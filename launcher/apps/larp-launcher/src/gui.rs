#![cfg_attr(not(windows), allow(dead_code))]
use anyhow::{Context, Result, bail, ensure};
use larp_launcher::{
    self as core, discover, frontier, launch, migrate, nv_heap, preflight, report, saves,
    steam_shortcut as steam, store, updater, versions,
};
use larp_settings::{legacy, lmb_config::LmbConfig};
use larp_ui::{
    hits::{HitMap, Part},
    motion::Spring,
    primitives::{FramePacket, OutputSpec, Rect, SLOT_MIDDLE, Shape},
    raster::Image,
    text::TextSystem,
    theme::*,
    views::Painter,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};
#[cfg(windows)]
mod desktop;
mod launching;
mod legacy_cache;
mod multiplayer;
mod paint;
mod rows;
pub mod smoke;
#[cfg(test)]
mod tests;
pub(crate) use launching::GameProcess;
use launching::{Fix, Launch, Outcome};
use rows::{Kind, ROWS, Section};

pub(crate) const PRESETS: [(&str, &str, &str); 5] = [
    ("low-end", "Low-End PC", "30 fps cap"),
    ("series-s", "Series S", "Balanced · frame gen off"),
    ("series-x", "Series X", "Quality · frame gen off"),
    ("ps5-pro", "PS5 Pro", "Balanced RR · frame gen off"),
    ("high-end", "High-End PC", "RR · frame gen off"),
];
const TABS: [&str; 6] = [
    "Home",
    "Graphics",
    "Display & HDR",
    "Controls & Audio",
    "Tools",
    "Multiplayer",
];
const PAGES: [Page; 6] = [
    Page::Home,
    Page::Graphics,
    Page::Display,
    Page::Controls,
    Page::Tools,
    Page::Multiplayer,
];
const PLAY: u32 = 1;
const NEXT: u32 = 2;
const BROWSE: u32 = 3;
const BACK: u32 = 4;
const DONE: u32 = 5;
const STEAM: u32 = 7;
const REPORT: u32 = 8;
const HEAP: u32 = 9;
const PRESET: u32 = 10;
const NAV: u32 = 20;
const UNDO: u32 = 35;
const GAME: u32 = 39;
const PREV: u32 = 41;
const MORE: u32 = 42;
const ACCOUNT: u32 = 43;
const CONSENT: u32 = 46;
const CLEAN: u32 = 47;
const CONFIRM_CLEAN: u32 = 48;
const DEVELOPER: u32 = 49;
const DESKTOP: u32 = 53;
const INCLUDE_SAVE: u32 = 54;
const CACHE_PICK: u32 = 55;
const CACHE_RESET: u32 = 56;
const ADV_TOGGLE: u32 = 57;
const WARP_FG_OFF: u32 = 58;
const WARP_BYPASS: u32 = 59;
const EXT_RELOAD: u32 = 60;
const EXT_KEEP: u32 = 61;
const MIG_DISMISS: u32 = 62;
const TREE_FIX: u32 = 63;
const QUAR_RESTORE: u32 = 64;
const UPDATE_APPLY: u32 = 65;
const UPDATE_OPEN: u32 = 66;
const CANCEL: u32 = 67;
const CACHE_OPEN: u32 = 68;
const CACHE_CLEAR: u32 = 69;
const LOGS: u32 = 70;
const LMB_FILE: u32 = 71;
const OVERRIDES: u32 = 72;
const SAVES: u32 = 73;
const HISTORY: u32 = 74;
const OVERLAY_PAGE: u32 = 75;
const SAVE_BACKUP: u32 = 76;
const SAVE_PICK: u32 = 77;
const SHADERS: u32 = 78;
const LAUNCH_DISMISS: u32 = 79;
const REPORT_REVEAL: u32 = 80;
const UPDATE_DISMISS: u32 = 81;
const OLD_CACHE: u32 = 82;
const VERSIONS: u32 = 83;
const VERSION_CHECK: u32 = 84;
const VERSION_PAGE: u32 = 85;
const MFG_GET: u32 = 86;
const PRERELEASES: u32 = 87;
const NEWS_TAB: u32 = 50; // 88-90 are the Multiplayer fields
const HEALTH_TAB: u32 = 51;
const CORE_ISOLATION: u32 = 2053;
const POWER_SETTINGS: u32 = 2054;
const PAGEFILE_SETTINGS: u32 = 2057;
const VERSION: u32 = 1000;
const ROW: u32 = 100;
const TITLE: u32 = 300;
const RESTORE: u32 = 500;
const PAGE_SIZE: usize = 7;
const GUARD: u32 = 600;
const CRASH: u32 = 700;
const SAVE_SOURCE: u32 = 800;
const BACKUP: u32 = 850;
const NVIDIA_ONLY: [&str; 7] = [
    "reflex",
    "dlss_preset",
    "dlss_nr",
    "dlss_nr_intensity",
    "dlss_nr_scale",
    "frame_warp",
    "streamline",
];
const HDR_DETAIL: [&str; 5] = [
    "hdr_auto",
    "hdr_tonemap",
    "hdr_peak_nits",
    "hdr_paper_white",
    "hdr_brightness",
];
use core::brand::RELEASES;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Page {
    Setup(u8),
    Home,
    Graphics,
    Display,
    Controls,
    Tools,
    Shader,
    Saves,
    Snapshots,
    Versions,
    Overlay,
    Multiplayer,
    Launching,
    Crash,
}
impl Page {
    fn tab(self) -> Option<usize> {
        match self {
            Page::Home => Some(0),
            Page::Graphics => Some(1),
            Page::Display => Some(2),
            Page::Controls => Some(3),
            Page::Tools
            | Page::Shader
            | Page::Saves
            | Page::Snapshots
            | Page::Versions
            | Page::Overlay => Some(4),
            Page::Multiplayer => Some(5),
            _ => None,
        }
    }
    fn list(self) -> bool {
        matches!(
            self,
            Page::Graphics | Page::Display | Page::Controls | Page::Overlay
        )
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Item {
    Head(Section),
    Row(usize),
    Warp,
}
#[derive(Debug, PartialEq)]
pub enum Action {
    None,
    Play,
    Pick,
    PickCache,
    PickSave,
    Reveal(PathBuf),
    Open(PathBuf),
    Draft(String),
    Copy(String),
    DeveloperMode,
    CoreIsolation,
    PowerSettings,
    PagefileSettings,
    Hide,
    Restore,
    Quit,
}
#[derive(Clone, Copy, Debug)]
pub enum Input {
    Move(f32, f32),
    Down(f32, f32),
    Up(f32, f32),
    Wheel(f32),
    Key(u32),
    Char(char),
    Search,
    Pad(u16),
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum InputMode {
    Pointer,
    Keyboard,
    Gamepad,
}
#[derive(Debug)]
enum Job {
    Cleaned(u64),
    Steam,
    Report(PathBuf),
    Heap(nv_heap::Record),
    /// The report, and the version id the install now holds (or will once the launcher closes).
    Updated(updater::UpdateApplyReport, String),
    Cache(u64),
    OldCache(u64),
    Imported(saves::ImportResult),
    Backup(Option<PathBuf>),
    MfgUnlocker,
    Dlss5,
}
struct Task {
    worker: std::thread::JoinHandle<Result<Job>>,
    label: &'static str,
    progress: Arc<AtomicUsize>,
}
struct HeapReading {
    dir: PathBuf,
    gpu: String,
    driver: String,
    leaf: String,
    target: u32,
    value: Option<u32>,
}
impl HeapReading {
    fn record(self) -> Result<nv_heap::Record> {
        nv_heap::Record::observe(
            &self.dir,
            &self.gpu,
            &self.driver,
            &self.leaf,
            Some(self.target),
            self.value,
        )
    }
}
pub(crate) type Http = Arc<dyn updater::HttpClient + Send + Sync>;
type Stamp = Option<(SystemTime, u64)>;
pub(crate) struct Banner {
    text: String,
    buttons: Vec<(u32, &'static str)>,
    alert: bool,
}
pub struct AppState {
    root: PathBuf,
    art: PathBuf,
    smoke: bool,
    pub game: Option<PathBuf>,
    titles: Vec<PathBuf>,
    release: Option<discover::Release>,
    version: String,
    pub(crate) hw: discover::Hardware,
    banner: Option<String>,
    cfg: LmbConfig,
    saved: LmbConfig,
    stamp: Stamp,
    pending: Option<Instant>,
    note: String,
    save_error: Option<String>,
    external: bool,
    guardrails: Vec<frontier::Guardrail>,
    migration: Option<migrate::MigrationReport>,
    quarantine: Option<migrate::ShaderQuarantineNotice>,
    local_app_data: Option<PathBuf>,
    update_notice: Option<String>,
    health: Option<preflight::HealthReport>,
    /// Home's right panel: 0 What's new, 1 System health.
    home_tab: u8,
    /// The installed release's changes (CHANGELOG.txt), for What's new.
    changes: Option<core::changelog::Changes>,
    health_job: Option<std::thread::JoinHandle<Result<preflight::HealthReport>>>,
    update: Option<updater::ReleaseInfo>,
    update_job: Option<std::thread::JoinHandle<Result<updater::UpdateStatus>>>,
    versions: Vec<versions::Entry>,
    releases: Vec<updater::ReleaseInfo>,
    releases_job: Option<std::thread::JoinHandle<Result<Vec<updater::ReleaseInfo>>>>,
    releases_status: &'static str,
    armed_version: Option<String>,
    http: Http,
    page: Page,
    focus: u32,
    down: Option<(u32, Part)>,
    hover: Option<u32>,
    pointer: Option<(f32, f32)>,
    mode: InputMode,
    scroll: f32,
    scroll_max: f32,
    advanced: bool,
    reveal: bool,
    typing: Option<(usize, String)>,
    offset: usize,
    libraries: Vec<PathBuf>,
    steam: Vec<(PathBuf, u32)>,
    account: usize,
    installed: bool,
    first_steam: bool,
    mfg_tried: bool,
    /// When the DLSS 5 file is looked for next, and how often it was tried.
    nr_next: Option<Instant>,
    nr_tries: u32,
    close_steam: bool,
    include_save: bool,
    heap: Option<nv_heap::Record>,
    heap_status: String,
    probe: Option<std::thread::JoinHandle<Result<HeapReading>>>,
    snapshots: Vec<store::SnapshotInfo>,
    save_sources: Vec<saves::SaveSource>,
    backups: Vec<PathBuf>,
    last_report: Option<PathBuf>,
    developer_mode: Option<bool>,
    undo: Option<String>,
    message: String,
    until: f64,
    task: Option<Task>,
    cleanup: legacy_cache::Cleanup,
    after: Option<u32>,
    launch: Option<Launch>,
    multi: multiplayer::Multi,
    launch_error: Option<String>,
    crash: Option<preflight::CrashDiagnosis>,
    pub hits: HitMap,
    displayed: larp_ui::primitives::Stamp,
    mask: u32,
    clock: Instant,
    pub packet: FramePacket,
    pub text: Option<TextSystem>,
    seq: u64,
    pub backdrop: Image,
    alternate: Option<Image>,
    pub home_bg: bool,
    pub bg_revision: u64,
    sources: Option<(Option<image::DynamicImage>, Option<image::DynamicImage>)>,
    custom_art: bool,
    logo_art: bool,
    pub live_resize: bool,
    resampled: bool,
    springs: std::collections::HashMap<u32, Spring>,
    pub animate: bool,
    pub os_reduce: bool,
}

#[cfg(not(windows))]
fn developer_mode() -> Option<bool> {
    None
}

#[cfg(windows)]
fn developer_mode() -> Option<bool> {
    use windows::{
        Win32::{
            Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
            System::Registry::*,
        },
        core::{PCWSTR, w},
    };
    let mut key = HKEY::default();
    let mut value = 0u32;
    let mut bytes = size_of::<u32>() as u32;
    unsafe {
        match RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\AppModelUnlock"),
            None,
            KEY_QUERY_VALUE,
            &mut key,
        ) {
            ERROR_SUCCESS => {}
            ERROR_FILE_NOT_FOUND => return Some(false),
            _ => return None,
        }
        let status = RegGetValueW(
            key,
            PCWSTR::null(),
            w!("AllowDevelopmentWithoutDevLicense"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut bytes),
        );
        let _ = RegCloseKey(key);
        match status {
            ERROR_FILE_NOT_FOUND => Some(false),
            ERROR_SUCCESS if bytes == 4 && value <= 1 => Some(value == 1),
            _ => None,
        }
    }
}

fn file_stamp(root: &Path) -> Stamp {
    let meta = fs::metadata(root.join("lmb.toml")).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}


impl AppState {
    pub fn refresh_developer_mode(&mut self) {
        self.developer_mode = developer_mode();
    }

    pub fn open(root: &Path, art: PathBuf, smoke: bool) -> Result<Self> {
        Self::open_with(root, art, smoke, Arc::new(updater::WinHttpClient))
    }

    pub(crate) fn open_with(root: &Path, art: PathBuf, smoke: bool, http: Http) -> Result<Self> {
        let real_root = legacy_cache::real_directory(root);
        let root = core::resolved_root(root)?;
        let changes = core::changelog::installed(&root);
        #[cfg(windows)]
        let (verified, probe) = match nv_heap::open(&root) {
            Ok((release, probe)) => (Ok(release), probe),
            Err(e) => (Err(e), None),
        };
        #[cfg(not(windows))]
        let verified = discover::verify(&root);
        let (release, banner) = match verified {
            Ok(r) => (Some(r), None),
            Err(e) => (None, Some(format!("Read only · {e:#}"))),
        };
        let version = release
            .as_ref()
            .map(|r| r.version.clone())
            .unwrap_or_default();
        let (libraries, xbox) = if smoke {
            (vec![root.join("fake-steam")], Vec::new())
        } else {
            (discover::steam_roots(), discover::xbox_roots())
        };
        let titles = discover::auto_discover_titles(&root, &libraries, &xbox);
        let game = discover::game(&root, &libraries, &xbox);
        let steam = libraries
            .iter()
            .flat_map(|p| {
                steam::accounts(p)
                    .unwrap_or_default()
                    .into_iter()
                    .map(move |a| (p.clone(), a))
            })
            .collect();
        let hw = discover::hardware();
        let mut s = Self {
            local_app_data: if smoke {
                Some(root.join("fixture-local"))
            } else {
                std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
            },
            root,
            art,
            smoke,
            game,
            titles,
            release,
            version,
            heap_status: if hw.vendor == Some(0x10de) {
                "No driver profile for this build"
            } else {
                "Requires a supported NVIDIA graphics card"
            }
            .into(),
            hw,
            banner,
            cfg: LmbConfig::default(),
            saved: LmbConfig::default(),
            stamp: None,
            pending: None,
            note: String::new(),
            save_error: None,
            external: false,
            guardrails: vec![],
            migration: None,
            quarantine: None,
            update_notice: None,
            health: None,
            home_tab: 0,
            changes,
            health_job: None,
            update: None,
            update_job: None,
            versions: vec![],
            releases: vec![],
            releases_job: None,
            releases_status: "",
            armed_version: None,
            http,
            page: Page::Home,
            focus: PLAY,
            down: None,
            hover: None,
            pointer: None,
            mode: InputMode::Pointer,
            scroll: 0.,
            scroll_max: 0.,
            advanced: false,
            reveal: false,
            typing: None,
            offset: 0,
            libraries,
            steam,
            account: 0,
            installed: false,
            first_steam: false,
            mfg_tried: false,
            nr_next: None,
            nr_tries: 0,
            close_steam: false,
            include_save: false,
            heap: None,
            probe: None,
            snapshots: vec![],
            save_sources: vec![],
            backups: vec![],
            last_report: None,
            developer_mode: developer_mode(),
            undo: None,
            message: String::new(),
            until: 0.,
            task: None,
            cleanup: Default::default(),
            after: None,
            launch: None,
            multi: Default::default(),
            launch_error: None,
            crash: None,
            hits: HitMap::default(),
            displayed: Default::default(),
            mask: 0,
            clock: Instant::now(),
            packet: FramePacket::with_capacity(),
            text: Some(TextSystem::new()),
            seq: 0,
            backdrop: Image::new(0, 0),
            alternate: None,
            home_bg: false,
            bg_revision: 0,
            sources: None,
            custom_art: false,
            logo_art: false,
            live_resize: false,
            resampled: true,
            springs: Default::default(),
            animate: false,
            os_reduce: false,
        };
        s.load_config();
        if real_root
            && s.writable()
            && !smoke
            && let Some(r) = &s.release
        {
            s.cleanup.scan(s.root.clone(), r);
        }
        s.check_steam();
        s.passive_update_check(std::env::var_os(updater::EXTERNAL_UPDATER_VAR).as_deref());
        #[cfg(windows)]
        if !smoke
            && let Some(r) = &s.release
            && s.banner.is_none()
            && let Some(target) = nv_heap::target(s.hw.vendor, s.hw.dedicated_mib)
            && let Some(leaf) = r.exe.file_name().and_then(|n| n.to_str())
        {
            let leaf = leaf.to_owned();
            let gpu = s.hw.gpu.clone().unwrap_or("NVIDIA".into());
            let driver = s.hw.driver_version.clone().unwrap_or_else(|| "unknown".into());
            match std::thread::Builder::new().spawn(move || {
                let dir = nv_heap::profile_dir().context("Cannot access NVIDIA profile folder")?;
                let v = probe.context("NVIDIA profile unavailable")?.query()?;
                Ok(HeapReading {
                    dir,
                    gpu,
                    driver,
                    leaf,
                    target,
                    value: v,
                })
            }) {
                Ok(p) => s.probe = Some(p),
                Err(e) => s.heap_status = format!("Cannot start NVIDIA profile check · {e}"),
            }
        }
        if !smoke && s.probe.is_none() {
            s.start_health();
        }
        Ok(s)
    }

    pub(crate) fn load_config(&mut self) {
        self.migration = None;
        self.quarantine = None;
        self.update_notice = None;
        let loaded = if self.writable() && self.release.as_ref().is_some_and(|r| r.is_v07) {
            migrate::migrate_if_needed(&self.root).map(|(cfg, report)| {
                if report.migrated || report.tree_tess_carryover {
                    self.migration = Some(report);
                }
                cfg
            })
        } else {
            store::load_lmb(&self.root)
        };
        match loaded {
            Ok(cfg) => {
                self.saved = cfg.clone();
                self.cfg = cfg;
            }
            Err(e) => {
                self.log(&format!("lmb.toml unavailable: {e:#}"));
                if self.banner.is_none() {
                    self.banner = Some(format!("Settings unavailable · {e:#}"));
                }
            }
        }
        self.stamp = file_stamp(&self.root);
        if self.writable()
            && let Some(r) = self.release.as_ref().filter(|r| r.is_v07)
        {
            match migrate::check_and_quarantine_shader_replace(&self.root, &r.version) {
                Ok(notice) => self.quarantine = notice,
                Err(e) => self.log(&format!("Shader check failed: {e:#}")),
            }
        }
        self.reconcile_shader_cache();
        let dir = PathBuf::from(self.cfg.meta.game_dir.trim());
        if dir.is_absolute()
            && let Some(exe) = discover::resolve_executable(&dir)
        {
            self.game = Some(exe);
        }
        self.recheck();
        let setup = self.writable() && (!self.cfg.meta.setup_done || self.game.is_none());
        self.goto(if setup { Page::Setup(1) } else { Page::Home });
    }

    fn reconcile_shader_cache(&mut self) {
        if !self.writable() || self.cfg != self.saved {
            return;
        }
        let Some(release) = self.release.as_ref().filter(|r| r.is_v07) else {
            return;
        };
        let outcome = frontier::reconcile_cache_epoch(
            &self.root,
            &mut self.cfg,
            frontier::ReleaseShaders::of(release),
            self.local_app_data.as_deref(),
        );
        self.update_notice = outcome.notice;
        if outcome.changed {
            self.save_quietly("Shader cache version recorded");
        }
    }

    fn save_quietly(&mut self, summary: &str) {
        match store::save_lmb(&self.root, &self.cfg, summary) {
            Ok(_) => {
                self.saved = self.cfg.clone();
                self.stamp = file_stamp(&self.root);
            }
            Err(e) => {
                self.log(&format!("Could not save lmb.toml: {e:#}"));
                self.cfg = self.saved.clone();
            }
        }
    }

    fn acknowledge_update(&mut self) -> Result<()> {
        ensure!(self.writable(), "Read only");
        if let Some(release) = self.release.as_ref() {
            frontier::ReleaseShaders::of(release).acknowledge(&mut self.cfg);
            self.save_quietly("Update acknowledged");
        }
        self.update_notice = None;
        Ok(())
    }

    pub(crate) fn old_cache(&self) -> Option<PathBuf> {
        frontier::old_cache_dir(&self.root, &self.cfg, self.local_app_data.as_deref())
            .filter(|dir| dir.is_dir())
    }

    fn start_health(&mut self) {
        if self.smoke || self.health_job.is_some() {
            return;
        }
        let root = self.root.clone();
        let cfg = self.cfg.clone();
        let hw = self.hw.clone();
        let heap = self.heap.as_ref().and_then(|r| r.last_read);
        if let Ok(job) = std::thread::Builder::new()
            .spawn(move || preflight::run_health_checks(&root, &cfg, &hw, heap))
        {
            self.health_job = Some(job);
        }
    }

    fn passive_update_check(&mut self, external_updater: Option<&std::ffi::OsStr>) {
        if !self.smoke
            && self.cfg.ui.check_updates
            && self.release.is_some()
            && updater::startup_check_allowed(external_updater)
        {
            self.start_update_check();
        }
    }

    fn start_update_check(&mut self) {
        let http = self.http.clone();
        let version = self.version.clone();
        let prereleases = self.cfg.ui.prereleases;
        if let Ok(job) = std::thread::Builder::new().spawn(move || {
            if prereleases {
                return updater::check_with_prereleases(&version, core::brand::LIST_API, &*http);
            }
            updater::check_for_updates(
                &version,
                core::brand::LATEST_API,
                None,
                &*http,
            )
        }) {
            self.update_job = Some(job);
        }
    }

    fn list_versions(&mut self) {
        self.versions = versions::merge(
            &self.version,
            versions::stored(&self.root),
            self.releases
                .iter()
                .filter(|r| self.cfg.ui.prereleases || !r.prerelease)
                .cloned()
                .collect(),
        );
    }
    fn toggle_prereleases(&mut self) -> Result<()> {
        let on = !self.cfg.ui.prereleases;
        self.save_now(if on { "Pre-releases shown" } else { "Pre-releases hidden" }, |c| {
            c.ui.prereleases = on;
            Ok(())
        })?;
        self.armed_version = None;
        self.offset = 0;
        self.update = None;
        self.list_versions();
        if !self.smoke && self.cfg.ui.check_updates {
            self.start_update_check();
        }
        Ok(())
    }

    fn start_mfg(&mut self) -> Result<()> {
        let (root, http) = (self.root.clone(), self.http.clone());
        self.start("Downloading the DLSS frame generation mod (MB)", move |progress| {
            core::extras::get_mfg(&root, &*http, &progress)?;
            Ok(Job::MfgUnlocker)
        })
    }
    /// Turning on DLSS frame generation is enough on RTX 20 and 30: the mod it needs comes by itself, tried once per run.
    fn fetch_needed_mfg(&mut self) {
        if self.smoke
            || self.mfg_tried
            || !self.cfg.meta.setup_done
            || self.task.is_some()
            || self.launch.is_some()
            || !self.writable()
            || !core::extras::needs_mfg(&self.cfg, self.hw.gpu.as_deref())
        {
            return;
        }
        self.mfg_tried = true;
        if !core::extras::mfg_installed(&self.root)
            && let Err(e) = self.start_mfg()
        {
            self.log(&format!("DLSS frame generation mod: {e:#}"));
        }
    }
    /// Turning on DLSS 5 is enough: its file comes by itself, while the game runs too when it is switched on there.
    fn fetch_needed_nr(&mut self) {
        let now = Instant::now();
        if self.smoke
            || self.nr_tries >= 3
            || !self.cfg.meta.setup_done
            || self.task.is_some()
            || self.nr_next.is_some_and(|next| now < next)
        {
            return;
        }
        // In a game the switch is in the file only.
        let wanted = if self.launch.is_some() {
            self.nr_next = Some(now + Duration::from_secs(3));
            store::load_lmb(&self.root).is_ok_and(|c| core::extras::needs_nr(&self.root, &c, &self.hw))
        } else if self.writable() && self.cfg.graphics.dlss_nr {
            self.nr_next = Some(now + Duration::from_secs(1));
            core::extras::needs_nr(&self.root, &self.cfg, &self.hw)
        } else {
            false
        };
        if !wanted {
            return;
        }
        self.nr_tries += 1;
        self.nr_next = Some(now + Duration::from_secs(60));
        let (root, http, hw) = (self.root.clone(), self.http.clone(), self.hw.clone());
        if let Err(e) = self.start("Downloading the DLSS 5 file (MB of 184)", move |progress| {
            core::extras::get_nr(&root, &hw, &*http, &progress)?;
            Ok(Job::Dlss5)
        }) {
            self.log(&format!("DLSS 5 file: {e:#}"));
        }
    }
    fn fetch_releases(&mut self) {
        if self.smoke || self.releases_job.is_some() {
            return;
        }
        let http = self.http.clone();
        if let Ok(job) = std::thread::Builder::new().spawn(move || {
            updater::parse_release_list(&http.get_bytes(core::brand::LIST_API, 8 << 20)?)
        }) {
            self.releases_job = Some(job);
            self.releases_status = "Looking for releases…";
        }
    }

    /// First press arms the button, the second one switches.
    fn switch_version(&mut self, entry: versions::Entry) -> Result<()> {
        ensure!(self.writable(), "Read only");
        ensure!(entry.installable(), "This version cannot be installed");
        if self.armed_version.as_ref() != Some(&entry.version) {
            self.armed_version = Some(entry.version);
            return Ok(());
        }
        self.armed_version = None;
        let root = self.root.clone();
        let http = self.http.clone();
        let label = if entry.stored.is_some() {
            "Switching version"
        } else {
            "Downloading (MB)"
        };
        let version = entry.version.clone();
        self.start(label, move |progress| {
            Ok(Job::Updated(
                versions::install(&root, &entry, &*http, &progress)?,
                version,
            ))
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn log(&self, message: &str) {
        launch::launcher_log(&self.root, message);
    }
    pub fn refresh_display(&mut self, hw: discover::Hardware) -> Result<()> {
        self.hw = hw;
        self.recheck();
        Ok(())
    }
    fn check_steam(&mut self) {
        self.installed = self.steam.get(self.account).is_some_and(|(p, a)| {
            steam::installed(p, *a, &core::current_launcher_exe(&self.root)).unwrap_or(false)
        })
    }
    fn recheck(&mut self) {
        self.guardrails = frontier::evaluate_guardrails(&self.root, &self.cfg, &self.hw);
    }
    pub fn live(&self) -> bool {
        self.release.is_some()
    }
    fn writable(&self) -> bool {
        self.live() && self.banner.is_none()
    }
    fn nvidia(&self) -> bool {
        !matches!(self.hw.vendor_name(), "amd" | "intel")
    }
    fn title_id(&self) -> String {
        discover::title_id(&self.root, self.game.as_ref().and_then(|g| g.parent()))
    }
    fn edit(&mut self, note: &str, change: impl FnOnce(&mut LmbConfig)) -> Result<()> {
        ensure!(self.writable(), "Read only");
        ensure!(self.launch.is_none(), "Close the game first");
        change(&mut self.cfg);
        self.pending = Some(Instant::now() + Duration::from_millis(250));
        self.note = note.into();
        self.recheck();
        Ok(())
    }
    fn save_now(
        &mut self,
        note: &str,
        change: impl FnOnce(&mut LmbConfig) -> Result<()>,
    ) -> Result<()> {
        ensure!(self.writable(), "Read only");
        ensure!(self.launch.is_none(), "Close the game first");
        change(&mut self.cfg)?;
        self.pending = None;
        self.note = note.into();
        self.recheck();
        self.commit()
    }
    pub fn flush(&mut self) -> Result<()> {
        if self.pending.take().is_some() {
            self.commit()?;
        }
        Ok(())
    }
    fn commit(&mut self) -> Result<()> {
        let result = (|| -> Result<Option<String>> {
            ensure!(
                file_stamp(&self.root) == self.stamp,
                "lmb.toml changed outside the launcher"
            );
            let summary = self.cfg.diff_summary(&self.saved);
            store::save_lmb(&self.root, &self.cfg, &summary)
        })();
        match result {
            Ok(id) => {
                self.saved = self.cfg.clone();
                self.stamp = file_stamp(&self.root);
                self.save_error = None;
                if id.is_some() {
                    let note = std::mem::take(&mut self.note);
                    self.toast(note, id);
                }
                Ok(())
            }
            Err(e) => {
                let reason = format!("{e:#}");
                self.log(&format!("Could not save changes: {reason}"));
                if reason.contains("outside the launcher") {
                    self.external = true;
                }
                self.save_error = Some(if reason.contains("game already running") {
                    "Could not save · close the game first".into()
                } else if self.external {
                    "Could not save · lmb.toml changed outside the launcher".into()
                } else {
                    format!("Could not save lmb.toml · {reason}")
                });
                Err(e.context("Could not save changes"))
            }
        }
    }
    fn reload_cfg(&mut self) {
        match store::load_lmb(&self.root) {
            Ok(cfg) => {
                self.saved = cfg.clone();
                self.cfg = cfg;
                self.save_error = None;
            }
            Err(e) => self.save_error = Some(format!("Could not read lmb.toml · {e:#}")),
        }
        self.pending = None;
        self.external = false;
        self.typing = None;
        self.stamp = file_stamp(&self.root);
        self.recheck();
    }
    pub(crate) fn activated(&mut self) {
        self.refresh_developer_mode();
        self.check_external();
    }
    pub fn check_external(&mut self) {
        if !self.writable() || self.launch.is_some() || file_stamp(&self.root) == self.stamp {
            return;
        }
        if self.pending.is_none() && self.cfg == self.saved && self.typing.is_none() {
            self.reload_cfg();
            self.toast("Reloaded lmb.toml changes".into(), None);
        } else {
            self.external = true;
        }
    }
    fn selected(&self) -> Option<usize> {
        let profile = self.cfg.meta.profile.trim().to_ascii_lowercase();
        if matches!(profile.as_str(), "" | "auto" | "custom" | "default") {
            return None;
        }
        let canonical = LmbConfig::canonical_profile_name(&profile)?;
        PRESETS.iter().position(|(k, _, _)| *k == canonical)
    }
    fn recommended(&self) -> usize {
        let key = preflight::recommended_profile_for_vram(self.hw.dedicated_mib);
        PRESETS.iter().position(|(k, _, _)| *k == key).unwrap_or(2)
    }
    fn customized(&self) -> bool {
        self.selected().is_some_and(|i| {
            let mut fresh = self.cfg.clone();
            fresh.apply_profile(PRESETS[i].0).is_ok() && fresh != self.cfg
        })
    }
    fn preset(&mut self, i: usize) -> Result<()> {
        let (key, name, _) = PRESETS[i];
        self.save_now(&format!("{name} applied"), |c| c.apply_profile(key))
    }
    fn visible(&self, i: usize) -> bool {
        let key = ROWS[i].key;
        if key == "rr_mode" && self.cfg.graphics.upscaler != "dlss-rr" {
            return false;
        }
        self.nvidia() || !(NVIDIA_ONLY.contains(&key) || key == "mfg_unlocker")
    }
    fn enabled(&self, i: usize) -> bool {
        self.writable()
            && self.launch.is_none()
            && !(HDR_DETAIL.contains(&ROWS[i].key) && !self.cfg.display.hdr)
    }
    fn warp_conflict(&self) -> bool {
        self.guardrails.iter().any(|guard| guard.id == "fg.warp")
    }
    fn advanced_changes(&self) -> usize {
        let mut base = LmbConfig::default();
        if let Some(i) = self.selected() {
            let _ = base.apply_profile(PRESETS[i].0);
        }
        ROWS.iter()
            .enumerate()
            .filter(|(i, r)| {
                r.section == Section::Advanced
                    && self.visible(*i)
                    && (r.get)(&self.cfg) != (r.get)(&base)
            })
            .count()
    }
    fn sections(&self) -> &'static [Section] {
        match self.page {
            Page::Graphics => &[Section::Core, Section::Visuals, Section::Advanced],
            Page::Display => &[Section::Display, Section::Hdr],
            Page::Controls => &[Section::Controls, Section::DualSense],
            Page::Overlay => &[Section::Overlay],
            _ => &[],
        }
    }
    pub(crate) fn items(&self) -> Vec<Item> {
        let mut out = vec![];
        for &section in self.sections() {
            out.push(Item::Head(section));
            if section == Section::Advanced && !self.advanced {
                continue;
            }
            if section == Section::Advanced && self.warp_conflict() {
                out.push(Item::Warp);
            }
            out.extend(
                ROWS.iter()
                    .enumerate()
                    .filter(|(i, r)| r.section == section && self.visible(*i))
                    .map(|(i, _)| Item::Row(i)),
            );
        }
        out
    }
    pub(crate) fn choices(&self, i: usize) -> Vec<(String, String)> {
        let row = ROWS[i];
        if let Kind::Monitor = row.kind {
            return std::iter::once(("primary".to_string(), "Primary display".to_string()))
                .chain(
                    self.hw
                        .monitors
                        .iter()
                        .map(|m| (m.index.to_string(), m.display_label())),
                )
                .collect();
        }
        let nvidia = self.nvidia();
        row.choices()
            .iter()
            .filter(|(v, _)| {
                nvidia
                    || !match row.key {
                        "upscaler" => matches!(*v, "dlss" | "dlss-rr"),
                        "frame_generator" => *v == "dlss",
                        _ => false,
                    }
            })
            .map(|(v, l)| (v.to_string(), l.to_string()))
            .collect()
    }
    pub(crate) fn value_label(&self, i: usize) -> String {
        let row = ROWS[i];
        let raw = (row.get)(&self.cfg);
        if let Kind::Monitor = row.kind {
            return self
                .choices(i)
                .into_iter()
                .find(|(v, _)| v.eq_ignore_ascii_case(&raw))
                .map_or(raw, |(_, l)| l);
        }
        row.label(&raw)
    }
    fn set_row(&mut self, i: usize, v: &str) -> Result<()> {
        let row = ROWS[i];
        let note = format!("{} · {}", row.title, row.label(v));
        self.edit(&note, |c| {
            if row.key == "frame_rate" && c.display.frame_pacing == "auto_vrr" {
                c.set_frame_pacing("manual");
            }
            (row.set)(c, v)
        })
    }
    fn row_activate(&mut self, i: usize, dir: i32, fraction: Option<f32>) -> Result<()> {
        ensure!(
            self.items().contains(&Item::Row(i)) && self.enabled(i),
            "Setting unavailable"
        );
        let row = ROWS[i];
        let current = (row.get)(&self.cfg);
        match row.kind {
            Kind::Toggle => self.set_row(i, if current == "on" { "off" } else { "on" }),
            Kind::Slider { min, max, step, .. } => {
                let value = match fraction {
                    Some(f) => min + ((max - min) as f32 * f / step as f32).round() as i32 * step,
                    None => current.parse::<i32>().unwrap_or(min) + dir * step,
                };
                self.set_row(i, &value.clamp(min, max).to_string())
            }
            Kind::Text => {
                self.typing = Some((i, current));
                self.focus = ROW + i as u32;
                Ok(())
            }
            _ => {
                let choices = self.choices(i);
                ensure!(!choices.is_empty(), "Setting unavailable");
                let n = choices.len() as i32;
                let next = match choices
                    .iter()
                    .position(|(v, _)| v.eq_ignore_ascii_case(&current))
                {
                    Some(at) => (at as i32 + dir).rem_euclid(n),
                    None if dir > 0 => 0,
                    None => n - 1,
                } as usize;
                let value = choices[next].0.clone();
                if value == "custom" {
                    let typed = if rows::FRAME_RATES.iter().any(|(v, _)| *v == current) {
                        String::new()
                    } else {
                        current
                    };
                    self.typing = Some((i, typed));
                    self.focus = ROW + i as u32;
                    return Ok(());
                }
                self.set_row(i, &value)
            }
        }
    }
    fn commit_edits(&mut self, strict: bool) -> Result<()> {
        let Some((i, typed)) = self.typing.clone() else {
            return Ok(());
        };
        let frame_rate = matches!(ROWS[i].kind, Kind::FrameRate);
        let valid = if frame_rate {
            frontier::custom_rate(&typed)
        } else {
            rows::valid_extra_ids(&typed)
        };
        if !valid {
            if strict {
                bail!(if frame_rate {
                    "Enter 1 to 1000 fps"
                } else {
                    "Use 4 to 20 letters or digits per ID, separated by commas"
                });
            }
            self.typing = None;
            return Ok(());
        }
        self.typing = None;
        if typed != (ROWS[i].get)(&self.cfg) {
            self.set_row(i, &typed)?;
        }
        Ok(())
    }
    fn reset_focus(&mut self) {
        for i in 920..924 {
            self.springs.remove(&i);
        }
    }
    fn highlighted(&self, id: u32) -> bool {
        id != 0
            && if self.mode == InputMode::Pointer {
                self.hover == Some(id)
            } else {
                self.focus == id
            }
    }
    fn first_row(&self) -> u32 {
        self.items()
            .iter()
            .find_map(|item| match item {
                Item::Row(i) => Some(ROW + *i as u32),
                _ => None,
            })
            .unwrap_or(BACK)
    }
    fn goto(&mut self, page: Page) {
        if let Err(e) = self.commit_edits(false) {
            self.log(&format!("Could not keep typed value: {e:#}"));
        }
        self.commit_session_field();
        self.reset_focus();
        self.cleanup.disarm();
        self.page = page;
        if page == Page::Multiplayer {
            self.load_session_fields();
        }
        self.typing = None;
        self.save_error = None;
        self.close_steam = false;
        self.armed_version = None;
        self.hover = None;
        self.offset = 0;
        self.scroll = 0.;
        self.springs.remove(&902);
        self.down = None;
        self.mask = 0;
        self.focus = match page {
            Page::Home | Page::Setup(3) => PLAY,
            Page::Setup(1) => NEXT,
            Page::Setup(_) => PRESET + self.recommended() as u32,
            Page::Graphics | Page::Display | Page::Controls | Page::Overlay => self.first_row(),
            Page::Tools => SHADERS,
            Page::Shader => CACHE_PICK,
            Page::Saves => SAVE_BACKUP,
            Page::Launching => CANCEL,
            Page::Crash => CRASH,
            Page::Snapshots | Page::Versions => BACK,
            Page::Multiplayer => multiplayer::JOIN,
        };
        self.springs.remove(&900);
        self.until = 0.;
    }
    fn now(&self) -> f64 {
        self.clock.elapsed().as_secs_f64()
    }
    pub fn toast(&mut self, m: String, id: Option<String>) {
        self.message = m;
        self.undo = id;
        self.until = self.now() + 5.;
        self.springs.remove(&901);
    }
    pub fn tick(&self) -> bool {
        self.animate || self.multi.hosting() || self.polling() || self.until > 0. || !self.resampled
    }
    fn start(
        &mut self,
        label: &'static str,
        work: impl FnOnce(Arc<AtomicUsize>) -> Result<Job> + Send + 'static,
    ) -> Result<()> {
        ensure!(self.task.is_none(), "Wait for the current operation");
        let progress = Arc::new(AtomicUsize::new(0));
        let p = progress.clone();
        self.task = Some(Task {
            label,
            progress,
            worker: std::thread::Builder::new().spawn(move || work(p))?,
        });
        Ok(())
    }
    fn background_jobs(&mut self) {
        if self.probe.as_ref().is_some_and(|p| p.is_finished()) {
            match self
                .probe
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("NVIDIA profile check stopped")))
                .and_then(HeapReading::record)
            {
                Ok(r) => self.heap = Some(r),
                Err(e) => {
                    self.log(&format!("NVIDIA profile check failed: {e:#}"));
                    self.heap_status = format!("Profile check failed · {e:#}")
                }
            }
            self.start_health();
        }
        if self.health_job.as_ref().is_some_and(|j| j.is_finished()) {
            match self.health_job.take().unwrap().join() {
                Ok(Ok(report)) => self.health = Some(report),
                Ok(Err(e)) => self.log(&format!("Health checks failed: {e:#}")),
                Err(_) => self.log("Health checks stopped"),
            }
        }
        if self.update_job.as_ref().is_some_and(|j| j.is_finished()) {
            match self.update_job.take().unwrap().join() {
                Ok(Ok(updater::UpdateStatus::UpdateAvailable(info))) => self.update = Some(info),
                Ok(Ok(_)) => {}
                Ok(Err(e)) => self.log(&format!("Update check failed: {e:#}")),
                Err(_) => self.log("Update check stopped"),
            }
        }
        if self.releases_job.as_ref().is_some_and(|j| j.is_finished()) {
            match self.releases_job.take().unwrap().join() {
                Ok(Ok(list)) => {
                    self.releases_status = if list.is_empty() {
                        "No releases published yet"
                    } else {
                        ""
                    };
                    self.releases = list;
                }
                Ok(Err(e)) => {
                    self.log(&format!("Release list failed: {e:#}"));
                    self.releases_status = "Could not reach the release page";
                }
                Err(_) => self.releases_status = "Could not read the release list",
            }
            self.list_versions();
        }
    }
    pub fn poll(&mut self) -> Result<Action> {
        self.cleanup.poll();
        self.poll_host();
        match self.poll_join()? {
            Action::None => {}
            action => return Ok(action),
        }
        self.background_jobs();
        self.fetch_needed_mfg();
        self.fetch_needed_nr();
        if !self.external && self.pending.is_some_and(|due| Instant::now() >= due) {
            self.flush()?;
        }
        if let Some(action) = self.poll_launch()? {
            return Ok(action);
        }
        if self.task.as_ref().is_none_or(|t| !t.worker.is_finished()) {
            return Ok(Action::None);
        }
        let worker = self.task.take().unwrap().worker;
        let after = self.after.take();
        let job = worker
            .join()
            .map_err(|_| anyhow::anyhow!("Tool stopped"))
            .and_then(|r| r);
        let job = match job {
            Err(e) if after.is_some() => {
                self.optional_failed(e);
                return Ok(Action::None);
            }
            other => other?,
        };
        match job {
            Job::Cleaned(bytes) => self.toast(
                format!(
                    "Freed {} from old v0.5 shader cache",
                    legacy_cache::readable(bytes)
                ),
                None,
            ),
            Job::MfgUnlocker => self.toast(
                "DLSS frame generation mod installed · Ready for the next start of the game".into(),
                None,
            ),
            Job::Dlss5 => {
                self.recheck();
                self.toast("DLSS 5 is ready".into(), None)
            }
            Job::Steam => {
                self.check_steam();
                self.first_steam = false;
                self.toast("Added to Steam · Start Steam again".into(), None)
            }
            Job::Report(p) => {
                self.toast(format!("Report saved · {}", p.display()), None);
                self.last_report = Some(p.clone());
                return Ok(Action::Reveal(p));
            }
            Job::Heap(r) => {
                self.toast(format!("NVIDIA shader heap · {:?}", r.state), None);
                self.heap = Some(r)
            }
            Job::Updated(r, version) => {
                // The folder's name follows the version shown. Not with the game running, nor
                // when Steam has a shortcut into the folder: its path would stop working.
                let renamed = if self.launch.is_none() && !self.installed {
                    match larp_launcher::rename::schedule(&self.root, &version) {
                        Ok(new) => new,
                        Err(e) => {
                            self.log(&format!("Folder rename not started: {e:#}"));
                            None
                        }
                    }
                } else {
                    None
                };
                if let Some(new) = &renamed {
                    self.log(&format!("Folder renamed to {} after this launcher closes", new.display()));
                }
                if r.awaiting_exit || renamed.is_some() {
                    return Ok(Action::Quit);
                }
                self.update = None;
                self.list_versions();
                self.toast(
                    format!(
                        "Updated {} files · saves and lmb.toml kept · Restart the launcher",
                        r.files_updated
                    ),
                    None,
                )
            }
            Job::Cache(bytes) => self.toast(
                format!("Shader cache cleared · {}", legacy_cache::readable(bytes)),
                None,
            ),
            Job::OldCache(bytes) => {
                self.cfg.meta.old_cache_dir.clear();
                self.save_quietly("Old shader cache deleted");
                self.toast(
                    format!("Old shader cache deleted · {}", legacy_cache::readable(bytes)),
                    None,
                )
            }
            Job::Imported(r) => {
                self.refresh_saves();
                self.toast(
                    format!(
                        "Copied {} save files · {} kept",
                        r.copied_files, r.skipped_existing
                    ),
                    None,
                )
            }
            Job::Backup(dir) => {
                self.refresh_saves();
                self.toast(
                    match dir {
                        Some(d) => format!("Saves backed up · {}", d.display()),
                        None => "No saves to back up yet".into(),
                    },
                    None,
                )
            }
        }
        if let Some(id) = after {
            return self.activate(id, 1, None);
        }
        Ok(Action::None)
    }
    fn poll_launch(&mut self) -> Result<Option<Action>> {
        let root = self.root.clone();
        let Some(l) = &mut self.launch else {
            return Ok(None);
        };
        let now = Instant::now();
        if now >= l.next_read {
            l.next_read = now + Duration::from_millis(125);
            if let Some(p) = launch::read_prewarm_progress(&root) {
                let mut ready = p.phase == "window_ready";
                if l.progress.as_ref() != Some(&p) {
                    l.progress_changed = now;
                }
                // Fallback for an engine that never writes `window_ready`: the last step is finished,
                // nothing has changed for a few seconds and the game owns a visible window.
                if !ready
                    && p.total > 0
                    && p.done >= p.total
                    && now.duration_since(l.progress_changed) >= Duration::from_secs(4)
                    && launch::process_has_visible_window(p.pid)
                {
                    ready = true;
                }
                l.progress = Some(p);
                if ready && !l.hidden {
                    l.hidden = true;
                    l.next_rehide = now + Duration::from_millis(1200);
                    return Ok(Some(Action::Hide));
                }
            }
        }
        if l.hidden && l.rehides < 4 && now >= l.next_rehide {
            l.rehides += 1;
            l.next_rehide = now + Duration::from_millis(1200);
            return Ok(Some(Action::Hide));
        }
        let Some(code) = l.process.try_wait()? else {
            return Ok(None);
        };
        let l = self.launch.take().unwrap();
        self.finish_launch(code, l.started, l.canceled);
        Ok(Some(Action::Restore))
    }
    pub(crate) fn game_pid(&self) -> u32 {
        self.launch.as_ref().and_then(|l| l.progress.as_ref()).map_or(0, |p| p.pid)
    }
    pub(crate) fn begin_launch(&mut self, process: Box<dyn GameProcess>) {
        self.launch_error = None;
        self.crash = None;
        self.goto(Page::Launching);
        self.launch = Some(Launch::new(process, unix_now()));
    }
    fn finish_launch(&mut self, code: i32, started: i64, canceled: bool) {
        self.reload_cfg();
        let after = if std::mem::take(&mut self.multi.playing) {
            Page::Multiplayer
        } else {
            Page::Home
        };
        match launching::outcome(&self.root, code, started, canceled) {
            Outcome::Success => {
                self.goto(after);
                self.toast("Game closed · Settings reloaded".into(), None);
            }
            Outcome::Canceled => {
                self.goto(after);
                self.toast("Launch canceled".into(), None);
            }
            Outcome::Failed(reason) => {
                self.goto(Page::Home);
                self.launch_error = Some(reason);
            }
            Outcome::Crash(diag) => {
                self.crash = Some(diag);
                self.goto(Page::Crash);
            }
        }
    }
    fn optional_failed(&mut self, e: anyhow::Error) {
        self.first_steam = false;
        self.close_steam = false;
        self.toast(format!("Play now · Retry in Tools · {e:#}"), None);
    }
    pub fn closing(&mut self) {
        self.cleanup.cancel();
        self.after = None;
    }
    fn game_hint(exe: &Path) -> &Path {
        exe.parent()
            .filter(|dir| discover::resolve_executable(dir).as_deref() == Some(exe))
            .unwrap_or(exe)
    }
    pub fn choose(&mut self, target: PathBuf) -> Result<()> {
        let resolved = if target.is_file() {
            let parent = core::resolved_root(target.parent().context("Select the game folder")?)?;
            let name = target.file_name().context("Select the game folder")?;
            core::inside(&parent, Path::new(name))?
        } else {
            core::resolved_root(&target)?
        };
        let exe = discover::resolve_executable(&resolved)
            .context("No game found in that folder. Select the folder that holds the game.")?;
        let hint = Self::game_hint(&exe)
            .to_str()
            .context("Path encoding")?
            .to_owned();
        self.save_now("Game folder saved", |c| {
            c.meta.game_dir = hint;
            Ok(())
        })?;
        self.game = Some(exe);
        Ok(())
    }
    pub fn choose_cache_dir(&mut self, dir: PathBuf) -> Result<()> {
        let raw = dir.to_str().context("Path encoding")?.trim().to_owned();
        ensure!(
            !raw.contains(['"', '\'', '\r', '\n', '\0']),
            "Select a folder without quotes"
        );
        let path = Path::new(&raw);
        ensure!(path.is_absolute() && path.is_dir(), "Select an existing folder");
        self.save_now("Shader cache folder saved", |c| {
            c.meta.cache_dir = raw;
            Ok(())
        })
    }
    pub fn import_saves_from(&mut self, dir: PathBuf) -> Result<()> {
        ensure!(self.writable(), "Read only");
        let root = self.root.clone();
        let tid = saves::import_title_id(&self.title_id(), &dir)?;
        self.start("Importing saves", move |_| {
            Ok(Job::Imported(saves::import_saves(&root, &tid, &dir, true)?))
        })
    }
    fn refresh_saves(&mut self) {
        let tid = self.title_id();
        self.save_sources = saves::discover_save_sources(&self.root, &tid, &[]).unwrap_or_default();
        self.backups = saves::list_backups(&self.root, &tid).unwrap_or_default();
    }
    pub(crate) fn cache_dir(&self) -> PathBuf {
        frontier::resolved_cache_dir(&self.root, &self.cfg, self.local_app_data.as_deref())
    }
    fn finish_setup(&mut self) -> Result<()> {
        if !self.cfg.meta.setup_done {
            self.save_now("Setup complete", |c| {
                c.meta.setup_done = true;
                Ok(())
            })?;
        }
        if !self.smoke {
            let exes = preflight::runtime_exe_paths(&self.root);
            if let Err(e) = preflight::ensure_gpu_preference(&exes) {
                self.log(&format!("GPU preference: {e:#}"));
            }
            if let Err(e) = preflight::ensure_game_bar_registration(&exes) {
                self.log(&format!("Game Bar registration: {e:#}"));
            }
        }
        Ok(())
    }
    pub(crate) fn crash_fixes(&self) -> Vec<Fix> {
        self.crash
            .as_ref()
            .map(|d| launching::fixes(d, self.nvidia()))
            .unwrap_or_default()
    }
    fn crash_fix(&mut self, fix: Fix) -> Result<Action> {
        let root = self.root.clone();
        match fix {
            Fix::Heap => return self.activate(HEAP, 1, None),
            Fix::Skip(hashes) => {
                let merged = preflight::apply_skip_pipelines(&root, &hashes)?;
                self.reload_cfg();
                self.toast(
                    format!("{} shader pipeline(s) skipped next launch", merged.len()),
                    None,
                );
            }
            Fix::V3 => {
                preflight::apply_force_v3(&root)?;
                self.reload_cfg();
                self.toast("Next launch uses the x86-64-v3 build".into(), None);
            }
            Fix::ClearCache => return self.activate(CACHE_CLEAR, 1, None),
            Fix::Restore => {
                let last = store::list_snapshots(&root)?
                    .into_iter()
                    .next()
                    .context("No saved settings to restore yet")?;
                let id = store::restore(&root, &last.id, false)?;
                self.reload_cfg();
                self.toast(format!("Restored settings from {}", last.display_time), id);
            }
            Fix::Report => return self.activate(REPORT, 1, None),
            Fix::Dismiss => {
                self.crash = None;
                self.goto(Page::Home);
            }
        }
        Ok(Action::None)
    }
    pub(crate) fn banners(&self) -> Vec<Banner> {
        let mut out = vec![];
        if self.external {
            out.push(Banner {
                text: "lmb.toml changed outside the launcher".into(),
                buttons: vec![(EXT_RELOAD, "Reload"), (EXT_KEEP, "Keep mine")],
                alert: true,
            });
        }
        if let Some(reason) = &self.launch_error {
            out.push(Banner {
                text: format!("Could not start the game · {reason}"),
                buttons: vec![(LOGS, "Open logs"), (LAUNCH_DISMISS, "Dismiss")],
                alert: true,
            });
        }
        if let Some(reason) = &self.banner {
            out.push(Banner {
                text: reason.clone(),
                buttons: vec![],
                alert: true,
            });
        }
        if let Some(q) = &self.quarantine {
            out.push(Banner {
                text: format!(
                    "{} old shader file(s) moved to {}",
                    q.dxil_count,
                    q.quarantined_to.display()
                ),
                buttons: vec![(QUAR_RESTORE, "Restore shaders")],
                alert: false,
            });
        }
        if let Some(text) = &self.update_notice {
            out.push(Banner {
                text: text.clone(),
                buttons: vec![(UPDATE_DISMISS, "Dismiss")],
                alert: false,
            });
        }
        if let Some(m) = &self.migration {
            if m.tree_tess_carryover && self.cfg.graphics.tree_tessellation_enabled {
                out.push(Banner {
                    text: "Tree tessellation is on".into(),
                    buttons: vec![(TREE_FIX, "Reset tree_tessellation_enabled to Off")],
                    alert: false,
                });
            }
            if m.migrated {
                out.push(Banner {
                    text: format!(
                        "Settings moved to lmb.toml · {} kept",
                        m.migrated_keys.len()
                    ),
                    buttons: vec![(MIG_DISMISS, "Dismiss")],
                    alert: false,
                });
            }
        }
        if let Some(u) = &self.update {
            out.push(Banner {
                text: format!("{} {} available", core::brand::BUILD, core::brand::shown(&u.tag)),
                buttons: vec![if u.asset_url.is_some() {
                    (UPDATE_APPLY, "Update & preserve saves/lmb.toml")
                } else {
                    (UPDATE_OPEN, "Download release")
                }],
                alert: false,
            });
        }
        out
    }
    fn activate(&mut self, id: u32, dir: i32, fraction: Option<f32>) -> Result<Action> {
        use Page::*;
        let root = self.root.clone();
        if id != CONFIRM_CLEAN {
            self.cleanup.disarm();
        }
        if !(ROW..TITLE).contains(&id) && !self.external {
            self.flush()?;
        }
        if self.launch.is_some() && id != CANCEL {
            return Ok(Action::None);
        }
        match id {
            NAV..=25 => self.goto(PAGES[(id - NAV) as usize]),
            GAME if !self.writable() => bail!("Read only"),
            GAME => self.goto(Setup(1)),
            DEVELOPER => return Ok(Action::DeveloperMode),
            CORE_ISOLATION => return Ok(Action::CoreIsolation),
            POWER_SETTINGS => return Ok(Action::PowerSettings),
            PAGEFILE_SETTINGS => return Ok(Action::PagefileSettings),
            NEWS_TAB => self.home_tab = 0,
            HEALTH_TAB => self.home_tab = 1,
            CLEAN | CONFIRM_CLEAN => self.clean_old(id == CONFIRM_CLEAN)?,
            BROWSE => return Ok(Action::Pick),
            TITLE..RESTORE => {
                let dir = self
                    .titles
                    .get((id - TITLE) as usize)
                    .context("Game not found")?
                    .clone();
                self.choose(dir)?;
            }
            NEXT => match self.page {
                Setup(1) => {
                    ensure!(self.game.is_some(), "Choose your game folder first");
                    self.goto(Setup(2));
                }
                Setup(2) => {
                    if self.selected().is_none() {
                        self.preset(self.recommended())?
                    }
                    self.goto(Setup(3))
                }
                _ => {}
            },
            BACK if self.page == Setup(1) && !self.cfg.meta.setup_done => return Ok(Action::Quit),
            BACK => self.goto(match self.page {
                Setup(n) if n > 1 => Setup(n - 1),
                Shader | Saves | Snapshots | Versions | Overlay => Tools,
                _ => Home,
            }),
            multiplayer::FIELD..=multiplayer::DECLINE | multiplayer::MOD..=multiplayer::MOD_LAST => {
                return self.session_action(id);
            }
            PLAY | DONE => {
                ensure!(!self.busy(), "Wait for the current operation");
                if self.page == Setup(3) {
                    self.finish_setup()?;
                }
                if self.page == Setup(3) && self.first_steam {
                    if let Err(e) = self.tool() {
                        self.optional_failed(e)
                    } else {
                        self.after = Some(id);
                    }
                } else if id == DONE {
                    self.goto(Home)
                } else if self.game.is_none() && self.writable() {
                    self.goto(Setup(1))
                } else if let Some(reason) = &self.banner {
                    bail!("{reason}");
                } else {
                    self.commit_edits(false)?;
                    self.flush()?;
                    return Ok(Action::Play);
                }
            }
            CANCEL => {
                if let Some(l) = &mut self.launch {
                    l.canceled = true;
                    if let Err(e) = l.process.kill() {
                        self.log(&format!("Cancel: {e:#}"));
                    }
                    self.toast("Stopping the game…".into(), None);
                }
            }
            PRESET..=14 => self.preset((id - PRESET) as usize)?,
            ADV_TOGGLE => {
                self.advanced = !self.advanced;
                self.focus = ADV_TOGGLE;
            }
            WARP_FG_OFF => self.save_now("Frame generation off", |c| {
                frontier::apply_guardrail_fix(c, &frontier::GuardrailFixAction::DisableFg);
                Ok(())
            })?,
            WARP_BYPASS => self.save_now("Frame Warp bypass on", |c| {
                frontier::apply_guardrail_fix(
                    c,
                    &frontier::GuardrailFixAction::EnableFrameWarpWithFg,
                );
                Ok(())
            })?,
            EXT_RELOAD => {
                self.reload_cfg();
                self.toast("Reloaded lmb.toml".into(), None);
            }
            EXT_KEEP => {
                self.external = false;
                self.pending = None;
                self.stamp = file_stamp(&root);
                self.note = "Kept launcher settings".into();
                self.commit()?;
            }
            MIG_DISMISS => {
                if let Some(m) = &mut self.migration {
                    m.migrated = false;
                }
            }
            TREE_FIX => self.save_now("Tree tessellation off", |c| {
                c.graphics.tree_tessellation_enabled = false;
                Ok(())
            })?,
            QUAR_RESTORE => {
                let notice = self.quarantine.clone().context("Nothing to restore")?;
                migrate::restore_quarantined_shader_replace(&root, &notice.quarantined_to)?;
                self.quarantine = None;
                self.toast("Shader files restored".into(), None);
            }
            LAUNCH_DISMISS => self.launch_error = None,
            UPDATE_DISMISS => self.acknowledge_update()?,
            OLD_CACHE => {
                ensure!(self.writable(), "Read only");
                let old = self.old_cache().context("No old shader cache found")?;
                self.start("Deleting old shader cache", move |_| {
                    launch::ensure_idle(&root)?;
                    Ok(Job::OldCache(frontier::remove_old_cache(&old)?))
                })?;
            }
            UPDATE_OPEN => {
                let tag = self.update.as_ref().map(|u| u.tag.clone()).unwrap_or_default();
                return Ok(Action::Draft(if tag.is_empty() {
                    RELEASES.into()
                } else {
                    format!("{RELEASES}/tag/{tag}")
                }));
            }
            UPDATE_APPLY => {
                ensure!(self.writable(), "Read only");
                let info = self.update.clone().context("No update available")?;
                let entry = versions::merge("", vec![], vec![info])
                    .pop()
                    .context("No update package")?;
                // The banner button names the version, so it needs no second press.
                self.armed_version = Some(entry.version.clone());
                self.switch_version(entry)?;
            }
            GUARD..CRASH => {
                let (g, f) = (((id - GUARD) / 4) as usize, ((id - GUARD) % 4) as usize);
                let fix = self
                    .guardrails
                    .get(g)
                    .and_then(|r| r.fixes.get(f))
                    .context("Fix unavailable")?
                    .clone();
                self.save_now(&fix.label, |c| {
                    frontier::apply_guardrail_fix(c, &fix.action);
                    Ok(())
                })?;
            }
            CRASH..SAVE_SOURCE => {
                let fix = self
                    .crash_fixes()
                    .get((id - CRASH) as usize)
                    .context("Action unavailable")?
                    .clone();
                return self.crash_fix(fix);
            }
            SHADERS => self.goto(Shader),
            SAVES => {
                self.refresh_saves();
                self.goto(Saves)
            }
            HISTORY => {
                self.snapshots = store::list_snapshots(&root)?;
                self.goto(Snapshots)
            }
            VERSIONS => {
                self.list_versions();
                self.goto(Versions);
                self.fetch_releases();
            }
            MFG_GET if self.writable() => {
                self.start_mfg()?
            }
            VERSION_CHECK => self.fetch_releases(),
            PRERELEASES => self.toggle_prereleases()?,
            VERSION_PAGE => return Ok(Action::Draft(RELEASES.into())),
            VERSION.. => {
                let entry = self
                    .versions
                    .get(self.offset + (id - VERSION) as usize)
                    .context("Version not found")?
                    .clone();
                self.switch_version(entry)?;
            }
            OVERLAY_PAGE => self.goto(Overlay),
            CACHE_PICK if self.writable() => return Ok(Action::PickCache),
            CACHE_RESET if self.writable() => self.save_now("Shader cache reset to default", |c| {
                c.meta.cache_dir.clear();
                Ok(())
            })?,
            CACHE_OPEN => {
                let dir = self.cache_dir();
                fs::create_dir_all(&dir)
                    .with_context(|| format!("Cannot open {}", dir.display()))?;
                return Ok(Action::Open(dir));
            }
            CACHE_CLEAR => {
                ensure!(self.writable(), "Read only");
                let dir = self.cache_dir();
                self.start("Clearing shader cache", move |_| {
                    launch::ensure_idle(&root)?;
                    Ok(Job::Cache(frontier::clear_cache(&dir)?))
                })?;
            }
            SAVE_BACKUP => {
                ensure!(self.writable(), "Read only");
                let tid = self.title_id();
                self.start("Backing up saves", move |_| {
                    Ok(Job::Backup(saves::backup_saves(&root, &tid)?))
                })?;
            }
            SAVE_PICK if self.writable() => return Ok(Action::PickSave),
            SAVE_SOURCE..BACKUP => {
                let source = self
                    .save_sources
                    .get((id - SAVE_SOURCE) as usize)
                    .context("Save folder not found")?
                    .path
                    .clone();
                self.import_saves_from(source)?;
            }
            BACKUP..900 => {
                ensure!(self.writable(), "Read only");
                let dir = self
                    .backups
                    .get((id - BACKUP) as usize)
                    .context("Backup not found")?
                    .clone();
                let tid = self.title_id();
                self.start("Restoring saves", move |_| {
                    Ok(Job::Imported(saves::restore_backup(&root, &tid, &dir)?))
                })?;
            }
            LOGS => {
                let dir = core::inside(&root, Path::new("logs"))?;
                fs::create_dir_all(&dir)?;
                return Ok(Action::Open(dir));
            }
            LMB_FILE | OVERRIDES => {
                let path = core::inside(&root, Path::new("lmb.toml"))?;
                if !path.try_exists()? {
                    self.save_now("Created lmb.toml", |_| Ok(()))?;
                    if !path.try_exists()? {
                        store::save_lmb(&root, &self.cfg, "Created lmb.toml")?;
                        self.stamp = file_stamp(&root);
                    }
                }
                ensure!(
                    fs::symlink_metadata(&path)?.file_type().is_file(),
                    "Cannot open lmb.toml"
                );
                return Ok(Action::Open(path));
            }
            REPORT_REVEAL => {
                return Ok(Action::Reveal(
                    self.last_report.clone().context("Create a report first")?,
                ));
            }
            MORE => self.offset += PAGE_SIZE,
            PREV => self.offset = self.offset.saturating_sub(PAGE_SIZE),
            UNDO | RESTORE..GUARD => {
                ensure!(self.writable(), "Read only");
                let name = if id == UNDO {
                    self.undo.clone()
                } else {
                    self.snapshots
                        .get(self.offset + (id - RESTORE) as usize)
                        .map(|s| s.id.clone())
                }
                .context("Snapshot not found")?;
                let restored = store::restore(&root, &name, id == UNDO)?;
                self.reload_cfg();
                if id != UNDO {
                    self.snapshots = store::list_snapshots(&root)?;
                }
                self.toast("Settings restored".into(), restored)
            }
            ROW..TITLE => self.row_activate((id - ROW) as usize, dir, fraction)?,
            STEAM if self.page == Setup(3) => self.first_steam = !self.first_steam,
            CONSENT => self.close_steam = !self.close_steam,
            STEAM => self.tool()?,
            ACCOUNT => {
                if !self.steam.is_empty() {
                    self.account = (self.account + 1) % self.steam.len();
                    self.check_steam();
                }
            }
            INCLUDE_SAVE => self.include_save = !self.include_save,
            #[cfg(windows)]
            DESKTOP => {
                ensure!(self.writable(), "Read only");
                ensure!(
                    !self.smoke,
                    "Desktop shortcuts unavailable during smoke tests"
                );
                desktop::create(&root, &desktop::folder()?)?;
                self.toast("Desktop shortcut created".into(), None);
            }
            REPORT => {
                let include_save = std::mem::take(&mut self.include_save);
                let version = self.version.clone();
                let libraries = self.libraries.clone();
                self.start("Creating report", move |_| {
                    let canaries = report::runtime_canaries(&root, &libraries);
                    Ok(Job::Report(report::build(report::ReportPlan {
                        root: &root,
                        include_save,
                        version: &version,
                        canaries: &canaries.iter().map(String::as_str).collect::<Vec<_>>(),
                    })?))
                })?;
            }
            #[cfg(windows)]
            HEAP => {
                ensure!(self.writable(), "Read only");
                let mut r = self.heap.clone().context("No NVIDIA profile")?;
                self.start("Updating NVIDIA profile", move |_| {
                    let retry = r.state != nv_heap::State::Offer;
                    r.fix_once(&root, &nv_heap::profile_dir()?, retry)?;
                    Ok(Job::Heap(r))
                })?
            }
            #[cfg(not(windows))]
            HEAP => bail!("NVIDIA profile tools need Windows"),
            _ => {}
        }
        Ok(Action::None)
    }
    fn tool(&mut self) -> Result<()> {
        ensure!(self.writable(), "Read only");
        let (steam, account) = self
            .steam
            .get(self.account)
            .context("No Steam account found. Sign into Steam once and restart the launcher.")?
            .clone();
        let exe = core::current_launcher_exe(&self.root);
        let art = core::art::search_dirs(
            &self.root,
            self.game.as_ref().and_then(|g| g.parent()),
            Some(&self.art),
        );
        let smoke = self.smoke;
        let consent = std::mem::take(&mut self.close_steam);
        self.start("Adding Steam shortcut", move |_| {
            ensure!(exe.is_file(), "Cannot locate launcher executable");
            let plan = steam::Install {
                steam: &steam,
                account,
                exe: &exe,
                art: &art,
                proton: false,
            };
            if smoke {
                steam::smoke_install(plan)?;
            } else {
                steam::apply_with_consent(plan, consent)?;
            }
            Ok(Job::Steam)
        })
    }
    pub fn publish(&mut self, h: &HitMap, mask: u32) {
        self.displayed = self.packet.stamp();
        self.hits.copy_display(h);
        self.mask = mask;
    }
    pub fn soft_publish(&mut self) {
        self.displayed = self.packet.stamp();
        self.hits.copy_display(self.packet.hits());
        self.mask = self.packet.slot_mask();
    }
    pub fn busy(&self) -> bool {
        self.task.is_some()
    }
    pub fn polling(&self) -> bool {
        self.busy()
            || self.multi.working()
            || self.probe.is_some()
            || self.pending.is_some()
            || self.health_job.is_some()
            || self.update_job.is_some()
            || self.releases_job.is_some()
            || self.launch.is_some()
            || self.cleanup.pending()
            || self.cleanup.armed()
    }
    pub fn clear_pointer(&mut self, leave: bool) {
        if leave {
            self.pointer = None;
            if self.hover == Some(self.focus) {
                self.focus = 0;
            }
            self.hover = None
        } else {
            self.down = None
        }
    }
    pub fn prepare_close(&mut self) {
        if let Err(e) = self.commit_edits(false).and_then(|_| self.flush()) {
            self.log(&format!("Close: unsaved changes dropped: {e:#}"));
        }
        self.commit_session_field();
        self.multi.host = None;
        self.closing();
    }
    pub fn preflight(&mut self) -> Result<()> {
        self.commit_edits(false)?;
        self.flush()?;
        ensure!(self.launch.is_none(), "The game is already starting");
        if let Some(reason) = &self.banner {
            bail!("{reason}")
        }
        if let Err(e) = launch::preflight(&self.root, &self.hw) {
            let reason = format!("{e:#}");
            if reason.contains("Select target executable") {
                self.game = None;
                self.goto(Page::Setup(1));
            } else if reason.contains("conflict") {
                self.goto(Page::Graphics);
            } else if reason.contains("Refresh") || reason.contains("display rate") {
                self.goto(Page::Display)
            }
            return Err(e);
        }
        let progress = self.root.join("logs/prewarm-progress.json");
        if progress.is_file() {
            fs::remove_file(&progress).context("Cannot reset launch progress")?;
        }
        Ok(())
    }
    pub(crate) fn wheel(&mut self, notches: f32) {
        if self.page.list() {
            self.scroll = (self.scroll - notches * 132.).clamp(0., self.scroll_max);
        } else if matches!(self.page, Page::Snapshots | Page::Versions) {
            let len = if self.page == Page::Versions {
                self.versions.len()
            } else {
                self.snapshots.len()
            };
            if notches < 0. && self.offset + PAGE_SIZE < len {
                self.offset += PAGE_SIZE;
            } else if notches > 0. {
                self.offset = self.offset.saturating_sub(PAGE_SIZE);
            }
        }
    }
    fn list_step(&mut self, key: u32) -> bool {
        if !self.page.list() {
            return false;
        }
        let ids: Vec<u32> = self
            .items()
            .iter()
            .filter_map(|item| match item {
                Item::Row(i) => Some(ROW + *i as u32),
                Item::Head(Section::Advanced) => Some(ADV_TOGGLE),
                Item::Warp => Some(WARP_FG_OFF),
                Item::Head(_) => None,
            })
            .collect();
        let Some(at) = ids
            .iter()
            .position(|id| *id == self.focus || (self.focus == WARP_BYPASS && *id == WARP_FG_OFF))
        else {
            return false;
        };
        let next = if key == 38 {
            at.checked_sub(1)
        } else {
            Some(at + 1).filter(|n| *n < ids.len())
        };
        match next {
            Some(n) => {
                self.focus = ids[n];
                self.reveal = true;
                true
            }
            None => false,
        }
    }
    pub fn input(&mut self, input: Input) -> Result<Action> {
        if let Input::Wheel(notches) = input {
            self.wheel(notches);
            return Ok(Action::None);
        }
        if let Input::Move(x, y) | Input::Down(x, y) | Input::Up(x, y) = input {
            let prev = self.pointer.replace((x, y));
            if matches!(input, Input::Move(..))
                && (prev == Some((x, y)) || (prev.is_none() && self.mode != InputMode::Pointer))
            {
                return Ok(Action::None);
            }
        }
        let mode = match input {
            Input::Move(..) | Input::Down(..) | Input::Up(..) => InputMode::Pointer,
            Input::Pad(_) => InputMode::Gamepad,
            _ => InputMode::Keyboard,
        };
        if mode != self.mode {
            self.reset_focus();
            self.hover = None;
            self.mode = mode;
        }
        let hit = |x, y| self.hits.test(x, y, self.displayed, self.mask);
        if let Input::Down(x, y) | Input::Up(x, y) = input {
            self.hover = hit(x, y).map(|h| h.node);
        }
        let typing_id = self.typing.as_ref().map(|(i, _)| ROW + *i as u32);
        let key = match input {
            Input::Wheel(_) => return Ok(Action::None),
            Input::Move(x, y) => {
                self.hover = hit(x, y).map(|h| h.node);
                if let Some(h) = hit(x, y) {
                    self.focus = h.node;
                }
                return Ok(Action::None);
            }
            Input::Down(x, y) => {
                self.down = hit(x, y).map(|h| (h.node, h.part));
                return Ok(Action::None);
            }
            Input::Up(x, y) => {
                let h = hit(x, y);
                let pressed = h.filter(|h| Some((h.node, h.part)) == self.down.take());
                let open = self.multi.typing.map(|i| multiplayer::FIELD + i as u32);
                if open.is_some() && pressed.map(|h| h.node) != open {
                    self.commit_session_field();
                }
                if typing_id.is_some() && pressed.is_none_or(|h| Some(h.node) != typing_id) {
                    self.commit_edits(false)?;
                }
                let Some(h) = pressed else {
                    return Ok(Action::None);
                };
                self.focus = h.node;
                if h.part == Part::Label {
                    return Ok(Action::None);
                }
                if Some(h.node) == typing_id {
                    if h.part == Part::Value {
                        return Ok(Action::None);
                    }
                    return self.input(Input::Key(if h.part == Part::StepLeft { 37 } else { 39 }));
                }
                return self.activate(
                    h.node,
                    if h.part == Part::StepLeft { -1 } else { 1 },
                    (h.part == Part::SliderTrack)
                        .then(|| ((x - h.rect.x) / h.rect.w).clamp(0., 1.)),
                );
            }
            Input::Search => return Ok(Action::None),
            Input::Char(c) => {
                if self.multi.typing.is_some() {
                    self.multi.push(c);
                    return Ok(Action::None);
                }
                if let Some((i, s)) = &mut self.typing {
                    let digits = matches!(ROWS[*i].kind, Kind::FrameRate);
                    if digits {
                        if c.is_ascii_digit() && s.len() < 4 {
                            s.push(c)
                        }
                    } else if (c.is_ascii_alphanumeric() || matches!(c, ',' | ' '))
                        && s.len() < 256
                    {
                        s.push(c);
                    }
                }
                return Ok(Action::None);
            }
            Input::Pad(b) => match b {
                1 => 38,
                2 => 40,
                4 => 37,
                8 => 39,
                4096 => 13,
                8192 if self.page == Page::Home
                    || (self.page == Page::Setup(1) && !self.cfg.meta.setup_done) =>
                {
                    self.toast("Press Esc to quit".into(), None);
                    return Ok(Action::None);
                }
                8192 => 27,
                256 | 512 => {
                    if self.launch.is_none()
                        && let Some(i) = self.page.tab()
                    {
                        if !self.external {
                            self.flush()?;
                        }
                        let step = if b == 256 { PAGES.len() - 1 } else { 1 };
                        self.goto(PAGES[(i + step) % PAGES.len()]);
                    }
                    return Ok(Action::None);
                }
                _ => 0,
            },
            Input::Key(k) => k,
        };
        if self.session_key(key) {
            return Ok(Action::None);
        }
        if let Some((i, s)) = &mut self.typing {
            match key {
                8 => {
                    s.pop();
                }
                27 => self.typing = None,
                37 | 39 if matches!(ROWS[*i].kind, Kind::FrameRate) => {
                    let start = s
                        .parse::<i32>()
                        .ok()
                        .filter(|n| *n > 0)
                        .unwrap_or(self.cfg.display.frame_rate.max(60) as i32);
                    *s = (start + if key == 37 { -5 } else { 5 })
                        .clamp(1, 1000)
                        .to_string()
                }
                13 => self.commit_edits(true)?,
                _ => {}
            }
            return Ok(Action::None);
        }
        self.hover = None;
        if key == 27 {
            return match self.page {
                Page::Home => Ok(Action::Quit),
                Page::Launching => Ok(Action::None),
                Page::Crash => self.crash_fix(Fix::Dismiss),
                _ => self.activate(BACK, 1, None),
            };
        }
        let mut ids: Vec<_> = self
            .hits
            .iter()
            .filter(|h| h.slot & self.mask != 0)
            .map(|h| h.node)
            .collect();
        ids.dedup();
        if ids.is_empty() {
            return Ok(Action::None);
        }
        let i = ids.iter().position(|v| *v == self.focus);
        if i.is_some()
            && (key == 13 || matches!(key, 37 | 39) && (ROW..TITLE).contains(&self.focus))
        {
            return self.activate(self.focus, if key == 37 { -1 } else { 1 }, None);
        }
        if matches!(key, 38 | 40) && self.list_step(key) {
            return Ok(Action::None);
        }
        if matches!(key, 9 | 37..=40) {
            let step = if matches!(key, 37 | 38) {
                ids.len() - 1
            } else {
                1
            };
            self.focus = ids[i.map_or(0, |i| (i + step) % ids.len())];
            self.reveal = true;
        }
        Ok(Action::None)
    }
}

impl AppState {
    pub fn software(&self) -> Image {
        larp_ui::raster::render(
            &self.packet,
            &self.backdrop,
            self.text.as_ref().unwrap().atlas().pixels(),
            larp_ui::text::ATLAS_SIZE,
            Default::default(),
        )
    }
}
