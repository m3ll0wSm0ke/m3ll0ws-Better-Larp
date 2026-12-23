//! Fresh input without Reflex (`LARP_LATE_TICK`). While the game holds its frame limit, a frame
//! is ready before its turn and lies waiting for it, and the input in it grows old: about 20 ms
//! at 30 fps. Here the wait goes to the front: a game tick begins later by what its frame would
//! have waited, so that a frame is ready [`READY_US`] before its turn.
//!
//! The hold grows slowly, and only after three seconds without a tight frame; it is halved at
//! once when a frame comes close to its turn or misses it. Where frames do not hold the limit nothing lies waiting, and no tick is held.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Instant;

/// How long before its turn a frame should be ready: room for a frame that takes longer.
const READY_US: u32 = 9_000;
/// Closer than this to its turn: the hold is halved.
const TIGHT_US: u32 = 4_000;
/// The most the hold grows by a frame.
const UP_US: u32 = 100;
/// The shortest wait of this many frames counts: three seconds at 30 fps. With 12 frames the
/// hold was back at its longest right after each tight frame, and a drive lost 0.4 fps.
const LOOK: usize = 90;
/// The longest hold, and of the frame's time the share it never passes.
const MOST_US: u32 = 20_000;
const SHARE: (u32, u32) = (3, 5);

struct Hold {
    /// When the frames on their way to the submit thread were ready.
    ready: VecDeque<Instant>,
    waited: VecDeque<u32>,
    us: u32,
}

static HOLD: Mutex<Hold> = Mutex::new(Hold { ready: VecDeque::new(), waited: VecDeque::new(), us: 0 });

impl Hold {
    /// The submit thread took a frame that had been ready for `waited` microseconds.
    fn took(&mut self, waited: u32, limit_us: u32) {
        self.waited.push_back(waited);
        while self.waited.len() > LOOK {
            self.waited.pop_front();
        }
        if limit_us == 0 {
            self.us = 0;
        } else if waited < TIGHT_US {
            self.us /= 2;
            // What was seen under the longer hold does not count for the shorter one.
            self.waited.clear();
        } else if self.waited.len() == LOOK {
            let least = self.waited.iter().copied().min().unwrap_or(0);
            if least > READY_US {
                self.us += UP_US.min((least - READY_US) / 4);
            }
            self.us = self.us.min(MOST_US).min(limit_us / SHARE.1 * SHARE.0);
        }
    }
}

fn hold() -> std::sync::MutexGuard<'static, Hold> {
    HOLD.lock().unwrap_or_else(|e| e.into_inner())
}

/// The render thread has a frame ready for the submit thread.
pub(crate) fn ready() {
    if crate::live::LATE_TICK.on() {
        let mut hold = hold();
        hold.ready.push_back(Instant::now());
        while hold.ready.len() > 8 {
            hold.ready.pop_front();
        }
    }
}

/// The submit thread begins the oldest ready frame.
pub(crate) fn taken() {
    if crate::live::LATE_TICK.on() {
        let limit = crate::frame::limit_us();
        let mut hold = hold();
        // None ready: the frame limit is not what frames wait for.
        let waited = hold.ready.pop_front().map_or(0, |at| at.elapsed().as_micros().min(1_000_000) as u32);
        hold.took(waited, limit);
        if crate::delay::on() && crate::frame::current().is_multiple_of(150) {
            tracing::info!(
                held_us = hold.us,
                waited_us = waited,
                least_us = hold.waited.iter().copied().min(),
                "late tick (LARP_LATE_TICK): the hold now, and how long frames lie ready"
            );
        }
    }
}

/// A game tick is about to begin without Reflex: waits as long as its frame would have.
pub(crate) fn before_tick() {
    if !crate::live::LATE_TICK.on() || crate::pacing::active() {
        let mut hold = hold();
        hold.us = 0;
        hold.ready.clear();
        hold.waited.clear();
        return;
    }
    let us = hold().us;
    if us != 0 {
        crate::frame::sleep_precise(std::time::Duration::from_micros(u64::from(us)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new() -> Hold {
        Hold { ready: VecDeque::new(), waited: VecDeque::new(), us: 0 }
    }

    /// A game at `limit` whose frames take `work` from tick to ready; three frames on the way.
    fn run(hold: &mut Hold, frames: usize, limit: u32, mut work: impl FnMut(usize) -> u32) -> usize {
        let mut held: VecDeque<u32> = VecDeque::from([hold.us; 3]);
        let mut late = 0;
        for i in 0..frames {
            held.push_back(hold.us);
            let of = held.pop_front().unwrap();
            let waited = limit.saturating_sub(work(i) + of);
            late += usize::from(work(i) + of > limit);
            hold.took(waited, limit);
        }
        late
    }

    #[test]
    fn a_steady_game_is_held_until_its_frames_are_ready_shortly_before_their_turn() {
        let mut hold = new();
        assert_eq!(run(&mut hold, 600, 33_333, |_| 15_000), 0, "no frame is made late");
        let ready = 33_333 - 15_000 - hold.us;
        assert!((TIGHT_US..=READY_US + 500).contains(&ready), "ready {ready} us before its turn");
    }

    #[test]
    fn a_game_that_misses_its_limit_is_not_held() {
        let mut hold = new();
        run(&mut hold, 600, 33_333, |_| 15_000);
        run(&mut hold, 40, 33_333, |_| 40_000);
        assert_eq!(hold.us, 0);
        run(&mut hold, 600, 33_333, |_| 32_000);
        assert_eq!(hold.us, 0, "ready just in time already");
    }

    #[test]
    fn after_a_tight_frame_the_hold_does_not_grow_for_three_seconds() {
        let mut hold = new();
        run(&mut hold, 900, 33_333, |_| 15_000);
        let before = hold.us;
        hold.took(1_000, 33_333);
        assert_eq!(hold.us, before / 2);
        for _ in 0..LOOK - 1 {
            hold.took(20_000, 33_333);
        }
        assert_eq!(hold.us, before / 2);
        hold.took(20_000, 33_333);
        assert!(hold.us > before / 2);
    }

    #[test]
    fn uneven_frames_leave_room_for_the_longer_ones() {
        let mut hold = new();
        // Every tenth frame takes 5 ms more.
        let late = run(&mut hold, 2_000, 33_333, |i| if i % 10 == 0 { 20_000 } else { 15_000 });
        assert_eq!(late, 0);
        assert!(hold.us > 2_000, "{}", hold.us);
    }

    #[test]
    fn the_hold_never_takes_more_than_its_share_and_ends_without_a_limit() {
        let mut hold = new();
        run(&mut hold, 3_000, 33_333, |_| 0);
        assert!(hold.us <= 33_333 / SHARE.1 * SHARE.0 && hold.us <= MOST_US);
        hold.took(30_000, 0);
        assert_eq!(hold.us, 0);
    }
}
