//! `LARP_MIP_RELEASE_LATER` (live, on by default): a mip handle the title gives back
//! ([`super::release`]) is taken apart by a worker after the next submission, not by the title's
//! render thread.
//!
//! Late is safe: until the worker has it the handle keeps its record, its index and its texture, so
//! nothing it holds is freed or used again early. What it rests on: the title does not use a handle
//! it has given back. `LARP_MIP_RELEASE_CHECK=1` looks for such a use and warns of it.
//!
//! The handles' lock is taken for one handle at a time, so the title's threads wait for one at most.

use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::{Acquire, Relaxed, Release}};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::thread::Thread;
use std::time::Instant;

/// With this many waiting (no submission comes) a handle is released where it is.
const MOST: usize = 512;
/// Releases between two lines of the check.
const PER_LINE: u64 = 5_000;

struct Given {
    handle: u64,
    /// With the check: when it was given back.
    at: Option<Instant>,
}

static GIVEN: Mutex<VecDeque<Given>> = Mutex::new(VecDeque::new());
static WAITING: AtomicUsize = AtomicUsize::new(0);
static WORKER: OnceLock<Option<Thread>> = OnceLock::new();

/// With the check: the handles given back whose release has not begun.
static LEAVING: Mutex<Option<HashSet<u64>>> = Mutex::new(None);
/// Releases, uses of a handle given back, microseconds until the release (sum, most).
static CHECKED: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn checking() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_MIP_RELEASE_CHECK").is_ok_and(|v| v.trim() == "1"))
}

fn worker() -> Option<&'static Thread> {
    WORKER
        .get_or_init(|| {
            std::thread::Builder::new().name("larp-mip-release".into()).spawn(serve).ok().map(|t| t.thread().clone())
        })
        .as_ref()
}

/// Leaves `handle` to the worker; false: the caller releases it.
pub(super) fn give(handle: u64) -> bool {
    crate::live::MIP_RELEASE_LATER.on() && worker().is_some() && queue(handle)
}

fn queue(handle: u64) -> bool {
    let at = checking().then(Instant::now);
    let mut given = lock(&GIVEN);
    if given.len() >= MOST {
        return false;
    }
    if at.is_some() {
        lock(&LEAVING).get_or_insert_default().insert(handle);
    }
    given.push_back(Given { handle, at });
    WAITING.fetch_add(1, Release);
    true
}

/// A submission took the handles' copies: what was given back until now can go.
pub(super) fn submitted() {
    if WAITING.load(Acquire) != 0
        && let Some(worker) = worker()
    {
        worker.unpark();
    }
}

fn serve() {
    // It takes the handles' lock, which the title's threads wait for: put aside with it in hand by busier threads above
    // it, it would hold them all until Windows lets a starved thread run, seconds later.
    #[cfg(windows)]
    {
        use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL};
        // SAFETY: this thread's own pseudo-handle.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
    }
    loop {
        std::thread::park();
        run();
    }
}

/// Releases every handle waiting.
fn run() {
    loop {
        let Some(Given { handle, at }) = lock(&GIVEN).pop_front() else { return };
        WAITING.fetch_sub(1, Release);
        if let Some(at) = at {
            if let Some(leaving) = lock(&LEAVING).as_mut() {
                leaving.remove(&handle);
            }
            checked(at.elapsed().as_micros() as u64);
        }
        super::release_now(handle);
    }
}

/// The title or the layer asks for the record of `handle` (the check).
#[inline]
pub(super) fn asked(handle: u64) {
    if checking() && WAITING.load(Relaxed) != 0 {
        asked_slow(handle);
    }
}

#[cold]
#[inline(never)]
fn asked_slow(handle: u64) {
    if lock(&LEAVING).as_ref().is_some_and(|l| l.contains(&handle)) && CHECKED[1].fetch_add(1, Relaxed) < 20 {
        tracing::warn!(
            "mip handle {handle:#x} used after it was given back: {}",
            std::backtrace::Backtrace::force_capture()
        );
    }
}

fn checked(us: u64) {
    CHECKED[2].fetch_add(us, Relaxed);
    CHECKED[3].fetch_max(us, Relaxed);
    let n = CHECKED[0].fetch_add(1, Relaxed) + 1;
    if n % PER_LINE == 0 {
        let c = |i: usize| CHECKED[i].load(Relaxed);
        tracing::info!(
            "mip handles released later (LARP_MIP_RELEASE_CHECK), since the start: {n}, {} used after they were given \
             back, released after {} us on average, {} us at most",
            c(1),
            c(2) / n,
            c(3),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Kind, Range, hand_out, record, with_mips};
    use super::*;

    fn handed() -> u64 {
        // A 64x64 texture of one level, as the title describes it, or nothing the layer can lay out:
        // the handle and its record are the same.
        hand_out(&Range {
            kind: Kind::Whole,
            texinfo: 0,
            class: 0,
            desc: [0; 14],
            first: 0,
            size: 0,
            cpu_read: false,
            shifted: false,
            content: None,
        })
    }

    fn lives(handle: u64) -> bool {
        with_mips(|m| record(m, handle).is_ok())
    }

    /// One test: the queue is the process's.
    #[test]
    fn a_handle_given_back_lives_until_the_worker_has_it_and_no_handle_is_lost() {
        let (a, b, now) = (handed(), handed(), handed());
        crate::live::MIP_RELEASE_LATER.set(false);
        assert!(!give(a), "off: the caller releases it");
        super::super::release(now);
        assert!(!lives(now), "off: gone at once");

        assert!(queue(a) && queue(b));
        assert!(lives(a) && lives(b), "still whole, its index not free");
        let next = handed();
        assert!(next != a && next != b);
        run();
        assert!(!lives(a) && !lives(b) && lives(next));
        assert_eq!(WAITING.load(Relaxed), 0);

        // Full: the caller does it.
        let many: Vec<u64> = (0..MOST).map(|_| handed()).collect();
        assert!(many.iter().all(|&h| queue(h)));
        assert!(!queue(next));
        // The worker is woken by a submission and takes them all.
        submitted();
        let end = Instant::now() + std::time::Duration::from_secs(10);
        while many.iter().any(|&h| lives(h)) {
            assert!(Instant::now() < end, "the worker released them");
            std::thread::yield_now();
        }
        super::super::release(next);
        assert!(!lives(next));
        crate::live::MIP_RELEASE_LATER.set(true);
    }
}
