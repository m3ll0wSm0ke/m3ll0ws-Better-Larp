//! Native settings tab registration (default-on, opt-out via LARP_NATIVE_SETTINGS=0) for the supported build.

pub mod catalog;
mod dev_override;
pub mod dump;
pub mod offsets;
mod preview;
pub(crate) mod rows;
mod tabs;

/// Whether the native Settings screen is currently open.
pub(crate) fn settings_open() -> bool {
    preview::settings_open()
}

/// Whether Live Preview is actively showing the live scene behind Settings.
pub(crate) fn preview_active() -> bool {
    preview::is_active()
}

/// Flushes any pending debounced `Reset`-class native settings edit directly to the
/// settings backend without touching title UI pointers (safe on process shutdown).
pub(crate) fn flush_staged_reset() {
    rows::flush_staged_reset_on_shutdown();
}

/// Keeps Streamline DLSS-G paused (`eff_mult = 1`) during Pause Root, Pause Map,
/// Frontend menus, and opaque Settings while restoring FG immediately when Live
/// Preview is active or gameplay resumes.
pub(crate) fn sync_menu_fg_pause() {
    larp_gpu::slfg::set_menu_fg_pause(menu_pauses_fg(
        crate::mousehook::pause_state(),
        settings_open(),
        preview_active(),
    ));
}

/// Gameplay always runs frame generation: a Settings flag left set after the
/// screen closed must not keep it paused for the rest of the session.
fn menu_pauses_fg(pause: larp_ingame_ui::GamePauseState, settings: bool, preview: bool) -> bool {
    use larp_ingame_ui::GamePauseState::{Cutscene, Frontend, Loading, NativePauseMenu, Playing};
    !preview
        && match pause {
            NativePauseMenu | Frontend => true,
            Loading => settings,
            Playing | Cutscene => false,
        }
}

#[cfg(test)]
#[test]
fn a_stale_settings_flag_never_pauses_frame_generation_in_gameplay() {
    use larp_ingame_ui::GamePauseState::{Frontend, Loading, NativePauseMenu, Playing};
    assert!(!menu_pauses_fg(Playing, true, false), "stale flag after closing Settings");
    assert!(!menu_pauses_fg(Playing, false, false));
    for menu in [NativePauseMenu, Frontend] {
        assert!(menu_pauses_fg(menu, false, false));
        assert!(!menu_pauses_fg(menu, true, true), "Live Preview shows the scene");
    }
    assert!(menu_pauses_fg(Loading, true, false));
    assert!(!menu_pauses_fg(Loading, false, false));
}

use larp_loader::{LoadedImage, detour};
use std::sync::atomic::AtomicUsize;

pub(crate) const fn joaat_lower(text: &str) -> u32 {
    let mut hash = 0u32;
    let mut index = 0;
    while index < text.len() {
        hash = hash.wrapping_add(text.as_bytes()[index].to_ascii_lowercase() as u32);
        hash = hash.wrapping_add(hash << 10);
        hash ^= hash >> 6;
        index += 1;
    }
    hash = hash.wrapping_add(hash << 3);
    hash ^= hash >> 11;
    hash.wrapping_add(hash << 15)
}

fn native_enabled(value: Option<&str>) -> bool {
    value
        .and_then(crate::settings::lmb_config::parse_tolerant_bool)
        .unwrap_or(true)
}

fn rows_wanted(text_installed: bool, text_objects: bool, switch: Option<&str>) -> bool {
    text_installed && text_objects && native_enabled(switch)
}

/// Installs Graphics and the requested diagnostic mode at startup.
///
/// # Safety
/// `image` is the identified Series 1.0.2.1 build and the title is stopped.
pub unsafe fn install(image: &LoadedImage) {
    let switch = std::env::var("LARP_NATIVE_SETTINGS").ok();
    if !native_enabled(switch.as_deref()) {
        return;
    }
    // SAFETY: only the supported, stopped title reaches this path.
    let text_installed = match unsafe { crate::ui_text::install(image) } {
        Ok(()) => true,
        Err(why) => {
            tracing::warn!(why, "UI text resolver installation skipped");
            false
        }
    };
    let mut apply_owned = false;
    if rows_wanted(text_installed, crate::ui_text::text_objects_resolved(), switch.as_deref()) {
        match catalog::register_text() {
            Ok(()) => unsafe {
                tabs::install(image);
                apply_owned = rows::install(image);
                if apply_owned {
                    preview::install(image);
                }
            },
            Err(why) => tracing::warn!(why, "native settings: Graphics tab installation skipped"),
        }
    } else if native_enabled(switch.as_deref()) {
        tracing::warn!("native settings: title text hooks missing, native rows left stock");
    }
    tracing::info!(apply_owned, text_installed, "native settings: installation complete");
    unsafe { dump::install(image, text_installed, apply_owned) };
}

unsafe fn install_detour(
    image: &LoadedImage,
    rva: u32,
    prologue: &[u8],
    hook: usize,
    original: &AtomicUsize,
) -> bool {
    let Ok(target) = image.code_address(rva) else {
        tracing::warn!(rva, "native settings: invalid hook address");
        return false;
    };
    // SAFETY: callers use the known title's verified entry bytes and ABI before title code runs.
    match unsafe { detour(target, prologue, &[], hook, original) } {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(rva, %error, "native settings: hook skipped");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_settings_default_on_and_respect_explicit_opt_out() {
        for setting in [None, Some(""), Some("   "), Some("invalid")] {
            assert!(native_enabled(setting), "expected default-on for {setting:?}");
        }
        for setting in [
            Some("0"),
            Some(" 0 "),
            Some("false"),
            Some("FALSE"),
            Some("off"),
            Some(" Off "),
            Some("no"),
            Some("NO"),
        ] {
            assert!(!native_enabled(setting), "expected opt-out for {setting:?}");
        }
        for setting in [Some("1"), Some(" on "), Some("TRUE"), Some("Yes")] {
            assert!(native_enabled(setting), "expected opt-in for {setting:?}");
        }
    }

    #[test]
    fn native_rows_need_both_text_paths_and_respect_the_kill_switch() {
        assert!(rows_wanted(true, true, None));
        assert!(rows_wanted(true, true, Some("1")));
        assert!(!rows_wanted(true, true, Some("0")));
        assert!(!rows_wanted(true, true, Some("off")));
        assert!(!rows_wanted(true, false, None));
        assert!(!rows_wanted(false, true, None));
    }
}
