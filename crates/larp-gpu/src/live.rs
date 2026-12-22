//! Switches that a running game takes from a file, for measuring a change on and off in one session
//! (`LARP_LIVE_FILE=<path>`: lines `NAME=0` or `NAME=1`, looked at once a second). Without the file each switch is
//! its variable of the same name, on unless that says `0`, `off`, `false` or `no`, and never changes.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

pub(crate) struct Live {
    name: &'static str,
    on: AtomicBool,
    first: OnceLock<()>,
}

pub(crate) static KEPT_INDEX: Live = Live::new("LARP_KEPT_INDEX");
static ALL: [&Live; 1] = [&KEPT_INDEX];

fn word(value: &str) -> bool {
    !matches!(value.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no")
}

/// What `text` says of `name`: its last line for it.
fn said(text: &str, name: &str) -> Option<bool> {
    text.lines().filter_map(|l| l.split_once('=')).filter(|(n, _)| n.trim() == name).next_back().map(|(_, v)| word(v))
}

impl Live {
    const fn new(name: &'static str) -> Self {
        Self { name, on: AtomicBool::new(true), first: OnceLock::new() }
    }

    #[inline]
    pub(crate) fn on(&self) -> bool {
        self.first.get_or_init(|| {
            self.on.store(std::env::var(self.name).map_or(true, |v| word(&v)), Relaxed);
            watch();
        });
        self.on.load(Relaxed)
    }
}

fn watch() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        let Some(path) = std::env::var_os("LARP_LIVE_FILE").filter(|p| !p.is_empty()) else { return };
        tracing::info!(path = %path.display(), "live switches: taken from this file while the game runs (LARP_LIVE_FILE)");
        let _ = std::thread::Builder::new().name("larp-live".into()).spawn(move || {
            loop {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    for s in ALL {
                        if let Some(on) = said(&text, s.name)
                            && s.on.swap(on, Relaxed) != on
                        {
                            tracing::info!(name = s.name, on, "live switches: changed");
                        }
                    }
                }
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_line_for_a_name_counts() {
        assert_eq!(said("A=1\nB=0\r\nA = off\n", "A"), Some(false));
        assert_eq!(said("A=0\nA=1", "A"), Some(true));
        assert_eq!(said("AB=0\nnothing", "A"), None);
        assert!(Live::new("LARP_TEST_NOT_SET").on());
    }
}
