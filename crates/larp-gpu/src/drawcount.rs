//! `LARP_DRAW_COUNT=1` (a measuring aid, off by default): counts of how the native route's
//! producer draws are packed and sent, and of the draw cache (`draw::pc_pass::native`'s
//! `pack_point`), in windows. Nothing is changed by it: it only counts and times.
//!
//! Each frame line ([`report`], every five seconds) is followed by one line of the window's
//! counts; a window is placed in the benchmark's parts afterwards by its time.
//!
//! Counts are kept per thread and added to the shared ones every [`FLUSH`] notes and at a
//! batch's end, so a window's edge may move a few hundred draws.

use std::cell::RefCell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

/// Whether the counts are on: `LARP_DRAW_COUNT=1`.
#[inline]
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LARP_DRAW_COUNT").as_deref().map(str::trim) == Ok("1");
        if on {
            tracing::info!("draw counts: on (LARP_DRAW_COUNT); counting only, nothing changes");
        }
        on
    })
}

macro_rules! counts {
    ($($name:ident),* $(,)?) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        #[derive(Clone, Copy)]
        #[repr(usize)]
        pub(crate) enum C { $($name),* }
        const NAMES: &[&str] = &[$(stringify!($name)),*];
    };
}

counts! {
    // Producer batches (one pipeline, one pass each) and their draws.
    batches, draws,
    // Runs: draws in a row sharing one packet (bindings), ended by the next draw's change.
    runs, run_1, run_2_3, run_4_7, run_8_15, run_16_up, draws_in_runs_of_2_up,
    // What ended a run (several may be counted for one end).
    end_batch, end_legacy, end_unbatchable, end_crowded, end_bank, end_material, end_inline, end_layer,
    // Draws known empty before they are sent (a direct dispatch with no groups); indirect draws
    // are counted apart, their groups are read by the card.
    direct, direct_empty, indirect,
    // Processor ticks: sending (the emit of each run: root records and the dispatch calls)
    // and the whole batch (preparing = batch - send).
    ticks_send, ticks_batch,
    // The cache: draws whose four tables (start and rows) are those of the draw before on this
    // thread, and those that also have its pipeline.
    tables_match_prev, tables_and_pipeline_match_prev,
    // pack_point: calls, cold (nothing kept), and of misses by pipeline (cold or another key):
    // whose pipeline was one of the last 4 / 8 this thread packed for, and of those, the
    // tables read and how many of them were unchanged since then.
    points, points_cold, points_clean, pipeline_misses, recent_4, recent_8, recent_tables_read, recent_tables_same,
    // Processor ticks inside pack_point.
    ticks_point, ticks_plan_whole, ticks_plan_tables, ticks_admit_write,
}

const N: usize = NAMES.len();
const FLUSH: u64 = 512;

static SHARED: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
static FRAMES: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static LOCAL: RefCell<Local> = const { RefCell::new(Local { c: [0; N], notes: 0, last: None, recent: [(0, [0; 4]); 8], next: 0 }) };
}

struct Local {
    c: [u64; N],
    notes: u64,
    /// The draw before on this thread: its pipeline and tables.
    last: Option<(usize, [u64; 4])>,
    /// The last eight (pipeline, tables) packed on this thread, newest at `next - 1`.
    recent: [(usize, [u64; 4]); 8],
    next: usize,
}

impl Local {
    fn flush(&mut self) {
        for (shared, c) in SHARED.iter().zip(&mut self.c) {
            if *c != 0 {
                shared.fetch_add(*c, Relaxed);
                *c = 0;
            }
        }
        self.notes = 0;
    }
}

/// Adds `n` to count `c` on this thread.
#[inline]
pub(crate) fn add(c: C, n: u64) {
    LOCAL.with_borrow_mut(|l| {
        l.c[c as usize] += n;
        l.notes += 1;
        if l.notes >= FLUSH {
            l.flush();
        }
    });
}

/// Adds this thread's counts to the shared ones: at a batch's end.
pub(crate) fn flush() {
    LOCAL.with_borrow_mut(Local::flush);
}

/// Processor ticks (the time-stamp counter).
#[inline]
pub(crate) fn ticks() -> u64 {
    // SAFETY: every x86-64 processor has it.
    unsafe { core::arch::x86_64::_rdtsc() }
}

/// A run of `len` draws ended.
pub(crate) fn run(len: usize) {
    if len == 0 {
        return;
    }
    add(C::runs, 1);
    add(
        match len {
            1 => C::run_1,
            2..=3 => C::run_2_3,
            4..=7 => C::run_4_7,
            8..=15 => C::run_8_15,
            _ => C::run_16_up,
        },
        1,
    );
    if len > 1 {
        add(C::draws_in_runs_of_2_up, len as u64);
    }
}

/// A producer draw with `pipeline` and its four tables (start and rows): matched against the
/// draw before on this thread.
pub(crate) fn producer_draw(pipeline: usize, tables: [u64; 4]) {
    LOCAL.with_borrow_mut(|l| {
        if let Some((p, t)) = l.last
            && t == tables
        {
            l.c[C::tables_match_prev as usize] += 1;
            l.c[C::tables_and_pipeline_match_prev as usize] += u64::from(p == pipeline);
        }
        l.last = Some((pipeline, tables));
    });
}

/// pack_point missed by its pipeline (cold or another key) for `pipeline` with `tables` (a
/// signature per table) of which `read` (a mask) are read: was it packed lately?
pub(crate) fn pipeline_miss(pipeline: usize, tables: [u64; 4], read: u8) {
    LOCAL.with_borrow_mut(|l| {
        l.c[C::pipeline_misses as usize] += 1;
        let age = (1..=8).find(|&back| {
            let at = (l.next + 8 - back) % 8;
            l.recent[at].0 == pipeline && pipeline != 0
        });
        if let Some(age) = age {
            let at = (l.next + 8 - age) % 8;
            l.c[C::recent_8 as usize] += 1;
            l.c[C::recent_4 as usize] += u64::from(age <= 4);
            let then = l.recent[at].1;
            for t in 0..4 {
                if read & (1 << t) != 0 {
                    l.c[C::recent_tables_read as usize] += 1;
                    l.c[C::recent_tables_same as usize] += u64::from(then[t] == tables[t]);
                }
            }
        }
    });
}

/// pack_point was called for `pipeline` with `tables`: the newest of the recent ones (once per
/// run of the same pipeline).
pub(crate) fn packed(pipeline: usize, tables: [u64; 4]) {
    LOCAL.with_borrow_mut(|l| {
        let newest = (l.next + 7) % 8;
        if l.recent[newest].0 == pipeline {
            l.recent[newest].1 = tables;
            return;
        }
        l.recent[l.next] = (pipeline, tables);
        l.next = (l.next + 1) % 8;
    });
}

/// At each frame presented.
#[inline]
pub(crate) fn frame() {
    if on() {
        FRAMES.fetch_add(1, Relaxed);
    }
}

/// After the frame line: the window's counts, then all are set to zero.
pub(crate) fn report() {
    if !on() {
        return;
    }
    static SINCE: std::sync::Mutex<Option<(Instant, u64)>> = std::sync::Mutex::new(None);
    let mut since = SINCE.lock().unwrap_or_else(|e| e.into_inner());
    let now = (Instant::now(), ticks());
    let Some((at, from)) = since.replace(now) else {
        for c in &SHARED {
            c.store(0, Relaxed);
        }
        FRAMES.store(0, Relaxed);
        return;
    };
    let us = now.0.duration_since(at).as_micros().max(1) as f64;
    let per_us = now.1.wrapping_sub(from) as f64 / us;
    let frames = FRAMES.swap(0, Relaxed);
    let mut text = String::with_capacity(1024);
    for (name, c) in NAMES.iter().zip(&SHARED) {
        let v = c.swap(0, Relaxed);
        if name.starts_with("ticks_") {
            // As microseconds of thread time.
            text.push_str(&format!(" {}_us={}", &name[6..], (v as f64 / per_us) as u64));
        } else {
            text.push_str(&format!(" {name}={v}"));
        }
    }
    tracing::info!("draw counts: window_ms={} frames={frames}{text}", (us / 1000.0) as u64);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_fall_in_their_length_buckets_and_count_their_draws() {
        LOCAL.with_borrow_mut(|l| l.c = [0; N]);
        for len in [0, 1, 2, 3, 4, 9, 40] {
            run(len);
        }
        LOCAL.with_borrow(|l| {
            let c = |k: C| l.c[k as usize];
            assert_eq!(c(C::runs), 6);
            assert_eq!((c(C::run_1), c(C::run_2_3), c(C::run_4_7), c(C::run_8_15), c(C::run_16_up)), (1, 2, 1, 1, 1));
            assert_eq!(c(C::draws_in_runs_of_2_up), 2 + 3 + 4 + 9 + 40);
        });
    }

    #[test]
    fn a_pipeline_seen_lately_is_found_with_its_unchanged_tables() {
        LOCAL.with_borrow_mut(|l| {
            l.c = [0; N];
            l.recent = [(0, [0; 4]); 8];
            l.next = 0;
        });
        packed(10, [1, 2, 3, 4]);
        for p in 20..25 {
            packed(p, [0; 4]);
        }
        // Pipeline 10 is six back: in the last 8, not the last 4; tables 0 and 1 read, one same.
        pipeline_miss(10, [1, 9, 3, 4], 0b0011);
        // 99 was never packed.
        pipeline_miss(99, [0; 4], 0b1111);
        // The same pipeline twice in a row keeps one slot.
        packed(24, [5; 4]);
        pipeline_miss(24, [5; 4], 0b0001);
        LOCAL.with_borrow(|l| {
            let c = |k: C| l.c[k as usize];
            assert_eq!(c(C::pipeline_misses), 3);
            assert_eq!((c(C::recent_8), c(C::recent_4)), (2, 1));
            assert_eq!((c(C::recent_tables_read), c(C::recent_tables_same)), (3, 2));
        });
    }

    #[test]
    fn a_draw_matches_the_one_before_by_tables_and_by_pipeline() {
        LOCAL.with_borrow_mut(|l| {
            l.c = [0; N];
            l.last = None;
        });
        producer_draw(1, [7, 7, 0, 0]);
        producer_draw(1, [7, 7, 0, 0]);
        producer_draw(2, [7, 7, 0, 0]);
        producer_draw(2, [8, 7, 0, 0]);
        LOCAL.with_borrow(|l| {
            assert_eq!(l.c[C::tables_match_prev as usize], 2);
            assert_eq!(l.c[C::tables_and_pipeline_match_prev as usize], 1);
        });
    }
}
