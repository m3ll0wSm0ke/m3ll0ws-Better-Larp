//! Presses Player (A) for the player at the title's start screen
//! ("ACCOUNT PICKER (Y)  PLAYER (A)"), which the title shows once its
//! pipelines are loaded, in story and multiplayer starts alike.
//!
//! When: the title gets no input while its first pipelines are made
//! (`larp_gpu::pipeline::holding_input`); the start screen is up once that
//! hold ends. Nothing is pressed while any pipeline is still queued (the
//! screen's count under 100%, `larp_gpu::pipeline::pipelines_waiting`): A
//! is pressed once every one is made and none has been queued for a second
//! (150 ms), again every 2.5 s, until
//! the title asks for its player (`XUserAddAsync`, which pressing A or Y
//! leads to), and at most four times. It stops at once, for the rest of the
//! run, when the player presses a button or key, when the world is on
//! screen, or with `LARP_AUTO_PLAYER=0`. With no hold seen (opt-in
//! `LARP_PIPELINE_DEMAND_ONLY=1`) nothing is pressed. If the title asked for
//! its player before the screen, A is pressed once only.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use super::A;

const SETTLE: Duration = Duration::from_millis(1000);
const PERIOD: Duration = Duration::from_millis(2500);
const PRESS: Duration = Duration::from_millis(150);
const MAX_PRESSES: u8 = 4;

/// What the poll saw this time.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Seen {
    /// The pipeline hold is on.
    pub hold: bool,
    /// The title gets no input now (the hold, or our F10 menu is open).
    pub blocked: bool,
    /// The world has been on screen.
    pub world: bool,
    /// The player pressed a button or key (before anything of ours).
    pub user: bool,
    /// The title has asked for its player.
    pub added: bool,
    /// Pipelines are queued and not made yet (the count is under 100%).
    pub compiling: bool,
}

#[derive(Debug, PartialEq)]
enum Phase {
    /// Before and during the hold.
    Waiting { saw_hold: bool },
    /// The start screen is up.
    Armed {
        since: Instant,
        added_before: bool,
        presses: u8,
        next: Instant,
        release: Option<Instant>,
    },
    Done,
}

#[derive(Debug)]
pub(super) struct Engage {
    phase: Phase,
}

impl Engage {
    pub(super) fn new(enabled: bool) -> Self {
        Self { phase: if enabled { Phase::Waiting { saw_hold: false } } else { Phase::Done } }
    }

    fn done(&mut self, why: &str) -> u32 {
        if self.phase != Phase::Done {
            tracing::info!("auto Player: {why}; no more presses this run");
        }
        self.phase = Phase::Done;
        0
    }

    /// The buttons to add to the title's pads now.
    pub(super) fn step(&mut self, now: Instant, seen: Seen) -> u32 {
        if self.phase == Phase::Done {
            return 0;
        }
        if seen.world {
            return self.done("the world is on screen");
        }
        if let Phase::Waiting { saw_hold } = &mut self.phase {
            if seen.hold {
                *saw_hold = true;
                return 0;
            }
            if !*saw_hold || seen.compiling {
                return 0;
            }
            tracing::info!(
                added_before = seen.added,
                "auto Player: pipelines 100% made, the start screen is up; pressing A (LARP_AUTO_PLAYER=0: off)"
            );
            self.phase = Phase::Armed {
                since: now,
                added_before: seen.added,
                presses: 0,
                next: now + SETTLE,
                release: None,
            };
        }
        let Phase::Armed { since, added_before, presses, next, release } = &mut self.phase else {
            return 0;
        };
        if seen.added && !*added_before {
            let (n, s) = (*presses, now.saturating_duration_since(*since).as_secs_f32());
            return self.done(&format!("the title took its player after {n} press(es), {s:.1} s"));
        }
        if seen.user {
            return self.done("you pressed a button or key yourself");
        }
        let max = if *added_before { 1 } else { MAX_PRESSES };
        if let Some(at) = *release {
            if now < at && !seen.blocked {
                return A;
            }
            *release = None;
            if *presses >= max {
                let n = *presses;
                return self.done(&format!("{n} press(es) made"));
            }
            return 0;
        }
        if seen.compiling {
            // More pipelines were queued: wait for 100% again, then the settle second.
            *next = (*next).max(now + SETTLE);
            return 0;
        }
        if seen.blocked || now < *next {
            return 0;
        }
        *presses += 1;
        *release = Some(now + PRESS);
        *next = now + PERIOD;
        tracing::info!(press = *presses, of = max, "auto Player: A pressed");
        A
    }
}

fn enabled() -> bool {
    !matches!(
        std::env::var("LARP_AUTO_PLAYER").ok().as_deref().map(str::trim),
        Some("0" | "false" | "off" | "no")
    )
}

static ENGAGE: Mutex<Option<Engage>> = Mutex::new(None);
/// The buttons [`poll`] last chose, for the pads the title is given.
static HELD: AtomicU32 = AtomicU32::new(0);

/// Steps the run's [`Engage`] once per hub poll.
pub(super) fn poll(seen: Seen) {
    let mut engage = ENGAGE.lock().unwrap_or_else(|e| e.into_inner());
    let engage = engage.get_or_insert_with(|| Engage::new(enabled()));
    HELD.store(engage.step(Instant::now(), seen), Ordering::Relaxed);
}

/// The buttons to add to every pad the title reads now.
pub(super) fn held() -> u32 {
    HELD.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }

    fn idle() -> Seen {
        Seen::default()
    }

    fn held() -> Seen {
        Seen { hold: true, blocked: true, ..Seen::default() }
    }

    #[test]
    fn nothing_is_pressed_before_and_during_the_pipeline_hold() {
        let t0 = Instant::now();
        let mut e = Engage::new(true);
        assert_eq!(e.step(at(t0, 0), idle()), 0, "the intro, before any hold");
        assert_eq!(e.step(at(t0, 5000), idle()), 0);
        assert_eq!(e.step(at(t0, 6000), held()), 0);
        assert_eq!(e.step(at(t0, 60_000), held()), 0);
    }

    #[test]
    fn a_is_pressed_a_second_after_the_hold_ends_and_released() {
        let t0 = Instant::now();
        let mut e = Engage::new(true);
        e.step(at(t0, 0), held());
        assert_eq!(e.step(at(t0, 100), idle()), 0, "the screen settles first");
        assert_eq!(e.step(at(t0, 900), idle()), 0);
        assert_eq!(e.step(at(t0, 1100), idle()), A);
        assert_eq!(e.step(at(t0, 1200), idle()), A, "held 150 ms");
        assert_eq!(e.step(at(t0, 1260), idle()), 0, "then up");
    }

    #[test]
    fn a_is_pressed_only_once_the_pipelines_are_100_percent_made() {
        let t0 = Instant::now();
        let mut e = Engage::new(true);
        let compiling = Seen { compiling: true, ..idle() };
        e.step(at(t0, 0), held());
        assert_eq!(e.step(at(t0, 100), compiling), 0, "the hold ended with pipelines still queued");
        assert_eq!(e.step(at(t0, 5000), compiling), 0, "still under 100%");
        assert_eq!(e.step(at(t0, 5100), idle()), 0, "100%: the screen settles first");
        assert_eq!(e.step(at(t0, 5900), compiling), 0, "more were queued");
        assert_eq!(e.step(at(t0, 6200), idle()), 0, "a second from the last queued one is not up yet");
        assert_eq!(e.step(at(t0, 6950), idle()), A, "a second at 100%");
    }

    #[test]
    fn it_stops_once_the_title_asks_for_its_player() {
        let t0 = Instant::now();
        let mut e = Engage::new(true);
        e.step(at(t0, 0), held());
        e.step(at(t0, 100), idle());
        assert_eq!(e.step(at(t0, 1100), idle()), A);
        let added = Seen { added: true, ..idle() };
        assert_eq!(e.step(at(t0, 1150), added), 0, "released at once");
        assert_eq!(e.step(at(t0, 10_000), idle()), 0, "and never again");
    }

    #[test]
    fn a_lost_press_is_tried_again_up_to_four_times() {
        let t0 = Instant::now();
        let mut e = Engage::new(true);
        e.step(at(t0, 0), held());
        e.step(at(t0, 100), idle());
        let mut presses = 0;
        let mut was = 0;
        for ms in (100..30_000).step_by(50) {
            let now = e.step(at(t0, ms), idle());
            if now == A && was == 0 {
                presses += 1;
            }
            was = now;
        }
        assert_eq!(presses, MAX_PRESSES);
    }

    #[test]
    fn a_title_that_asked_before_the_screen_gets_one_press() {
        let t0 = Instant::now();
        let mut e = Engage::new(true);
        let early = Seen { added: true, ..idle() };
        e.step(at(t0, 0), Seen { added: true, ..held() });
        e.step(at(t0, 100), early);
        let mut presses = 0;
        let mut was = 0;
        for ms in (100..30_000).step_by(50) {
            let now = e.step(at(t0, ms), early);
            if now == A && was == 0 {
                presses += 1;
            }
            was = now;
        }
        assert_eq!(presses, 1);
    }

    #[test]
    fn the_players_own_press_or_the_world_ends_it() {
        let t0 = Instant::now();
        let mut e = Engage::new(true);
        e.step(at(t0, 0), held());
        e.step(at(t0, 100), Seen { user: true, ..idle() });
        assert_eq!(e.step(at(t0, 2000), idle()), 0, "the player chose themselves");

        let mut e = Engage::new(true);
        e.step(at(t0, 0), held());
        e.step(at(t0, 100), Seen { world: true, ..idle() });
        assert_eq!(e.step(at(t0, 2000), idle()), 0, "already in the world");
    }

    #[test]
    fn nothing_is_pressed_under_the_f10_menu_or_when_off() {
        let t0 = Instant::now();
        let mut e = Engage::new(true);
        e.step(at(t0, 0), held());
        e.step(at(t0, 100), idle());
        let menu = Seen { blocked: true, ..idle() };
        assert_eq!(e.step(at(t0, 1100), menu), 0, "our menu is open");
        assert_eq!(e.step(at(t0, 1200), idle()), A, "pressed once it closes");

        let mut off = Engage::new(false);
        off.step(at(t0, 0), held());
        assert_eq!(off.step(at(t0, 2000), idle()), 0);
    }
}
