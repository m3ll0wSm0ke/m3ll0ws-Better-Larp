//! Tells Windows how much of the card's own memory the game needs (`IDXGIAdapter3::SetVideoMemoryReservation`), so
//! that under pressure its video memory manager moves less of the game's memory out to the PC's, and gives the game's
//! memory back to the card first once there is room.
//!
//! Why (docs/1.3/PERFORMANCE_FINDINGS.md, F5): on an 8 GB card, after going over budget the game could stay at 2-7 fps
//! with the card waiting at low power, even after memory was back under budget: consistent with the memory it reads
//! every frame left in the PC's memory. Forcing it back with `Evict` + `MakeResident` needs every queue idle, which the
//! engine has no point for; a reservation is a plain call, safe at any time from any thread.
//!
//! Once a second at most, from the card memory look (`cardmem`): the reservation follows what the game uses on the
//! card, never more than Windows says may be reserved (`AvailableForReservation`), changed only by 128 MB or more.
//! `LARP_VRAM_RESERVE` = `auto` (default: from 7 GiB, as the residency priorities), `1` or `0`.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

const STEP: u64 = 128 << 20;
const EVERY: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Auto,
    On,
    Off,
}

fn mode(value: Option<&std::ffi::OsStr>) -> Mode {
    const WORDS: [&str; 9] = ["auto", "1", "on", "true", "yes", "0", "off", "false", "no"];
    match larp_core::switch::word_in("LARP_VRAM_RESERVE", value, &WORDS) {
        Some("1" | "on" | "true" | "yes") => Mode::On,
        Some("0" | "off" | "false" | "no") => Mode::Off,
        _ => Mode::Auto,
    }
}

fn decide(mode: Mode, dedicated: u64) -> Option<bool> {
    match mode {
        Mode::On => Some(true),
        Mode::Off => Some(false),
        Mode::Auto if dedicated == 0 => None,
        Mode::Auto => Some(dedicated >= crate::heaps::TINY_CARD),
    }
}

/// What to reserve: what the game uses on the card, at most what may be reserved, in whole steps; `None` when it is
/// within a step of what is reserved now.
fn wanted(used: u64, available: u64, reserved: u64) -> Option<u64> {
    let want = used.min(available) / STEP * STEP;
    (want.abs_diff(reserved) >= STEP).then_some(want)
}

struct State {
    on: Option<bool>,
    at: Option<Instant>,
    failed: bool,
}

static STATE: Mutex<State> = Mutex::new(State { on: None, at: None, failed: false });
static SAID: AtomicBool = AtomicBool::new(false);

/// Called by the card memory look; does something once a second at most.
pub(crate) fn step() {
    let Some(host) = crate::host::host_if_initialized() else { return };
    let mut s = STATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if s.failed || s.at.is_some_and(|at| at.elapsed() < EVERY) {
        return;
    }
    s.at = Some(Instant::now());
    let on = match s.on {
        Some(on) => on,
        None => {
            let m = mode(std::env::var_os("LARP_VRAM_RESERVE").as_deref());
            let Some(on) = decide(m, host.adapter_memory()) else { return };
            tracing::info!(on, mode = ?m, "vram reserve: the card memory the game uses is reserved (LARP_VRAM_RESERVE=0|1|auto; auto is on from 7 GiB)");
            s.on = Some(on);
            on
        }
    };
    if !on {
        return;
    }
    let Some([[_, used, available, reserved], _]) = host.video_memory_groups() else { return };
    let Some(want) = wanted(used, available, reserved) else { return };
    if let Err(e) = host.set_video_memory_reservation(want) {
        s.failed = true;
        tracing::warn!(error = %e, "vram reserve: refused; not asked again this run");
        return;
    }
    if !SAID.swap(true, Relaxed) {
        tracing::info!(reserved_mb = want >> 20, available_mb = available >> 20, used_mb = used >> 20, "vram reserve: first reservation (said once)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserves_what_is_used_up_to_what_may_be_reserved_in_steps() {
        let mb = |n: u64| n << 20;
        assert_eq!(wanted(mb(5000), mb(3500), 0), Some(mb(3456)));
        assert_eq!(wanted(mb(2000), mb(3500), 0), Some(mb(1920)));
        assert_eq!(wanted(mb(2000), mb(3500), mb(1920)), None);
        assert_eq!(wanted(mb(2100), mb(3500), mb(1920)), Some(mb(2048)));
        assert_eq!(wanted(mb(1700), mb(3500), mb(1920)), Some(mb(1664)));
        assert_eq!(wanted(mb(5000), 0, mb(1920)), Some(0));
        assert_eq!(wanted(mb(100), mb(3500), 0), None);
    }

    #[test]
    fn auto_from_7_gib_and_overrides_win() {
        let gib = |n: u64| n << 30;
        for (dedicated, auto) in [(gib(6), false), (gib(7) - 1, false), (gib(7), true), (7949 << 20, true), (gib(16), true)] {
            assert_eq!(decide(Mode::Auto, dedicated), Some(auto), "{dedicated}");
            assert_eq!(decide(Mode::On, dedicated), Some(true));
            assert_eq!(decide(Mode::Off, dedicated), Some(false));
        }
        assert_eq!(decide(Mode::Auto, 0), None);
    }

    #[test]
    fn reads_its_words() {
        use std::ffi::OsStr;
        assert_eq!(mode(None), Mode::Auto);
        assert_eq!(mode(Some(OsStr::new("auto"))), Mode::Auto);
        assert_eq!(mode(Some(OsStr::new("1"))), Mode::On);
        assert_eq!(mode(Some(OsStr::new("off"))), Mode::Off);
    }
}
