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

pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_MIP_WAITS").is_ok_and(|v| v.trim() == "1"))
}

/// When a change passed each step, while measuring; all `None` otherwise.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Steps {
    opened: Option<Instant>,
    /// The title made its first read of it.
    read: Option<Instant>,
    /// The last of its reads was put in a storage queue.
    queued: Option<Instant>,
    /// The title gave the queue free to run (its Submit).
    submitted: Option<Instant>,
    /// A worker started the last of them.
    started: Option<Instant>,
    /// The last of its reads was in, its bytes detiled.
    landed: Option<Instant>,
}

/// Where a late texture spent its time, in the order of [`Steps`]; the last: held back with its bytes in (its issue, an
/// earlier change of its handle).
const WHERE: [&str; 6] = [
    "before the title read it", "read but not queued", "queued but not submitted", "in the storage queue",
    "being loaded", "in but held back",
];
static LATE_IN: [AtomicU64; WHERE.len()] = [const { AtomicU64::new(0) }; WHERE.len()];

impl Steps {
    pub(crate) fn opened() -> Self {
        Self { opened: on().then(Instant::now), ..Self::default() }
    }

    pub(crate) fn read(&mut self) {
        if self.opened.is_some() && self.read.is_none() {
            self.read = Some(Instant::now());
        }
    }

    /// One of its buffers is in, last queued, submitted and started at these times.
    pub(crate) fn landed(&mut self, [queued, submitted, started]: [Option<Instant>; 3]) {
        if self.opened.is_some() {
            self.queued = self.queued.max(queued);
            self.submitted = self.submitted.max(submitted);
            self.started = self.started.max(started);
            self.landed = Some(Instant::now());
        }
    }

    /// The step of [`WHERE`] that took the longest up to `now`.
    fn longest(&self, now: Instant) -> usize {
        let mut from = self.opened.unwrap_or(now);
        let mut most = (Duration::ZERO, 0);
        for (i, to) in [self.read, self.queued, self.submitted, self.started, self.landed, Some(now)].into_iter().enumerate() {
            let Some(to) = to else { continue };
            let took = to.saturating_duration_since(from);
            if took > most.0 {
                most = (took, i);
            }
            from = from.max(to);
        }
        most.1
    }
}

fn bucket(ms: u64) -> usize {
    BOUNDS.iter().position(|&b| ms <= b).unwrap_or(BOUNDS.len())
}

/// A change is complete: it brought levels (`grew`) or gave some up, from the kept textures (`found`)
/// or by reads.
pub(crate) fn complete(steps: Steps, grew: bool, found: bool) {
    let Some(at) = steps.opened else { return };
    if !grew {
        GIVEN_UP.fetch_add(1, Relaxed);
    } else if found {
        KEPT.fetch_add(1, Relaxed);
    } else {
        let ms = at.elapsed().as_millis() as u64;
        READ[bucket(ms)].fetch_add(1, Relaxed);
        MOST_MS.fetch_max(ms, Relaxed);
        if ms > 200 {
            LATE_IN[steps.longest(Instant::now())].fetch_add(1, Relaxed);
        }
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
    let late: Vec<String> =
        WHERE.iter().zip(&LATE_IN).map(|(what, n)| format!("{what} {}", n.swap(0, Relaxed))).collect();
    let past = |ms: u64| n.iter().skip(bucket(ms) + 1).sum::<u64>();
    tracing::info!(
        "texture waits, 10 s: at once {}, read {}, half within {} ms, 90% {} ms, 99% {} ms, longest {} ms; past 200 ms \
         {}, past 1 s {}; given up {}; the late ones' longest step: {}",
        KEPT.swap(0, Relaxed),
        n.iter().sum::<u64>(),
        under(&n, 0.5, most),
        under(&n, 0.9, most),
        under(&n, 0.99, most),
        most,
        past(200),
        past(1_000),
        GIVEN_UP.swap(0, Relaxed),
        late.join(", "),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_texture_is_charged_to_its_longest_step() {
        let t = Instant::now();
        let at = |ms| Some(t + Duration::from_millis(ms));
        let now = t + Duration::from_millis(1_000);
        let of = |read, queued, submitted, started, landed| {
            Steps { opened: Some(t), read, queued, submitted, started, landed }.longest(now)
        };
        assert_eq!(of(at(700), at(710), at(711), at(715), at(720)), 0);
        assert_eq!(of(at(10), at(900), at(901), at(905), at(910)), 1);
        assert_eq!(of(at(10), at(20), at(970), at(980), at(990)), 2);
        assert_eq!(of(at(10), at(20), at(21), at(980), at(990)), 3);
        assert_eq!(of(at(10), at(20), at(21), at(30), at(990)), 4);
        assert_eq!(of(at(10), at(20), at(21), at(25), at(30)), 5);
        assert_eq!(of(None, None, None, None, None), 5);
    }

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
