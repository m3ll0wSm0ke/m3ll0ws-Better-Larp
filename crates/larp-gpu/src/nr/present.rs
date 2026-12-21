//! DLSS 5 neural rendering on RTX 20, 30 and 40 cards: NVIDIA offers the model to RTX 50 only, the openNR build of it
//! (by clshortfuse) runs on all of them. It is not part of this program: the player puts the file into
//! `bin\\dlss-nr-compat`, and only that one build is loaded (SHA-256, `runtime/digest.rs`).
//!
//! Ported from VODKA (skuza-oss/vodka da4549a, GPL-3.0): by bangforyourbuck-sudo (#479) and somacoder (#272), from work
//! by Git-Uzair and morphberry (larpcity/larp#3157), HDR by Giuseppe Barchetta, resolution scaling by Jx275.
//!
//! It runs at the title's present ([`present`], from `Host::present`), on the picture the title hands to the display,
//! before frame generation reads it. Its guides are the copies of depth and motion vectors that frame generation gathers
//! at the title's upscaler dispatch (`crate::dlssfg`). One list of ours (`Host::run_own_over_picture`):
//!
//! - a pass makes the "proxy" the model is shown: the picture as 8-bit, display-encoded colour at the model's working
//!   size ([`SCALES`] of each side); HDR10 is brought to linear light and pressed into the proxy's range;
//! - the model is evaluated on the proxy;
//! - a second pass lays the model's answer on the picture at its own size and encoding, into a texture of ours. The
//!   title's image is never written. Where the model worked smaller, only its change is laid on, so the picture keeps
//!   its own detail.
//!
//! Planes the title lays over its picture stay out of it. scRGB pictures are shown as they are.

mod runtime;
mod timing;

use crate::resource::HostTexture;
use std::any::Any;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, Once, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::DXGI_ERROR_DEVICE_REMOVED;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::core::Interface;

use crate::dlss::{Map, succeeded};
use crate::host::{Host, OwnRun, transition};

/// `NVSDK_NGX_Feature_Reserved18` (`nvsdk_ngx_defs.h`): neural rendering.
const NGX_FEATURE_NEURAL_RENDERING: i32 = 18;

/// The state the proxy is in between lists: read by the model.
const PROXY_REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
/// The model output rests in UAV state. The presentation surface rests in COMMON.
const OUTPUT_REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;

/// The proxy's and the model's format: the one the model was seen to take.
const PROXY_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;

/// HDR10: the most a pixel's light is raised by the model's change (a
/// highlight in a part the model brightened as a whole, at a working size
/// below the picture's).
const MAX_RATIO: f32 = 2.0;

/// Evaluations NGX refuses in a row before neural rendering is given up.
const GIVE_UP_AFTER: u32 = 8;

// Only settings.ini drives these choices. No shader preparation inputs,
// polling or global search path changes. The direct safety override is read once.
// Zero is off, one is waiting for the runtime check. Values above one
// identify a specific activation, so a late probe cannot undo an F10 edit.
const PENDING: u64 = 1;
// Zero until it is known.
static ASKED_SCALE: AtomicU32 = AtomicU32::new(0);
static EPOCH: AtomicU64 = AtomicU64::new(0);
static NEEDS_CLEANUP: AtomicBool = AtomicBool::new(false);
static GIVEN_UP: OnceLock<String> = OnceLock::new();
static ACTIVE_SCALE: AtomicU32 = AtomicU32::new(0);
static BUSY: AtomicU64 = AtomicU64::new(0);
static EVALUATED: AtomicU64 = AtomicU64::new(0);
/// [`EVALUATED`] when the marker was last made: it is cleared [`SETTLED`] frames after each start, not only the
/// run's first (owner 2026-12-20: a Resolution change re-made it, it stood to the end of a normal game, and the next run
/// kept DLSS 5 off as if the game had stopped).
static ARMED_AT: AtomicU64 = AtomicU64::new(0);
static NO_INPUTS: AtomicU64 = AtomicU64::new(0);
static NOT_THIS_PICTURE: AtomicU64 = AtomicU64::new(0);
static FAILED: AtomicU64 = AtomicU64::new(0);
static FEATURES: AtomicU64 = AtomicU64::new(0);

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

// The marker file stands from just before the model is loaded until it has drawn [`SETTLED`] frames: a game that died
// in between finds it at its next start and leaves neural rendering off for that one run.
static RUN: OnceLock<Mutex<Run>> = OnceLock::new();
static DIRECT_LEGACY: AtomicBool = AtomicBool::new(false);
/// The in-game menu chose (DLSS 5 Frame Gen): the start's value is not read over it.
static DIRECT_SET: AtomicBool = AtomicBool::new(false);

/// DLSS 5 Frame Gen: true lets DLSS's frame generation run with DLSS 5 through the MFG unlocker; false pauses DLSS 5
/// for it, and FSR generates instead ([`avoids_dlss_fg`]). Taken at the next present.
pub(crate) fn set_direct(on: bool) {
    DIRECT_SET.store(true, Relaxed);
    DIRECT_LEGACY.store(on, Relaxed);
}
const SETTLED: u64 = 120;

struct Run {
    _owner: File,
    marker: PathBuf,
    build: &'static str,
    admitted: bool,
    armed: bool,
}

fn ordinary(metadata: &fs::Metadata) -> io::Result<()> {
    const REPARSE_POINT: u32 = 0x400;
    if metadata.file_attributes() & REPARSE_POINT != 0 {
        return Err(io::Error::other("redirected NR session path"));
    }
    Ok(())
}

impl Run {
    fn acquire(marker: PathBuf, build: &'static str) -> io::Result<Self> {
        const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        let owner = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .custom_flags(OPEN_REPARSE_POINT)
            .open(marker.with_extension("owner"))?;
        ordinary(&owner.metadata()?)?;
        Ok(Self {
            _owner: owner,
            marker,
            build,
            admitted: false,
            armed: false,
        })
    }

    // Never parse a stale marker. Even a zero-byte write is evidence.
    fn start(&mut self) -> io::Result<bool> {
        match fs::symlink_metadata(&self.marker) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                self.admitted = true;
                Ok(true)
            }
            Err(e) => Err(e),
            Ok(meta) => {
                ordinary(&meta)?;
                fs::remove_file(&self.marker)?;
                Ok(false)
            }
        }
    }

    fn arm(&mut self, evidence: &str) -> io::Result<()> {
        let build = self.build;
        self.persist(|file| writeln!(file, "build={build:.128}\n{evidence:.512}"))
    }

    fn persist(&mut self, write: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
        if !self.admitted || self.armed {
            return Err(io::Error::other("NR admission closed"));
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .open(&self.marker)?;
        // Keep a torn marker on failure. Never enter the backend before sync.
        write(&mut file)?;
        file.sync_all()?;
        self.armed = true;
        Ok(())
    }

    fn disarm(&mut self) -> io::Result<()> {
        if self.armed {
            ordinary(&fs::symlink_metadata(&self.marker)?)?;
            fs::remove_file(&self.marker)?;
            self.armed = false;
        }
        Ok(())
    }
}

fn direct_override(value: Option<&str>) -> bool {
    value == Some("1")
}

/// Once, before the model is first looked for.
fn begin_run() {
    if RUN.get().is_some() || GIVEN_UP.get().is_some() {
        return;
    }
    if !DIRECT_SET.load(Relaxed) {
        DIRECT_LEGACY.store(
            direct_override(std::env::var("LARP_NR_DIRECT_LEGACY").ok().as_deref()),
            Relaxed,
        );
    }
    let Some(marker) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.join("dlss-nr-compat").join("nr-session.lock")))
    else {
        return give_up("Cannot locate the program folder".into());
    };
    match Run::acquire(marker, env!("CARGO_PKG_VERSION")) {
        Ok(mut run) => {
            match run.start() {
                Ok(true) => {}
                Ok(false) => give_up("The game stopped while DLSS 5 started last time".into()),
                Err(e) => session_error("Cannot check the NR session marker", e),
            }
            let _ = RUN.set(Mutex::new(run));
        }
        Err(e) => session_error("Cannot own the NR session lock", e),
    }
}

fn session_error(reason: &str, e: io::Error) {
    let detail = e
        .raw_os_error()
        .map_or_else(|| e.to_string(), |code| format!("error {code}"));
    give_up(format!("{reason} ({detail})"));
}

/// Whether the openNR file was found: it is never looked for from a dispatch.
static FOUND: AtomicBool = AtomicBool::new(false);

/// Whether this path does the work in this run: the card is an RTX 20, 30 or 40 and an openNR file is there. `nr.rs`
/// leaves the upscaler's output alone then, with DLSS 5 on or off.
pub(super) fn chosen() -> bool {
    static FIRST: Once = Once::new();
    if !FIRST.is_completed() {
        FIRST.call_once(|| {
            look();
            follow();
        });
    }
    FOUND.load(Relaxed)
}

/// Looks for the file until it is there: at the first question, when DLSS 5 is switched on and while a menu shows its state.
pub(super) fn look() {
    if FOUND.load(Relaxed) || !runtime::installed() {
        return;
    }
    if ASKED_SCALE.load(Relaxed) == 0 {
        ask_scale(std::env::var("LARP_DLSS_NR_SCALE").ok().as_deref());
    }
    if !FOUND.swap(true, Relaxed) {
        tracing::info!(scale = scale(), "DLSS neural rendering: the openNR build is used, at the present");
    }
}

/// Puts the activation where the switch is.
pub(super) fn follow() {
    if !super::switched_on() {
        EPOCH.store(0, Relaxed);
        ACTIVE_SCALE.store(0, Relaxed);
    } else if FOUND.load(Relaxed) {
        let _ = EPOCH.compare_exchange(0, PENDING, Relaxed, Relaxed);
    }
}

fn asked() -> bool {
    chosen() && EPOCH.load(Relaxed) != 0
}

/// DLSS 5 is on here and would stop for `generated` frames from DLSS's frame generation through the MFG unlocker (RTX 20
/// and 30 need it for any, RTX 40 for more than one): [`crate::dlssfg`] lets FSR generate instead.
pub(crate) fn avoids_dlss_fg(generated: u32) -> bool {
    if generated == 0 || !super::switched_on() || !FOUND.load(Relaxed) || DIRECT_LEGACY.load(Relaxed) {
        return false;
    }
    match crate::mfg::arch() {
        crate::mfg::Arch::AmpereTuring => true,
        crate::mfg::Arch::Ada => generated > 1,
        _ => false,
    }
}

/// The dispatch path only needs an atomic read. Never verify a DLL or ask
/// the driver from a dispatch, a settings query or offline preparation.
pub(crate) fn epoch() -> u64 {
    match EPOCH.load(Relaxed) {
        0 | PENDING => 0,
        active => active,
    }
}

/// The model's working scale, each side as a part of the picture's: percent, the nearest of [`SCALES`]. Not said or "auto":
/// half of each side on a card with less than 11 GB to give (the model and its textures grow with it), else all of it.
pub(super) fn ask_scale(asked: Option<&str>) {
    let budget = crate::cardmem::figures().map_or(0, |f| f.system);
    ASKED_SCALE.store(scale_for(asked, budget).to_bits(), Relaxed);
}

fn scale_for(asked: Option<&str>, budget: u64) -> f32 {
    match asked.and_then(|v| v.trim().trim_end_matches('%').parse::<f32>().ok()).filter(|v| v.is_finite()) {
        Some(percent) => nearest_scale(percent / 100.0),
        None if budget < 11 << 30 => 0.5,
        None => 1.0,
    }
}

/// Fractions of each output dimension, largest first to break ties.
const SCALES: [f32; 4] = [1.0, 0.75, 0.5, 0.25];

fn nearest_scale(v: f32) -> f32 {
    let mut best = SCALES[0];
    for s in SCALES {
        if (s - v).abs() < (best - v).abs() {
            best = s;
        }
    }
    best
}

fn scale() -> f32 {
    match ASKED_SCALE.load(Relaxed) {
        0 => 1.0,
        bits => f32::from_bits(bits),
    }
}

/// Keep using the current feature while a sequence of scale edits settles.
struct Resolution {
    applied: f32,
    pending: Option<(f32, Instant)>,
}

impl Resolution {
    fn new(applied: f32) -> Self {
        Self {
            applied,
            pending: None,
        }
    }

    fn update(&mut self, requested: f32, now: Instant) -> f32 {
        const DEBOUNCE: Duration = Duration::from_millis(250);
        match self.pending {
            _ if requested == self.applied => self.pending = None,
            Some((value, since)) if value == requested => {
                if now.duration_since(since) >= DEBOUNCE {
                    self.applied = value;
                    self.pending = None;
                }
            }
            _ => self.pending = Some((requested, now)),
        }
        self.applied
    }
}

/// The model's working size for a picture of `size` at `scale`: even, and
/// at least 64 pixels a side (the picture's own size at a scale of 1).
fn work_size(size: [u32; 2], scale: f32) -> [u32; 2] {
    if scale >= 1.0 {
        return size;
    }
    let side = |v: u32| (((v as f32 * scale).round() as u32) & !1).clamp(64.min(v), v);
    [side(size[0]), side(size[1])]
}

/// Model defaults shared by creation and evaluation.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tuning {
    preset: u32,
    style: u32,
    intensity: f32,
    local_structure: f32,
    local_tone: f32,
    skin_structure: f32,
    auto_mask: bool,
}

impl Tuning {
    /// What the player set in the launcher or the game's menu (`nr.rs`).
    fn now() -> Tuning {
        let t = super::tuning();
        Tuning {
            preset: t.preset,
            style: t.style,
            intensity: t.intensity,
            local_structure: t.structure,
            local_tone: t.tone,
            skin_structure: t.skin,
            auto_mask: t.auto_mask,
        }
    }

    /// Read by the model when the feature is made, and given again at
    /// every evaluation.
    fn set(&self, map: &Map) {
        map.set_f32(c"DLSSNR.Intensity", self.intensity);
        map.set_u32(c"DLSSNR.Style", self.style);
        map.set_f32(c"DLSSNR.LocalStructureStrength", self.local_structure);
        map.set_f32(c"DLSSNR.LocalToneStrength", self.local_tone);
        map.set_f32(c"DLSSNR.SkinStructureStrength", self.skin_structure);
        map.set_u32(c"DLSSNR.UseAutoMask", u32::from(self.auto_mask));
    }
}

fn feature_creation_error(result: u32) -> String {
    format!("NR {result:#x}. Check the driver and the DLL")
}

fn failure_status(why: &str) -> String {
    // One 74-column F10 row. Long driver errors remain in the local log.
    let message = format!("{why}. Restart to retry.");
    if message.chars().count() <= 74 {
        message
    } else {
        "Unavailable. See local log for details. Restart to retry.".into()
    }
}

// F10 has one 74-column row. The log gives the full warning (#2435, #3756).
const DIRECT_PAUSE: &str =
    "openNR paused: MFG Unlocker GPU hang risk. Force: LARP_NR_DIRECT_LEGACY=1";

/// The latest frame determines status. A cumulative count cannot establish
/// that a new resolution or a resumed scene actually evaluated.
pub(super) fn status() -> String {
    if let Some(why) = GIVEN_UP.get() {
        return failure_status(why);
    }
    if !asked() {
        return String::new();
    }
    match PAUSE.load(Relaxed) {
        MEMORY => return "Paused for GPU memory. Waiting for 300 stable frames.".into(),
        DIRECT => return DIRECT_PAUSE.into(),
        _ => {}
    }
    if !crate::dlss::on() {
        return "Turn on DLSS or another upscaler to use DLSS 5.".into();
    }
    let applied = f32::from_bits(ACTIVE_SCALE.load(Relaxed));
    if applied == 0.0 {
        return "Waiting for depth and motion vectors from DLSS, FSR or XeSS.".into();
    }
    let mut text = format!("Active at {}.", scale_name(applied));
    let requested = scale();
    if requested != applied {
        text.push_str(&format!(" Pending {}.", scale_name(requested)));
    }
    text
}

fn scale_name(scale: f32) -> String {
    format!("{:.0}% resolution", scale.min(1.0) * 100.0)
}

/// Keep the saved preference, but require fresh guides when upscaling resumes.
fn suspend() {
    let _ = EPOCH.fetch_update(Relaxed, Relaxed, |current| {
        (current > PENDING).then_some(PENDING)
    });
    ACTIVE_SCALE.store(0, Relaxed);
}

/// The game closes normally: a DLSS 5 start under way did not stop it, so the next run need not keep DLSS 5 off
/// (owner 2026-12-20: DLSS 5 stayed off for a whole run after a game closed while it was starting). Never waits on the
/// presenter: a busy lock leaves the marker, as a stop would.
pub(super) fn closing() {
    if let Some(run) = RUN.get()
        && let Ok(mut run) = run.try_lock()
    {
        let _ = run.disarm();
    }
}

/// Ends neural rendering for the run, saying why once.
fn give_up(why: String) {
    suspend();
    if GIVEN_UP.set(why.clone()).is_ok() {
        tracing::warn!("DLSS neural rendering: off for the rest of the run: {why}");
    }
}

/// How our passes read and write the title's picture.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Picture {
    /// HDR10: PQ over BT.2020.
    hdr: bool,
    /// The format our passes view the picture in.
    view: DXGI_FORMAT,
    /// That view decodes sRGB itself.
    srgb_view: bool,
    /// The resolved picture's format: the view's without sRGB (an
    /// unordered access view cannot be sRGB), and one a copy takes to the
    /// picture.
    store: DXGI_FORMAT,
}

/// The picture's resource format as our passes take it, where they can:
/// 8 or 10 bits a channel, and HDR10 (`hdr`, the swap chain's colour
/// space) only in 10 bits.
fn picture(resource: DXGI_FORMAT, hdr: bool) -> Option<Picture> {
    let (view, srgb_view) = match resource.0 {
        27 | 28 => (28, false),
        29 => (29, true),
        87 | 90 => (87, false),
        91 => (91, true),
        23 | 24 => (24, false),
        _ => return None,
    };
    if hdr && view != 24 {
        return None;
    }
    let store = match view {
        29 => 28,
        91 => 87,
        v => v,
    };
    Some(Picture {
        hdr,
        view: DXGI_FORMAT(view),
        srgb_view,
        store: DXGI_FORMAT(store),
    })
}

fn valid_surface(
    desc: &D3D12_RESOURCE_DESC,
    size: [u32; 2],
    format: DXGI_FORMAT,
    kind: Picture,
) -> bool {
    desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
        && desc.Width == u64::from(size[0])
        && desc.Height == size[1]
        && size.into_iter().all(|side| side >= 64)
        && desc.MipLevels == 1
        && desc.DepthOrArraySize == 1
        && desc.SampleDesc.Count == 1
        && desc.SampleDesc.Quality == 0
        && desc.Flags.0 & D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE.0 == 0
        && format == kind.store
}

fn usable(device: &ID3D12Device, format: DXGI_FORMAT, store: bool, sample: bool) -> bool {
    let mut support = D3D12_FEATURE_DATA_FORMAT_SUPPORT {
        Format: format,
        ..Default::default()
    };
    // SAFETY: a plain query into a struct of its size.
    let asked = unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_FORMAT_SUPPORT,
            (&raw mut support).cast(),
            size_of_val(&support) as u32,
        )
    };
    asked.is_ok()
        && support.Support1.0 & D3D12_FORMAT_SUPPORT1_SHADER_LOAD.0 != 0
        && (!sample || support.Support1.0 & D3D12_FORMAT_SUPPORT1_SHADER_SAMPLE.0 != 0)
        && (!store
            || (support.Support1.0 & D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW.0 != 0
                && support.Support2.0 & D3D12_FORMAT_SUPPORT2_UAV_TYPED_STORE.0 != 0))
}

/// What the NGX feature itself takes on the card, before one was measured in
/// this run: 151 MB were measured on an RTX 4060 Ti at 1920x1080 (model
/// 960x540), so a little more is assumed.
const FEATURE_GUESS: u64 = 192 << 20;

/// The card memory the last feature made in this run took (the system's
/// count right after less right before), 0 until one was made.
static FEATURE_COST: AtomicU64 = AtomicU64::new(0);

fn feature_cost() -> u64 {
    match FEATURE_COST.load(Relaxed) {
        0 => FEATURE_GUESS,
        n => n,
    }
}

/// Whether the feature and its textures fit under the layer's target (the
/// budget less its margin, `cardmem::Figures::target`). The textures alone
/// were counted before (about 12 MB at 1080p) against the whole budget: on an
/// 8 GB card the feature was made with 170 MB free, took 151 MB, left 30 MB,
/// and the card paged to the PC's memory at 5 fps until the run ended.
fn fits_budget(memory: Option<crate::cardmem::Figures>, size: [u32; 2], work: [u32; 2], feature: u64) -> bool {
    let Some(f) = memory else {
        return false;
    };
    let pixels = |[w, h]: [u32; 2]| u64::from(w) * u64::from(h);
    let need = pixels(size)
        .saturating_mul(4)
        .saturating_add(pixels(work).saturating_mul(8))
        .saturating_add(feature);
    f.used.saturating_add(need) <= f.target()
}

/// Whether the use is so near the budget that a running feature is let go:
/// within a thirty-second of it (half the target's margin, so a feature
/// admitted under the target is not let go at once, and one let go is not
/// made again until the use is back under the target with room for it).
fn near_budget(f: &crate::cardmem::Figures) -> bool {
    f.used.saturating_add(f.budget / 32) > f.budget
}

fn fresh_dispatch(serial: u64, last: u64) -> bool {
    serial != 0 && serial != last
}

fn slot_available(next: u64, finished: u64) -> bool {
    next.saturating_sub(u64::from(VIEW_RING)) <= finished
}

/// A motion vector scale as the upscalers take it: 0 says none, which is 1.
fn scale_or_one(v: f32) -> f32 {
    if v == 0.0 { 1.0 } else { v }
}

/// The part of a guide texture the frame uses, within the texture: the
/// whole texture where the frame did not say (a size of 0).
fn guide_region(used: [u32; 2], texture: [u32; 2]) -> [u32; 2] {
    [
        if used[0] == 0 {
            texture[0]
        } else {
            used[0].min(texture[0])
        },
        if used[1] == 0 {
            texture[1]
        } else {
            used[1].min(texture[1])
        },
    ]
}

/// The NGX feature and the map it is made and evaluated with.
struct Feature {
    inner: Arc<runtime::Feature>,
    /// Our fence's value behind the list that made it: evaluated only on
    /// lists that run after that one has finished.
    made_at: u64,
    /// Nothing was evaluated with it yet: the model's history starts anew.
    fresh: bool,
}

/// Our three textures: the proxy the model is shown and what it gives,
/// at its working size, and the resolved picture at the picture's.
struct Textures {
    proxy: ID3D12Resource,
    model: ID3D12Resource,
    resolved: Arc<HostTexture>,
}

/// What the textures and the feature are made for: made again when any of
/// it changes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Made {
    size: [u32; 2],
    work: [u32; 2],
    picture: Picture,
}

/// Our compute passes (`nr/shader.hlsl`): the root signature, the
/// pipeline and a ring of descriptors.
#[derive(Clone)]
struct Pass {
    device: ID3D12Device,
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
}

const SHADER: &str = include_str!("present/shader.hlsl");

/// The shader's constants, as its `Params`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Constants {
    mode: u32,
    hdr: u32,
    src_srgb: u32,
    same_size: u32,
    src: [u32; 2],
    work: [u32; 2],
    white: f32,
    max_ratio: f32,
    pad: [f32; 2],
}

const CONSTANT_WORDS: u32 = (size_of::<Constants>() / 4) as u32;
const _: () = assert!(CONSTANT_WORDS == 12);

/// Descriptors a frame takes: three views read and one written, for each
/// of the two passes.
const VIEWS_PER_FRAME: u32 = 8;
/// Frames whose descriptors are kept before they are written again: more
/// than lists of ours are ever in flight.
const VIEW_RING: u32 = 16;

impl Pass {
    fn new(device: &ID3D12Device) -> Result<Pass, String> {
        let ranges = [
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
                NumDescriptors: 3,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: 0,
            },
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
                NumDescriptors: 1,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: 3,
            },
        ];
        let params = [
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    Constants: D3D12_ROOT_CONSTANTS {
                        ShaderRegister: 0,
                        RegisterSpace: 0,
                        Num32BitValues: CONSTANT_WORDS,
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                        NumDescriptorRanges: ranges.len() as u32,
                        pDescriptorRanges: ranges.as_ptr(),
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
        ];
        let sampler = D3D12_STATIC_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            MaxLOD: f32::MAX,
            ShaderRegister: 0,
            RegisterSpace: 0,
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            ..Default::default()
        };
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: params.len() as u32,
            pParameters: params.as_ptr(),
            NumStaticSamplers: 1,
            pStaticSamplers: &sampler,
            Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
        };
        let code = crate::host::compile(
            SHADER,
            windows::core::s!("main"),
            windows::core::s!("cs_5_1"),
        )
        .map_err(|e| format!("its shader did not compile ({e})"))?;
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        // SAFETY: the descriptions point at live parameters, ranges, sampler
        // and code; the blob's bytes are used before it is dropped.
        unsafe {
            let mut blob: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
            D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)
                .map_err(|e| format!("its root signature was refused ({e})"))?;
            let blob = blob.ok_or("no root signature blob")?;
            let bytes = std::slice::from_raw_parts(
                blob.GetBufferPointer().cast::<u8>(),
                blob.GetBufferSize(),
            );
            let root: ID3D12RootSignature = device
                .CreateRootSignature(0, bytes)
                .map_err(|e| format!("its root signature was not made ({e})"))?;
            let pipeline: ID3D12PipelineState = device
                .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE {
                        pShaderBytecode: code.as_ptr().cast(),
                        BytecodeLength: code.len(),
                    },
                    ..Default::default()
                })
                .map_err(|e| format!("its pipeline was not made ({e})"))?;
            let views: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: kind,
                    NumDescriptors: VIEWS_PER_FRAME * VIEW_RING,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })
                .map_err(|e| format!("its descriptor heap was not made ({e})"))?;
            Ok(Pass {
                device: device.clone(),
                cpu: views.GetCPUDescriptorHandleForHeapStart().ptr,
                gpu: views.GetGPUDescriptorHandleForHeapStart().ptr,
                step: device.GetDescriptorHandleIncrementSize(kind),
                root,
                pipeline,
                views,
            })
        }
    }

    /// Records one dispatch over `groups_of` pixels into `list`: `read` as
    /// t0 to t2 (none: a null view), `target` as u0, with `constants`.
    /// Descriptors from `slot` on are written: no list still to run may
    /// use them.
    ///
    /// # Safety
    /// An open list of ours; the resources live and in the states the
    /// views ask for until the list has run.
    unsafe fn dispatch(
        &self,
        list: &ID3D12GraphicsCommandList,
        slot: u32,
        read: [Option<(&ID3D12Resource, DXGI_FORMAT)>; 3],
        target: (&ID3D12Resource, DXGI_FORMAT),
        constants: &Constants,
        groups_of: [u32; 2],
    ) {
        let cpu = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE {
            ptr: self.cpu + ((slot + at) * self.step) as usize,
        };
        let srv = |format: DXGI_FORMAT| D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_SRV {
                    MostDetailedMip: 0,
                    MipLevels: 1,
                    ..Default::default()
                },
            },
        };
        // SAFETY: the caller's.
        unsafe {
            for (at, view) in read.iter().enumerate() {
                let at = cpu(at as u32);
                match view {
                    Some((resource, format)) => {
                        self.device
                            .CreateShaderResourceView(*resource, Some(&srv(*format)), at)
                    }
                    None => self.device.CreateShaderResourceView(
                        None::<&ID3D12Resource>,
                        Some(&srv(PROXY_FORMAT)),
                        at,
                    ),
                }
                crate::shows::wrote(
                    at,
                    view.map(|(r, _)| r),
                    "as a view of neural rendering's passes",
                );
            }
            let uav = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: target.1,
                ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
                Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                    Texture2D: D3D12_TEX2D_UAV {
                        MipSlice: 0,
                        PlaneSlice: 0,
                    },
                },
            };
            self.device.CreateUnorderedAccessView(
                target.0,
                None::<&ID3D12Resource>,
                Some(&uav),
                cpu(3),
            );
            crate::shows::wrote(
                cpu(3),
                Some(target.0),
                "as the target of neural rendering's passes",
            );
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetComputeRootSignature(&self.root);
            list.SetPipelineState(&self.pipeline);
            list.SetComputeRoot32BitConstants(0, CONSTANT_WORDS, (&raw const *constants).cast(), 0);
            list.SetComputeRootDescriptorTable(
                1,
                D3D12_GPU_DESCRIPTOR_HANDLE {
                    ptr: self.gpu + u64::from(slot * self.step),
                },
            );
            list.Dispatch(groups_of[0].div_ceil(8), groups_of[1].div_ceil(8), 1);
        }
    }
}

/// A title texture a list of ours reads, held until that list
/// has run (the title may let go of it before then), and let go of then
/// the way the host lets go of what its lists name ([`crate::host::retire`]).
struct Held(Option<ID3D12Resource>);

impl Drop for Held {
    fn drop(&mut self) {
        if let Some(texture) = self.0.take() {
            crate::host::retire(texture);
        }
    }
}

/// A list of ours and its allocator, and our fence's value behind its last run.
struct OwnList {
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    sent: u64,
}

/// Everything neural rendering has on the host, under one lock.
struct State {
    fence: ID3D12Fence,
    /// The value last signalled behind a list of ours.
    sent: u64,
    lists: Vec<OwnList>,
    /// What the textures and the feature are made for.
    made_for: Option<Made>,
    /// Our passes, made at the first frame.
    pass: Option<Pass>,
    textures: Option<Textures>,
    session: Option<Arc<runtime::Backend>>,
    feature: Option<Feature>,
    /// Things lists of ours name, each until our fence passes its value.
    retiring: Vec<(u64, Box<dyn Any + Send>)>,
    /// The dispatch whose inputs were last evaluated with.
    last_serial: u64,
    epoch: u64,
    resolution: Resolution,
    timer: Option<timing::Timer>,
    /// The last present was not evaluated: the model's history is not of
    /// the frame before this one.
    gap: bool,
    failures: u32,
}

// SAFETY: host objects that are free-threaded, used by whoever holds the lock.
unsafe impl Send for State {}

const MEMORY: u32 = 1;
const DIRECT: u32 = 2;
static PAUSE: AtomicU32 = AtomicU32::new(0);

fn pause(reason: u32) {
    // The presenter is the sole writer. F10 only reads the snapshot.
    if PAUSE.load(Relaxed) != reason {
        PAUSE.store(reason, Relaxed);
        match reason {
            MEMORY => tracing::warn!("DLSS neural rendering: paused for GPU memory pressure"),
            DIRECT => tracing::warn!(
                "DLSS neural rendering: openNR paused to avoid a known GPU hang with DLSS FG \
                 and MFG Unlocker (#2435/#3756). Set LARP_NR_DIRECT_LEGACY=1 at your own risk."
            ),
            _ => tracing::info!("DLSS neural rendering: resuming with fresh guides"),
        }
    }
}

// Lives across teardown and F10 changes. Only the presenter advances it.
#[derive(Default)]
struct Recovery {
    good: u16,
    last: Option<u64>,
}

impl Recovery {
    fn observe(&mut self, frame: u64, good: bool) -> bool {
        if !good {
            self.good = 0;
        } else if self.last != Some(frame) {
            self.good += 1;
        }
        self.last = Some(frame);
        self.good >= 300
    }
}

fn pressured(level: u32, memory: Option<crate::cardmem::Figures>) -> bool {
    level >= 3 || memory.is_some_and(|f| f.over_budget() || near_budget(&f))
}

struct Presenter {
    state: Option<State>,
    recovery: Option<Recovery>,
}

static STATE: Mutex<Presenter> = Mutex::new(Presenter {
    state: None,
    recovery: None,
});

impl Presenter {
    fn memory_blocked(
        &mut self,
        frame: u64,
        level: u32,
        memory: Option<crate::cardmem::Figures>,
        size: [u32; 2],
        work: [u32; 2],
    ) -> bool {
        let bad = pressured(level, memory);
        if bad {
            self.recovery.get_or_insert_default();
        }
        let Some(recovery) = &mut self.recovery else {
            return false;
        };
        let good = !bad && self.state.is_none() && fits_budget(memory, size, work, feature_cost());
        if recovery.observe(frame, good) {
            self.recovery = None;
            return false;
        }
        true
    }

    fn stop(&mut self) {
        suspend();
        if NEEDS_CLEANUP.load(Relaxed) {
            release(&mut self.state);
            if self.state.is_none() {
                crate::dlssfg::release_nr_inputs();
                NEEDS_CLEANUP.store(false, Relaxed);
            }
        }
    }
}

fn reap_completed<T>(finished: u64, retiring: &mut Vec<(u64, T)>) -> Option<u64> {
    // D3D12 reports device removal as UINT64_MAX. No work can be inferred
    // complete, including timestamp readbacks and command allocator reuse.
    if finished == u64::MAX {
        return None;
    }
    retiring.retain(|(value, _)| *value > finished);
    Some(finished)
}

impl State {
    fn new(host: &Host) -> Option<State> {
        // SAFETY: plain object creation.
        let fence = unsafe {
            host.device
                .CreateFence::<ID3D12Fence>(0, D3D12_FENCE_FLAG_NONE)
        }
        .ok()?;
        Some(State {
            fence,
            sent: 0,
            lists: Vec::new(),
            made_for: None,
            pass: None,
            textures: None,
            session: None,
            feature: None,
            retiring: Vec::new(),
            last_serial: 0,
            epoch: epoch(),
            resolution: Resolution::new(scale()),
            timer: timing::Timer::new(host),
            gap: true,
            failures: 0,
        })
    }

    /// Lets go of what lists that have finished named; our fence's value.
    fn reap(&mut self) -> u64 {
        // SAFETY: our fence.
        let finished = unsafe { self.fence.GetCompletedValue() };
        let Some(finished) = reap_completed(finished, &mut self.retiring) else {
            crate::host::fail(format_args!(
                "DLSS neural rendering: device removed while checking the submission fence ({DXGI_ERROR_DEVICE_REMOVED:?})"
            ));
        };
        if let Some(timer) = &mut self.timer {
            timer.reap(finished);
        }
        finished
    }

    /// Keeps `thing` until the list of ours run last has finished.
    fn retire(&mut self, thing: Box<dyn Any + Send>) {
        self.retiring.push((self.sent, thing));
    }

    /// The feature and the textures, kept until no list names them.
    fn retire_made(&mut self) {
        if let Some(feature) = self.feature.take() {
            self.retire(Box::new(feature));
        }
        if let Some(textures) = self.textures.take() {
            // The presents and the frame generators read it on lists of their own.
            self.retire(Box::new(Held(Some(textures.resolved.texture.clone()))));
            self.retire(Box::new(textures));
        }
        self.made_for = None;
        self.gap = true;
    }

    /// Records with `record` into a list of ours whose last run has
    /// finished (a new one if none has), runs it on the graphics queue
    /// behind everything sent to it so far and every compute flight in the
    /// air, as a send the compute queue's later work goes behind
    /// (`Host::run_own_over_picture`), and signals our fence behind it.
    /// False if there was no list or it did not run.
    fn run(&mut self, host: &Host, record: impl FnOnce(&ID3D12GraphicsCommandList)) -> bool {
        let finished = self.reap();
        let index = match self.lists.iter().position(|l| l.sent <= finished) {
            Some(i) => i,
            None => {
                // SAFETY: plain object creation.
                let made = unsafe {
                    (|| -> windows::core::Result<OwnList> {
                        let allocator: ID3D12CommandAllocator = host
                            .device
                            .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
                        let list: ID3D12GraphicsCommandList = host.device.CreateCommandList(
                            0,
                            D3D12_COMMAND_LIST_TYPE_DIRECT,
                            &allocator,
                            None,
                        )?;
                        crate::host::name(&list, || "dlss nr".to_owned());
                        list.Close()?;
                        Ok(OwnList {
                            allocator,
                            list,
                            sent: 0,
                        })
                    })()
                };
                match made {
                    Ok(list) => {
                        self.lists.push(list);
                        self.lists.len() - 1
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "DLSS neural rendering: no host list");
                        return false;
                    }
                }
            }
        };
        let own = &mut self.lists[index];
        // SAFETY: the list's last run has finished and `record` records into an open list.
        let recorded = unsafe {
            (|| -> windows::core::Result<()> {
                own.allocator.Reset()?;
                own.list.Reset(&own.allocator, None)?;
                record(&own.list);
                own.list.Close()
            })()
        };
        if let Err(error) = recorded {
            tracing::warn!(%error, "DLSS neural rendering: a list of ours did not record");
            return false;
        }
        // The queue may have accepted the list before signalling failed:
        // what it names cannot be let go without the fence.
        match host.run_own_over_picture(&own.list, &self.fence, self.sent + 1) {
            OwnRun::Submitted => {}
            OwnRun::NotSubmitted(error) => {
                tracing::warn!(%error, "DLSS neural rendering: a list of ours was not submitted");
                return false;
            }
            OwnRun::SignalFailed(error) => crate::host::fail(format_args!(
                "DLSS neural rendering: a submitted list could not be tracked ({error})"
            )),
        }
        self.sent += 1;
        own.sent = self.sent;
        true
    }
}

/// A texture of ours for a picture of `width` by `height` in `format`.
fn texture(
    host: &Host,
    [width, height]: [u32; 2],
    format: DXGI_FORMAT,
    flags: D3D12_RESOURCE_FLAGS,
    state: D3D12_RESOURCE_STATES,
) -> Result<ID3D12Resource, String> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(width),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Flags: flags,
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_DEFAULT,
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: plain creation of a texture.
    unsafe {
        host.device.CreateCommittedResource(
            &heap,
            D3D12_HEAP_FLAG_NONE,
            &desc,
            state,
            None,
            &mut made,
        )
    }
    .map_err(|e| {
        format!(
            "a {width}x{height} texture of format {} could not be made ({e})",
            format.0
        )
    })?;
    made.inspect(|t| crate::hostmem::committed(crate::hostmem::Pool::FrameGen, &heap, t))
        .ok_or_else(|| "a texture was not made".to_owned())
}

/// A map of the core's for the feature, with what the model reads when the
/// feature is made: its size, its tuning, and no interface or mask inputs.
fn configure_creation(map: &Map, [width, height]: [u32; 2], tuning: &Tuning) {
    map.set_u32(c"DLSSNR.Enabled", 1);
    map.set_u32(c"DLSSNR.Width", width);
    map.set_u32(c"DLSSNR.Height", height);
    map.set_u32(c"CreationNodeMask", 1);
    map.set_u32(c"VisibilityNodeMask", 1);
    map.set_u32(c"DLSSNR.Hint.Render.Preset", tuning.preset);
    tuning.set(map);
    map.set_u32(c"DLSSNR.UICorrection", 1);
    for name in [
        c"DLSSNR.ControlMask",
        c"DLSSNR.UI",
        c"DLSSNR.UIAlpha",
        c"DLSSNR.Backbuffer",
    ] {
        map.set_resource(name, std::ptr::null_mut());
    }
    for name in [
        c"DLSSNR.UISubrectBaseX",
        c"DLSSNR.UISubrectBaseY",
        c"DLSSNR.UISubrectWidth",
        c"DLSSNR.UISubrectHeight",
        c"DLSSNR.UIAlphaSubrectBaseX",
        c"DLSSNR.UIAlphaSubrectBaseY",
        c"DLSSNR.UIAlphaSubrectWidth",
        c"DLSSNR.UIAlphaSubrectHeight",
        c"DLSSNR.BackbufferSubrectBaseX",
        c"DLSSNR.BackbufferSubrectBaseY",
        c"DLSSNR.BackbufferSubrectWidth",
        c"DLSSNR.BackbufferSubrectHeight",
    ] {
        map.set_u32(name, 0);
    }
}

/// What one evaluation is given.
struct Frame<'a> {
    textures: &'a Textures,
    inputs: &'a crate::dlssfg::NrInputs,
    size: [u32; 2],
    reset: bool,
}

/// What the model reads at an evaluation: the frame's resources, the part
/// of each it uses, and how its guides are encoded.
fn set_evaluation(map: &Map, frame: &Frame, tuning: &Tuning) {
    let Frame {
        textures,
        inputs,
        size,
        reset,
    } = frame;
    map.set_resource(c"DLSSNR.Color", textures.proxy.as_raw());
    map.set_resource(c"DLSSNR.Depth", inputs.depth.as_raw());
    map.set_resource(c"DLSSNR.MVec", inputs.vectors.as_raw());
    map.set_resource(c"DLSSNR.Output", textures.model.as_raw());
    map.set_u32(c"DLSSNR.Enabled", 1);
    map.set_u32(c"DLSSNR.Width", size[0]);
    map.set_u32(c"DLSSNR.Height", size[1]);
    map.set_u32(c"DLSSNR.DepthInverted", u32::from(inputs.depth_inverted));
    map.set_u32(c"DLSSNR.Reset", u32::from(*reset));
    let extent = |texture: &ID3D12Resource| {
        // SAFETY: a live resource.
        let desc = unsafe { texture.GetDesc() };
        [desc.Width as u32, desc.Height]
    };
    let depth = guide_region(inputs.render, extent(&inputs.depth));
    let vectors = guide_region(inputs.vectors_size, extent(&inputs.vectors));
    for (base_x, base_y, width, height, region) in [
        (
            c"DLSSNR.ColorSubrectBaseX",
            c"DLSSNR.ColorSubrectBaseY",
            c"DLSSNR.ColorSubrectWidth",
            c"DLSSNR.ColorSubrectHeight",
            *size,
        ),
        (
            c"DLSSNR.OutputSubrectBaseX",
            c"DLSSNR.OutputSubrectBaseY",
            c"DLSSNR.OutputSubrectWidth",
            c"DLSSNR.OutputSubrectHeight",
            *size,
        ),
        (
            c"DLSSNR.DepthSubrectBaseX",
            c"DLSSNR.DepthSubrectBaseY",
            c"DLSSNR.DepthSubrectWidth",
            c"DLSSNR.DepthSubrectHeight",
            depth,
        ),
        (
            c"DLSSNR.MVecSubrectBaseX",
            c"DLSSNR.MVecSubrectBaseY",
            c"DLSSNR.MVecSubrectWidth",
            c"DLSSNR.MVecSubrectHeight",
            vectors,
        ),
    ] {
        map.set_u32(base_x, 0);
        map.set_u32(base_y, 0);
        map.set_u32(width, region[0]);
        map.set_u32(height, region[1]);
    }
    // The title's own encoding, as its upscaler is told it.
    map.set_f32(c"DLSSNR.MVecScaleX", scale_or_one(inputs.vectors_scale[0]));
    map.set_f32(c"DLSSNR.MVecScaleY", scale_or_one(inputs.vectors_scale[1]));
    tuning.set(map);
}

/// Lets go of everything once no list of ours is still to run; until then
/// it is kept, and asked again at the next present.
fn release(state: &mut Option<State>) {
    let Some(s) = state.as_mut() else { return };
    s.retire_made();
    if s.reap() >= s.sent {
        *state = None;
        if let Some(run) = RUN.get()
            && let Err(e) = held(run).disarm()
        {
            session_error("Cannot clear the NR session marker", e);
        }
        tracing::info!("DLSS neural rendering: off; its feature and textures are released");
    }
}

/// Called under the presenter lock. All consumers submit their reads to
/// the graphics queue before the next resolve can overwrite this surface.
/// Each consumer retains the resource to its own fence, including when
/// the next present changes dimensions or disables NR.
pub(crate) fn present(
    host: &Host,
    shown: &HostTexture,
    size: [u32; 2],
    format: DXGI_FORMAT,
    frame: u64,
) -> Option<Arc<HostTexture>> {
    if !asked() || GIVEN_UP.get().is_some() || !crate::dlss::on() {
        if NEEDS_CLEANUP.load(Relaxed) || PAUSE.load(Relaxed) != 0 {
            let mut presenter = held(&STATE);
            if let Some(recovery) = &mut presenter.recovery {
                recovery.observe(frame, false);
            }
            presenter.stop();
        }
        return None;
    }
    begin_run();
    let mut presenter = held(&STATE);
    if presenter.memory_blocked(
        frame,
        crate::cardmem::pressure_level(),
        crate::cardmem::figures(),
        size,
        work_size(size, scale()),
    ) {
        pause(MEMORY);
        presenter.stop();
        return None;
    }
    let evidence = match runtime::check(host) {
        Ok(evidence) => evidence,
        Err(reason) => {
            give_up(reason.to_owned());
            presenter.stop();
            return None;
        }
    };
    if evidence.blocked() || (PAUSE.load(Relaxed) == DIRECT && presenter.state.is_some()) {
        pause(DIRECT);
        presenter.stop();
        return None;
    }
    pause(0);
    if epoch() == 0 {
        static NEXT: AtomicU64 = AtomicU64::new(PENDING + 1);
        EPOCH
            .compare_exchange(PENDING, NEXT.fetch_add(1, Relaxed), Relaxed, Relaxed)
            .ok()?;
    }
    let _zone = larp_tracy::zone!("neural rendering: present");
    let mut enhanced = None;
    let start = Instant::now();
    NEEDS_CLEANUP.store(true, Relaxed);
    evaluate(
        host,
        shown,
        size,
        format,
        &mut presenter.state,
        evidence,
        &mut enhanced,
    );
    let blocked = PAUSE.load(Relaxed);
    if blocked != 0 {
        if blocked == MEMORY {
            presenter
                .recovery
                .get_or_insert_default()
                .observe(frame, false);
        }
        presenter.stop();
        return None;
    }
    let guard = &presenter.state;
    let applied = if enhanced.is_some() {
        guard.as_ref().map_or(0, |s| s.resolution.applied.to_bits())
    } else {
        0
    };
    ACTIVE_SCALE.store(applied, Relaxed);
    if !asked() {
        enhanced = None;
        ACTIVE_SCALE.store(0, Relaxed);
    }
    if let Some(s) = guard.as_ref() {
        let count = EVALUATED.load(Relaxed);
        if enhanced.is_some() && (count == 1 || count.is_multiple_of(300)) {
            tracing::debug!(
                serial = s.last_serial,
                evaluated = count,
                no_guides = NO_INPUTS.load(Relaxed),
                unsupported = NOT_THIS_PICTURE.load(Relaxed),
                busy = BUSY.load(Relaxed),
                failures = FAILED.load(Relaxed),
                cpu_submit_us = start.elapsed().as_micros() as u64,
                "DLSS neural rendering: local submission statistics"
            );
        }
    }
    enhanced
}

fn evaluate(
    host: &Host,
    shown: &HostTexture,
    size: [u32; 2],
    format: DXGI_FORMAT,
    guard: &mut Option<State>,
    evidence: &runtime::Evidence,
    enhanced: &mut Option<Arc<HostTexture>>,
) {
    let current = epoch();
    if current == 0 {
        return;
    }
    let inputs = crate::dlssfg::peek_for_nr(current);
    if guard.is_none() && inputs.is_none() {
        NO_INPUTS.fetch_add(1, Relaxed);
        return;
    }
    if guard.is_none() {
        *guard = State::new(host);
    }
    let Some(s) = guard.as_mut() else {
        give_up("no fence could be made".to_owned());
        return;
    };
    s.reap();
    if s.epoch != current {
        s.epoch = current;
        s.gap = true;
    }
    let applied = s.resolution.update(scale(), Instant::now());
    let aside = |s: &mut State, counter: &AtomicU64| {
        counter.fetch_add(1, Relaxed);
        s.gap = true;
    };
    let Some(inputs) = inputs.filter(|i| fresh_dispatch(i.serial, s.last_serial)) else {
        return aside(s, &NO_INPUTS);
    };
    s.last_serial = inputs.serial;
    // SAFETY: a live resource.
    let desc = unsafe { shown.texture.GetDesc() };
    let hdr = crate::hdr::hdr_active();
    let kind = picture(desc.Format, hdr).filter(|p| valid_surface(&desc, size, format, *p));
    let Some(kind) = kind.filter(|p| {
        s.made_for.is_some_and(|m| m.picture == *p)
            || (usable(&host.device, p.view, false, false)
                && usable(&host.device, p.store, true, false)
                && usable(&host.device, PROXY_FORMAT, true, true))
    }) else {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::info!(
                format = desc.Format.0,
                hdr,
                mips = desc.MipLevels,
                samples = desc.SampleDesc.Count,
                "DLSS neural rendering: not applied to a picture of this kind (not one plain 8- or 10-bit \
                 image, or HDR other than HDR10); such frames are shown as they are (said once; counted)"
            );
        }
        return aside(s, &NOT_THIS_PICTURE);
    };
    if s.pass.is_none() {
        match Pass::new(&host.device) {
            Ok(pass) => s.pass = Some(pass),
            Err(why) => return give_up(why),
        }
    }
    let tuning = Tuning::now();
    let work = work_size(size, applied);
    let made = Made {
        size,
        work,
        picture: kind,
    };
    if s.made_for != Some(made) {
        // Another picture or working size: the feature and the textures
        // are made again.
        s.retire_made();
        s.reap();
        if !fits_budget(crate::cardmem::fresh_figures(), size, work, feature_cost()) {
            return pause(MEMORY);
        }
        let uav = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
        let textures = (|| {
            Ok::<_, String>(Textures {
                proxy: texture(host, work, PROXY_FORMAT, uav, PROXY_REST)?,
                model: texture(host, work, PROXY_FORMAT, uav, OUTPUT_REST)?,
                resolved: Arc::new(HostTexture::own(
                    texture(host, size, kind.store, uav, D3D12_RESOURCE_STATE_COMMON)?,
                    D3D12_RESOURCE_STATE_COMMON.0 as u32,
                )),
            })
        })();
        match textures {
            Ok(textures) => {
                s.textures = Some(textures);
                s.made_for = Some(made);
            }
            Err(why) => return give_up(why),
        }
    }
    if s.feature.is_none() {
        // Made on a list of its own: it is evaluated only once that list
        // has run, so this frame is shown as it is.
        if s.session.is_none() {
            let Some(run) = RUN.get() else {
                return give_up("Cannot own the NR session lock".into());
            };
            if let Err(e) = held(run).arm(&evidence.describe()) {
                return session_error("Cannot persist the NR session marker", e);
            }
            ARMED_AT.store(EVALUATED.load(Relaxed), Relaxed);
            match runtime::Backend::open(host) {
                Ok(Some(session)) => s.session = Some(Arc::new(session)),
                Ok(None) => return pause(DIRECT),
                Err(why) => return give_up(why),
            }
        }
        let mut inner = match runtime::Feature::prepare(s.session.as_ref().unwrap(), |map| {
            configure_creation(map, work, &tuning)
        }) {
            Ok(feature) => feature,
            Err(why) => return give_up(why.into()),
        };
        host.log_video_memory("right before the DLSS neural rendering feature is made");
        let before = crate::cardmem::fresh_figures().map(|f| f.used);
        let mut result = 0;
        let ran = s.run(host, |list| result = inner.create(list));
        host.log_video_memory("right after the DLSS neural rendering feature is made");
        if let (Some(before), Some(after)) = (before, crate::cardmem::fresh_figures().map(|f| f.used)) {
            // What the next admission counts it as (fits_budget). Other work in the frame moves the count too, so
            // only a plausible size is kept.
            let took = after.saturating_sub(before);
            if (16 << 20..=2048 << 20).contains(&took) {
                FEATURE_COST.store(took, Relaxed);
                tracing::info!(mb = took >> 20, "DLSS neural rendering: the feature took this much card memory");
            }
        }
        // (Dropped behind the list that may name it: the map and, if one
        // was made, the feature.)
        let feature = Feature {
            inner: Arc::new(inner),
            made_at: s.sent,
            fresh: true,
        };
        if !ran || !succeeded(result) || !feature.inner.created() {
            s.retire(Box::new(feature));
            return give_up(if result == runtime::OUT_OF_DATE {
                runtime::UPDATE.into()
            } else if ran {
                feature_creation_error(result)
            } else {
                "the list that makes the feature did not run".to_owned()
            });
        }
        FEATURES.fetch_add(1, Relaxed);
        tracing::info!(
            picture = format_args!("{}x{} format {}", size[0], size[1], format.0),
            model = format_args!("{}x{}", work[0], work[1]),
            hdr10 = kind.hdr,
            ?tuning,
            "DLSS neural rendering: feature made (experimental; evaluated from the next frame with depth and motion \
             vectors on)"
        );
        s.feature = Some(feature);
        s.gap = true;
        return;
    }
    let finished = s.reap();
    let next = s.sent + 1;
    if !slot_available(next, finished) {
        // This frame's views take the slot of the list sent `VIEW_RING`
        // lists before it, which has not run yet.
        return aside(s, &BUSY);
    }
    let (Some(feature), Some(textures)) = (s.feature.as_ref(), s.textures.as_ref()) else {
        return;
    };
    if feature.made_at > finished {
        // The list that makes the feature has not run yet.
        s.gap = true;
        return;
    }
    // (Shares of our own: the list names them, and `s` runs it.)
    let textures = Textures {
        proxy: textures.proxy.clone(),
        model: textures.model.clone(),
        resolved: textures.resolved.clone(),
    };
    let Some(pass) = s.pass.clone() else {
        return;
    };
    let inner = feature.inner.clone();
    let frame = Frame {
        textures: &textures,
        inputs: &inputs,
        size: work,
        reset: inputs.reset || feature.fresh || s.gap,
    };
    let constants = Constants {
        mode: 0,
        hdr: u32::from(kind.hdr),
        src_srgb: u32::from(kind.srgb_view),
        same_size: u32::from(work == size),
        src: size,
        work,
        white: crate::hdr::paper_white(),
        max_ratio: MAX_RATIO,
        pad: [0.0; 2],
    };
    // Each frame's descriptors in a slot of the ring of its own.
    let slot = (next % u64::from(VIEW_RING)) as u32 * VIEWS_PER_FRAME;
    let (proxy, model, resolved) = (&textures.proxy, &textures.model, &textures.resolved.texture);
    let picture_view = Some((&shown.texture, kind.view));
    let mut result = None;
    let mut timer = s.timer.take();
    let sample = timer.as_ref().filter(|t| t.sample(EVALUATED.load(Relaxed)));
    let ran = s.run(host, |list| {
        if let Some(t) = sample {
            t.mark(list, 0);
        }
        let (read, unread) =
            crate::barriers::bracket(shown, crate::barriers::ACCESS_SHADER_RESOURCE);
        // SAFETY: an open list of ours; the title's picture, bracketed to
        // where a shader reads it; our textures, at rest before and after.
        unsafe {
            crate::barriers::record_textures(list, &read);
            list.ResourceBarrier(&[transition(
                proxy,
                PROXY_REST,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            )]);
            pass.dispatch(
                list,
                slot,
                [picture_view, None, None],
                (proxy, PROXY_FORMAT),
                &constants,
                work,
            );
            list.ResourceBarrier(&[transition(
                proxy,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                PROXY_REST,
            )]);
        }
        if let Some(t) = sample {
            t.mark(list, 1);
        }
        let evaluated = inner.evaluate(list, |map| set_evaluation(map, &frame, &tuning));
        if let Some(t) = sample {
            t.mark(list, 2);
        }
        result = Some(evaluated);
        let ok = succeeded(evaluated);
        // SAFETY: as above. NGX's evaluation set state of its own on the
        // list: the dispatch sets everything it uses again.
        unsafe {
            if ok {
                let read_back = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
                list.ResourceBarrier(&[
                    transition(model, OUTPUT_REST, read_back),
                    transition(resolved, D3D12_RESOURCE_STATE_COMMON, OUTPUT_REST),
                ]);
                pass.dispatch(
                    list,
                    slot + 4,
                    [
                        picture_view,
                        Some((proxy, PROXY_FORMAT)),
                        Some((model, PROXY_FORMAT)),
                    ],
                    (resolved, kind.store),
                    &Constants {
                        mode: 1,
                        ..constants
                    },
                    size,
                );
                list.ResourceBarrier(&[
                    transition(model, read_back, OUTPUT_REST),
                    transition(resolved, OUTPUT_REST, D3D12_RESOURCE_STATE_COMMON),
                ]);
            }
            crate::barriers::record_textures(list, &unread);
        }
        if let Some(t) = sample {
            t.mark(list, 3);
        }
    });
    if ran
        && sample.is_some()
        && let Some(t) = &mut timer
    {
        t.submitted(s.sent, inputs.serial);
    }
    s.timer = timer;
    match result {
        Some(code) if ran && succeeded(code) => {
            *enhanced = Some(textures.resolved.clone());
            EVALUATED.fetch_add(1, Relaxed);
            s.failures = 0;
            s.gap = false;
            if settled_since(EVALUATED.load(Relaxed), ARMED_AT.load(Relaxed))
                && let Some(run) = RUN.get()
                && let Err(e) = held(run).disarm()
            {
                session_error("Cannot clear the NR session marker", e);
            }
            if let Some(feature) = s.feature.as_mut() {
                feature.fresh = false;
            }
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::info!(
                    picture = format_args!("{}x{} format {}", size[0], size[1], format.0),
                    depth = ?frame_region(&frame, false),
                    motion_vectors = ?frame_region(&frame, true),
                    "DLSS neural rendering: the first frame was evaluated"
                );
            }
        }
        refused => {
            FAILED.fetch_add(1, Relaxed);
            s.failures += 1;
            s.gap = true;
            if let Some(code) = refused.filter(|_| s.failures == 1) {
                tracing::warn!(
                    result = format_args!("{code:#x}"),
                    "DLSS neural rendering: NGX refused an evaluation; the frame is shown as it is"
                );
            }
            if refused == Some(runtime::OUT_OF_DATE) {
                give_up(runtime::UPDATE.into());
            } else if s.failures >= GIVE_UP_AFTER {
                give_up(match refused {
                    Some(code) => {
                        format!("NGX refused {GIVE_UP_AFTER} evaluations in a row (last {code:#x})")
                    }
                    None => format!("{GIVE_UP_AFTER} lists in a row did not run"),
                });
            }
        }
    }
    // Until that list has run: the frame's guides, our textures, and the
    // unmodified title picture it reads.
    s.retire(Box::new((
        inputs.hold,
        inputs.depth,
        inputs.vectors,
        textures,
        Held(Some(shown.texture.clone())),
    )));
}

/// The part of a frame's depth (or motion vector) texture it uses, for the log.
fn frame_region(frame: &Frame, vectors: bool) -> [u32; 2] {
    let (used, texture) = if vectors {
        (frame.inputs.vectors_size, &frame.inputs.vectors)
    } else {
        (frame.inputs.render, &frame.inputs.depth)
    };
    // SAFETY: a live resource.
    let desc = unsafe { texture.GetDesc() };
    guide_region(used, [desc.Width as u32, desc.Height])
}


#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;

    fn card(budget_mb: u64, used_mb: u64) -> Option<crate::cardmem::Figures> {
        Some(crate::cardmem::Figures { budget: budget_mb * MB, system: budget_mb * MB, used: used_mb * MB, non_local: [0; 2] })
    }

    #[test]
    fn the_feature_is_not_made_on_a_card_that_it_would_fill() {
        let (size, work) = ([1920, 1080], [960, 540]);
        // The run that fell to 5 fps: 6770 of 6942 MB in use when it was made, 151 MB for the feature.
        assert!(!fits_budget(card(6942, 6770), size, work, 151 * MB));
        assert!(!fits_budget(card(6942, 6770), size, work, FEATURE_GUESS), "not before one was measured either");
        // With room under the target (6942 less 434 MB of margin), it is made.
        assert!(fits_budget(card(6942, 6000), size, work, 151 * MB));
        assert!(!fits_budget(None, size, work, 151 * MB), "no figures: not made");
        // A 12 GB card in the same scene has room.
        assert!(fits_budget(card(11800, 6770), size, work, 151 * MB));
    }

    #[test]
    fn a_running_feature_is_let_go_before_the_card_is_full_and_not_made_again_at_once() {
        // 6921 of 6951 MB with the feature running: it was not "over budget", so it ran on at 5 fps.
        assert!(pressured(0, card(6951, 6921)));
        assert!(pressured(0, card(6951, 7000)), "over the budget");
        // Admitted under the target, it is not let go at once: the stop line is half the target's margin.
        let (size, work) = ([1920, 1080], [960, 540]);
        let admitted = card(6942, 6942 - 434 - 151 - 13);
        assert!(fits_budget(admitted, size, work, 151 * MB));
        let running = card(6942, 6942 - 434 - 13);
        assert!(!pressured(0, running), "running right after it was admitted");
        // Let go at 6921, the 151 MB it freed do not make room to make it again.
        assert!(!fits_budget(card(6951, 6921 - 151), size, work, 151 * MB));
    }

    #[test]
    fn the_feature_cost_is_the_measured_one_once_there_is_one() {
        assert_eq!(FEATURE_COST.load(Relaxed), 0);
        assert_eq!(feature_cost(), FEATURE_GUESS);
    }

    #[test]
    fn the_working_size_goes_by_the_card_unless_it_is_set() {
        assert_eq!(scale_for(None, 7 << 30), 0.5);
        assert_eq!(scale_for(Some("auto"), 15 << 30), 1.0);
        assert_eq!(scale_for(Some("75"), 7 << 30), 0.75);
        assert_eq!(scale_for(Some("100%"), 7 << 30), 1.0);
        assert_eq!(scale_for(Some("10"), 7 << 30), 0.25);
        assert_eq!(work_size([1920, 1080], 0.5), [960, 540]);
        assert_eq!(work_size([1920, 1080], 1.0), [1920, 1080]);
    }

    #[test]
    fn a_start_that_never_finished_is_seen_once() {
        let dir = std::env::temp_dir().join(format!("nr-run-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let marker = dir.join("nr-session.lock");
        let mut first = Run::acquire(marker.clone(), "test").unwrap();
        assert!(first.start().unwrap());
        first.arm("model").unwrap();
        assert!(marker.is_file());
        assert!(Run::acquire(marker.clone(), "test").is_err(), "a second game does not touch it");
        drop(first);
        let mut second = Run::acquire(marker.clone(), "test").unwrap();
        assert!(!second.start().unwrap(), "the interrupted start is seen");
        assert!(second.arm("model").is_err());
        drop(second);
        let mut third = Run::acquire(marker.clone(), "test").unwrap();
        assert!(third.start().unwrap(), "and only once");
        third.arm("model").unwrap();
        third.disarm().unwrap();
        assert!(!marker.exists());
        drop(third);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn it_comes_back_after_300_good_frames() {
        let mut r = Recovery::default();
        assert!((1..300).all(|f| !r.observe(f, true)));
        assert!(r.observe(300, true));
        assert!(!r.observe(301, false) && !r.observe(302, true));
    }

    #[test]
    fn pictures_it_takes() {
        assert!(picture(DXGI_FORMAT(28), false).is_some());
        assert!(picture(DXGI_FORMAT(24), true).is_some_and(|p| p.hdr));
        assert!(picture(DXGI_FORMAT(28), true).is_none());
        assert!(picture(DXGI_FORMAT(10), false).is_none());
    }

    /// Our two passes on the machine's own card, with a model that changes nothing (its answer is the proxy): the picture
    /// must come back as it was, at every working size.
    #[test]
    fn the_passes_give_the_picture_back_when_the_model_changes_nothing() {
        use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
        const SIZE: [u32; 2] = [256, 128];
        let mut device: Option<ID3D12Device> = None;
        // SAFETY: plain device creation on the default adapter.
        if unsafe { D3D12CreateDevice(None, D3D_FEATURE_LEVEL_12_0, &mut device) }.is_err() {
            return; // no card here
        }
        let device = device.unwrap();
        let pass = Pass::new(&device).unwrap();
        let desc = |size: [u32; 2], uav: bool| D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(size[0]),
            Height: size[1],
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: PROXY_FORMAT,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: if uav { D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS } else { D3D12_RESOURCE_FLAG_NONE },
            ..Default::default()
        };
        let buffer = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: u64::from(SIZE[0] * 4 * SIZE[1]),
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let make = |kind: D3D12_HEAP_TYPE, desc: &D3D12_RESOURCE_DESC, state| {
            let heap = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
            let mut made: Option<ID3D12Resource> = None;
            // SAFETY: plain creation.
            unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut made) }.unwrap();
            made.unwrap()
        };
        let pixels: Vec<u8> = (0..SIZE[1])
            .flat_map(|y| (0..SIZE[0]).flat_map(move |x| [x as u8, (y * 2) as u8, (x / 2 + y / 2) as u8, 255]))
            .collect();
        for scale in SCALES {
            let work = work_size(SIZE, scale);
            let up = make(D3D12_HEAP_TYPE_UPLOAD, &buffer, D3D12_RESOURCE_STATE_GENERIC_READ);
            let back = make(D3D12_HEAP_TYPE_READBACK, &buffer, D3D12_RESOURCE_STATE_COPY_DEST);
            let picture = make(D3D12_HEAP_TYPE_DEFAULT, &desc(SIZE, false), D3D12_RESOURCE_STATE_COPY_DEST);
            let proxy = make(D3D12_HEAP_TYPE_DEFAULT, &desc(work, true), D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
            let resolved = make(D3D12_HEAP_TYPE_DEFAULT, &desc(SIZE, true), D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
            let constants = Constants {
                same_size: u32::from(work == SIZE),
                src: SIZE,
                work,
                white: 150.0,
                max_ratio: MAX_RATIO,
                ..Default::default()
            };
            // SAFETY: live objects of this device; the list is waited for before anything is read or dropped.
            let got = unsafe {
                let mut at = std::ptr::null_mut();
                up.Map(0, None, Some(&mut at)).unwrap();
                std::ptr::copy_nonoverlapping(pixels.as_ptr(), at.cast::<u8>(), pixels.len());
                up.Unmap(0, None);
                let queue: ID3D12CommandQueue = device
                    .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() })
                    .unwrap();
                let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
                let list: ID3D12GraphicsCommandList =
                    device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).unwrap();
                let texture = |t: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(t),
                    Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
                };
                let bytes = |b: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(b),
                    Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                        PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                            Offset: 0,
                            Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                                Format: PROXY_FORMAT,
                                Width: SIZE[0],
                                Height: SIZE[1],
                                Depth: 1,
                                RowPitch: SIZE[0] * 4,
                            },
                        },
                    },
                };
                let read = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
                list.CopyTextureRegion(&texture(&picture), 0, 0, 0, &bytes(&up), None);
                list.ResourceBarrier(&[transition(&picture, D3D12_RESOURCE_STATE_COPY_DEST, read)]);
                let view = Some((&picture, PROXY_FORMAT));
                pass.dispatch(&list, 0, [view, None, None], (&proxy, PROXY_FORMAT), &constants, work);
                list.ResourceBarrier(&[transition(&proxy, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, read)]);
                let same = Some((&proxy, PROXY_FORMAT));
                let second = Constants { mode: 1, ..constants };
                pass.dispatch(&list, 4, [view, same, same], (&resolved, PROXY_FORMAT), &second, SIZE);
                list.ResourceBarrier(&[transition(
                    &resolved,
                    D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                )]);
                list.CopyTextureRegion(&bytes(&back), 0, 0, 0, &texture(&resolved), None);
                list.Close().unwrap();
                queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
                let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
                queue.Signal(&fence, 1).unwrap();
                fence.SetEventOnCompletion(1, Default::default()).unwrap();
                device.GetDeviceRemovedReason().unwrap();
                let mut at = std::ptr::null_mut();
                back.Map(0, None, Some(&mut at)).unwrap();
                let got = std::slice::from_raw_parts(at.cast::<u8>(), pixels.len()).to_vec();
                back.Unmap(0, None);
                got
            };
            let worst = got
                .chunks(4)
                .zip(pixels.chunks(4))
                .map(|(g, p)| (0..3).map(|c| g[c].abs_diff(p[c])).max().unwrap())
                .max()
                .unwrap();
            assert!(worst <= 2, "at {scale}: off by up to {worst} of 255");
        }
    }

    /// The real model on this machine's card, without a game. Needs `LARP_NR_TEST_PROGRAM` (a `bin` folder that holds
    /// `dlss-nr-compat`) and `LARP_DLSS_PATH`; `LARP_NR_TEST_PICTURE` (1920x1080, raw RGBA) and `LARP_NR_TEST_OUT` are
    /// optional. Run alone: `--ignored the_real_model`.
    #[test]
    #[ignore]
    fn the_real_model_draws() {
        const SIZE: [u32; 2] = [1920, 1080];
        let program = PathBuf::from(std::env::var_os("LARP_NR_TEST_PROGRAM").expect("LARP_NR_TEST_PROGRAM"));
        let host = crate::host::host().expect("a D3D12 device");
        println!("{}", crate::dlss::prepare().expect("NGX"));
        let session = runtime::open_for_test(&host.device, &program).expect("the model opens");
        let pass = Pass::new(&host.device).unwrap();
        let pixels = std::env::var_os("LARP_NR_TEST_PICTURE").map_or_else(
            || {
                (0..SIZE[1])
                    .flat_map(|y| (0..SIZE[0]).flat_map(move |x| [(x * 255 / 1920) as u8, (y * 255 / 1080) as u8, ((x / 40 + y / 40) % 2 * 120) as u8, 255]))
                    .collect()
            },
            |p| fs::read(p).unwrap(),
        );
        let bytes_len = (SIZE[0] * 4 * SIZE[1]) as usize;
        assert_eq!(pixels.len(), bytes_len);
        let buffer = |kind: D3D12_HEAP_TYPE, state| {
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: bytes_len as u64,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                ..Default::default()
            };
            let heap = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
            let mut made: Option<ID3D12Resource> = None;
            // SAFETY: plain creation.
            unsafe { host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }.unwrap();
            made.unwrap()
        };
        let up = buffer(D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_STATE_GENERIC_READ);
        let back = buffer(D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_STATE_COPY_DEST);
        // SAFETY: an upload buffer of that size.
        unsafe {
            let mut at = std::ptr::null_mut();
            up.Map(0, None, Some(&mut at)).unwrap();
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), at.cast::<u8>(), bytes_len);
            up.Unmap(0, None);
        }
        let uav = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
        let read = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
        let picture = texture(host, SIZE, PROXY_FORMAT, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST).unwrap();
        // Nothing moves, and everything is equally far: committed textures start as zeros.
        let inputs = crate::dlssfg::NrInputs {
            depth: texture(host, [1280, 720], DXGI_FORMAT(41), D3D12_RESOURCE_FLAG_NONE, read).unwrap(),
            vectors: texture(host, [1280, 720], DXGI_FORMAT(34), D3D12_RESOURCE_FLAG_NONE, read).unwrap(),
            render: [1280, 720],
            vectors_size: [1280, 720],
            vectors_scale: [1.0, 1.0],
            reset: false,
            depth_inverted: true,
            serial: 1,
            hold: Box::new(()),
        };
        // SAFETY: live objects of this device; each list is waited for before anything is read or dropped.
        let queue: ID3D12CommandQueue = unsafe {
            host.device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() })
        }
        .unwrap();
        let run = |record: &mut dyn FnMut(&ID3D12GraphicsCommandList)| unsafe {
            let allocator: ID3D12CommandAllocator = host.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
            let list: ID3D12GraphicsCommandList =
                host.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).unwrap();
            record(&list);
            list.Close().unwrap();
            let fence: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            let start = Instant::now();
            queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
            queue.Signal(&fence, 1).unwrap();
            fence.SetEventOnCompletion(1, Default::default()).unwrap();
            host.device.GetDeviceRemovedReason().unwrap();
            start.elapsed()
        };
        let at_texture = |t: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: borrowed for the call that records the copy.
            pResource: unsafe { std::mem::transmute_copy(t) },
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        let at_buffer = |b: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: as above.
            pResource: unsafe { std::mem::transmute_copy(b) },
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: 0,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                        Format: PROXY_FORMAT,
                        Width: SIZE[0],
                        Height: SIZE[1],
                        Depth: 1,
                        RowPitch: SIZE[0] * 4,
                    },
                },
            },
        };
        run(&mut |list| unsafe {
            list.CopyTextureRegion(&at_texture(&picture), 0, 0, 0, &at_buffer(&up), None);
            list.ResourceBarrier(&[transition(&picture, D3D12_RESOURCE_STATE_COPY_DEST, read)]);
        });
        let mut changes = Vec::new();
        for (scale, intensity) in [(1.0, 1.0), (0.75, 1.0), (0.5, 1.0), (0.25, 1.0), (0.5, 0.75), (0.5, 0.5), (0.5, 0.25), (0.5, 0.0)] {
            let tuning = Tuning {
                preset: 2,
                style: 0,
                intensity,
                local_structure: 0.5,
                local_tone: 0.5,
                skin_structure: 0.5,
                auto_mask: true,
            };
            let work = work_size(SIZE, scale);
            let textures = Textures {
                proxy: texture(host, work, PROXY_FORMAT, uav, PROXY_REST).unwrap(),
                model: texture(host, work, PROXY_FORMAT, uav, OUTPUT_REST).unwrap(),
                resolved: Arc::new(HostTexture::own(
                    texture(host, SIZE, PROXY_FORMAT, uav, D3D12_RESOURCE_STATE_COMMON).unwrap(),
                    D3D12_RESOURCE_STATE_COMMON.0 as u32,
                )),
            };
            let before = crate::cardmem::fresh_figures().map_or(0, |f| f.used);
            let mut feature = runtime::Feature::prepare(&session, |map| configure_creation(map, work, &tuning)).expect("a map");
            let mut result = 0;
            run(&mut |list| result = feature.create(list));
            assert!(succeeded(result) && feature.created(), "{}", feature_creation_error(result));
            let memory = crate::cardmem::fresh_figures().map_or(0, |f| f.used).saturating_sub(before) >> 20;
            let resolved = &textures.resolved.texture;
            let constants = Constants { same_size: u32::from(work == SIZE), src: SIZE, work, white: 150.0, max_ratio: MAX_RATIO, ..Default::default() };
            let mut times = Vec::new();
            for turn in 0..24 {
                let frame = Frame { textures: &textures, inputs: &inputs, size: work, reset: turn == 0 };
                let view = Some((&picture, PROXY_FORMAT));
                let took = run(&mut |list| unsafe {
                    list.ResourceBarrier(&[transition(&textures.proxy, PROXY_REST, OUTPUT_REST)]);
                    pass.dispatch(list, 0, [view, None, None], (&textures.proxy, PROXY_FORMAT), &constants, work);
                    list.ResourceBarrier(&[transition(&textures.proxy, OUTPUT_REST, PROXY_REST)]);
                    result = feature.evaluate(list, |map| set_evaluation(map, &frame, &tuning));
                    list.ResourceBarrier(&[
                        transition(&textures.model, OUTPUT_REST, read),
                        transition(resolved, D3D12_RESOURCE_STATE_COMMON, OUTPUT_REST),
                    ]);
                    let views = [view, Some((&textures.proxy, PROXY_FORMAT)), Some((&textures.model, PROXY_FORMAT))];
                    pass.dispatch(list, 4, views, (resolved, PROXY_FORMAT), &Constants { mode: 1, ..constants }, SIZE);
                    list.ResourceBarrier(&[
                        transition(&textures.model, read, OUTPUT_REST),
                        transition(resolved, OUTPUT_REST, D3D12_RESOURCE_STATE_COMMON),
                    ]);
                });
                assert!(succeeded(result), "evaluation {turn}: {result:#x}");
                times.push(took);
            }
            run(&mut |list| unsafe {
                list.ResourceBarrier(&[transition(resolved, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
                list.CopyTextureRegion(&at_buffer(&back), 0, 0, 0, &at_texture(resolved), None);
                list.ResourceBarrier(&[transition(resolved, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COMMON)]);
            });
            // SAFETY: a readback buffer of that size; its list has run.
            let got = unsafe {
                let mut at = std::ptr::null_mut();
                back.Map(0, None, Some(&mut at)).unwrap();
                let got = std::slice::from_raw_parts(at.cast::<u8>(), bytes_len).to_vec();
                back.Unmap(0, None);
                got
            };
            if let Some(out) = std::env::var_os("LARP_NR_TEST_OUT") {
                let name = format!("size{:.0}_strength{:.0}.rgba", scale * 100.0, intensity * 100.0);
                fs::write(PathBuf::from(out).join(name), &got).unwrap();
            }
            let change = got.iter().zip(&pixels).map(|(g, p)| u64::from(g.abs_diff(*p))).sum::<u64>() as f64 / bytes_len as f64;
            let light = got.iter().map(|v| u64::from(*v)).sum::<u64>() / bytes_len as u64;
            times.sort();
            println!(
                "size {:.0}%, strength {:.0}%: {:.1} ms a frame, {memory} MB, the picture changed by {change:.2} of 255 (mean {light})",
                scale * 100.0,
                intensity * 100.0,
                times[times.len() / 2].as_secs_f64() * 1000.0
            );
            assert!(light > 70, "the picture went dark");
            changes.push(change);
        }
        assert!(changes[0] > 0.3 && changes[2] > 0.3, "the model changes nothing");
        assert!(changes[2] > changes[5] && changes[5] > changes[7], "the strength does nothing");
    }

    #[test]
    fn the_shader_compiles() {
        crate::host::compile(SHADER, windows::core::s!("main"), windows::core::s!("cs_5_1")).expect("it compiles");
    }
}

#[cfg(test)]
#[test]
fn dlss_5_gives_dlss_frame_generation_to_fsr_only_when_it_would_pause() {
    assert!(!avoids_dlss_fg(0), "no frames asked");
    set_direct(true);
    assert!(!avoids_dlss_fg(3), "DLSS 5 Frame Gen = DLSS: nothing is changed");
    set_direct(false);
    DIRECT_SET.store(false, Relaxed);
}

/// Whether the frame counted as `evaluated` is the [`SETTLED`]th since the marker was made at `armed_at`.
fn settled_since(evaluated: u64, armed_at: u64) -> bool {
    evaluated.wrapping_sub(armed_at) == SETTLED
}

#[cfg(test)]
#[test]
fn the_marker_is_cleared_after_every_start_not_only_the_first() {
    assert!(settled_since(SETTLED, 0), "the run's first start");
    assert!(!settled_since(SETTLED, 500), "a later start is not settled by the run's count");
    assert!(settled_since(500 + SETTLED, 500), "a start at frame 500 settles 120 frames later");
    assert!(!settled_since(500 + SETTLED + 1, 500), "and once");
}
