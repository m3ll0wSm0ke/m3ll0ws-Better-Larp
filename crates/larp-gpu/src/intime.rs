//! The wait before a game tick while the card is the limit, timed by whether the card ran dry (`LARP_REFLEX_GUARD`).
//!
//! The driver's Reflex sleep starts each tick as late as the frame before it lets it, so that nothing queues and input is fresh. Where the
//! processor's part of a frame varies by some milliseconds (a police fight), that is too late half of the time: the card has finished and
//! stands idle until the next frame's first lists come (3.5 ms a frame measured). Here the wait shortens by [`DOWN_US`] each time the card had
//! run dry before a frame's first lists were sent, and grows by [`UP_US`] each time it had not: about one frame in six finds the card dry, for
//! a third of a millisecond on average, and still hardly anything queues up.
//!
//! The game's simulation of a frame cannot overlap the one before it: a wait and the simulation after it must fit into the frame together, or the
//! wait makes the frame late by itself (the driver's sleep does that in fights, where the simulation takes 24 to 37 ms). So the wait is never
//! longer than what the simulation leaves of the frame limit, less [`SPARE_US`]; in a heavy fight that is none. While frames keep to the limit the driver's own sleep is used as before.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::Instant;

const DOWN_US: u32 = 500;
const UP_US: u32 = 100;
/// How much earlier than the driver the first wait is.
const EARLIER_US: u32 = 2_000;
/// What stays free of the frame beside the simulation and the wait.
const SPARE_US: u32 = 3_000;
/// How fast the longest simulation seen lately is forgotten, a frame.
const FORGET_US: u32 = 150;
/// The longest wait: a tick is never held longer than this, whatever was counted.
const MOST_US: u32 = 25_000;

/// Frame time against the limit, over about eight frames: above the first the card is the limit, below the second it is not any more.
const OVER: f64 = 1.03;
const UNDER: f64 = 1.005;

pub(crate) struct Guard {
    last: Option<Instant>,
    frame_us: f64,
    over: bool,
    hold_us: u32,
    /// The longest simulation lately.
    sim_us: u32,
}

impl Guard {
    pub(crate) const fn new() -> Self {
        Self { last: None, frame_us: 0.0, over: false, hold_us: 0, sim_us: 0 }
    }

    /// A tick is about to begin. `limit_us` is the frame limit's interval (0: none), `slept_us` what the driver slept before the last one. What to
    /// wait instead of the driver's sleep; `None`: the driver's sleep as ever.
    fn tick(&mut self, now: Instant, limit_us: u32, slept_us: u64) -> Option<u32> {
        let Some(last) = self.last.replace(now) else { return None };
        let us = now.saturating_duration_since(last).as_micros() as f64;
        // A pause or a load is no frame.
        if us > 250_000.0 {
            *self = Self { last: Some(now), ..Self::new() };
            return None;
        }
        self.frame_us = if self.frame_us == 0.0 { us } else { self.frame_us + (us - self.frame_us) / 8.0 };
        let limit = f64::from(limit_us);
        let was = self.over;
        self.over = self.frame_us > limit * if was { UNDER } else { OVER };
        if self.over && !was {
            // From where the driver stood, a little earlier.
            self.hold_us = u32::try_from(slept_us).unwrap_or(MOST_US).saturating_sub(EARLIER_US).min(MOST_US);
        }
        self.over.then(|| {
            self.hold_us = self.hold_us.min(limit_us.saturating_sub(self.sim_us).saturating_sub(SPARE_US));
            self.hold_us
        })
    }

    /// A tick's simulation took `us`.
    fn simulated(&mut self, us: u32) {
        self.sim_us = us.max(self.sim_us.saturating_sub(FORGET_US));
    }

    /// A frame's first lists are about to be sent; `dry`: the card had run everything sent before.
    fn sent(&mut self, dry: bool) {
        if self.over {
            self.hold_us = if dry { self.hold_us.saturating_sub(DOWN_US) } else { (self.hold_us + UP_US).min(MOST_US) };
        }
    }
}

static GUARD: Mutex<Guard> = Mutex::new(Guard::new());
/// The frame being submitted has sent nothing yet.
static FIRST: AtomicBool = AtomicBool::new(false);
/// Frames seen, those that found the card dry, waits made and their microseconds, for the log.
static SEEN: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// As [`Guard::tick`], with the switch on.
pub(crate) fn before_tick(limit_us: u32, slept_us: u64) -> Option<u32> {
    if !crate::live::REFLEX_GUARD.on() {
        return None;
    }
    let hold = GUARD.lock().unwrap_or_else(|e| e.into_inner()).tick(Instant::now(), limit_us, slept_us);
    if let Some(us) = hold {
        SEEN[2].fetch_add(1, Relaxed);
        SEEN[3].fetch_add(u64::from(us), Relaxed);
    }
    hold
}

/// The tick that began (after its wait) has handed its frame on.
pub(crate) fn simulated(us: u64) {
    if crate::live::REFLEX_GUARD.on() {
        GUARD.lock().unwrap_or_else(|e| e.into_inner()).simulated(u32::try_from(us).unwrap_or(u32::MAX).min(200_000));
    }
}

/// The title's submit thread begins a frame.
pub(crate) fn submission_begins() {
    FIRST.store(true, Relaxed);
}

/// Lists are about to go to the graphics queue: `dry` is asked for the first of a frame only.
#[inline]
pub(crate) fn sending(dry: impl FnOnce() -> bool) {
    if FIRST.load(Relaxed) && FIRST.swap(false, Relaxed) {
        let dry = dry();
        let frames = SEEN[0].fetch_add(1, Relaxed) + 1;
        SEEN[1].fetch_add(u64::from(dry), Relaxed);
        GUARD.lock().unwrap_or_else(|e| e.into_inner()).sent(dry);
        if frames.is_multiple_of(300) {
            let [_, dry, waits, us] = [0, 1, 2, 3].map(|i| SEEN[i].swap(0, Relaxed));
            tracing::info!(
                dry_of_300 = dry,
                own_waits = waits,
                own_wait_ms = us as f64 / 1000.0 / waits.max(1) as f64,
                on = crate::live::REFLEX_GUARD.on(),
                "frame starts: the card had run dry before the first lists of so many frames"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A card that needs `card` ms a frame and a processor part that varies: frame time, frames dry and queued ms with waits by `hold`.
    fn run(card: f64, mut cpu: impl FnMut(usize) -> f64, own: bool) -> (f64, usize, f64) {
        let (mut g, base) = (Guard::new(), Instant::now());
        let (mut tick, mut free, mut dry_n, mut queued, mut start, n) = (0.0f64, 0.0f64, 0, 0.0, 0.0, 4000);
        for i in 0..n {
            let hold = g.tick(base + Duration::from_micros((tick * 1000.0) as u64), 33_333, 9_000).filter(|_| own).unwrap_or(0);
            let sent = tick + f64::from(hold) / 1000.0 + cpu(i);
            let dry = sent > free;
            g.sent(dry);
            if i == n / 2 {
                start = free;
            }
            if i > n / 2 {
                dry_n += usize::from(dry);
                queued += (free - sent).max(0.0);
            }
            free = sent.max(free) + card;
            // The title begins the next tick once this frame is sent, at most one frame ahead of the card.
            tick = sent.max(free - 2.0 * card);
        }
        ((free - start) / (n / 2) as f64, dry_n, queued / (n / 2) as f64)
    }

    #[test]
    fn a_varying_processor_part_hardly_ever_leaves_the_card_dry_and_nothing_queues_up() {
        let mut seed = 7u32;
        let mut vary = move |_| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            20.0 + f64::from(seed >> 16 & 1023) / 128.0
        };
        let (frame, dry, queued) = run(38.0, &mut vary, true);
        assert!(frame < 38.5, "{frame}");
        assert!((60..500).contains(&dry), "{dry} of 2000");
        let (_, _, without) = run(38.0, &mut vary, false);
        assert!(queued < 12.0 && without > queued + 20.0, "queued {queued} against {without} ms");
    }

    #[test]
    fn a_slow_processor_part_is_never_held_back() {
        let (frame, _, _) = run(30.0, |_| 40.0, true);
        assert!(frame < 40.1, "{frame}");
    }

    #[test]
    fn a_wait_never_takes_time_the_simulation_needs() {
        let (mut g, mut at) = (Guard::new(), Instant::now());
        let mut next = |g: &mut Guard, sim: u32| {
            at += Duration::from_micros(40_000);
            g.simulated(sim);
            let hold = g.tick(at, 33_333, 25_000);
            g.sent(false);
            hold
        };
        let light: Vec<_> = (0..200).map(|_| next(&mut g, 15_000)).collect();
        assert_eq!(light.last(), Some(&Some(33_333 - 15_000 - SPARE_US)), "as much as fits");
        assert_eq!(next(&mut g, 24_000), Some(33_333 - 24_000 - SPARE_US));
        assert_eq!(next(&mut g, 34_000), Some(0), "a fight: none");
        assert!(next(&mut g, 20_000).unwrap() == 0, "and not at once again");
        let later = (0..100).map(|_| next(&mut g, 20_000)).last().unwrap().unwrap();
        assert!((7_000..=10_333).contains(&later), "{later}");
    }

    #[test]
    fn frames_at_the_limit_keep_the_drivers_sleep_and_a_pause_starts_over() {
        let (mut g, t) = (Guard::new(), Instant::now());
        for i in 0..100 {
            assert_eq!(g.tick(t + Duration::from_micros(33_333 * i), 33_333, 9_000), None);
        }
        let mut at = t + Duration::from_micros(33_333 * 99);
        let own = (0..40).filter_map(|_| { at += Duration::from_micros(40_000); g.tick(at, 33_333, 9_000) }).next();
        assert_eq!(own, Some(7_000), "from the driver's sleep, a little earlier");
        assert_eq!(g.tick(at + Duration::from_secs(2), 33_333, 9_000), None);
        assert_eq!((g.over, g.hold_us), (false, 0));
    }
}
