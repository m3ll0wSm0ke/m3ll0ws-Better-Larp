//! The Benchmark tab's run (owner, 2026-12-23: docs/OWNER_BENCHMARK_REQUEST_2026-12-23.md in the workspace).
//!
//! Two choices: **Drive** (the recorded 83 s ride, one warm-up lap and three measured) and **Full** (that, then the
//! story police fight: one short and three of 60 s). The game runs on a server of its own on this PC
//! (`multiplayer\vimp-server.exe` with the `larpbench` scenes built into this launcher), so every part is the same on
//! every PC, and the launcher types the parts on that server's console one after another.
//!
//! Nothing of the player's is changed: the run has its own folder (`benchmark\run`) with its own settings (the player's
//! `lmb.toml` read, the Series S preset put over it, never under 720p, written there and given to the game), its own
//! data folder (only the player's profile, so the game skips its first screens: no saves, no in-game settings) and
//! none of the player's mods. The game's frame times come from the engine's frame log (`LARP_FRAME_LOG`), where each
//! part starts and ends from the scenes' lines in the multiplayer client's log.

use anyhow::{Context, Result, bail, ensure};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Set for the game the benchmark starts (`--play` in a child launcher): the run's folder.
pub const ENV: &str = "LMB_BENCHMARK";
/// The player's name on the benchmark's server: its client log is `mods\vimp-Benchmark.log`.
pub const NAME: &str = "Benchmark";
/// The preset every run uses.
pub const PRESET: &str = "series_s";
/// Never under this (owner: "never under 720p").
pub const LEAST: (u32, u32) = (1280, 720);
/// Laps further apart than this are flagged (owner: "flag over 3% apart").
pub const APART: f64 = 0.03;

/// The scenes and the server's settings, built in (assets/benchmark). Written out for each run.
const SCENES: &[(&str, &str)] = &[
    ("larpbench/fxmanifest.lua", include_str!("../assets/benchmark/larpbench/fxmanifest.lua")),
    ("larpbench/server.lua", include_str!("../assets/benchmark/larpbench/server.lua")),
    ("larpbench/client.lua", include_str!("../assets/benchmark/larpbench/client.lua")),
    ("larpbench/path.lua", include_str!("../assets/benchmark/larpbench/path.lua")),
];
const SERVER_CFG: &str = include_str!("../assets/benchmark/server.cfg");
/// The shipped resources the benchmark server runs besides its scenes.
const RESOURCES: &[&str] = &["sessionmanager", "spawnmanager", "basic-gamemode", "hardcap", "chat"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Choice {
    #[default]
    Drive,
    Full,
}

/// One part of a run: a scene on the server, for how long (the drive takes as long as it takes), and whether it
/// counts (warm-ups don't).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub scene: &'static str,
    pub seconds: Option<u32>,
    pub measured: bool,
}

impl Part {
    /// What the timing file calls it: the fight's parts by their length.
    pub fn key(&self) -> String {
        match self.seconds {
            Some(s) => format!("{}{s}", self.scene),
            None => self.scene.into(),
        }
    }
    pub fn fight(&self) -> bool {
        self.scene == "story"
    }
}

/// The drive: the first 83 s of the recorded fast ride (the same 83 s every earlier comparison measured).
pub const RIDE_SECONDS: u32 = 83;
const DRIVE: Part = Part { scene: "ride", seconds: Some(RIDE_SECONDS), measured: true };
const WARM: Part = Part { scene: "ride", seconds: Some(RIDE_SECONDS), measured: false };
/// The drive with the camera turned to where the road goes, and all the way round four times.
const LOOK: Part = Part { scene: "look", seconds: Some(RIDE_SECONDS), measured: true };
const FIGHT: Part = Part { scene: "story", seconds: Some(60), measured: true };
const SHORT: Part = Part { scene: "story", seconds: Some(25), measured: false };

pub fn parts(choice: Choice) -> Vec<Part> {
    let mut p = vec![WARM, DRIVE, DRIVE, DRIVE];
    if let Some(n) = std::env::var("BENCH_LAPS").ok().and_then(|v| v.parse::<usize>().ok()) {
        p = vec![WARM];
        p.extend(vec![DRIVE; n]);
    }
    let looks = std::env::var("BENCH_LOOK").ok().and_then(|v| v.parse::<usize>().ok()).unwrap_or(1);
    p.extend(vec![LOOK; looks]);
    if choice == Choice::Full {
        p.extend([SHORT, FIGHT, FIGHT, FIGHT]);
        if let Some(n) = std::env::var("BENCH_FIGHTS").ok().and_then(|v| v.parse::<usize>().ok()) {
            p = vec![LOOK; if std::env::var_os("BENCH_LOOK").is_some() { looks } else { 0 }];
            p.push(SHORT);
            p.extend(vec![FIGHT; n]);
        }
    }
    p
}

/// How long things took on this PC last time (`benchmark\times.json`): the length shown before Start.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Times {
    /// From Start to the scenes being ready in the game.
    pub start: Option<f64>,
    /// Each part, from asking for it to its end (the street loading before it included).
    #[serde(default)]
    pub parts: std::collections::BTreeMap<String, f64>,
}

impl Times {
    pub fn load(root: &Path) -> Times {
        std::fs::read(root.join("benchmark").join("times.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, root: &Path) {
        if let Ok(b) = serde_json::to_vec_pretty(self) {
            let _ = std::fs::create_dir_all(root.join("benchmark"));
            let _ = crate::atomic(&root.join("benchmark").join("times.json"), &b);
        }
    }
    /// Seconds for these parts, and whether it was timed on this PC (else a first guess).
    pub fn length(&self, parts: &[Part]) -> (f64, bool) {
        let mut timed = self.start.is_some();
        let mut s = self.start.unwrap_or(150.);
        for p in parts {
            s += match self.parts.get(&p.key()) {
                Some(t) => *t,
                None => {
                    timed = false;
                    guess(p)
                }
            };
        }
        // Closing the game at the end.
        (s + 15., timed)
    }
    /// Seconds left from the start of part `next` (the time left shown between measured parts).
    pub fn left(&self, parts: &[Part], next: usize) -> f64 {
        parts.iter().skip(next).map(|p| self.parts.get(&p.key()).copied().unwrap_or_else(|| guess(p))).sum::<f64>() + 15.
    }
}

fn guess(p: &Part) -> f64 {
    // The street loads for about 10 s before each part.
    // (A fight has up to 30 s at three stars first.)
    12. + p.seconds.map_or(84., f64::from) + if p.fight() { 20. } else { 0. }
}

/// "3 min 20 s", "45 s".
pub fn span(seconds: f64) -> String {
    let s = seconds.max(0.).round() as u64;
    match (s / 60, s % 60) {
        (0, s) => format!("{s} s"),
        (m, 0) => format!("{m} min"),
        (m, s) if m >= 5 => format!("{} min", m + u64::from(s >= 30)),
        (m, s) => format!("{m} min {s} s"),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The numbers

/// One frame of the frame log: when it ended (Unix ms) and how long it took (µs).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub end_ms: f64,
    pub us: u32,
}

/// The engine's frame log (`LARP_FRAME_LOG`, larp-gpu frame_log.rs): `window,utc_end_ms,qpc_end,qpc_freq,index,
/// interval_us,...`. The last frame of a window ended at `utc_end_ms`; each frame before it ended its follower's
/// interval earlier.
pub fn frames(csv: &str) -> Vec<Frame> {
    let mut out = Vec::new();
    let mut window: Vec<(f64, u32)> = Vec::new();
    let mut current = None;
    let flush = |window: &mut Vec<(f64, u32)>, out: &mut Vec<Frame>| {
        let Some(&(end, _)) = window.last() else { return };
        let mut t = end;
        let mut rebuilt = Vec::with_capacity(window.len());
        for &(_, us) in window.iter().rev() {
            rebuilt.push(Frame { end_ms: t, us });
            t -= f64::from(us) / 1000.;
        }
        out.extend(rebuilt.into_iter().rev());
        window.clear();
    };
    for line in csv.lines().skip(1) {
        let f: Vec<&str> = line.split(',').collect();
        let (Some(w), Some(end), Some(us)) = (f.first(), f.get(1).and_then(|v| v.parse::<f64>().ok()), f.get(5).and_then(|v| v.parse::<u32>().ok())) else {
            continue;
        };
        if current != Some(*w) {
            flush(&mut window, &mut out);
            current = Some(*w);
        }
        window.push((end, us));
    }
    flush(&mut window, &mut out);
    out
}

/// What one measured part did.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Stats {
    pub frames: usize,
    pub seconds: f64,
    pub fps: f64,
    pub median_ms: f64,
    /// The slowest 1 % of frames take at least this long.
    pub low1_ms: f64,
    pub over50: usize,
    pub worst_ms: f64,
}

pub fn stats(frames: &[Frame], from_ms: f64, to_ms: f64) -> Option<Stats> {
    let mut ms: Vec<f64> = frames.iter().filter(|f| f.end_ms >= from_ms && f.end_ms <= to_ms).map(|f| f64::from(f.us) / 1000.).collect();
    if ms.len() < 30 {
        return None;
    }
    let seconds = ms.iter().sum::<f64>() / 1000.;
    ms.sort_by(f64::total_cmp);
    let at = |q: f64| ms[((ms.len() as f64 * q) as usize).min(ms.len() - 1)];
    Some(Stats {
        frames: ms.len(),
        seconds,
        fps: ms.len() as f64 / seconds,
        median_ms: at(0.5),
        low1_ms: at(0.99),
        over50: ms.iter().filter(|m| **m > 50.).count(),
        worst_ms: ms[ms.len() - 1],
    })
}

/// While a measured part ran: draws per frame, card memory, how busy the card was (samples about once a second).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Watch {
    pub draws: Vec<u32>,
    pub vram_used: Vec<f32>,
    pub vram_budget: f32,
    /// The card's 3D engine busy, in percent, for the game.
    pub card_busy: Vec<f32>,
    pub render: Option<(u32, u32)>,
    pub output: Option<(u32, u32)>,
}

fn median<T: Copy + PartialOrd>(v: &[T]) -> Option<T> {
    let mut v = v.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    v.get(v.len() / 2).copied()
}

/// A measured part: which, and what it did.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Measured {
    pub scene: String,
    pub stats: Stats,
    pub watch: Watch,
}

/// What held the frame rate back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Limit {
    /// It ran at the frame limit: nothing.
    None,
    Card,
    Processor,
    CardMemory,
    Unclear,
}

impl Limit {
    pub fn words(self) -> &'static str {
        match self {
            Limit::None => "Nothing: it ran at the frame limit",
            Limit::Card => "The graphics card",
            Limit::Processor => "The processor",
            Limit::CardMemory => "The graphics card's memory",
            Limit::Unclear => "Unclear",
        }
    }
}

/// From the parts: the card's memory near full, the card busy nearly all the time, or the card waiting while the
/// frame rate stays under the limit (the processor). `limit`: the frame limit (30).
pub fn limit(parts: &[&Measured], limit_fps: f64) -> Limit {
    if parts.is_empty() {
        return Limit::Unclear;
    }
    let fps = parts.iter().map(|m| m.stats.fps).fold(f64::MAX, f64::min);
    if fps >= limit_fps * 0.97 {
        return Limit::None;
    }
    let full = parts.iter().any(|m| {
        let w = &m.watch;
        w.vram_budget > 0. && median(&w.vram_used).is_some_and(|u| u >= w.vram_budget * 0.95)
    });
    if full {
        return Limit::CardMemory;
    }
    let busy: Vec<f32> = parts.iter().flat_map(|m| m.watch.card_busy.iter().copied()).collect();
    match median(&busy) {
        Some(b) if b >= 90. => Limit::Card,
        Some(b) if b <= 75. => Limit::Processor,
        _ => Limit::Unclear,
    }
}

/// The three measured laps: the middle one (by frame rate), and whether they are further apart than [`APART`].
pub fn middle(laps: &[&Measured]) -> Option<(Measured, bool)> {
    if laps.is_empty() {
        return None;
    }
    let mut by: Vec<&Measured> = laps.to_vec();
    by.sort_by(|a, b| a.stats.fps.total_cmp(&b.stats.fps));
    let mid = by[by.len() / 2].clone();
    let (lo, hi) = (by[0].stats.fps, by[by.len() - 1].stats.fps);
    Some((mid.clone(), mid.stats.fps > 0. && (hi - lo) / mid.stats.fps > APART))
}

// ---------------------------------------------------------------------------------------------------------------
// The results and what is shared

/// The PC and the settings, as shared: specs, settings and numbers only. No names, paths or serial numbers.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Specs {
    pub card: String,
    pub card_memory_mib: Option<usize>,
    pub driver: Option<String>,
    pub processor: String,
    pub cores: usize,
    pub ram_mib: u64,
    pub windows: String,
    pub version: String,
    pub preset: String,
    pub output: Option<(u32, u32)>,
    pub render: Option<(u32, u32)>,
}

impl Specs {
    pub fn of(hw: &crate::discover::Hardware, version: &str) -> Specs {
        let (processor, cores) = processor();
        Specs {
            card: hw.gpu.clone().unwrap_or_else(|| "unknown".into()),
            card_memory_mib: hw.dedicated_mib,
            driver: hw.driver_version.clone(),
            processor,
            cores,
            ram_mib: hw.ram_mib,
            windows: if hw.is_windows_11_or_newer { "Windows 11".into() } else { "Windows 10".into() },
            version: version.into(),
            preset: "Series S".into(),
            ..Default::default()
        }
    }
}

fn processor() -> (String, usize) {
    let mut s = sysinfo::System::new();
    s.refresh_cpu_all();
    let name = s.cpus().first().map(|c| c.brand().trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| "unknown".into());
    (name, s.cpus().len())
}

/// A finished (or stopped) run.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Results {
    pub choice: Choice,
    pub specs: Specs,
    pub parts: Vec<Measured>,
    /// Fights that ended in an arrest: the rest of their minute was a quiet police station, so they don't count.
    #[serde(default)]
    pub arrested: usize,
    /// It did not get to the end: why (a crash keeps what finished).
    pub cut: Option<String>,
}

impl Results {
    pub fn drives(&self) -> Vec<&Measured> {
        self.parts.iter().filter(|m| m.scene == "ride").collect()
    }
    pub fn looks(&self) -> Vec<&Measured> {
        self.parts.iter().filter(|m| m.scene == "look").collect()
    }
    pub fn fights(&self) -> Vec<&Measured> {
        self.parts.iter().filter(|m| m.scene == "story").collect()
    }
    pub fn limit(&self) -> Limit {
        let all: Vec<&Measured> = self.parts.iter().collect();
        limit(&all, 30.)
    }

    /// Every line that would be shared, as shown on the result page and copied.
    pub fn text(&self) -> String {
        let s = &self.specs;
        let mut t = String::new();
        let res = |r: Option<(u32, u32)>| r.map_or("unknown".into(), |(w, h)| format!("{w}x{h}"));
        t += &format!("Better Larp {} benchmark ({})\n", s.version, if self.choice == Choice::Full { "Full" } else { "Drive" });
        t += &format!("Held back by: {}\n", self.limit().words());
        t += &format!(
            "Card: {}{}{}\n",
            s.card,
            s.card_memory_mib.map_or(String::new(), |m| format!(", {:.0} GB", m as f64 / 1024.)),
            s.driver.as_deref().map_or(String::new(), |d| format!(", driver {d}"))
        );
        t += &format!("Processor: {}, {} threads\n", s.processor, s.cores);
        t += &format!("Memory: {:.0} GB, {}\n", s.ram_mib as f64 / 1024., s.windows);
        t += &format!("Settings: {} preset, output {}, rendered at {}, limit 30 fps\n", s.preset, res(s.output), res(s.render));
        if let Some((m, apart)) = middle(&self.drives()) {
            let laps: Vec<String> = self.drives().iter().map(|l| format!("{:.1}", l.stats.fps)).collect();
            t += &format!(
                "Drive (middle of {} laps): {:.1} fps, 1% low {:.1} ms, frames over 50 ms {}, longest {:.0} ms; laps {}{}\n",
                laps.len(),
                m.stats.fps,
                m.stats.low1_ms,
                m.stats.over50,
                m.stats.worst_ms,
                laps.join(" / "),
                if apart { " (more than 3% apart)" } else { "" }
            );
        }
        if let Some((m, _)) = middle(&self.looks()) {
            t += &format!(
                "Drive, looking around: {:.1} fps, 1% low {:.1} ms, frames over 50 ms {}, longest {:.0} ms\n",
                m.stats.fps, m.stats.low1_ms, m.stats.over50, m.stats.worst_ms
            );
        }
        let fights = self.fights();
        if !fights.is_empty() {
            let lo = fights.iter().map(|f| f.stats.fps).fold(f64::MAX, f64::min);
            let hi = fights.iter().map(|f| f.stats.fps).fold(0., f64::max);
            let draws: Vec<u32> = fights.iter().flat_map(|f| f.watch.draws.iter().copied()).collect();
            let worst = fights.iter().map(|f| f.stats.low1_ms).fold(0., f64::max);
            t += &format!(
                "Police fight ({} x 60 s): {:.1} to {:.1} fps, 1% low up to {:.1} ms, {} draws per frame\n",
                fights.len(),
                lo,
                hi,
                worst,
                median(&draws).map_or("unknown".into(), |d| d.to_string())
            );
        }
        if self.arrested > 0 {
            t += &format!("Police fights left out (the player was arrested): {}\n", self.arrested);
        }
        if let Some(why) = &self.cut {
            t += &format!("Not finished: {why}\n");
        }
        t
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The run's folder and settings

/// The run's folder, made new: its server (config, the shipped resources and the scenes) and its data folder with
/// only the player's profile.
pub fn make_run(root: &Path, player_data: Option<&Path>) -> Result<PathBuf> {
    let dir = root.join("benchmark").join("run");
    // VI:MP's copy of the data folder for the run's own name is made once and kept: cleared too, so each run starts
    // from this run's data (and never an older one's). Only ever the benchmark's own name.
    for d in [dir.clone(), root.join("vimp").join(NAME)] {
        if d.exists() {
            std::fs::remove_dir_all(&d).with_context(|| format!("Cannot clear {}", d.display()))?;
        }
    }
    let res = dir.join("server").join("resources");
    std::fs::create_dir_all(&res)?;
    let shipped = root.join("multiplayer").join("resources");
    for r in RESOURCES {
        copy_dir(&shipped.join(r), &res.join(r)).with_context(|| format!("The multiplayer part {r} is missing: is multiplayer installed?"))?;
    }
    for (rel, text) in SCENES {
        let p = res.join(rel);
        std::fs::create_dir_all(p.parent().unwrap())?;
        // BENCH_SCENES: a folder whose files are taken before the built-in ones (trying out a scene).
        match std::env::var_os("BENCH_SCENES").and_then(|d| std::fs::read(Path::new(&d).join(rel)).ok()) {
            Some(own) => std::fs::write(p, own)?,
            None => std::fs::write(p, text)?,
        }
    }
    std::fs::write(dir.join("server").join("server.cfg"), SERVER_CFG)?;
    let data = dir.join("data");
    std::fs::create_dir_all(&data)?;
    if let Some(from) = player_data {
        profile_only(from, &data)?;
    }
    Ok(dir)
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    ensure!(from.is_dir(), "{} is missing", from.display());
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let t = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &t)?;
        } else {
            std::fs::copy(e.path(), t)?;
        }
    }
    Ok(())
}

/// From the player's data folder, only the profile and the game's own settings (`<title>\saves\<user>\<id>\Player~*`
/// and `SettingsProfileSettings~*`): with them the game goes straight in, past its legal and first-start screens
/// that the player already went through (owner, 2026-12-23: "skip the whole thing and just go straight into the
/// game"). No saves (SARC*), nothing else; copies, so the player's own stay as they are.
pub fn profile_only(from: &Path, to: &Path) -> Result<usize> {
    let mut n = 0;
    let Ok(titles) = std::fs::read_dir(from) else { return Ok(0) };
    for title in titles.flatten() {
        let Ok(users) = std::fs::read_dir(title.path().join("saves")) else { continue };
        for user in users.flatten() {
            let Ok(ids) = std::fs::read_dir(user.path()) else { continue };
            for id in ids.flatten() {
                let Ok(items) = std::fs::read_dir(id.path()) else { continue };
                for item in items.flatten() {
                    let name = item.file_name().to_string_lossy().into_owned();
                    if name.starts_with("Player~") || name.starts_with("SettingsProfileSettings~") {
                        let rel = item.path().strip_prefix(from)?.to_path_buf();
                        let t = to.join(rel);
                        if item.file_type()?.is_dir() {
                            copy_dir(&item.path(), &t)?;
                        } else {
                            std::fs::create_dir_all(t.parent().unwrap())?;
                            std::fs::copy(item.path(), &t)?;
                        }
                        n += 1;
                    }
                }
            }
        }
    }
    Ok(n)
}

/// Why a run cannot start, written by the game's starter (a program of its own) for the page.
const WHY: &str = "why.txt";

/// Without a profile the game stops at its legal and privacy screens. Those are the player's to answer, not ours.
pub fn no_story(run: &Path) -> anyhow::Error {
    let why = "Start the story once first and answer the game's first questions. The benchmark cannot do that for you.";
    let _ = std::fs::write(run.join(WHY), why);
    anyhow::anyhow!(why)
}

/// The run's settings: the player's, with the Series S preset over them, never under 720p, the frame log and the
/// status block on. Never saved over the player's own file: the run writes it to its folder.
pub fn settings(mut cfg: larp_settings::lmb_config::LmbConfig, presets: &[larp_settings_core::presets::Preset], dir: &Path) -> Result<larp_settings::lmb_config::LmbConfig> {
    let preset = crate::preset_library::find(presets, PRESET).context("The Series S preset is missing")?;
    crate::preset_library::apply(&mut cfg, preset);
    let res = cfg.display.resolution.clone();
    let frames = dir.join("frames.csv");
    let input = dir.join("input.txt");
    std::fs::write(&input, "")?;
    std::fs::write(dir.join("steps.txt"), "")?;
    let steps = dir.join("steps.txt");
    cfg.edit_document(|doc| {
        if at_least_720(&res).is_some() {
            doc.set("display", "resolution", format!("{}x{}", LEAST.0, LEAST.1).as_str());
        }
        for (k, v) in [
            ("LARP_FRAME_LOG", frames.display().to_string()),
            ("LARP_QA_REMOTE", "1".into()),
            ("LARP_SKIP_INTRO", "1".into()),
            // The scripted pad presses A on the "press A" screen, if one comes (the launcher writes the step).
            ("LARP_INPUT_SCRIPT", steps.display().to_string()),
            ("LARP_INPUT_SCRIPT_LIVE", input.display().to_string()),
        ] {
            doc.set("overrides", k, v.as_str());
        }
    });
    Ok(cfg)
}

/// A resolution under 720p (`"1024x576"`), else None (also "match_monitor": checked against the screen).
pub fn at_least_720(res: &str) -> Option<(u32, u32)> {
    let (w, h) = res.split_once('x')?;
    let (w, h) = (w.trim().parse::<u32>().ok()?, h.trim().parse::<u32>().ok()?);
    (h < LEAST.1 || w < LEAST.0).then_some((w, h))
}

// ---------------------------------------------------------------------------------------------------------------
// The engine's status block (`LARP_QA_REMOTE`, larp-gpu qa_remote.rs)

#[derive(Clone, Copy, Debug, Default)]
pub struct Status {
    pub state: u32,
    pub draws: u32,
    pub prewarm: (u32, u32),
    pub vram_used: f32,
    pub vram_budget: f32,
    pub render: (u32, u32),
    pub output: (u32, u32),
    pub hwnd: u64,
}

pub const PLAYING: u32 = 5;
/// "Press A" (the loading screen that waits for a button).
pub const LOADING: u32 = 3;

#[cfg(windows)]
pub fn status(pid: u32) -> Option<Status> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Memory::{FILE_MAP_READ, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile};
    use windows::core::HSTRING;
    let name = HSTRING::from(format!("Local\\LarpQaRemoteV1_{pid}"));
    // SAFETY: a read-only view of the engine's 4 KiB page, read under its sequence lock, then let go.
    unsafe {
        let h = OpenFileMappingW(FILE_MAP_READ.0, false, &name).ok()?;
        let view = MapViewOfFile(h, FILE_MAP_READ, 0, 0, 0x1000);
        let _ = CloseHandle(h);
        if view.Value.is_null() {
            return None;
        }
        let base = view.Value as *const u8;
        let mut out = None;
        for _ in 0..100 {
            let seq = |b: *const u8| std::ptr::read_volatile(b.add(0x10) as *const u64);
            let s1 = seq(base);
            if s1 == 0 || s1 & 1 == 1 {
                std::thread::sleep(Duration::from_micros(200));
                continue;
            }
            std::sync::atomic::fence(std::sync::atomic::Ordering::Acquire);
            let mut page = [0u8; 0x130];
            std::ptr::copy_nonoverlapping(base, page.as_mut_ptr(), page.len());
            std::sync::atomic::fence(std::sync::atomic::Ordering::Acquire);
            if seq(base) == s1 {
                out = Some(page);
                break;
            }
        }
        let _ = UnmapViewOfFile(view);
        let p = out?;
        let u = |o: usize| u32::from_le_bytes([p[o], p[o + 1], p[o + 2], p[o + 3]]);
        let f = |o: usize| f32::from_le_bytes([p[o], p[o + 1], p[o + 2], p[o + 3]]);
        Some(Status {
            state: u(0x40),
            hwnd: u64::from(u(0x48)) | (u64::from(u(0x4C)) << 32),
            output: (u(0x50), u(0x54)),
            render: (u(0x58), u(0x5C)),
            prewarm: (u(0x60), u(0x64)),
            draws: u(0x80),
            vram_used: f(0xB0),
            vram_budget: f(0xB4),
        })
    }
}

#[cfg(not(windows))]
pub fn status(_pid: u32) -> Option<Status> {
    None
}

// ---------------------------------------------------------------------------------------------------------------
// How busy the graphics card is, for the game (Windows' "GPU Engine" counters, the 3D engines of its process)

#[cfg(windows)]
pub struct CardBusy {
    query: isize,
    counter: isize,
    pid: u32,
}

#[cfg(windows)]
impl CardBusy {
    pub fn new(pid: u32) -> Option<CardBusy> {
        use windows::Win32::System::Performance::{PdhAddEnglishCounterW, PdhCollectQueryData, PdhOpenQueryW};
        use windows::core::w;
        // SAFETY: a PDH query of this process's own, closed in Drop.
        unsafe {
            let mut query = Default::default();
            if PdhOpenQueryW(None, 0, &mut query) != 0 {
                return None;
            }
            let mut counter = Default::default();
            if PdhAddEnglishCounterW(query, w!("\\GPU Engine(*engtype_3D)\\Utilization Percentage"), 0, &mut counter) != 0 {
                let _ = windows::Win32::System::Performance::PdhCloseQuery(query);
                return None;
            }
            let _ = PdhCollectQueryData(query);
            Some(CardBusy { query: query.0 as isize, counter: counter.0 as isize, pid })
        }
    }

    /// Percent busy since the last call, summed over the game's 3D engines.
    pub fn sample(&mut self) -> Option<f32> {
        use windows::Win32::System::Performance::{
            PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
        };
        // SAFETY: the query and counter are this object's; the buffer is sized by PDH's first answer.
        unsafe {
            let (query, counter) = (PDH_HQUERY(self.query as _), PDH_HCOUNTER(self.counter as _));
            if PdhCollectQueryData(query) != 0 {
                return None;
            }
            let (mut size, mut count) = (0u32, 0u32);
            let _ = PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None);
            if size == 0 {
                return None;
            }
            let mut buf = vec![0u8; size as usize];
            let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, Some(items)) != 0 {
                return None;
            }
            let mine = format!("pid_{}_", self.pid);
            let mut sum = 0.;
            for i in 0..count as usize {
                let it = &*items.add(i);
                if it.szName.to_string().is_ok_and(|n| n.starts_with(&mine)) {
                    sum += it.FmtValue.Anonymous.doubleValue;
                }
            }
            Some(sum.min(100.) as f32)
        }
    }
}

#[cfg(windows)]
impl Drop for CardBusy {
    fn drop(&mut self) {
        // SAFETY: closes the query opened in new.
        unsafe {
            let _ = windows::Win32::System::Performance::PdhCloseQuery(windows::Win32::System::Performance::PDH_HQUERY(self.query as _));
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The client log: where each part starts and ends

/// New lines of a growing file since the last look.
pub struct Tail {
    path: PathBuf,
    at: u64,
    rest: String,
}

impl Tail {
    /// From the end of what is there now (an old log's lines are not this run's).
    pub fn new(path: PathBuf) -> Tail {
        let at = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        Tail { path, at, rest: String::new() }
    }
    pub fn lines(&mut self) -> Vec<String> {
        use std::io::{Read, Seek, SeekFrom};
        let Ok(mut f) = std::fs::File::open(&self.path) else { return vec![] };
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        if len < self.at {
            // A new file (the client renames the old one away when it starts).
            self.at = 0;
            self.rest.clear();
        }
        let mut buf = Vec::new();
        if f.seek(SeekFrom::Start(self.at)).is_err() || f.read_to_end(&mut buf).is_err() {
            return vec![];
        }
        self.at += buf.len() as u64;
        self.rest += &String::from_utf8_lossy(&buf);
        let mut out = Vec::new();
        while let Some(i) = self.rest.find('\n') {
            out.push(self.rest[..i].trim_end().to_string());
            self.rest.drain(..=i);
        }
        out
    }
}

/// What a line of the client log says for the run.
#[derive(Debug, PartialEq, Eq)]
pub enum Said {
    /// The fight's player was arrested and taken away.
    Arrested,
    /// The first officers are down and it goes to six stars: measured from here.
    Fight,
    Ready,
    Start(String),
    End(String),
    Failed(String),
    /// Steps for the scripted controller ("stick r 0.5 0; trigger l 1"): the fight is played with it.
    Pad(String),
    Other,
}

pub fn said(line: &str) -> Said {
    if line.contains("started larpbench") {
        return Said::Ready;
    }
    let Some(i) = line.find("bench: ") else { return Said::Other };
    let rest = &line[i + 7..];
    if let Some(steps) = rest.strip_prefix("pad: ") {
        return Said::Pad(steps.trim().into());
    }
    if line[i..].starts_with("bench: story: ARRESTED") {
        return Said::Arrested;
    }
    if line[i..].trim_end() == "bench: story fight" {
        return Said::Fight;
    }
    let mut w = rest.split_whitespace();
    match (w.next(), w.next()) {
        (Some(scene), Some("start")) => Said::Start(scene.into()),
        (Some(scene), Some("end")) => Said::End(scene.into()),
        (Some(scene), Some("failed:")) => Said::Failed(scene.into()),
        (Some("unknown"), Some("scene")) => Said::Failed(rest.into()),
        _ => Said::Other,
    }
}

fn now_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.).unwrap_or(0.)
}

// ---------------------------------------------------------------------------------------------------------------
// The run

/// Where a run is, for the tab.
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Starting { prewarm: Option<(u32, u32)> },
    /// Part `index` of `of`: measured or not, seconds left in the whole run.
    Part { index: usize, of: usize, measured: bool, left: f64 },
    Closing,
    Done(Box<Results>),
    Failed(String, Option<Box<Results>>),
}

/// What the runner needs from the launcher: start the game (a child launcher with `--play`, the server's address
/// and name and the run's folder in its environment); returns its process.
pub type StartGame = Box<dyn FnOnce(&crate::multiplayer::Request, &Path) -> Result<std::process::Child> + Send>;

pub struct Run {
    pub phase: std::sync::Arc<std::sync::Mutex<Phase>>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub choice: Choice,
    pub started: Instant,
}

impl Run {
    pub fn phase(&self) -> Phase {
        self.phase.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub fn stop(&self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    pub fn finished(&self) -> bool {
        matches!(self.phase(), Phase::Done(_) | Phase::Failed(..))
    }

    /// A run that only shows `phase` (the tab's tests and pictures): no game, no server.
    #[doc(hidden)]
    pub fn showing(choice: Choice, phase: Phase) -> Run {
        Run {
            phase: std::sync::Arc::new(std::sync::Mutex::new(phase)),
            stop: Default::default(),
            choice,
            started: Instant::now() - Duration::from_secs(200),
        }
    }

    /// Starts a run on its own thread.
    pub fn start(root: &Path, choice: Choice, specs: Specs, start_game: StartGame) -> Run {
        let phase = std::sync::Arc::new(std::sync::Mutex::new(Phase::Starting { prewarm: None }));
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (p, s, root) = (phase.clone(), stop.clone(), root.to_path_buf());
        std::thread::Builder::new()
            .name("benchmark".into())
            .spawn(move || {
                let set = |ph: Phase| *p.lock().unwrap_or_else(|e| e.into_inner()) = ph;
                let mut results = Results { choice, specs, ..Default::default() };
                let out = run(&root, choice, &mut results, start_game, &s, &set);
                let saved = root.join("benchmark").join("results.json");
                match out {
                    Ok(()) => {
                        if let Ok(b) = serde_json::to_vec_pretty(&results) {
                            let _ = crate::atomic(&saved, &b);
                        }
                        set(Phase::Done(Box::new(results)))
                    }
                    Err(e) => {
                        let why = format!("{e:#}");
                        crate::launch::launcher_log(&root, &format!("benchmark: {why}"));
                        let kept = (!results.parts.is_empty()).then(|| {
                            results.cut = Some(why.clone());
                            if let Ok(b) = serde_json::to_vec_pretty(&results) {
                                let _ = crate::atomic(&saved, &b);
                            }
                            Box::new(results)
                        });
                        set(Phase::Failed(why, kept))
                    }
                }
            })
            .expect("a thread");
        Run { phase, stop, choice, started: Instant::now() }
    }
}

/// The benchmark's server: this PC only, its console fed by the launcher.
struct Server {
    child: std::process::Child,
    #[cfg(windows)]
    _job: std::os::windows::io::OwnedHandle,
}

impl Server {
    fn start(root: &Path, dir: &Path, port: u16, password: &str) -> Result<Server> {
        use std::process::Stdio;
        let exe = root.join("multiplayer").join("vimp-server.exe");
        ensure!(exe.is_file(), "Multiplayer is not installed (multiplayer\\vimp-server.exe is missing)");
        let log = std::fs::File::create(dir.join("server.log"))?;
        let mut cmd = std::process::Command::new(exe);
        cmd.arg("--cfg")
            .arg(dir.join("server").join("server.cfg"))
            .args(["--bind", &format!("127.0.0.1:{port}")])
            .arg("--resources")
            .arg(dir.join("server").join("resources"))
            .current_dir(root.join("multiplayer"))
            .env("VIMP_SERVER_PASSWORD", password)
            .stdin(Stdio::piped())
            .stdout(log.try_clone()?)
            .stderr(log);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = cmd.spawn().context("Cannot start the benchmark's server")?;
        #[cfg(windows)]
        let _job = match crate::multiplayer::end_with_us(&child) {
            Ok(j) => j,
            Err(e) => {
                let _ = child.kill();
                return Err(e);
            }
        };
        Ok(Server {
            child,
            #[cfg(windows)]
            _job,
        })
    }
    fn ended(&mut self) -> bool {
        self.child.try_wait().ok().flatten().is_some()
    }
    fn say(&mut self, line: &str) -> Result<()> {
        use std::io::Write;
        let input = self.child.stdin.as_mut().context("the server's console")?;
        input.write_all(format!("{line}\n").as_bytes())?;
        input.flush()?;
        Ok(())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A port free for both of the server's sockets: the players' (UDP) and the files' (TCP). Another program's UDP
/// port is free for TCP.
fn free_port() -> u16 {
    (0..50)
        .filter_map(|_| {
            let tcp = std::net::TcpListener::bind("127.0.0.1:0").ok()?;
            let port = tcp.local_addr().ok()?.port();
            both_free(port, tcp).then_some(port)
        })
        .next()
        .unwrap_or(7799)
}

/// Whether `port`, held for TCP by `_tcp`, is free for UDP too.
fn both_free(port: u16, _tcp: std::net::TcpListener) -> bool {
    std::net::UdpSocket::bind(("127.0.0.1", port)).is_ok()
}

/// The benchmark's server, up, and its port. One that ends at once (its port taken since) is started again on another.
fn start_server(root: &Path, dir: &Path, password: &str) -> Result<(Server, u16)> {
    for _ in 0..5 {
        let port = free_port();
        let mut server = Server::start(root, dir, port, password)?;
        std::thread::sleep(Duration::from_millis(1500));
        if !server.ended() {
            return Ok((server, port));
        }
    }
    bail!("The benchmark's server did not start: {}", last_line(&dir.join("server.log")))
}

fn last_line(log: &Path) -> String {
    let text = std::fs::read(log).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("it said nothing").trim().to_owned()
}

fn password() -> String {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(1);
    format!("bench{:x}", n ^ u128::from(std::process::id()) << 17)
}

/// Ends the game as the player would (its window asked to close), then for sure.
fn close_game(game: &mut std::process::Child, hwnd: u64) {
    #[cfg(windows)]
    if hwnd != 0 {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
        // SAFETY: a message to the game's window; nothing is read back.
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    let _ = hwnd;
    let until = Instant::now() + Duration::from_secs(40);
    while Instant::now() < until {
        if game.try_wait().ok().flatten().is_some() {
            return;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    let _ = game.kill();
    let _ = game.wait();
}

/// The game's own process, started by the child launcher: the status block is named by its id.
fn game_pid(root: &Path) -> Option<u32> {
    let mut s = sysinfo::System::new();
    s.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    let wanted = game_exes(root);
    s.processes()
        .values()
        .find(|p| p.exe().is_some_and(|e| wanted.iter().any(|w| e.eq_ignore_ascii_case(w) || e == w)))
        .map(|p| p.pid().as_u32())
}

/// Where the game runs from: `bin\larp.exe` on the hosted route, the converted `larp.exe` in the
/// install's own folder on the native route.
fn game_exes(root: &Path) -> [PathBuf; 2] {
    [root.join("bin").join("larp.exe"), root.join("larp.exe")]
}

trait EqIgnore {
    fn eq_ignore_ascii_case(&self, other: &Path) -> bool;
}
impl EqIgnore for Path {
    fn eq_ignore_ascii_case(&self, other: &Path) -> bool {
        self.to_string_lossy().eq_ignore_ascii_case(&other.to_string_lossy())
    }
}

/// Hands steps to the engine's scripted controller (`LARP_INPUT_SCRIPT_LIVE`).
fn pad(input: &Path, steps: &str) {
    use std::io::Write;
    let text: String = steps.split(';').map(|s| format!("0s {}\n", s.trim())).collect();
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(input) {
        let _ = f.write_all(text.as_bytes());
    }
}

fn run(
    root: &Path,
    choice: Choice,
    results: &mut Results,
    start_game: StartGame,
    stop: &std::sync::atomic::AtomicBool,
    set: &dyn Fn(Phase),
) -> Result<()> {
    use std::sync::atomic::Ordering::Relaxed;
    let stopped = || stop.load(Relaxed);
    let began = Instant::now();
    let dir = root.join("benchmark").join("run");
    ensure!(dir.is_dir(), "The run's folder was not made");
    let password = password();
    let (mut server, port) = start_server(root, &dir, &password)?;
    let mut tail = Tail::new(root.join("mods").join(format!("vimp-{NAME}.log")));
    let req = crate::multiplayer::Request {
        server: format!("127.0.0.1:{port}"),
        name: NAME.into(),
        password: password.clone(),
        mods: crate::multiplayer::Mods::None,
    };
    let mut game = start_game(&req, &dir)?;
    let mut times = Times::load(root);
    let list = parts(choice);
    let gone = |game: &mut std::process::Child| game.try_wait().ok().flatten().is_some();

    // Up to the scenes being ready in the game (the shader build at a first start can take many minutes).
    let mut pid = None;
    let mut last = Status::default();
    let mut pressed = Instant::now() - Duration::from_secs(60);
    let input = dir.join("input.txt");
    loop {
        if stopped() {
            close_game(&mut game, last.hwnd);
            bail!("Stopped");
        }
        if gone(&mut game) {
            if let Ok(why) = std::fs::read_to_string(dir.join(WHY)) {
                bail!("{why}");
            }
            bail!("The game closed before the benchmark could start. See logs\\play.log.err.");
        }
        if server.ended() {
            close_game(&mut game, last.hwnd);
            bail!("The benchmark's server closed: {}", last_line(&dir.join("server.log")));
        }
        if began.elapsed() > Duration::from_secs(60 * 60) {
            close_game(&mut game, last.hwnd);
            bail!("The game did not get ready within an hour");
        }
        if pid.is_none() {
            pid = game_pid(root);
        }
        if let Some(s) = pid.and_then(status) {
            last = s;
            set(Phase::Starting { prewarm: (s.prewarm.1 > 0 && s.prewarm.0 < s.prewarm.1).then_some(s.prewarm) });
            if s.state == LOADING && pressed.elapsed() > Duration::from_secs(4) {
                use std::io::Write;
                if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(&input) {
                    let _ = writeln!(f, "0s press A");
                }
                pressed = Instant::now();
            }
        }
        if tail.lines().iter().any(|l| said(l) == Said::Ready) {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    let ready = began.elapsed().as_secs_f64();
    let pid = pid.or_else(|| game_pid(root));
    // The street around the spot loads, and the game settles, before the first part.
    std::thread::sleep(Duration::from_secs(5));

    for (index, part) in list.iter().enumerate() {
        let asked = Instant::now();
        let left = times.left(&list, index);
        set(Phase::Part { index, of: list.len(), measured: part.measured, left });
        // Between measured parts only: how long it still takes, in the game's chat.
        server.say(&format!("say {} left", span(left)))?;
        std::thread::sleep(Duration::from_millis(300));
        server.say(&match part.seconds {
            Some(s) => format!("go {} {s}", part.scene),
            None => format!("go {}", part.scene),
        })?;
        let (mut from, mut to) = (None, None);
        let mut arrested = false;
        let mut watch = Watch::default();
        let mut busy = None;
        #[cfg(windows)]
        if part.measured {
            busy = pid.and_then(CardBusy::new);
        }
        let mut sampled = Instant::now();
        let longest = Duration::from_secs_f64(60. + 3. * guess(part));
        while to.is_none() {
            if stopped() {
                close_game(&mut game, last.hwnd);
                bail!("Stopped");
            }
            if gone(&mut game) {
                bail!("The game closed during the {}", if part.fight() { "police fight" } else { "drive" });
            }
            if asked.elapsed() > longest {
                close_game(&mut game, last.hwnd);
                bail!("A part did not end in time");
            }
            for l in tail.lines() {
                match said(&l) {
                    Said::Start(s) if s == part.scene => from = Some(now_ms()),
                    Said::End(s) if s == part.scene && from.is_some() => to = Some(now_ms()),
                    Said::Pad(steps) => pad(&input, &steps),
                    Said::Arrested => arrested = true,
                    // Measured from here: how long the three stars took is different each time.
                    Said::Fight => (from, watch) = (Some(now_ms()), Watch::default()),
                    Said::Failed(why) => {
                        close_game(&mut game, last.hwnd);
                        bail!("The scene did not run: {why}");
                    }
                    _ => {}
                }
            }
            if from.is_some() && part.measured && sampled.elapsed() >= Duration::from_secs(1) {
                sampled = Instant::now();
                if let Some(s) = pid.and_then(status) {
                    last = s;
                    watch.draws.push(s.draws);
                    watch.vram_used.push(s.vram_used);
                    watch.vram_budget = s.vram_budget;
                    watch.render = Some(s.render).filter(|r| r.0 > 0);
                    watch.output = Some(s.output).filter(|r| r.0 > 0);
                }
                #[cfg(windows)]
                if let Some(b) = busy.as_mut().and_then(CardBusy::sample) {
                    watch.card_busy.push(b);
                }
            }
            // (The fight and the look steer by what they see: their steps are passed on at once.)
            std::thread::sleep(Duration::from_millis(if part.scene == "ride" { 200 } else { 15 }));
        }
        pad(&input, "stick l 0 0; stick r 0 0; trigger l 0; trigger r 0");
        drop(busy);
        times.parts.insert(part.key(), asked.elapsed().as_secs_f64());
        if part.measured {
            // The frame log is written every fifth second: what this part had.
            std::thread::sleep(Duration::from_secs(6));
            let all = frames(&std::fs::read_to_string(dir.join("frames.csv")).unwrap_or_default());
            let (a, b) = (from.unwrap_or(0.), to.unwrap_or(0.));
            // The fight: from when the police are there (10 s in).
            let a = if part.fight() { a + 10_000. } else { a };
            let stats = stats(&all, a, b).context("The game's frame log has no frames for a part")?;
            if results.specs.output.is_none() {
                results.specs.output = watch.output;
                results.specs.render = watch.render;
            }
            if arrested {
                results.arrested += 1;
            } else {
                results.parts.push(Measured { scene: part.scene.into(), stats, watch });
            }
        }
    }
    times.start = Some(ready);
    times.save(root);
    set(Phase::Closing);
    close_game(&mut game, last.hwnd);
    drop(server);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_game_is_looked_for_in_bin_and_beside_the_launcher_for_the_native_route() {
        let root = Path::new(r"C:\Games\Better-Larp");
        let [hosted, native] = game_exes(root);
        assert_eq!(hosted, root.join("bin").join("larp.exe"));
        assert_eq!(native, root.join("larp.exe"));
    }

    #[test]
    fn the_frame_log_is_read_back_to_each_frames_end() {
        let csv = "window,utc_end_ms,qpc_end,qpc_freq,index,interval_us,lost_reports,loading_frames,fg_state\n\
                   1,1000,0,0,0,33000,0,0,0\n1,1000,0,0,1,34000,0,0,0\n2,1100,0,0,0,33000,0,0,0\n";
        let f = frames(csv);
        assert_eq!(f.len(), 3);
        assert_eq!(f[1], Frame { end_ms: 1000., us: 34000 });
        assert_eq!(f[0], Frame { end_ms: 966., us: 33000 });
        assert_eq!(f[2].end_ms, 1100.);
    }

    fn lap(fps: f64) -> Measured {
        Measured { scene: "ride".into(), stats: Stats { fps, ..Default::default() }, ..Default::default() }
    }

    #[test]
    fn the_middle_lap_counts_and_laps_far_apart_are_flagged() {
        let (a, b, c) = (lap(28.6), lap(29.0), lap(28.8));
        let (m, apart) = middle(&[&a, &b, &c]).unwrap();
        assert_eq!(m.stats.fps, 28.8);
        assert!(!apart, "within 3 %");
        let d = lap(26.0);
        assert!(middle(&[&a, &b, &d]).unwrap().1, "26 to 29 is more than 3 % apart");
    }

    #[test]
    fn stats_cut_the_part_by_time() {
        let fr: Vec<Frame> = (0..100).map(|i| Frame { end_ms: f64::from(i) * 33.3, us: if i == 50 { 120_000 } else { 33_300 } }).collect();
        let s = stats(&fr, 0., 10_000.).unwrap();
        assert_eq!(s.frames, 100);
        assert_eq!(s.over50, 1);
        assert!((s.worst_ms - 120.).abs() < 0.01);
        assert!(stats(&fr, 5_000., 6_000.).is_none(), "too few frames");
    }

    #[test]
    fn what_held_it_back() {
        let part = |fps: f64, used: f32, busy: f32| Measured {
            scene: "ride".into(),
            stats: Stats { fps, ..Default::default() },
            watch: Watch { vram_used: vec![used; 5], vram_budget: 8000., card_busy: vec![busy; 5], ..Default::default() },
        };
        assert_eq!(limit(&[&part(29.9, 5000., 99.)], 30.), Limit::None);
        assert_eq!(limit(&[&part(25., 7900., 99.)], 30.), Limit::CardMemory);
        assert_eq!(limit(&[&part(25., 5000., 97.)], 30.), Limit::Card);
        assert_eq!(limit(&[&part(25., 5000., 60.)], 30.), Limit::Processor);
        assert_eq!(limit(&[&part(25., 5000., 82.)], 30.), Limit::Unclear);
    }

    #[test]
    fn the_scenes_lines_are_read() {
        assert_eq!(said("[20:45:22.926 s145.629] scripts: started larpbench (2 scripts)"), Said::Ready);
        assert_eq!(said("[20:45:54.918 s177.786] [larpbench] bench: story start"), Said::Start("story".into()));
        assert_eq!(said("[20:49:15.300 s378.173] [larpbench] bench: ride end"), Said::End("ride".into()));
        assert_eq!(said("[..] [larpbench] bench: ride: path done"), Said::Other);
        assert_eq!(said("[..] [larpbench] bench: story failed: x"), Said::Failed("story".into()));
        assert_eq!(said("[..] [larpbench] bench: story: ARRESTED at 31 s"), Said::Arrested);
        assert_eq!(said("[..] [larpbench] bench: story fight"), Said::Fight);
        assert_eq!(said("[..] [larpbench] bench: pad: stick r 0.5 0; trigger l 1"), Said::Pad("stick r 0.5 0; trigger l 1".into()));
    }

    #[test]
    fn lengths_are_shown_short() {
        assert_eq!(span(45.), "45 s");
        assert_eq!(span(200.), "3 min 20 s");
        assert_eq!(span(120.), "2 min");
        assert_eq!(span(14. * 60. + 40.), "15 min");
    }

    #[test]
    fn the_length_is_timed_on_this_pc_once_it_ran() {
        let mut t = Times::default();
        let p = parts(Choice::Drive);
        let (guessed, timed) = t.length(&p);
        assert!(!timed && guessed > 300.);
        t.start = Some(90.);
        for part in &p {
            t.parts.insert(part.key(), 95.);
        }
        assert_eq!(t.length(&p), (90. + 5. * 95. + 15., true));
        assert!(!t.length(&parts(Choice::Full)).1, "the fight never ran here");
        assert_eq!(t.left(&p, 2), 3. * 95. + 15.);
    }

    #[test]
    fn only_the_profile_and_game_settings_leave_the_players_data() {
        let d = tempfile::tempdir().unwrap();
        let (from, to) = (d.path().join("data"), d.path().join("run"));
        let user = from.join("7952987A").join("saves").join("0009").join("id");
        for n in ["Player~1", "SARC0000~2", "SettingsProfileSettings~3"] {
            std::fs::create_dir_all(user.join(n)).unwrap();
            std::fs::write(user.join(n).join("v1"), n).unwrap();
        }
        std::fs::write(from.join("7952987A").join("achievements.json"), "{}").unwrap();
        assert_eq!(profile_only(&from, &to).unwrap(), 2);
        let got = to.join("7952987A").join("saves").join("0009").join("id");
        assert!(got.join("Player~1").join("v1").is_file());
        assert!(got.join("SettingsProfileSettings~3").join("v1").is_file(), "past the game's first screens");
        assert!(!got.join("SARC0000~2").exists(), "no saves");
        assert!(!to.join("7952987A").join("achievements.json").exists());
        // Never played: nothing to take, and the page is told why it cannot start.
        let none = d.path().join("none");
        assert_eq!(profile_only(&none, &to).unwrap(), 0);
        let said = no_story(d.path()).to_string();
        assert_eq!(std::fs::read_to_string(d.path().join(WHY)).unwrap(), said);
    }

    #[test]
    fn a_run_starts_from_its_own_data_and_leaves_other_players_alone() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        for r in RESOURCES {
            std::fs::create_dir_all(root.join("multiplayer").join("resources").join(r)).unwrap();
            std::fs::write(root.join("multiplayer").join("resources").join(r).join("fxmanifest.lua"), "x").unwrap();
        }
        // VI:MP's copies: the benchmark's from an earlier run, and a player's.
        std::fs::create_dir_all(root.join("vimp").join(NAME).join("data")).unwrap();
        std::fs::write(root.join("vimp").join(NAME).join("data.made"), "old").unwrap();
        std::fs::create_dir_all(root.join("vimp").join("DaddyClaude").join("data")).unwrap();
        std::fs::write(root.join("vimp").join("DaddyClaude").join("data.made"), "theirs").unwrap();
        let dir = make_run(root, None).unwrap();
        assert!(!root.join("vimp").join(NAME).exists(), "made again from this run's data");
        assert!(root.join("vimp").join("DaddyClaude").join("data.made").is_file(), "a player's copy stays");
        assert!(dir.join("server").join("resources").join("larpbench").join("client.lua").is_file());
        assert!(dir.join("server").join("server.cfg").is_file() && dir.join("data").is_dir());
    }

    #[test]
    fn under_720p_is_raised() {
        assert_eq!(at_least_720("1024x576"), Some((1024, 576)));
        assert_eq!(at_least_720("1920x1080"), None);
        assert_eq!(at_least_720("match_monitor"), None);
    }

    #[test]
    fn a_port_another_program_has_for_udp_is_not_taken() {
        let other = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = other.local_addr().unwrap().port();
        // (Unless a third program has it for TCP.)
        if let Ok(tcp) = std::net::TcpListener::bind(("127.0.0.1", port)) {
            assert!(!both_free(port, tcp));
        }
        let port = free_port();
        assert!(std::net::UdpSocket::bind(("127.0.0.1", port)).is_ok());
        assert!(std::net::TcpListener::bind(("127.0.0.1", port)).is_ok());
    }

    #[test]
    fn the_shared_text_has_specs_settings_and_numbers_only() {
        let r = Results {
            choice: Choice::Full,
            specs: Specs {
                card: "NVIDIA GeForce RTX 3060 Ti".into(),
                card_memory_mib: Some(8192),
                driver: Some("591.44".into()),
                processor: "Intel Core i7".into(),
                cores: 16,
                ram_mib: 16 * 1024,
                windows: "Windows 11".into(),
                version: "2.0.2".into(),
                preset: "Series S".into(),
                output: Some((1920, 1080)),
                render: Some((1114, 626)),
            },
            parts: vec![lap(29.0), lap(29.5), lap(29.2), Measured { scene: "look".into(), stats: Stats { fps: 28.4, ..Default::default() }, ..Default::default() }, Measured { scene: "story".into(), stats: Stats { fps: 26.2, low1_ms: 54., ..Default::default() }, watch: Watch { draws: vec![6200, 6300], ..Default::default() } }],
            arrested: 1,
            cut: None,
        };
        let t = r.text();
        assert!(t.contains("Drive (middle of 3 laps): 29.2 fps"), "{t}");
        assert!(t.contains("Police fight (1 x 60 s): 26.2 to 26.2 fps"), "{t}");
        assert!(t.contains("6300 draws per frame") || t.contains("6200 draws per frame"), "{t}");
        assert!(t.contains("Drive, looking around: 28.4 fps"), "{t}");
        assert!(t.contains("left out (the player was arrested): 1"), "{t}");
        assert!(t.contains("output 1920x1080"), "{t}");
        for personal in ["C:\\", "E:\\", "Users", "@"] {
            assert!(!t.contains(personal), "nothing personal: {personal} in {t}");
        }
    }
}
