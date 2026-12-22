//! How long the title's streamed textures wait for the levels it asked for (`LARP_MIP_WAITS=1`, off by default):
//! measuring only. A texture shows its coarser levels from the ask until its change is complete, so these are the
//! times a surface is seen blurred. Every ten seconds one line: the asks answered at once from the kept textures,
//! those read, and how long these took (a histogram's bounds), and the levels the title gave up meanwhile.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// Upper bounds, ms; the last bucket is past them all.
const BOUNDS: [u64; 11] = [17, 34, 67, 100, 200, 400, 700, 1_000, 2_000, 4_000, 8_000];
const EVERY: Duration = Duration::from_secs(10);

static KEPT: AtomicU64 = AtomicU64::new(0);
static READ: [AtomicU64; BOUNDS.len() + 1] = [const { AtomicU64::new(0) }; BOUNDS.len() + 1];
static MOST_MS: AtomicU64 = AtomicU64::new(0);
static GIVEN_UP: AtomicU64 = AtomicU64::new(0);

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_MIP_WAITS").is_ok_and(|v| v.trim() == "1"))
}

/// The time a change opens, while measuring.
pub(crate) fn opened() -> Option<Instant> {
    on().then(Instant::now)
}

fn bucket(ms: u64) -> usize {
    BOUNDS.iter().position(|&b| ms <= b).unwrap_or(BOUNDS.len())
}

/// A change is complete: opened at `at`, it brought levels (`grew`) or gave some up, from the kept textures (`found`)
/// or by reads.
pub(crate) fn complete(at: Option<Instant>, grew: bool, found: bool) {
    let Some(at) = at else { return };
    if !grew {
        GIVEN_UP.fetch_add(1, Relaxed);
    } else if found {
        KEPT.fetch_add(1, Relaxed);
    } else {
        let ms = at.elapsed().as_millis() as u64;
        READ[bucket(ms)].fetch_add(1, Relaxed);
        MOST_MS.fetch_max(ms, Relaxed);
    }
    say();
}

/// The bound under which `share` of `counts` lie, ms (`most` for the last bucket).
fn under(counts: &[u64], share: f64, most: u64) -> u64 {
    let all: u64 = counts.iter().sum();
    let mut seen = 0;
    for (i, n) in counts.iter().enumerate() {
        seen += n;
        if seen as f64 >= all as f64 * share {
            return BOUNDS.get(i).copied().unwrap_or(most).min(most);
        }
    }
    0
}

fn say() {
    static LAST: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    let Ok(mut last) = LAST.try_lock() else { return };
    if last.get_or_insert_with(Instant::now).elapsed() < EVERY {
        return;
    }
    *last = Some(Instant::now());
    let n = READ.each_ref().map(|c| c.swap(0, Relaxed));
    let most = MOST_MS.swap(0, Relaxed);
    let past = |ms: u64| n.iter().skip(bucket(ms) + 1).sum::<u64>();
    tracing::info!(
        "texture waits, 10 s: at once {}, read {}, half within {} ms, 90% {} ms, 99% {} ms, longest {} ms; past 200 ms \
         {}, past 1 s {}; given up {}",
        KEPT.swap(0, Relaxed),
        n.iter().sum::<u64>(),
        under(&n, 0.5, most),
        under(&n, 0.9, most),
        under(&n, 0.99, most),
        most,
        past(200),
        past(1_000),
        GIVEN_UP.swap(0, Relaxed),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_are_counted_under_their_bounds() {
        assert_eq!((bucket(0), bucket(17), bucket(18), bucket(8_000), bucket(8_001)), (0, 0, 1, 10, 11));
        let mut n = [0u64; BOUNDS.len() + 1];
        (n[0], n[4], n[11]) = (50, 45, 5);
        assert_eq!(under(&n, 0.5, 9_000), 17);
        assert_eq!(under(&n, 0.9, 9_000), 200);
        assert_eq!(under(&n, 0.99, 9_000), 9_000);
        assert_eq!(under(&[0; 12], 0.5, 0), 0);
    }
}
