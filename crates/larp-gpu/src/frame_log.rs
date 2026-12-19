//! `LARP_FRAME_LOG=<file>` (a test aid, off by default): every real frame's time between the title's presents,
//! one CSV row per frame, written by the frame meter's report thread each fifth second, before the meter reduces
//! the times to the percentiles of its logged line. Frames made by frame generation are never in it: the meter
//! counts one frame per present of the title.
//!
//! Row: `window,utc_end_ms,qpc_end,qpc_freq,index,interval_us,lost_reports,loading_frames,fg_state`. The window
//! fields repeat on each row of the window. The last frame of a window ended at `qpc_end`; the frame before it
//! ended `interval_us` earlier, and so on back to `index` 0, so each frame's time is rebuilt from `qpc_end`.
//! `lost_reports` is the number of meter reports dropped before this one (a window the thread missed is not in
//! the file: a run with a count above 0 is not complete). `loading_frames` counts frames presented while the
//! title showed a loading screen; `fg_state` is the flight recorder's code of the last frame.

use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

pub(crate) const HEADER: &str = "window,utc_end_ms,qpc_end,qpc_freq,index,interval_us,lost_reports,loading_frames,fg_state";

static LOG: OnceLock<Option<Mutex<std::io::BufWriter<std::fs::File>>>> = OnceLock::new();
static WINDOW: AtomicU64 = AtomicU64::new(0);

/// What one report adds to the file.
pub(crate) struct Window<'a> {
    pub(crate) intervals: &'a [u32],
    pub(crate) utc_end_ms: u128,
    pub(crate) qpc_end: u64,
    pub(crate) qpc_freq: u64,
    pub(crate) lost_reports: u64,
    pub(crate) loading_frames: u32,
    pub(crate) fg_state: u32,
}

/// The rows of one window, as bytes to append.
pub(crate) fn write_window(out: &mut impl Write, window_number: u64, w: &Window<'_>) -> std::io::Result<()> {
    for (index, interval_us) in w.intervals.iter().enumerate() {
        writeln!(
            out,
            "{window_number},{},{},{},{index},{interval_us},{},{},{}",
            w.utc_end_ms, w.qpc_end, w.qpc_freq, w.lost_reports, w.loading_frames, w.fg_state
        )?;
    }
    Ok(())
}

fn log() -> Option<&'static Mutex<std::io::BufWriter<std::fs::File>>> {
    LOG.get_or_init(|| {
        let path = std::env::var_os("LARP_FRAME_LOG").filter(|p| !p.is_empty())?;
        match std::fs::File::create(&path) {
            Ok(file) => {
                let mut out = std::io::BufWriter::new(file);
                if writeln!(out, "{HEADER}").and_then(|()| out.flush()).is_err() {
                    tracing::warn!(path = %std::path::Path::new(&path).display(), "frame log: not written, none is kept");
                    return None;
                }
                tracing::info!(path = %std::path::Path::new(&path).display(), "frame log (LARP_FRAME_LOG): every real frame's time is written here");
                Some(Mutex::new(out))
            }
            Err(e) => {
                tracing::warn!(path = %std::path::Path::new(&path).display(), %e, "frame log: file not created, none is kept");
                None
            }
        }
    })
    .as_ref()
}

/// Appends one window; flushes at once so a killed run keeps what it had.
pub(crate) fn append(w: &Window<'_>) {
    let Some(log) = log() else {
        return;
    };
    let number = WINDOW.fetch_add(1, Ordering::Relaxed);
    let mut out = log.lock().unwrap_or_else(|e| e.into_inner());
    if let Err(e) = write_window(&mut *out, number, w).and_then(|()| out.flush()) {
        static WARNED: std::sync::Once = std::sync::Once::new();
        WARNED.call_once(|| tracing::warn!(%e, "frame log: a write failed; rows may be missing"));
    }
}

/// Milliseconds since the Unix epoch, 0 if the clock is before it.
pub(crate) fn utc_now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_is_one_row_per_frame_with_the_window_fields_repeated() {
        let mut out = Vec::new();
        let w = Window {
            intervals: &[33_333, 33_400, 50_000],
            utc_end_ms: 1_700_000_000_123,
            qpc_end: 987_654_321,
            qpc_freq: 10_000_000,
            lost_reports: 2,
            loading_frames: 1,
            fg_state: 36,
        };
        write_window(&mut out, 7, &w).unwrap();
        let text = String::from_utf8(out).unwrap();
        let rows: Vec<&str> = text.lines().collect();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0], "7,1700000000123,987654321,10000000,0,33333,2,1,36");
        assert_eq!(rows[2], "7,1700000000123,987654321,10000000,2,50000,2,1,36");
        assert_eq!(HEADER.split(',').count(), rows[0].split(',').count());
    }

    #[test]
    fn an_empty_window_writes_nothing() {
        let mut out = Vec::new();
        let w = Window { intervals: &[], utc_end_ms: 0, qpc_end: 0, qpc_freq: 1, lost_reports: 0, loading_frames: 0, fg_state: 0 };
        write_window(&mut out, 0, &w).unwrap();
        assert!(out.is_empty());
    }
}
