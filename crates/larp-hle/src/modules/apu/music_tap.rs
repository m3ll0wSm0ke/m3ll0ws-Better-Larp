//! The game's pause menu music, kept for the launcher (owner, 2026-12-23): when the player's own game plays it, the
//! sound our decoder makes for it is written to the player's PC, and the launcher plays it from there. Nothing of the
//! game's archives is opened and nothing is copied from anywhere else: it is only what this PC's game played.
//!
//! A two-channel stream that starts while the game's pause menu is up is recorded from its first packet, on a writer
//! thread so the audio thread never waits for the disk. It ends when the stream stops, starts over or the menu
//! closes; it is kept if it is at least 30 s of real sound and longer than what was kept before, so a later, longer
//! listen replaces a short one. `%LOCALAPPDATA%\LarpLauncher\music\pause-menu.wav`. `LARP_MUSIC_TAP=0` turns it off.
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};
use std::time::Instant;

/// The shortest recording worth keeping, in seconds.
const KEEP_SECONDS: u32 = 30;
/// The longest recorded, in seconds (about 90 MB at most).
const MOST_SECONDS: u32 = 8 * 60;
const RATE: u32 = 48_000;

enum Msg {
    Start(u64),
    Samples(u64, Vec<i16>),
    End(u64, &'static str),
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_MUSIC_TAP").map_or(true, |v| v.trim() != "0"))
}

/// Where the launcher looks for it.
pub fn path() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join("LarpLauncher").join("music").join("pause-menu.wav"))
}

/// One recording in progress: its group, its file, samples written so far, and their energy.
struct Open {
    group: u64,
    file: BufWriter<File>,
    tmp: PathBuf,
    samples: u64,
    energy: f64,
}

fn writer() -> Option<&'static Sender<Msg>> {
    static TX: OnceLock<Option<Sender<Msg>>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = channel::<Msg>();
        std::thread::Builder::new()
            .name("larp music tap".into())
            .spawn(move || {
                // The pause menu's music is several layers played together (8 streams starting at once, each coming
                // in at its own time): each is recorded, and when all of a group have ended they are mixed into one.
                let mut open: std::collections::HashMap<u64, Open> = Default::default();
                let mut ended: std::collections::HashMap<u64, Vec<(PathBuf, u64, f64)>> = Default::default();
                let (mut group, mut last) = (0u64, None::<Instant>);
                for m in rx {
                    match m {
                        Msg::Start(id) => {
                            let now = Instant::now();
                            if last.is_none_or(|t| now.duration_since(t).as_secs_f32() > 1.5) {
                                group += 1;
                            }
                            last = Some(now);
                            let made = path().and_then(|p| {
                                let dir = p.parent()?.to_path_buf();
                                std::fs::create_dir_all(&dir).ok()?;
                                let tmp = dir.join(format!("recording-{}-{id}.tmp", std::process::id()));
                                let mut file = BufWriter::with_capacity(1 << 18, File::create(&tmp).ok()?);
                                file.write_all(&header(0)).ok()?;
                                Some(Open { group, file, tmp, samples: 0, energy: 0. })
                            });
                            if let Some(o) = made {
                                open.insert(id, o);
                            }
                        }
                        Msg::Samples(id, s) => {
                            if let Some(o) = open.get_mut(&id)
                                && o.samples < (MOST_SECONDS * RATE * 2) as u64
                            {
                                for v in &s {
                                    o.energy += (*v as f64) * (*v as f64);
                                }
                                let bytes: Vec<u8> = s.iter().flat_map(|v| v.to_le_bytes()).collect();
                                let _ = o.file.write_all(&bytes);
                                o.samples += s.len() as u64;
                            }
                        }
                        Msg::End(id, why) => {
                            let Some(mut o) = open.remove(&id) else { continue };
                            let ok = o.file.flush().is_ok()
                                && o.file.get_mut().seek(SeekFrom::Start(0)).is_ok()
                                && o.file.get_mut().write_all(&header(o.samples)).is_ok();
                            drop(o.file);
                            if ok {
                                ended.entry(o.group).or_default().push((o.tmp, o.samples, o.energy));
                            } else {
                                let _ = std::fs::remove_file(&o.tmp);
                            }
                            if !open.values().any(|x| x.group == o.group)
                                && let Some(parts) = ended.remove(&o.group)
                            {
                                finish(parts, why);
                            }
                        }
                    }
                }
            })
            .ok()?;
        Some(tx)
    })
    .as_ref()
}

fn header(samples: u64) -> [u8; 44] {
    let data = (samples * 2) as u32;
    let mut h = [0u8; 44];
    h[..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(36 + data).to_le_bytes());
    h[8..16].copy_from_slice(b"WAVEfmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes());
    h[22..24].copy_from_slice(&2u16.to_le_bytes());
    h[24..28].copy_from_slice(&RATE.to_le_bytes());
    h[28..32].copy_from_slice(&(RATE * 4).to_le_bytes());
    h[32..34].copy_from_slice(&4u16.to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data.to_le_bytes());
    h
}

/// Seconds of sound in a kept recording (0 if none).
fn kept_seconds(p: &std::path::Path) -> f64 {
    std::fs::metadata(p).map_or(0., |m| m.len().saturating_sub(44) as f64 / (RATE * 4) as f64)
}

/// The layers mixed one second at a time (never all in memory): `out` gets each mixed block.
fn mix_blocks(layers: &[&PathBuf], samples: usize, mut out: impl FnMut(&[f32])) -> std::io::Result<()> {
    use std::io::Read;
    let mut files = layers.iter().map(|p| {
        let mut f = std::io::BufReader::new(File::open(p)?);
        f.seek_relative(44)?;
        Ok(f)
    }).collect::<std::io::Result<Vec<_>>>()?;
    let block = (RATE * 2) as usize;
    let (mut mix, mut raw) = (vec![0f32; block], vec![0u8; block * 2]);
    let mut done = 0;
    while done < samples {
        let n = block.min(samples - done);
        mix[..n].fill(0.);
        for f in &mut files {
            let mut got = 0;
            while got < n * 2 {
                match f.read(&mut raw[got..n * 2])? {
                    0 => break,
                    k => got += k,
                }
            }
            for (m, c) in mix[..got / 2].iter_mut().zip(raw[..got].chunks_exact(2)) {
                *m += i16::from_le_bytes([c[0], c[1]]) as f32;
            }
        }
        out(&mix[..n]);
        done += n;
    }
    Ok(())
}

/// A group's layers have all ended: mixed sample for sample, its loudest point at -1 dB, and kept if it is long and
/// real enough and longer than what was kept before.
fn finish(parts: Vec<(PathBuf, u64, f64)>, why: &str) {
    let clean = |parts: &[(PathBuf, u64, f64)]| {
        for (p, ..) in parts {
            let _ = std::fs::remove_file(p);
        }
    };
    let Some(dest) = path() else { return clean(&parts) };
    // Tests: every layer kept, to compare them (LARP_MUSIC_TAP_ALL=1).
    if std::env::var("LARP_MUSIC_TAP_ALL").is_ok_and(|v| v.trim() == "1") {
        for (p, ..) in &parts {
            let _ = std::fs::rename(p, p.with_extension("wav"));
        }
        return;
    }
    // Layers of near silence add nothing (about -50 dBFS RMS).
    let sounding: Vec<&(PathBuf, u64, f64)> = parts.iter().filter(|(_, n, e)| *n > 0 && (e / *n as f64).sqrt() > 100.).collect();
    let samples = sounding.iter().map(|(_, n, _)| *n).max().unwrap_or(0) as usize;
    let seconds = samples as f64 / (RATE * 2) as f64;
    let before = kept_seconds(&dest);
    let keep = seconds >= KEEP_SECONDS as f64 && seconds > before + 1.;
    tracing::info!(layers = parts.len(), sounding = sounding.len(), seconds, before, keep, why, "music tap: the pause menu's music ended");
    if keep {
        let layers: Vec<&PathBuf> = sounding.iter().map(|(p, ..)| p).collect();
        let mut peak = 1f32;
        let tmp = dest.with_extension("wav.new");
        let written = mix_blocks(&layers, samples, |b| peak = b.iter().fold(peak, |a, v| a.max(v.abs()))).and_then(|_| {
            let k = 0.89 * 32767. / peak;
            let mut w = BufWriter::new(File::create(&tmp)?);
            w.write_all(&header(samples as u64))?;
            let mut err = Ok(());
            mix_blocks(&layers, samples, |b| {
                let bytes: Vec<u8> = b.iter().flat_map(|v| ((v * k) as i16).to_le_bytes()).collect();
                if err.is_ok() {
                    err = w.write_all(&bytes);
                }
            })?;
            err?;
            w.flush()
        });
        if written.is_ok() && std::fs::rename(&tmp, &dest).is_ok() {
            tracing::info!(path = %dest.display(), "music tap: the pause menu music is kept for the launcher");
        } else {
            let _ = std::fs::remove_file(&tmp);
        }
    }
    clean(&parts);
}

/// A stream being recorded.
pub struct Tap {
    id: u64,
    packets: u32,
    began: Instant,
}

impl Tap {
    /// A stream starting: recorded if it is stereo and the game's pause menu is up.
    pub fn start(channels: u32) -> Option<Tap> {
        if !on() || channels != 2 {
            return None;
        }
        let state = crate::mousehook::pause_state();
        tracing::debug!(?state, "music tap: a stereo stream starts");
        if state != larp_ingame_ui::GamePauseState::NativePauseMenu {
            return None;
        }
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        writer()?.send(Msg::Start(id)).ok()?;
        tracing::info!(id, "music tap: a stereo stream started in the pause menu: recording");
        Some(Tap { id, packets: 0, began: Instant::now() })
    }
    /// Decoded frames, interleaved stereo floats. False once the recording has ended (the menu closed).
    pub fn feed(&mut self, frames: &[f32]) -> bool {
        self.packets += 1;
        // Now and then: is the menu still up?
        if self.packets % 50 == 0 && crate::mousehook::pause_state() != larp_ingame_ui::GamePauseState::NativePauseMenu {
            self.end("the pause menu closed");
            return false;
        }
        let s: Vec<i16> = frames.iter().map(|v| (v.clamp(-1., 1.) * 32767.) as i16).collect();
        if let Some(tx) = writer() {
            let _ = tx.send(Msg::Samples(self.id, s));
        }
        true
    }
    pub fn end(&mut self, why: &'static str) {
        if let Some(tx) = writer() {
            let _ = tx.send(Msg::End(self.id, why));
        }
        tracing::debug!(secs = self.began.elapsed().as_secs_f32(), why, "music tap: stream ended");
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        self.end("the stream stopped");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_wav_header_says_stereo_48k_16_bit() {
        let h = header(48_000 * 2);
        assert_eq!(&h[..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(h[40..44].try_into().unwrap()), 192_000);
        assert_eq!(u16::from_le_bytes(h[22..24].try_into().unwrap()), 2);
    }
}
