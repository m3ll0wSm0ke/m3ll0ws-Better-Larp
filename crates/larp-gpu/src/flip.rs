//! `LARP_FLIP=<name>[,<name>...]` (a measuring aid, off by default): the named live switches
//! (`crate::live`) go on and off together every `LARP_FLIP_MS` (2000) while the game runs, so both
//! sides of a comparison see the same scene. The order is on/off balanced against drift
//! ([`turn`]). Each block's end is a log line: which side it was, how long it lasted, and what the
//! table lists cost in it on all threads.

use std::cell::Cell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

static FLIPPING: AtomicBool = AtomicBool::new(false);

/// One thread's binds of table lists: how many, and their ticks.
#[repr(align(64))]
struct Mine([AtomicU64; 2]);
static THREADS: Mutex<Vec<&'static Mine>> = Mutex::new(Vec::new());
thread_local! {
    static MINE: Cell<Option<&'static Mine>> = const { Cell::new(None) };
}

fn mine() -> &'static Mine {
    MINE.get().unwrap_or_else(|| {
        let mine: &'static Mine = Box::leak(Box::new(Mine([const { AtomicU64::new(0) }; 2])));
        THREADS.lock().unwrap_or_else(|e| e.into_inner()).push(mine);
        MINE.set(Some(mine));
        mine
    })
}

fn ticks() -> u64 {
    #[allow(unused_unsafe)]
    // SAFETY: every x86-64 processor has it.
    unsafe {
        core::arch::x86_64::_rdtsc()
    }
}

/// The time of one bind's table lists, added when it goes; none while nothing flips.
pub(crate) struct Timed(u64);

#[inline]
pub(crate) fn timed() -> Option<Timed> {
    FLIPPING.load(Relaxed).then(|| Timed(ticks()))
}

impl Drop for Timed {
    fn drop(&mut self) {
        let [n, sum] = &mine().0;
        // (Only its own thread writes them.)
        n.store(n.load(Relaxed) + 1, Relaxed);
        sum.store(sum.load(Relaxed) + ticks().wrapping_sub(self.0), Relaxed);
    }
}

fn totals() -> [u64; 2] {
    THREADS.lock().unwrap_or_else(|e| e.into_inner()).iter().fold([0; 2], |a, m| [a[0] + m.0[0].load(Relaxed), a[1] + m.0[1].load(Relaxed)])
}

/// Whether block `n` is an "on" block (off on on off, on off off on, ...): in every four blocks
/// both sides come twice and at the same mean time, and a slow drift falls out over eight.
fn turn(n: u64) -> bool {
    n.count_ones() % 2 == 1
}

/// Starts the flipping, if it is asked for. Called once, before the title runs.
pub fn start() {
    let Some(names) = std::env::var("LARP_FLIP").ok().filter(|v| !v.trim().is_empty()) else { return };
    let ms = std::env::var("LARP_FLIP_MS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(2000u64).max(100);
    let mut switches = Vec::new();
    for name in names.split(',').map(str::trim) {
        match crate::live::named(name) {
            Some(s) => switches.push(s),
            None => tracing::warn!(name, "flip: no live switch of this name"),
        }
    }
    if switches.is_empty() {
        return;
    }
    let spawned = std::thread::Builder::new().name("larp-flip".into()).spawn(move || {
        FLIPPING.store(true, Relaxed);
        tracing::info!(names, ms, "flip: these switches go on and off while the game runs (LARP_FLIP)");
        for n in 0u64.. {
            let on = turn(n);
            for s in &switches {
                s.set(on);
            }
            let (from, at, before) = (ticks(), Instant::now(), totals());
            std::thread::sleep(Duration::from_millis(ms));
            let (now, us) = (totals(), at.elapsed().as_micros() as u64);
            let per_us = (ticks() - from) as f64 / us as f64;
            tracing::info!(
                n,
                on,
                us,
                binds = now[0] - before[0],
                binds_us = ((now[1] - before[1]) as f64 / per_us) as u64,
                "flip: block over"
            );
        }
    });
    if spawned.is_err() {
        tracing::warn!("flip: no thread, nothing flips");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_sides_come_as_often_and_at_the_same_mean_time() {
        for four in 0..64 {
            let blocks: Vec<u64> = (four * 4..four * 4 + 4).collect();
            let on: Vec<_> = blocks.iter().copied().filter(|&n| turn(n)).collect();
            assert_eq!(on.len(), 2);
            assert_eq!(on.iter().sum::<u64>() * 2, blocks.iter().sum::<u64>());
        }
    }

    #[test]
    fn a_timed_bind_is_counted_on_its_thread() {
        std::thread::spawn(|| {
            drop(Timed(ticks()));
            drop(Timed(ticks()));
            assert_eq!(mine().0[0].load(Relaxed), 2);
        })
        .join()
        .unwrap();
    }
}
