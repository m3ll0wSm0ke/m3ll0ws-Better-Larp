//! Names and addresses of this build. Based on Larp More Better (GPL-3.0-or-later).

pub const BUILD: &str = "m3ll0w's Better Larp";
pub const LAUNCHER: &str = "m3ll0w's Better Larp Launcher";
pub const CREDIT: &str = "Based on Larp More Better · GPL-3.0";
pub const RELEASES: &str = "https://github.com/m3ll0wSm0ke/m3ll0ws-Better-Larp/releases";
pub const ISSUES: &str = "https://github.com/m3ll0wSm0ke/m3ll0ws-Better-Larp/issues/new";
pub const LATEST_API: &str =
    "https://api.github.com/repos/m3ll0wSm0ke/m3ll0ws-Better-Larp/releases/latest";
pub const LIST_API: &str =
    "https://api.github.com/repos/m3ll0wSm0ke/m3ll0ws-Better-Larp/releases?per_page=30";

/// The version people see. Releases keep the id `0.7.0-better.N` (engine compatibility, and older
/// launchers must sort it as newer), shown as `0.N.0`; `better.N.P` is shown as `0.N.P`.
pub fn shown(version: &str) -> String {
    let plain = version.strip_prefix('v').unwrap_or(version);
    let Some(own) = plain.strip_prefix("0.7.0-better.") else {
        // From 1.0 on the id is the number itself: `1.0.0` is shown as `1.0`.
        return match plain.strip_suffix(".0") {
            Some(short) if !plain.starts_with("0.") && short.matches('.').count() == 1 => short.into(),
            _ => plain.into(),
        };
    };
    match own.split_once('.') {
        Some(_) => format!("0.{own}"),
        None => format!("0.{own}.0"),
    }
}

#[cfg(test)]
#[test]
fn own_versions_are_shown_by_their_own_number() {
    for (id, text) in [
        ("0.7.0-better.4", "0.4.0"),
        ("v0.7.0-better.4", "0.4.0"),
        ("0.7.0-better.4.1", "0.4.1"),
        ("0.7.0-better.12", "0.12.0"),
        ("v0.7.1", "0.7.1"),
        ("1.0.0", "1.0"),
        ("v1.0.0", "1.0"),
        ("1.0.1", "1.0.1"),
        ("1.2.0", "1.2"),
        ("2.0.0", "2.0"),
        ("v2.0.1", "2.0.1"),
        ("", ""),
    ] {
        assert_eq!(shown(id), text);
    }
}

/// The number a release goes out under must be one its own launcher starts.
#[cfg(test)]
#[test]
fn the_launcher_starts_its_own_release_number() {
    let own = env!("CARGO_PKG_VERSION");
    assert!(larp_settings::legacy::check_engine_version(own).is_native(), "{own}");
}
