//! `LARP_HEAPFEED_BEHIND=1` (off by default): the bytes of an enqueue's pages go into the card
//! buffer behind the title's render thread, on one worker.
//!
//! Each batch holds an [`InFlightGuard`] taken on the announcing thread, so the submission whose
//! lists read the pages waits for it as it waits for a copy running on any thread. The worker takes
//! batches in the order they came. A later announcement of the same bytes waits for the batch that
//! holds them ([`Behind::settle`]): the newer bytes always land last.
//!
//! What it rests on: the title leaves a page alone from its enqueue until the card has run the lists
//! that read it. `LARP_HEAPFEED_BEHIND_CHECK=1` sums the title's bytes at the hand-over and again
//! after the copy, and says how many batches changed between.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use super::InFlightGuard;
use super::fastcopy::Piece;

/// Below this a batch is copied where it is: waking the worker costs more.
pub(super) const LEAST: usize = 16 << 10;
/// How long the worker looks for a next batch before it sleeps.
const SPIN: Duration = Duration::from_micros(30);
/// Batches between two lines of the check.
const PER_LINE: u64 = 20_000;

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_HEAPFEED_BEHIND").is_ok_and(|v| v.trim() == "1"))
}

fn checking() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_HEAPFEED_BEHIND_CHECK").is_ok_and(|v| v.trim() == "1"))
}

struct Batch {
    pieces: Vec<Piece>,
    guard: InFlightGuard,
    /// With the check: the source's sum at the hand-over, and when that was.
    was: Option<(u64, Instant)>,
}

#[derive(Default)]
struct State {
    waiting: VecDeque<Batch>,
    /// The title ranges of every batch not yet landed, the one being copied first.
    spans: VecDeque<Vec<(usize, usize)>>,
    asleep: bool,
    settling: usize,
}

pub(super) struct Behind {
    state: Mutex<State>,
    /// Batches not yet landed: asked with no lock at every announcement.
    pending: AtomicUsize,
    came: Condvar,
    landed: Condvar,
    copy: fn(usize, *mut u8, usize),
    started: OnceLock<bool>,
}

/// Batches, bytes, batches whose source changed before the copy ended, and nanoseconds from
/// hand-over to landing (sum, most).
static CHECKED: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

/// A sum of title memory for the check, which any changed eight bytes change.
fn sum(pieces: &[Piece]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut add = |v: u64| h = (h ^ v).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29);
    for p in pieces {
        for at in (p.src..p.src + p.len / 8 * 8).step_by(8) {
            // SAFETY: inside the piece, which the title's heap holds; the title may write it
            // meanwhile, which is what the check looks for.
            add(unsafe { (at as *const u64).read_volatile() });
        }
        for at in p.src + p.len / 8 * 8..p.src + p.len {
            // SAFETY: as above.
            add(u64::from(unsafe { (at as *const u8).read_volatile() }));
        }
    }
    h
}

impl Behind {
    pub(super) fn new(copy: fn(usize, *mut u8, usize)) -> Self {
        Behind {
            state: Mutex::default(),
            pending: AtomicUsize::new(0),
            came: Condvar::new(),
            landed: Condvar::new(),
            copy,
            started: OnceLock::new(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether the worker runs (started at the first asking).
    pub(super) fn ready(&'static self) -> bool {
        *self.started.get_or_init(|| {
            std::thread::Builder::new().name("larp-heapfeed-behind".into()).spawn(move || self.serve()).is_ok()
        })
    }

    /// Hands `pieces` over; `guard` is let go once they have landed.
    pub(super) fn hand(&'static self, pieces: Vec<Piece>, guard: InFlightGuard) {
        let was = checking().then(|| (sum(&pieces), Instant::now()));
        let spans = pieces.iter().map(|p| (p.src, p.src + p.len)).collect();
        let mut state = self.state();
        state.waiting.push_back(Batch { pieces, guard, was });
        state.spans.push_back(spans);
        self.pending.fetch_add(1, Ordering::Release);
        let wake = std::mem::take(&mut state.asleep);
        drop(state);
        if wake {
            self.came.notify_one();
        }
    }

    /// Returns once no batch handed over before holds a byte of title memory `[from, to)`.
    #[inline]
    pub(super) fn settle(&self, from: usize, to: usize) {
        if self.pending.load(Ordering::Acquire) != 0 {
            self.settle_slow(from, to);
        }
    }

    #[cold]
    #[inline(never)]
    fn settle_slow(&self, from: usize, to: usize) {
        let mut state = self.state();
        while state.spans.iter().flatten().any(|&(a, b)| a < to && b > from) {
            state.settling += 1;
            state = self.landed.wait(state).unwrap_or_else(|e| e.into_inner());
            state.settling -= 1;
        }
    }

    fn next(&self) -> Batch {
        let idle = Instant::now();
        while self.pending.load(Ordering::Acquire) == 0 && idle.elapsed() < SPIN {
            std::hint::spin_loop();
        }
        let mut state = self.state();
        loop {
            if let Some(batch) = state.waiting.pop_front() {
                state.asleep = false;
                return batch;
            }
            state.asleep = true;
            state = self.came.wait(state).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn serve(&'static self) {
        // The submission waits for this thread, and runs above normal itself.
        #[cfg(windows)]
        {
            use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL};
            // SAFETY: this thread's own pseudo-handle.
            let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
        }
        loop {
            let Batch { pieces, guard, was } = self.next();
            for p in &pieces {
                (self.copy)(p.src, p.dst as *mut u8, p.len);
            }
            // Its locked subtraction drains the write-combined stores before a waiting submission
            // goes on, as for a copy on the announcing thread (`direct_write_rebar`).
            drop(guard);
            let mut state = self.state();
            state.spans.pop_front();
            self.pending.fetch_sub(1, Ordering::Release);
            let settling = state.settling != 0;
            drop(state);
            if settling {
                self.landed.notify_all();
            }
            if let Some((sum_was, at)) = was {
                checked(&pieces, sum_was, at.elapsed());
            }
        }
    }
}

fn checked(pieces: &[Piece], was: u64, took: Duration) {
    let took = took.as_nanos() as u64;
    let batches = CHECKED[0].fetch_add(1, Ordering::Relaxed) + 1;
    CHECKED[1].fetch_add(pieces.iter().map(|p| p.len as u64).sum(), Ordering::Relaxed);
    CHECKED[3].fetch_add(took, Ordering::Relaxed);
    CHECKED[4].fetch_max(took, Ordering::Relaxed);
    if sum(pieces) != was && CHECKED[2].fetch_add(1, Ordering::Relaxed) < 20 {
        tracing::warn!(pieces = pieces.len(), first = pieces[0].src, "heap copies behind: the title changed a page before its copy ended");
    }
    if batches % PER_LINE == 0 {
        let n = |i: usize| CHECKED[i].load(Ordering::Relaxed);
        tracing::info!(
            "heap copies behind (LARP_HEAPFEED_BEHIND_CHECK), since the start: {batches} batches, {:.1} KB each, {} changed \
             before their copy ended, landed after {:.0} us on average, {:.0} us at most",
            n(1) as f64 / 1e3 / batches as f64,
            n(2),
            n(3) as f64 / 1e3 / batches as f64,
            n(4) as f64 / 1e3,
        );
    }
}

pub(super) fn shared() -> &'static Behind {
    static BEHIND: OnceLock<Behind> = OnceLock::new();
    BEHIND.get_or_init(|| Behind::new(super::take))
}
