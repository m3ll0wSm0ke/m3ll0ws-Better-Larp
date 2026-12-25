//! Switches that a running game takes from a file, for measuring a change on and off in one session
//! (`LARP_LIVE_FILE=<path>`: lines `NAME=0` or `NAME=1`, looked at once a second). Without the file each switch is
//! its variable of the same name, else its own default, and never changes.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

pub struct Live {
    name: &'static str,
    default: bool,
    on: AtomicBool,
    first: OnceLock<()>,
}

pub(crate) static KEPT_INDEX: Live = Live::new("LARP_KEPT_INDEX", true);
/// One storage reader is there at once for textures and reads that waited long (`larp_hle` dstorage `guard_priority`).
/// Off: about a quarter fewer late textures over four rides, not sure.
pub static READER_GUARD: Live = Live::new("LARP_DSTORAGE_READER_GUARD", false);
/// Two more storage readers while reads wait too long (`larp_hle` dstorage `HELPERS`).
/// Off: far fewer late textures at speed, but 1 to 3 ms on the 1% low.
pub static READ_HELPERS: Live = Live::new("LARP_DSTORAGE_HELPERS", false);
/// Decoded blocks go into the buffers the working set let go (`larp_hle` dstorage `inflate_cache` `Spares`).
pub static INFLATE_REUSE: Live = Live::new("LARP_INFLATE_REUSE", true);
/// Only one of the two, and only once the next read has waited much longer (`HELPERS_LATE`).
pub static ONE_HELPER: Live = Live::new("LARP_DSTORAGE_ONE_HELPER", false);
pub static LATE_HELPERS: Live = Live::new("LARP_DSTORAGE_LATE_HELPERS", false);
/// Tests of `larp_hle`'s sound device filter in the running game: a controller seems to drop, through the filter and past it.
pub static SOUND_DROP_TEST: Live = Live::new("LARP_SOUND_DROP_TEST", false);
pub static SOUND_DROP_DIRECT: Live = Live::new("LARP_SOUND_DROP_DIRECT", false);
/// With `LARP_TUPDATE_JOB_TRACE=1`: each time it goes on, the update jobs' rolling trace is saved as it stands (`apps/larp` `tupdate_trace`).
pub static JOB_TRACE_SAVE: Live = Live::new("LARP_TUPDATE_SAVE", false);
/// Lighting Part A1's heavy pass on two recorders while it is long (`apps/larp` `a1split`).
pub static A1_SPLIT: Live = Live::new("LARP_A1_SPLIT", false);
/// A thread looks for a run of free view slots from where it found its last one (`descriptor::v2_fast`).
pub static SLOT_HINT: Live = Live::new("LARP_SLOT_HINT", false);
/// The driver's sleep before a game tick (`LARP_REFLEX_SLEEP` decides at the start; this one while the game runs).
pub(crate) static REFLEX_WAIT: Live = Live::new("LARP_REFLEX_WAIT", true);
/// On cards from 7 to under 10 GiB the kept textures give way later (`crate::cardmem::Figures::kept_reserve`): frame generation
/// takes about 400 MiB there, and all of it came out of them. Six fast rides on 8 GiB: 58 to 59 % of the asked textures ready at
/// once in place of 46 to 50 %, frame times the same.
pub(crate) static KEPT_CLOSE: Live = Live::new("LARP_KEPT_CLOSE", true);
/// Without Reflex a game tick waits at its beginning for what its frame would have waited at the end (`crate::latetick`).
pub(crate) static LATE_TICK: Live = Live::new("LARP_LATE_TICK", false);
// The next four (am-not-a-dog's) are on since 2.0.8: together in seven fast rides with friends' cars, on and off every second: 31.9 fps against
// 31.5 without the cap, 1% low 20.7 against 19.5, with the cap no difference; their checks found nothing in 280 million records, 220,000
// copies and 210,000 releases.
/// The records of a table the thread has just filled are read as they lie (`State::stand`).
pub(crate) static TABLE_DIRECT_READ: Live = Live::new("LARP_TABLE_DIRECT_READ", true);
/// The staged views a list is about to name are fetched ahead of the walk over them (`descriptor::stage::ahead`).
pub(crate) static TABLE_AHEAD: Live = Live::new("LARP_TABLE_AHEAD", true);
/// A mip handle the title gives back is taken apart by a worker after the next submission (`crate::mips` `later`).
pub(crate) static MIP_RELEASE_LATER: Live = Live::new("LARP_MIP_RELEASE_LATER", true);
/// An enqueue's pages are copied behind the render thread (`heapfeed::behind`).
pub(crate) static HEAPFEED_BEHIND: Live = Live::new("LARP_HEAPFEED_BEHIND", true);
static ALL: [&Live; 18] =
    [&HEAPFEED_BEHIND, &MIP_RELEASE_LATER, &TABLE_DIRECT_READ, &TABLE_AHEAD, &KEPT_CLOSE, &REFLEX_WAIT, &LATE_TICK, &SLOT_HINT, &A1_SPLIT, &JOB_TRACE_SAVE, &SOUND_DROP_TEST, &SOUND_DROP_DIRECT, &KEPT_INDEX, &READER_GUARD, &READ_HELPERS, &ONE_HELPER, &LATE_HELPERS, &INFLATE_REUSE];

/// `LARP_KEPT_MIPS_MB` as the file last gave it; `u64::MAX`: it did not.
static KEPT_MB: AtomicU64 = AtomicU64::new(u64::MAX);

/// The file's `LARP_KEPT_MIPS_MB`, in place of the variable's.
pub(crate) fn kept_mb() -> Option<u64> {
    Some(KEPT_MB.load(Relaxed)).filter(|&mb| mb != u64::MAX)
}

fn word(value: &str) -> bool {
    !matches!(value.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no")
}

/// What `text` says of `name`: its last line for it.
fn said<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.lines().filter_map(|l| l.split_once('=')).filter(|(n, _)| n.trim() == name).next_back().map(|(_, v)| v.trim())
}

impl Live {
    const fn new(name: &'static str, default: bool) -> Self {
        Self { name, default, on: AtomicBool::new(default), first: OnceLock::new() }
    }

    #[inline]
    pub fn on(&self) -> bool {
        self.first.get_or_init(|| {
            self.on.store(std::env::var(self.name).map_or(self.default, |v| word(&v)), Relaxed);
            watch();
        });
        self.on.load(Relaxed)
    }

    /// Sets it from now on; what it was.
    pub(crate) fn set(&self, on: bool) -> bool {
        let was = self.on();
        self.on.store(on, Relaxed);
        was
    }
}

/// The switch of this name.
pub(crate) fn named(name: &str) -> Option<&'static Live> {
    ALL.into_iter().find(|s| s.name == name)
}

fn watch() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        let Some(path) = std::env::var_os("LARP_LIVE_FILE").filter(|p| !p.is_empty()) else { return };
        tracing::info!(path = %path.display(), "live switches: taken from this file while the game runs (LARP_LIVE_FILE)");
        let _ = std::thread::Builder::new().name("larp-live".into()).spawn(move || {
            loop {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    if let Some(mb) = said(&text, "LARP_KEPT_MIPS_MB").and_then(|v| v.parse().ok())
                        && KEPT_MB.swap(mb, Relaxed) != mb
                    {
                        tracing::info!(name = "LARP_KEPT_MIPS_MB", mb, "live switches: changed");
                    }
                    for s in ALL {
                        if let Some(on) = said(&text, s.name).map(word)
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
        assert_eq!(said("A=1\nB=0\r\nA = off\n", "A"), Some("off"));
        assert_eq!(said("A=0\nA=1\r\n", "A").map(word), Some(true));
        assert_eq!(said("AB=0\nnothing", "A"), None);
        assert!(Live::new("LARP_TEST_NOT_SET", true).on() && !Live::new("LARP_TEST_NOT_SET", false).on());
    }
}
