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
/// 2.0 has the id `1.20.0`, 2.N.P `1.(20+N).P`: the launchers from 1.0 to 1.4.5 install only 0.7, 0.8 and 1.x, and would
/// answer "No update package" to a 2.x.
pub fn shown(version: &str) -> String {
    let plain = version.strip_prefix('v').unwrap_or(version);
    let Some(own) = plain.strip_prefix("0.7.0-better.") else {
        // From 1.0 on the id is the number itself: `1.0.0` is shown as `1.0`.
        if let Some((minor, patch)) = plain.strip_prefix("1.").and_then(|r| r.split_once('.'))
            && let Some(two) = minor.parse::<u32>().ok().and_then(|m| m.checked_sub(20))
        {
            return if patch == "0" { format!("2.{two}") } else { format!("2.{two}.{patch}") };
        }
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
        ("1.20.0", "2.0"),
        ("v1.20.1", "2.0.1"),
        ("1.23.4", "2.3.4"),
        ("1.19.0", "1.19"),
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
