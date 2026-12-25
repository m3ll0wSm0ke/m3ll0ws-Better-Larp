//! What `larp.exe` exports for a mod that draws the one in-game menu: the same settings as F10's, read and
//! changed through the overlay, so `lmb.toml` stays their only home.
//!
//! Text is UTF-8 with a terminating zero, cut to the buffer; each such function returns the length the
//! whole text has (0: nothing). Any thread may call them; a panic never crosses into the mod.

use std::panic::catch_unwind;

use larp_gpu::overlay::ingame;
use larp_gpu::overlay::ingame::When;

/// Raised when a function changes its meaning; new functions do not raise it.
const VERSION: u32 = 1;

fn put(text: &str, to: *mut u8, room: u32) -> u32 {
    let room = room as usize;
    if !to.is_null() && room > 0 {
        let mut n = text.len().min(room - 1);
        while !text.is_char_boundary(n) {
            n -= 1;
        }
        // SAFETY: the caller gives `room` writable bytes at `to`, and n < room.
        unsafe {
            std::ptr::copy_nonoverlapping(text.as_ptr(), to, n);
            to.add(n).write(0);
        }
    }
    text.len() as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn LarpMenuVersion() -> u32 {
    VERSION
}

/// Called each frame with 1 while the mod draws the one menu; 0 gives F10 back at once.
#[unsafe(no_mangle)]
pub extern "C" fn LarpMenuClaim(on: u32) {
    let _ = catch_unwind(|| ingame::claim_menu(on != 0));
}

/// Called each frame with 1 while a mod's menu is open: the title gets no pad or keys. 0 gives them back at once.
#[unsafe(no_mangle)]
pub extern "C" fn LarpMenuHoldInput(on: u32) {
    let _ = catch_unwind(|| ingame::hold_input(on != 0));
}

/// Whole wheel notches turned over a mod's menu since the last call (away from the player positive). While a mod
/// holds the input the engine gives it Windows' cursor and keeps the game's clicks: the wheel only comes here.
#[unsafe(no_mangle)]
pub extern "C" fn LarpMenuWheel() -> i32 {
    catch_unwind(larp_hle::modules::gameinput::mouse::take_mod_menu_wheel).unwrap_or(0)
}

/// Which buttons the player's pad has, for a mod's on-screen names: 1 a PlayStation pad (Cross, Circle, L1...) is
/// connected, 0 any other (A, B, LB...). An engine before 2.1 does not have it: the names stay Xbox's.
#[unsafe(no_mangle)]
pub extern "C" fn LarpPadKind() -> u32 {
    catch_unwind(|| u32::from(larp_hle::modules::gameinput::playstation_pad())).unwrap_or(0)
}

/// The player's pad, all of them put together, as `XINPUT_GAMEPAD` (12 bytes): 1 and written, or 0 with none connected.
/// Never held back, DualSense and DualShock 4 included, which no other way of asking has. Since 2.0.8.
#[unsafe(no_mangle)]
pub extern "C" fn LarpPadState(to: *mut larp_hle::modules::gameinput::mod_pad::ModPad) -> u32 {
    let Ok(Some(pad)) = catch_unwind(larp_hle::modules::gameinput::mod_pad::state) else { return 0 };
    if to.is_null() {
        return 0;
    }
    // SAFETY: the caller gives room for one at `to`.
    unsafe { to.write_unaligned(pad) };
    1
}

/// Called each frame with 1 while a mod's small menu is open: the title gets no D-pad, A and B, and all the rest.
/// 0 gives them back at once. Since 2.0.8.
#[unsafe(no_mangle)]
pub extern "C" fn LarpMenuHoldPadNav(on: u32) {
    let _ = catch_unwind(|| ingame::hold_pad_nav(on != 0));
}

/// 1 when F10 or Start+Select was pressed since the last call.
#[unsafe(no_mangle)]
pub extern "C" fn LarpMenuAsked() -> u32 {
    catch_unwind(|| u32::from(ingame::take_menu_asked())).unwrap_or(0)
}

/// Setting `index` as a line of tab-separated fields (`ingame::setting_line`).
#[unsafe(no_mangle)]
pub extern "C" fn LarpSettingLine(index: u32, to: *mut u8, room: u32) -> u32 {
    catch_unwind(|| ingame::setting_line(index as usize).map_or(0, |line| put(&line, to, room))).unwrap_or(0)
}

/// Applies and saves a setting: 0 live, 1 the picture restarts, 2 at the next start, -1 refused.
#[unsafe(no_mangle)]
pub extern "C" fn LarpSettingChange(index: u32, value: u32) -> i32 {
    let Ok(value) = u16::try_from(value) else { return -1 };
    match catch_unwind(|| ingame::change_setting(index as usize, value)) {
        Ok(Some(When::Now)) => 0,
        Ok(Some(When::Reset)) => 1,
        Ok(Some(When::Start)) => 2,
        _ => -1,
    }
}

/// What DLSS 5 neural rendering does now, in words.
#[unsafe(no_mangle)]
pub extern "C" fn LarpNeuralStatus(to: *mut u8, room: u32) -> u32 {
    catch_unwind(|| put(&larp_gpu::nr::status(), to, room)).unwrap_or(0)
}

/// Opens the engine's own panel on its achievements, which no other menu shows.
#[unsafe(no_mangle)]
pub extern "C" fn LarpOpenAchievements() {
    let _ = catch_unwind(ingame::request_open_achievements);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_cut_between_letters_and_always_ended() {
        let mut b = [9u8; 4];
        assert_eq!(put("ab\u{e9}z", b.as_mut_ptr(), 4), 5);
        assert_eq!(&b, b"ab\0\x09");
        assert_eq!(put("ab", std::ptr::null_mut(), 0), 2);
        assert_eq!(put("a", b.as_mut_ptr(), 4), 1);
        assert_eq!(&b[..2], b"a\0");
    }

    /// The linker gives a mod only what `build.rs` names: `LarpPadState` was written, tested and not to be found.
    #[test]
    fn every_function_here_is_exported() {
        let (code, list) = (include_str!("menu_api.rs"), include_str!("../build.rs"));
        let names: Vec<&str> = code
            .split("\npub extern \"C\" fn ")
            .skip(1)
            .filter_map(|rest| rest.split('(').next())
            .collect();
        assert!(names.len() >= 12, "{names:?}");
        for name in names {
            assert!(list.contains(&format!("\"{name}\"")), "{name} is missing in build.rs");
        }
    }

    #[test]
    fn a_setting_that_is_not_there_is_refused() {
        assert_eq!(LarpSettingChange(9999, 0), -1);
        assert_eq!(LarpSettingChange(0, 300), -1);
        assert_eq!(LarpSettingLine(9999, std::ptr::null_mut(), 0), 0);
    }
}
