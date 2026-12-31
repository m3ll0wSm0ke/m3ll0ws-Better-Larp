//! The title's first-person view, which no control of its reaches
//! (`larp_game::hooks::FirstPerson`): the settings' `first_person`, its
//! row of the menu, F7, or the camera button.
//!
//! The title's own test for that view is true when its view mode is 2; its
//! camera selector then picks the first-person camera. While the view is
//! on, the mode is kept at 2 from the selector's entry ([`selecting`]),
//! which runs on the title's camera thread; switched off, the value found
//! there is put back. A short black cut, as when the title changes view.
//! The hook: `apps/larp` `hooks.rs` `first_person`.
//!
//! In the camera button's round ([`Round`], `LARP_FIRST_PERSON_CYCLE=0`
//! turns it off) it is the view after the last third-person one. The title
//! steps a camera distance of three (0, 1, 2) with that button; only the
//! step from the last to the first changes it by two, whichever way it
//! counts. The next press goes on to the first third-person view, whether
//! the title steps its distance in first person or not.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const FIRST_PERSON: u32 = 2;
/// The title's camera distances.
const DISTANCES: u32 = 3;
/// How long the title may still answer the press that left first person, in looks (frames).
const SETTLES: u32 = 20;
/// How long after a press a step of the distance is the button's, in looks: a distance that
/// changes by itself never brings first person.
const ANSWERS: u32 = 45;

static ON: AtomicBool = AtomicBool::new(false);
/// The mode is ours, and what the title's was.
static HELD: AtomicBool = AtomicBool::new(false);
static SAVED: AtomicU32 = AtomicU32::new(0);
/// The camera button's presses so far, and the last of them that was a tap, by its number.
static PRESSES: AtomicU32 = AtomicU32::new(0);
static TAPPED: AtomicU32 = AtomicU32::new(0);
/// The round switched the view: the settings are to show it ([`switched`]).
static SWITCHED: AtomicBool = AtomicBool::new(false);

/// The option's value (`crate::settings`).
pub fn set(on: bool) {
    ON.store(on, Ordering::Release);
}

pub fn on() -> bool {
    ON.load(Ordering::Acquire)
}

/// The view as the camera button's round left it, once after each change.
pub(crate) fn switched() -> Option<bool> {
    SWITCHED.swap(false, Ordering::AcqRel).then(on)
}

/// The camera button as the title is about to get it, from any pad or key: told at every
/// poll, `alone` if nothing else is pressed. A press of up to [`Button::TAP_MS`] is a tap.
#[derive(Default)]
pub(crate) struct Button {
    since: Option<u64>,
    spoiled: bool,
}

impl Button {
    /// Longer is the map in multiplayer.
    const TAP_MS: u64 = 400;

    /// The number to add to the presses, and whether a tap ended.
    fn step(&mut self, down: bool, alone: bool, now_ms: u64) -> (bool, bool) {
        match (down, self.since) {
            (true, None) => {
                self.since = Some(now_ms);
                self.spoiled = !alone;
                (true, false)
            }
            (true, Some(_)) => {
                self.spoiled |= !alone;
                (false, false)
            }
            (false, Some(since)) => {
                self.since = None;
                (false, !self.spoiled && now_ms.saturating_sub(since) <= Self::TAP_MS)
            }
            (false, None) => (false, false),
        }
    }

    pub(crate) fn poll(&mut self, down: bool, alone: bool, now_ms: u64) {
        let (pressed, tapped) = self.step(down, alone, now_ms);
        if pressed {
            PRESSES.fetch_add(1, Ordering::AcqRel);
        }
        if tapped {
            TAPPED.store(PRESSES.load(Ordering::Acquire), Ordering::Release);
        }
    }
}

fn round_wanted() -> bool {
    static WANTED: OnceLock<bool> = OnceLock::new();
    *WANTED.get_or_init(|| std::env::var("LARP_FIRST_PERSON_CYCLE").map_or(true, |v| v.trim() != "0"))
}

/// Which of the title's two camera distances is in force, and its value.
type Distance = (bool, u32);

/// The camera button's round.
#[derive(Default)]
struct Round {
    last: Option<Distance>,
    on: bool,
    /// In first person: the distance to go back to, and the presses there had been when the
    /// round last changed the view.
    back: Option<Distance>,
    entered: u32,
    /// After it: how long a late step of the title's is taken back.
    settles: u32,
    /// The presses at the last look, and the looks since the last one.
    seen: u32,
    since: Option<u32>,
}

#[derive(Debug, PartialEq, Eq)]
struct Step {
    on: bool,
    /// The distance to give the title.
    distance: Option<u32>,
}

impl Round {
    fn step(&mut self, on: bool, now: Option<Distance>, presses: u32, tapped: u32) -> Step {
        let same = Step { on, distance: None };
        self.since = if presses == self.seen { self.since.map(|n| n.saturating_add(1)) } else { Some(0) };
        self.seen = presses;
        let Some(now) = now.filter(|d| d.1 < DISTANCES) else {
            self.last = None;
            self.on = on;
            return same;
        };
        // The option or F7 since the last look, or another of the two distances (into a car).
        if on != self.on || self.last.is_none_or(|last| last.0 != now.0) {
            (self.on, self.last, self.back, self.entered, self.settles) = (on, Some(now), Some(now), presses, 0);
            return same;
        }
        let last = self.last.replace(now).unwrap_or(now);
        if on {
            let back = self.back.unwrap_or(now);
            // (Wrapping: the counters go round after four billion presses.)
            let tap = tapped.wrapping_sub(self.entered) as i32 > 0;
            if now == back && !tap {
                return same;
            }
            (self.on, self.last, self.settles, self.entered) = (false, Some(back), SETTLES, presses);
            return Step { on: false, distance: (now != back).then_some(back.1) };
        }
        // (A new press is a step of its own.)
        if self.settles != 0 && presses == self.entered {
            self.settles -= 1;
            if let Some(back) = self.back.filter(|&back| back != now) {
                (self.last, self.settles) = (Some(back), 0);
                return Step { on, distance: Some(back.1) };
            }
            return same;
        }
        if now.1.abs_diff(last.1) == DISTANCES - 1 && self.since.is_some_and(|n| n <= ANSWERS) {
            (self.on, self.back, self.entered) = (true, Some(now), presses);
            return Step { on: true, distance: None };
        }
        same
    }
}

/// The title's view state as the hook finds it.
#[derive(Clone, Copy)]
pub struct View {
    /// The view mode.
    pub mode: *mut u32,
    /// The two camera distances, and the byte that says the second is in force.
    pub distances: [*mut u32; 2],
    pub second: *const u8,
}

/// At the entry of the title's camera selector: the camera button's round,
/// then the view mode is made first person while the view is on, and the
/// title's own again once it is off.
///
/// # Safety
/// `view` is the title's, readable and writable, on the thread that
/// selects the camera.
pub unsafe fn selecting(view: View) {
    static ROUND: std::sync::Mutex<Option<Round>> = std::sync::Mutex::new(None);
    if round_wanted() {
        // SAFETY: the caller's view state.
        let second = unsafe { view.second.read() } == 1;
        let at = view.distances[usize::from(second)];
        // SAFETY: as above.
        let distance = unsafe { at.read_unaligned() };
        let was = on();
        let step = ROUND.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().step(
            was,
            Some((second, distance)),
            PRESSES.load(Ordering::Acquire),
            TAPPED.load(Ordering::Acquire),
        );
        if step.on != was {
            set(step.on);
            SWITCHED.store(true, Ordering::Release);
        }
        if let Some(distance) = step.distance {
            // SAFETY: as above.
            unsafe { at.write_unaligned(distance) };
        }
    }
    // SAFETY: the caller's.
    unsafe { hold(view.mode) };
}

/// The view mode alone, held as [`selecting`] holds it (Larp More Better's native route, which
/// knows no camera distances).
///
/// # Safety
/// `mode` is the title's, readable and writable, on the thread that selects the camera.
pub unsafe fn selecting_mode(mode: *mut u32) {
    // SAFETY: the caller's.
    unsafe { hold(mode) };
}

/// # Safety
/// As [`selecting`].
unsafe fn hold(mode: *mut u32) {
    // SAFETY: the caller's view mode.
    let now = unsafe { mode.read_unaligned() };
    if on() {
        if now != FIRST_PERSON {
            if !HELD.swap(true, Ordering::Relaxed) {
                SAVED.store(now, Ordering::Relaxed);
            }
            // SAFETY: as above.
            unsafe { mode.write_unaligned(FIRST_PERSON) };
        }
    } else if HELD.swap(false, Ordering::Relaxed) {
        // SAFETY: as above.
        unsafe { mode.write_unaligned(SAVED.load(Ordering::Relaxed)) };
    }
}

#[cfg(test)]
pub(crate) static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holds_first_person_and_gives_the_titles_mode_back() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set(false);
        let mut mode = 1u32;
        // SAFETY: a u32 of the test's own.
        let mut select = || unsafe {
            hold(&mut mode);
            mode
        };
        assert_eq!(select(), 1);
        set(true);
        assert_eq!(select(), FIRST_PERSON);
        // Held: a second look does not take 2 for the title's mode.
        assert_eq!(select(), FIRST_PERSON);
        set(false);
        assert_eq!(select(), 1);
        assert_eq!(select(), 1);
    }

    /// A title that steps its distance by `by` at a press (`late` looks after it), and in
    /// first person only if `steps_inside`.
    struct Title {
        round: Round,
        on: bool,
        distance: u32,
        presses: u32,
        tapped: u32,
        by: u32,
        late: usize,
        steps_inside: bool,
    }

    impl Title {
        fn new(by: u32, late: usize, steps_inside: bool) -> Self {
            Self { round: Round::default(), on: false, distance: 0, presses: 0, tapped: 0, by, late, steps_inside }
        }

        fn look(&mut self) {
            let step = self.round.step(self.on, Some((false, self.distance)), self.presses, self.tapped);
            self.on = step.on;
            self.distance = step.distance.unwrap_or(self.distance);
        }

        /// One tap of the camera button; what is seen a while later: 3 is first person.
        fn tap(&mut self) -> u32 {
            let steps = !self.on || self.steps_inside;
            self.presses += 1;
            for i in 0..60 {
                if i == self.late && steps {
                    self.distance = (self.distance + self.by) % DISTANCES;
                }
                if i == 4 {
                    self.tapped = self.presses;
                }
                self.look();
            }
            if self.on { 3 } else { self.distance }
        }
    }

    #[test]
    fn first_person_comes_after_the_last_third_person_view_and_then_the_first_again() {
        for steps_inside in [false, true] {
            // The title may answer at the press, a little later or at the release.
            for late in [0, 2, 5, 9] {
                let mut up = Title::new(1, late, steps_inside);
                (0..5).for_each(|_| up.look());
                let seen: Vec<u32> = (0..9).map(|_| up.tap()).collect();
                assert_eq!(seen, [1, 2, 3, 0, 1, 2, 3, 0, 1], "up, late {late}, inside {steps_inside}");
                let mut down = Title::new(DISTANCES - 1, late, steps_inside);
                down.distance = 2;
                (0..5).for_each(|_| down.look());
                let seen: Vec<u32> = (0..8).map(|_| down.tap()).collect();
                assert_eq!(seen, [1, 0, 3, 2, 1, 0, 3, 2], "down, late {late}, inside {steps_inside}");
            }
        }
    }

    #[test]
    fn a_quick_second_press_after_first_person_counts() {
        let mut title = Title::new(1, 0, false);
        (0..5).for_each(|_| title.look());
        for _ in 0..3 {
            title.tap();
        }
        assert!(title.on);
        // Out of first person, and two looks later the next press.
        title.presses += 1;
        title.tapped = title.presses;
        title.look();
        assert_eq!((title.on, title.distance), (false, 0));
        title.look();
        title.presses += 1;
        title.distance = 1;
        title.look();
        assert_eq!((title.on, title.distance), (false, 1), "not taken back");
    }

    #[test]
    fn f7_and_a_car_are_not_steps_of_the_round() {
        let mut round = Round::default();
        let look = |round: &mut Round, on, second, distance| round.step(on, Some((second, distance)), 0, 0);
        let same = |on| Step { on, distance: None };
        assert_eq!(look(&mut round, false, false, 2), same(false));
        // Into a car whose distance is 0: no step from 2 to 0.
        assert_eq!(look(&mut round, false, true, 0), same(false));
        assert_eq!(look(&mut round, false, false, 2), same(false));
        // F7 on and off again.
        assert_eq!(look(&mut round, true, false, 2), same(true));
        assert_eq!(look(&mut round, true, false, 2), same(true));
        assert_eq!(look(&mut round, false, false, 2), same(false));
        // First person into a car and out of it: stays.
        assert_eq!(look(&mut round, true, false, 2), same(true));
        assert_eq!(look(&mut round, true, true, 1), same(true));
        assert_eq!(look(&mut round, true, false, 2), same(true));
        // A value that is no distance: left alone.
        assert_eq!(look(&mut round, true, false, 77), same(true));
    }

    #[test]
    fn a_distance_that_changes_by_itself_does_not_bring_first_person() {
        let mut round = Round::default();
        let mut look = |distance, presses| round.step(false, Some((false, distance)), presses, presses).on;
        assert!(!look(2, 0));
        assert!(!look(0, 0), "no press at all");
        assert!(look(2, 1), "0 to 2 at a press: the round counted downwards");
        let mut round = Round::default();
        let mut look = |distance, presses| round.step(false, Some((false, distance)), presses, presses).on;
        look(2, 1);
        look(2, 2);
        for _ in 0..=ANSWERS {
            assert!(!look(2, 2));
        }
        assert!(!look(0, 2), "long after the press");
    }

    #[test]
    fn a_tap_is_short_and_the_button_alone() {
        let mut button = Button::default();
        assert_eq!(button.step(true, true, 0), (true, false));
        assert_eq!(button.step(true, true, 100), (false, false));
        assert_eq!(button.step(false, true, 200), (false, true));
        // Held: the map.
        button.step(true, true, 1_000);
        assert_eq!(button.step(false, true, 1_000 + Button::TAP_MS + 1), (false, false));
        // With Start: our menu.
        button.step(true, true, 3_000);
        button.step(true, false, 3_050);
        assert_eq!(button.step(false, true, 3_100), (false, false));
    }
}
