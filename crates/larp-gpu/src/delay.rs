//! How old the input in a frame is when the card has finished it, with Reflex or without (`LARP_DELAY_LOG=1`, for measuring): from the game
//! tick that read it to the end of the last list sent before that frame's present. Said every five seconds. (The driver's own number
//! exists only while Reflex runs.)

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Instant;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_DELAY_LOG").is_ok_and(|v| v.trim() == "1"))
}

/// Where the ticks' beginnings are on their way through the title's threads.
struct Way {
    tick: Option<Instant>,
    built: Option<Instant>,
    posted: VecDeque<Option<Instant>>,
    submitting: Option<Instant>,
}

static WAY: Mutex<Way> = Mutex::new(Way { tick: None, built: None, posted: VecDeque::new(), submitting: None });
/// Presented frames the card has not finished: the fence value behind their lists and their tick.
static FRAMES: (Mutex<VecDeque<(u64, Instant)>>, Condvar) = (Mutex::new(VecDeque::new()), Condvar::new());

fn way(f: impl FnOnce(&mut Way)) {
    if on() {
        f(&mut WAY.lock().unwrap_or_else(|e| e.into_inner()));
    }
}

/// A game tick begins (after any sleep before it).
pub(crate) fn tick() {
    way(|w| w.tick = Some(Instant::now()));
}

/// The tick's frame is handed to the render thread.
pub(crate) fn built() {
    way(|w| w.built = w.tick.or(w.built));
}

/// The render thread posts a new frame to the submit thread.
pub(crate) fn posted() {
    way(|w| {
        let of = w.built.take();
        w.posted.push_back(of);
        while w.posted.len() > 8 {
            w.posted.pop_front();
        }
    });
}

/// The submit thread begins the oldest posted frame.
pub(crate) fn submitting() {
    way(|w| w.submitting = w.posted.pop_front().flatten());
}

/// That frame is presented; `value` is the graphics fence's behind everything sent for it, `finished` waits until the card has reached one.
pub(crate) fn presented(value: u64, finished: impl Fn(u64) -> bool + Send + 'static) {
    if !on() {
        return;
    }
    let Some(tick) = WAY.lock().unwrap_or_else(|e| e.into_inner()).submitting.take() else { return };
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        let _ = std::thread::Builder::new().name("larp-delay".into()).spawn(move || watch(finished));
    });
    FRAMES.0.lock().unwrap_or_else(|e| e.into_inner()).push_back((value, tick));
    FRAMES.1.notify_one();
}

fn watch(finished: impl Fn(u64) -> bool) {
    let (mut said, mut us) = (Instant::now(), Vec::with_capacity(256));
    loop {
        let (value, tick) = {
            let mut frames = FRAMES.0.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                match frames.pop_front() {
                    Some(f) => break f,
                    None => frames = FRAMES.1.wait(frames).unwrap_or_else(|e| e.into_inner()),
                }
            }
        };
        if !finished(value) {
            return;
        }
        us.push(tick.elapsed().as_micros() as u64);
        if said.elapsed().as_secs() >= 5 {
            let [half, most] = middle(&mut us);
            tracing::info!(frames = us.len(), median_ms = half as f64 / 1e3, p95_ms = most as f64 / 1e3, "input delay: from the game tick to the card's end of its frame");
            us.clear();
            said = Instant::now();
        }
    }
}

/// The median and the 95th percentile.
fn middle(us: &mut [u64]) -> [u64; 2] {
    us.sort_unstable();
    let at = |q: usize| us.get((us.len() * q / 100).min(us.len().saturating_sub(1))).copied().unwrap_or(0);
    [at(50), at(95)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_middle_of_none_one_and_many() {
        assert_eq!(middle(&mut []), [0, 0]);
        assert_eq!(middle(&mut [7]), [7, 7]);
        assert_eq!(middle(&mut (0..100).rev().collect::<Vec<_>>()), [50, 95]);
    }

    #[test]
    fn a_frame_keeps_its_own_tick_on_its_way() {
        let mut w = Way { tick: None, built: None, posted: VecDeque::new(), submitting: None };
        let t: Vec<_> = (0..3).map(|i| Instant::now() + std::time::Duration::from_millis(i * 30)).collect();
        // Two ticks are built and posted before the first is submitted; a third has begun already.
        for &at in &t[..2] {
            w.tick = Some(at);
            w.built = w.tick.or(w.built);
            let of = w.built.take();
            w.posted.push_back(of);
        }
        w.tick = Some(t[2]);
        assert_eq!(w.posted.pop_front().flatten(), Some(t[0]));
        assert_eq!(w.posted.pop_front().flatten(), Some(t[1]));
    }
}
