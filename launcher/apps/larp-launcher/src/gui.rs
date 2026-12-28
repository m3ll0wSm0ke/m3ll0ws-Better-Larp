#![cfg_attr(not(windows), allow(dead_code))]
use anyhow::{Context, Result, bail, ensure};
use larp_launcher::{
    self as core, achievements, discover, frontier, large_pages, launch, mfg_unlocker, migrate,
    mods, nv_heap, pagefile, preflight, preset_library, report, saves, steam_shortcut as steam,
    store, updater, versions,
};
use larp_settings::{
    legacy,
    lmb_config::LmbConfig,
};
use larp_settings_core::{
    pipeline::EffectivePipeline,
    presets::{self, BUILTIN_PRESETS, Preset},
    registry::{SearchHit, SurfaceFilter, search_settings},
    toml::LmbDoc,
};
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
/// LT and RT among a pad's button bits: two XInput leaves free.
pub(crate) const TRIGGER_LEFT: u16 = 0x0400;
pub(crate) const TRIGGER_RIGHT: u16 = 0x0800;

mod achievements_view;
mod beer_rr;
mod chrome;
mod front;
pub(crate) mod holiday;
pub(crate) mod music;
pub(crate) mod bench_tab;
#[cfg(windows)]
mod desktop;
mod launching;
mod legacy_cache;
mod lettering;
mod multiplayer;
mod mod_updates;
pub(crate) mod characters_view;
mod mods_view;
// Larp More Better 0.9's Native Setup page and its worker, drawn with our palette.
mod native_kit;
mod native_setup_backend;
pub(crate) mod native_setup_view;
mod paint;
mod options;
mod rows;
pub(crate) mod scenery;
pub mod smoke;
mod steer;
#[cfg(test)]
mod tests;
use achievements_view::AchievementFilter;
pub(crate) use launching::GameProcess;
use launching::{Fix, Launch, Outcome};
use mods_view::ModFilter;
pub(crate) use native_setup_view::{
    CapabilityBadge, NATIVE_SETUP_BROWSE_SOURCE, NATIVE_SETUP_MOVE_INSTALL, NativeSetupViewState,
    SetupUiAction,
};
use rows::{Kind, ROWS, Section};

/// The pages the ids from `NAV` open. The top bar shows some of them (`chrome::TOP`), the list in Settings others.
const PAGES: [Page; 10] = [
    Page::Home,
    Page::Graphics,
    Page::Display,
    Page::Controls,
    Page::Overlay,
    Page::Experimental,
    Page::PreLaunch,
    Page::Mods,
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
const RAW_TOGGLE: u32 = 57;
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
// m3ll0w's Better Larp: the Versions page and the Home tabs (5000 on, clear of upstream's ids).
const VERSIONS: u32 = 5000;
const VERSION_CHECK: u32 = 5001;
const VERSION_PAGE: u32 = 5002;
const MFG_GET: u32 = 5003;
const PRERELEASES: u32 = 5004;
const NEWS_TAB: u32 = 5005;
const HEALTH_TAB: u32 = 5006;
const CORE_ISOLATION: u32 = 2053;
const VERSION: u32 = 5100; // one per listed version
const HOME_MODS_PILL: u32 = 84;
const MOD_VISE_INSTALL: u32 = 85;
const MOD_VISE_ROLLBACK: u32 = 86;
const MOD_VISE_MASTER: u32 = 87;
const MOD_VISE_MENU: u32 = 88;
const MOD_VISE_ZIP: u32 = 89;
const MOD_ADD: u32 = 90;
const MOD_OPEN_ROOT: u32 = 91;
const MOD_CLEAN_LAUNCH: u32 = 92;
const MOD_FILTER_BASE: u32 = 93;
const ROW: u32 = 100;
const TITLE: u32 = 300;
const RESTORE: u32 = 500;
const PAGE_SIZE: usize = 7;
const GUARD: u32 = 600;
const CRASH: u32 = 700;
const SAVE_SOURCE: u32 = 800;
const BACKUP: u32 = 850;
const MOD_ITEM_BASE: u32 = 1000;
const MOD_CONFLICT_FIX: u32 = 1800;
const MOD_DIR_SCRIPTS: u32 = 1900;
const MOD_DIR_PLUGINS: u32 = 1901;
const MOD_DIR_STREAM: u32 = 1902;
const MOD_DIR_ROOT: u32 = 1903;
const HOME_ACHIEVEMENTS_PILL: u32 = 2000;
const TOOLS_ACHIEVEMENTS: u32 = 2001;
const ACH_FILTER_BASE: u32 = 2010;
const ACH_SET_ENABLED: u32 = 2020;
const ACH_SET_TOASTS: u32 = 2021;
const ACH_SET_SOUND: u32 = 2022;
const ACH_SET_VOLUME: u32 = 2023;
const ACH_SET_POSITION: u32 = 2024;
const ACH_SET_HIDE_SECRETS: u32 = 2025;
const ACH_SET_PROGRESS_TOASTS: u32 = 2026;
const ACH_IMPORT: u32 = 2030;
const ACH_RESET: u32 = 2031;
const UPDATE_CHECK: u32 = 2040;
const UPDATE_LATER: u32 = 2041;
const UPDATE_SKIP: u32 = 2042;
const UPDATE_ROLLBACK: u32 = 2043;
const SETTINGS_SEARCH: u32 = 2044;
const SETTINGS_SEARCH_CLEAR: u32 = 2045;
const PRESET_IMPORT: u32 = 2046;
const PRESET_EXPORT: u32 = 2047;
const ALLOW_CUSTOM_EXE: u32 = 2048;
const CACHE_PORTABLE: u32 = 2049;
const LARGE_PAGES: u32 = 2052;
const POWER_SETTINGS: u32 = 2054;
const BEER_RR: u32 = 2055;
const PAGEFILE: u32 = 2056;
const PAGEFILE_SETTINGS: u32 = 2057;
const MFG_INSTALL: u32 = 2058;
const MFG_REMOVE: u32 = 2059;
const HEALTH_ROW: u32 = 2060;
const MFG_DOWNLOAD: u32 = 2080;
const OPEN_NATIVE_SETUP: u32 = 2083;
const ACH_ITEM_BASE: u32 = 2100;
const TOP_PRESETS: u32 = 5300;
const TOP_SETTINGS: u32 = 5301;
const TOP_ACHIEVEMENTS: u32 = 5302;
const TOP_VERSIONS: u32 = 5303;
const TOP_HEALTH: u32 = 5304;
const TOP_SEARCH: u32 = 5305;
const HOME_CHANGE: u32 = 5306;
const HOME_SESSION: u32 = 5307;
const HOME_PRESET: u32 = 5308;
const PRESET_USE: u32 = 5309;
const PRESET_CUSTOM: u32 = 5310;
const PRESET_COMPARE: u32 = 5311;
const RAYS_UNDO: u32 = 5312;
const SLIDE_PAUSE: u32 = 5313;
const SLIDE_NEXT: u32 = 5314;
const RAW_PAGE: u32 = 5315;
const PAGE_RESET: u32 = 5316;
const LOOK_TINT: u32 = 5317;
const LOOK_SHOW: u32 = 5318;
const LOOK_SECONDS: u32 = 5319;
const LOOK_DRIFT: u32 = 5320;
const LOOK_FOLDER: u32 = 5321;
const LOOK_TIPS: u32 = 5322;
const LOOK_PAGE: u32 = 5323;
const BANNER_NEXT: u32 = 5324;
const TOP_CHARACTERS: u32 = 5330;
const CHAR_UPLOAD: u32 = 5331;
const CHAR_DELETE: u32 = 5340; // one per character
const CHAR_BRING: u32 = 5040; // one per character
const CHAR_SHOW: u32 = 4900; // one per character
const HOME_MUSIC: u32 = 5325;
const HOME_SHUFFLE: u32 = 5326;
// The Benchmark tab: 970 to 977 (clear of the Characters page's 5330 and up, from am-not-a-dog's branch).
const TOP_BENCHMARK: u32 = 970;
const BENCH_DRIVE: u32 = 971;
const BENCH_FULL: u32 = 972;
const BENCH_START: u32 = 973;
const BENCH_STOP: u32 = 974;
const BENCH_SEND: u32 = 975;
const BENCH_COPY: u32 = 976;
const BENCH_DONT: u32 = 977;
const PRESET_LIST: u32 = 5400; // one per preset
const VERSION_LIST: u32 = 5200; // one per listed version, to look at; `VERSION` installs it
const ROW_RESET: u32 = 5500; // one per setting
const SEGMENT: u32 = 6000; // eight per setting: its choices side by side
const SEGMENT_LOOK: u32 = 8000; // the same for the launcher's own look
const SEGMENT_END: u32 = 9000;
/// Springs that belong to the frame and to a button's glass.
const TAB_X: u32 = 930;
const TAB_WIDTH: u32 = 931;
const GLASS_PRESS: u32 = 100_000;
const GLASS_GLOW: u32 = 200_000;
const CHOICE: u32 = 2700;
const TEMPLATE: u32 = 3000;
use core::brand::RELEASES;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Page {
    Setup(u8),
    Home,
    Graphics,
    Display,
    Controls,
    Mods,
    Characters,
    Tools,
    Achievements,
    Shader,
    Saves,
    Snapshots,
    Versions,
    Overlay,
    Multiplayer,
    Benchmark,
    Experimental,
    PreLaunch,
    Launching,
    Crash,
    Presets,
    Health,
    Look,
    /// Native Setup: the converted game, its shaders and texture packs (Larp More Better 0.9).
    NativeSetup,
}
impl Page {
    /// Which tab of the top bar is lit.
    fn top(self) -> Option<usize> {
        let of = if self.settings() { Self::Graphics } else { self };
        chrome::TOP.iter().position(|(_, _, page)| *page == of)
    }
    fn settings(self) -> bool {
        self.list() || self == Self::Look
    }
    fn is_tools(self) -> bool {
        matches!(self, Self::Tools | Self::Shader | Self::Saves | Self::Snapshots)
    }
    fn section(self) -> Option<Section> {
        Some(match self {
            Self::Graphics => Section::Core,
            Self::Display => Section::Display,
            Self::Controls => Section::Controls,
            Self::Overlay => Section::Overlay,
            Self::Experimental => Section::Advanced,
            Self::PreLaunch => Section::PreLaunch,
            _ => return None,
        })
    }
    fn list(self) -> bool {
        self.section().is_some()
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Item {
    Head(Section),
    Row(usize),
    Preset(usize),
    Choice(usize, usize),
    Group(&'static str),
    Guard(usize),
    MfgUnlocker,
}
#[derive(Debug, PartialEq)]
pub enum Action {
    None,
    Play,
    /// The Benchmark tab's Start: a run of this test.
    Benchmark(core::benchmark::Choice),
    Pick,
    PickCache,
    PickSave,
    PickModFiles,
    PickViseZip,
    PickPresetImport,
    PickCharacter,
    PickMfgUnlocker,
    PickNativeSource,
    PickNativeInstall,
    Reveal(PathBuf),
    Open(PathBuf),
    Draft(String),
    Copy(String),
    DeveloperMode,
    CoreIsolation,
    PagefileSettings,
    PowerSettings,
    Hide,
    Restore,
    Restart(PathBuf),
    Quit,
}
#[derive(Clone, Debug)]
pub enum Input {
    Move(f32, f32),
    Down(f32, f32),
    Up(f32, f32),
    Wheel(f32),
    Key(u32),
    Char(char),
    /// Ctrl+A: the whole text of the open field.
    SelectAll,
    Search,
    Pad(u16),
    DropFiles(Vec<PathBuf>),
}
#[derive(Clone, Debug, PartialEq, Eq)]
enum LargePageNotice {
    EnabledNeedsSignOut,
    GrantedRebootAndRunAsAdmin,
    Canceled,
    Error(String),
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
    Heap(nv_heap::Record, Option<String>),
    LargePages(Result<large_pages::EnableOutcome, String>),
    Pagefile(Result<pagefile::FixOutcome, String>),
    /// The report, and the version id the install now holds (or will once the launcher closes).
    Updated(updater::UpdateApplyReport, String),
    Cache(u64),
    CacheMoved { dst: PathBuf, bytes: u64 },
    OldCache(u64),
    Imported(saves::ImportResult),
    Backup(Option<PathBuf>),
    /// It could not be fetched now, and why.
    MfgNotYet(String),
    MfgUnlocker,
    Dlss5,
    ViseInstalled(mods::ViseInstallResult),
    ViseChecked(mods::ViseReleaseInfo),
    ViseRolledBack(String),
    ModUpdatesChecked(mods::updates::Book, Vec<(String, Result<mods::updates::Latest, String>)>),
    ModsAllUpdated(mods::updates::Book, mods::updates::AllDone),
    ModUpdated(mods::updates::Book, String, mods::updates::Done),
    ModRolledBack(mods::updates::Book, String, Option<String>),
    ModsImported(mods::ImportSummary),
    MfgDownloaded(mfg_unlocker::DownloadedUnlocker),
    AchievementsImported(achievements::ImportResult),
    CharacterMade(larp_launcher::characters::Report),
    /// Native Setup copied the launcher to a new install folder: restart from there.
    InstallMoved(PathBuf),
}
struct Task {
    worker: std::thread::JoinHandle<Result<Job>>,
    label: &'static str,
    progress: Arc<AtomicUsize>,
    update_progress: Option<Arc<std::sync::Mutex<updater::UpdateProgress>>>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum UpdateCheckState {
    #[default]
    Idle,
    Checking,
    UpToDate(String),
    Available(String),
    Skipped(String),
    Failed(String),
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
    settings: LmbDoc,
    settings_fingerprint: String,
    pipeline: EffectivePipeline,
    presets: Vec<Preset>,
    preset_open: bool,
    open_choice: Option<usize>,
    preset_notice: Option<String>,
    game_running: bool,
    next_game_probe: Instant,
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
    /// The installed release's changes (CHANGELOG.txt), for What's new.
    changes: Option<core::changelog::Changes>,
    health_job: Option<std::thread::JoinHandle<Result<preflight::HealthReport>>>,
    carry_job: Option<frontier::CarryJob>,
    update: Option<updater::ReleaseInfo>,
    update_job: Option<std::thread::JoinHandle<Result<updater::UpdateStatus>>>,
    versions: Vec<versions::Entry>,
    releases: Vec<updater::ReleaseInfo>,
    releases_job: Option<std::thread::JoinHandle<Result<Vec<updater::ReleaseInfo>>>>,
    releases_status: &'static str,
    armed_version: Option<String>,
    update_check_state: UpdateCheckState,
    update_check_manual: bool,
    update_dismissed: bool,
    rollback: Option<updater::RollbackInfo>,
    http: Http,
    page: Page,
    focus: u32,
    /// The column up and down keep to: the focus it holds for, and its x.
    lane: Option<(u32, f32)>,
    /// Where the focus was on each page the shoulder buttons left.
    left_at: Vec<(Page, u32)>,
    down: Option<(u32, Part)>,
    /// The slider in hand (a setting's or the glass).
    drag: Option<options::Drag>,
    hover: Option<u32>,
    pointer: Option<(f32, f32)>,
    /// Where the pointer left the window: the light goes out there.
    pointer_left: Option<(f32, f32)>,
    mode: InputMode,
    scroll: f32,
    scroll_max: f32,
    raw_tweaks: bool,
    reveal: bool,
    typing: Option<(usize, String)>,
    settings_search: String,
    search_focused: bool,
    cache_bytes: u64,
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
    large_pages: large_pages::LargePageStatus,
    large_pages_note: Option<LargePageNotice>,
    probe: Option<std::thread::JoinHandle<Result<HeapReading>>>,
    native_setup: NativeSetupViewState,
    native_backend: Option<native_setup_backend::NativeSetupBackend>,
    native_shader_mode: Option<core::native_setup::ShaderMode>,
    native_setup_actions: Vec<SetupUiAction>,
    snapshots: Vec<store::SnapshotInfo>,
    save_sources: Vec<saves::SaveSource>,
    backups: Vec<PathBuf>,
    last_report: Option<PathBuf>,
    mod_inv: mods::ModInventory,
    mod_filter: ModFilter,
    mod_selected: usize,
    characters: Vec<larp_launcher::characters::Character>,
    blender: Option<larp_launcher::characters::Blender>,
    character_report: Option<larp_launcher::characters::Report>,
    /// The character that is looked at, instead of "What works".
    figure: Option<characters_view::Figure>,
    /// What of it this frame shows; the window draws it (`crate::figure`).
    pub(crate) figure_shown: Option<characters_view::Shown>,
    character_delete_arm: Option<(String, Instant)>,
    mod_delete_arm: Option<(String, Instant)>,
    vise_latest: Option<mods::ViseReleaseInfo>,
    mod_upd: mod_updates::ModUpdates,
    achievements: achievements::AchievementsSnapshot,
    ach_filter: AchievementFilter,
    ach_selected: usize,
    ach_reset_arm: Option<Instant>,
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
    pub home_bg: bool,
    /// The slideshow behind everything, what of it this frame shows, and the glass over it.
    pub(crate) slides: scenery::Slides,
    pub(crate) scene: scenery::Scene,
    /// The window draws the picture on the card; else the interface has it as one ready image.
    pub(crate) on_card: bool,
    /// Drawn by the processor's stand-in for a card, or Windows' transparency is off, or battery saver is on, or
    /// the glass took too long here: less of it.
    pub(crate) weak_card: bool,
    pub(crate) plain_windows: bool,
    pub(crate) saving_power: bool,
    pub(crate) slow_glass: bool,
    pub(crate) in_front: bool,
    /// The window is on screen (not minimized), in front or not.
    pub(crate) shown: bool,
    /// The preset shown on the right of its page, better ray tracing as chosen for it, and its list of differences.
    preset_shown: Option<usize>,
    preset_rays: Option<bool>,
    preset_compare: bool,
    /// Which of the lines on Home is shown.
    banner_at: usize,
    /// The version shown on the right of its page.
    version_shown: usize,
    last_session: options::LastSession,
    /// The tooltip: what it is for and since when, whether it is open, closed by a press, or due soon.
    tip: (u32, f64),
    tip_open: bool,
    tip_closed: bool,
    pub(crate) tip_due: bool,
    /// The smoke run shows tooltips without a wait.
    tip_now: bool,
    /// The lit row's empty middle: its id, from, to.
    row_free: Option<(u32, f32, f32)>,
    /// Which settings are not as their preset or default has them, for the settings with this fingerprint.
    changed: (String, Vec<bool>),
    sources: Option<Option<image::DynamicImage>>,
    custom_art: bool,
    pub live_resize: bool,
    resampled: bool,
    springs: std::collections::HashMap<u32, Spring>,
    pub animate: bool,
    pub os_reduce: bool,
    /// Snow, lights and New Year's fireworks by the date (holiday.rs); whether they move, for the next frame.
    pub(crate) holiday: holiday::Holiday,
    pub holiday_live: bool,
    /// The music on Home (music.rs).
    pub(crate) music: music::Music,
    /// The Benchmark tab: its choice, a running test, the last results.
    pub(crate) bench: bench_tab::Bench,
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
        let last_session = options::LastSession::read(&root);
        let slides = match std::env::var_os("LARP_SMOKE_SLIDES").filter(|_| smoke) {
            Some(other) => scenery::slide_files(Path::new(&other)),
            None => scenery::slide_files(&root),
        };
        let last_slide = fs::read_to_string(root.join(scenery::LAST)).ok();
        // A native install not set up yet has no game to verify: Native Setup opens instead of a read-only banner.
        let native_install = discover::launch_target(&root) == discover::LaunchTarget::NativeDirect;
        #[cfg(windows)]
        let (verified, probe) = match nv_heap::open(&root) {
            Ok((release, probe)) => (Ok(Some(release)), probe),
            Err(_) if native_install => (Ok(None), None),
            Err(e) => (Err(e), None),
        };
        #[cfg(not(windows))]
        let verified = match discover::verify(&root) {
            Ok(release) => Ok(Some(release)),
            Err(_) if native_install => Ok(None),
            Err(e) => Err(e),
        };
        let (release, banner) = match verified {
            Ok(r) => (r, None),
            Err(e) => (None, Some(format!("Read only · {e:#}"))),
        };
        let version = release
            .as_ref()
            .map(|r| r.version.clone())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| updater::installed_version(&root));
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
        let rollback = updater::available_rollback(&root);
        let presets = preset_library::discover(&root);
        let cfg = LmbConfig::default();
        let pipeline = frontier::effective_pipeline(&root, &cfg, &hw);
        let native_setup = NativeSetupViewState::new(Some(root.to_path_buf()));
        let native_backend =
            (native_install || discover::has_native_setup_payload(&root)).then(Default::default);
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
            cfg,
            settings: LmbDoc::new(),
            settings_fingerprint: String::new(),
            pipeline,
            presets,
            preset_open: false,
            open_choice: None,
            preset_notice: None,
            game_running: false,
            next_game_probe: Instant::now(),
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
            changes,
            health_job: None,
            carry_job: None,
            update: None,
            update_job: None,
            versions: vec![],
            releases: vec![],
            releases_job: None,
            releases_status: "",
            armed_version: None,
            update_check_state: UpdateCheckState::Idle,
            update_check_manual: false,
            update_dismissed: false,
            rollback,
            http,
            page: Page::Home,
            focus: PLAY,
            lane: None,
            left_at: vec![],
            down: None,
            drag: None,
            hover: None,
            pointer: None,
            pointer_left: None,
            mode: InputMode::Pointer,
            scroll: 0.,
            scroll_max: 0.,
            raw_tweaks: false,
            reveal: false,
            typing: None,
            settings_search: String::new(),
            search_focused: false,
            cache_bytes: 0,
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
            large_pages: large_pages::detect_status(),
            large_pages_note: None,
            probe: None,
            native_setup,
            native_backend,
            native_shader_mode: None,
            native_setup_actions: Vec::new(),
            snapshots: vec![],
            save_sources: vec![],
            backups: vec![],
            last_report: None,
            mod_inv: mods::ModInventory::default(),
            mod_filter: ModFilter::All,
            mod_selected: 0,
            mod_delete_arm: None,
            characters: vec![],
            blender: None,
            character_report: None,
            figure: None,
            figure_shown: None,
            character_delete_arm: None,
            vise_latest: None,
            mod_upd: Default::default(),
            achievements: achievements::AchievementsSnapshot::default(),
            ach_filter: AchievementFilter::All,
            ach_selected: 0,
            ach_reset_arm: None,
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
            home_bg: false,
            slides: scenery::Slides::new(slides, last_slide.as_deref(), unix_now() as u64 ^ std::process::id() as u64, scenery::before_first),
            scene: Default::default(),
            on_card: false,
            weak_card: false,
            plain_windows: false,
            saving_power: false,
            slow_glass: false,
            in_front: true,
            shown: true,
            preset_shown: None,
            preset_rays: None,
            preset_compare: false,
            banner_at: 0,
            version_shown: 0,
            last_session,
            tip: (0, 0.),
            tip_open: false,
            tip_closed: false,
            tip_due: false,
            tip_now: false,
            row_free: None,
            changed: Default::default(),
            sources: None,
            custom_art: false,
            live_resize: false,
            resampled: true,
            springs: Default::default(),
            animate: false,
            holiday: Default::default(),
            holiday_live: false,
            music: Default::default(),
            bench: Default::default(),
            os_reduce: false,
        };
        // The New Year whose show was seen: per Windows user, so an update or a second copy never plays it again.
        s.holiday.seen_file = if cfg!(test) { Some(s.root.join("new-year.txt")) } else { larp_launcher::state_dir().ok().map(|d| d.join("new-year.txt")) };
        let state = if cfg!(test) { Some(s.root.clone()) } else { larp_launcher::state_dir().ok() };
        let christmas = s.holiday.clock.unwrap_or_else(holiday::Local::now).christmas();
        s.music = music::Music::new(state.map(|d| d.join("music.json")), s.game.clone(), christmas);
        s.check_game_owner();
        s.load_config();
        if s.writable() {
            if let Ok(restored) = mods::inventory::restore_stashed_proxies(&s.root)
                && !restored.is_empty()
            {
                s.log(&format!(
                    "Restored clean-session proxies on startup: {}",
                    restored.join(", ")
                ));
            }
            let _ = mods::ensure_mods_dirs(&s.root);
        }
        s.retire_menu();
        s.refresh_mods();
        s.refresh_achievements();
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
            let driver =
                s.hw.driver_version
                    .clone()
                    .unwrap_or_else(|| "unknown".into());
            match std::thread::Builder::new().spawn(move || {
                let dir = nv_heap::profile_dir().context("Cannot access NVIDIA profile folder")?;
                let v = probe.context("NVIDIA profile unavailable")?.query()?;
                Ok(HeapReading {
                    dir,
                    gpu,
                    driver,
                    leaf,
                    target,
                    value: v.configured,
                })
            }) {
                Ok(p) => s.probe = Some(p),
                Err(e) => s.heap_status = format!("Cannot start NVIDIA profile check · {e}"),
            }
        }
        if native_install {
            s.native_setup.texture_packs_total = 0;
            s.native_setup.shader_baker_available = core::native_setup::has_shader_baker(&s.root);
            s.native_setup.ready_to_play = s.recorded_setup_is_ready();
            if s.native_setup.ready_to_play {
                s.game = core::native_setup::recorded_source(&s.root)
                    .and_then(|source| discover::resolve_executable(&source));
            } else {
                s.goto(Page::NativeSetup);
            }
            s.start_native_scan()?;
        } else if !smoke && s.probe.is_none() {
            s.start_health();
        }
        Ok(s)
    }

    pub(crate) fn load_config(&mut self) {
        self.migration = None;
        self.quarantine = None;
        self.update_notice = None;
        let loaded = if self.writable() && self.release.as_ref().is_some_and(|r| r.is_v07) {
            migrate::migrate_if_needed_with_hardware(&self.root, Some(&self.hw)).map(
                |(cfg, report)| {
                    if report.migrated || report.tree_tess_carryover {
                        self.migration = Some(report);
                    }
                    cfg
                },
            )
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
        // (Not without a settings file: a new one starts with the new default.)
        if self.writable()
            && self.cfg == self.saved
            && self.root.join("lmb.toml").is_file()
            && preset_library::adopt_reflex_off(&mut self.cfg)
        {
            self.save_quietly("Reflex is off by default from 2.0 on");
        }
        self.reconcile_shader_cache();
        let dir = PathBuf::from(self.cfg.meta.game_dir.trim());
        if dir.is_absolute()
            && let Some(exe) = discover::resolve_executable(&dir)
        {
            self.game = Some(exe);
        }
        self.recheck();
        let setup = self.writable()
            && !self.native_install()
            && (!self.cfg.meta.setup_done || self.game.is_none());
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
        if let Some(carry) = outcome.carry {
            self.start_catalog_carry(carry);
        }
        if outcome.changed {
            self.save_quietly("Shader cache version recorded");
        }
    }

    fn start_catalog_carry(&mut self, carry: frontier::CatalogCarry) {
        if self.carry_job.is_some() {
            return;
        }
        match carry.start() {
            Ok(job) => self.carry_job = Some(job),
            Err(e) => self.log(&format!("Pipeline catalog not carried: {e:#}")),
        }
    }

    fn stop_catalog_carry(&mut self) {
        if let Some(job) = self.carry_job.take() {
            let outcome = job.stop();
            self.settle_catalog_carry(outcome);
        }
    }

    fn poll_catalog_carry(&mut self) {
        if let Some(job) = self.carry_job.take() {
            let outcome = job.poll();
            self.settle_catalog_carry(outcome);
        }
    }

    fn settle_catalog_carry(
        &mut self,
        outcome: std::result::Result<Result<frontier::LaunchClaim>, frontier::CarryJob>,
    ) {
        match outcome {
            Err(running) => self.carry_job = Some(running),
            Ok(claim) => {
                if let Err(e) = claim.and_then(|claim| claim.carried) {
                    self.log(&format!("Pipeline catalog not carried: {e:#}"));
                }
            }
        }
    }

    fn carry_settled(&self) -> Result<()> {
        ensure!(
            self.carry_job.is_none(),
            "Wait for the shader cache carry-over to finish"
        );
        Ok(())
    }

    pub(crate) fn carry_status(&self) -> Option<String> {
        let job = self.carry_job.as_ref()?;
        Some(match job.percent() {
            Some(percent) => {
                format!("Carrying compiled pipelines into the new shader cache… {percent}%")
            }
            None => "Carrying compiled pipelines into the new shader cache…".into(),
        })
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
        let heap = self.heap.as_ref().and_then(|r| {
            r.last_read.or_else(|| {
                matches!(
                    r.state,
                    nv_heap::State::Offer
                        | nv_heap::State::Failed
                        | nv_heap::State::Declined
                        | nv_heap::State::Unknown
                )
                .then_some(512)
            })
        });
        let game_dir = self
            .game
            .as_ref()
            .and_then(|g| g.parent())
            .map(Path::to_path_buf);
        if let Ok(job) = std::thread::Builder::new().spawn(move || {
            preflight::run_health_checks(&root, &cfg, &hw, heap, game_dir.as_deref())
        }) {
            self.health_job = Some(job);
        }
    }

    fn passive_update_check(&mut self, external_updater: Option<&std::ffi::OsStr>) {
        if !self.smoke
            && self.cfg.updates.check_on_startup
            && self.cfg.ui.check_updates
            && self.release.is_some()
            && updater::startup_check_allowed(external_updater)
        {
            self.start_update_check(false);
        }
    }

    fn start_update_check(&mut self, manual: bool) {
        if self.update_job.is_some() {
            if manual {
                self.update_check_manual = true;
            }
            return;
        }
        let http = self.http.clone();
        let version = if self.version.trim().is_empty() {
            updater::installed_version(&self.root)
        } else {
            self.version.clone()
        };
        // Our Versions page switch "pre-releases" also counts as the experimental channel.
        let channel = if self.cfg.ui.prereleases {
            updater::UpdateChannel::Experimental
        } else {
            updater::UpdateChannel::parse(&self.cfg.updates.channel)
        };
        let skipped = self.cfg.updates.skipped_version.clone();
        self.update_check_manual = manual;
        self.update_check_state = UpdateCheckState::Checking;
        if manual {
            self.update_dismissed = false;
        }
        if let Ok(job) = std::thread::Builder::new().spawn(move || {
            let opts = updater::UpdateCheckOptions {
                channel,
                skipped_version: (!skipped.trim().is_empty()).then_some(skipped.as_str()),
                ignore_skipped: manual,
            };
            updater::check_for_updates_with_options(
                &version,
                core::brand::LIST_API,
                None,
                &opts,
                &*http,
            )
        }) {
            self.update_job = Some(job);
        } else {
            self.update_check_state =
                UpdateCheckState::Failed("Could not start update check".into());
        }
    }

    pub(crate) fn update_status_line(&self) -> String {
        match &self.update_check_state {
            UpdateCheckState::Idle => format!(
                "Installed {} · {}",
                updater::format_display_version(&self.version),
                updater::UpdateChannel::parse(&self.cfg.updates.channel).label()
            ),
            UpdateCheckState::Checking => "Checking for updates…".into(),
            UpdateCheckState::UpToDate(v) => format!("Up to date ({v})"),
            UpdateCheckState::Available(tag) => format!("Update available ({tag})"),
            UpdateCheckState::Skipped(msg) => msg.clone(),
            UpdateCheckState::Failed(_) => "Offline · update check unavailable".into(),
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
            self.start_update_check(false);
        }
        Ok(())
    }

    fn start_mfg(&mut self, asked: bool) -> Result<()> {
        let (root, http) = (self.root.clone(), self.http.clone());
        self.start_watched("Downloading the DLSS frame generation mod", http, move |net| {
            net.stage(updater::UpdateStage::Downloading, "Frame generation mod");
            // It comes by itself, so without internet the player is not told off for it: the next start tries again.
            match core::extras::get_mfg(&root, net) {
                Err(e) if !asked => Ok(Job::MfgNotYet(format!("{e:#}"))),
                done => done.map(|()| Job::MfgUnlocker),
            }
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
            && let Err(e) = self.start_mfg(false)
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
        if let Err(e) = self.start_watched("Downloading the DLSS 5 file", http, move |net| {
            net.stage(updater::UpdateStage::Downloading, "DLSS 5 file");
            core::extras::get_nr(&root, &hw, net, &|done, all| net.count(done, Some(all)))?;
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
            updater::parse_releases_json(&http.get_bytes(core::brand::LIST_API, 8 << 20)?)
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
        self.start_update(label, move |progress| {
            let mut watch = |stage, done, total| {
                if let Ok(mut p) = progress.lock() {
                    (p.stage, p.bytes_done, p.bytes_total) = (stage, done, total);
                }
            };
            Ok(Job::Updated(
                versions::install_watched(&root, &entry, &*http, &mut watch)?,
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
        self.settings = self.cfg.document();
        self.settings_fingerprint = preset_library::settings_fingerprint(&self.settings);
        self.pipeline = frontier::effective_pipeline(&self.root, &self.cfg, &self.hw);
        self.guardrails =
            frontier::guardrails_for_pipeline(&self.root, &self.cfg, &self.hw, &self.pipeline);
    }
    pub fn live(&self) -> bool {
        self.release.is_some()
    }
    /// The install holds a verified hosted game (the translation route), not a converted one.
    fn has_hosted_release(&self) -> bool {
        self.release
            .as_ref()
            .is_some_and(|release| release.launch_target() == discover::LaunchTarget::Hosted)
    }
    /// After a first Native Setup Larp More Better picks a preset for the PC. Better Larp keeps the
    /// player's own settings (the ones carried over from their install), so this only marks setup done.
    fn apply_native_recommendation(&mut self) -> Result<()> {
        if self.writable() && !self.cfg.meta.setup_done {
            self.save_now("Setup complete", |c| {
                c.meta.setup_done = true;
                Ok(())
            })?;
        }
        Ok(())
    }
    /// The install plays the converted game directly (Larp More Better 0.9's native route).
    fn native_install(&self) -> bool {
        discover::launch_target(&self.root) == discover::LaunchTarget::NativeDirect
    }
    fn writable(&self) -> bool {
        self.live() && self.banner.is_none() && !self.game_running && self.launch.is_none()
    }
    fn title_id(&self) -> String {
        discover::title_id(&self.root, self.game.as_ref().and_then(|g| g.parent()))
    }
    /// If `lmb.toml` changed on disk (e.g., user edited `[overrides]` in Notepad or F10 flushed
    /// an update) while the launcher has no unsaved in-memory edits, reload disk state first so
    /// subsequent launcher changes never fail on stale stamps or wipe `[overrides]`.
    fn sync_external_if_clean(&mut self) {
        if self.writable()
            && self.launch.is_none()
            && self.pending.is_none()
            && self.cfg == self.saved
            && self.typing.is_none()
            && file_stamp(&self.root) != self.stamp
        {
            self.reload_cfg();
        }
    }
    fn require_settings_writer(&self) -> Result<()> {
        ensure!(
            !self.game_running && self.launch.is_none(),
            "Close the game first"
        );
        ensure!(self.writable(), "Read only");
        launch::ensure_idle(&self.root)
    }
    fn edit(&mut self, note: &str, change: impl FnOnce(&mut LmbConfig)) -> Result<()> {
        self.require_settings_writer()?;
        self.sync_external_if_clean();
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
        self.require_settings_writer()?;
        self.sync_external_if_clean();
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
        self.commit_with(|| Ok(()))
    }
    fn commit_with(&mut self, before_save: impl FnOnce() -> Result<()>) -> Result<()> {
        let result = (|| -> Result<Option<String>> {
            self.require_settings_writer()?;
            let summary = self.cfg.diff_summary(&self.saved);
            let summary = if self.cfg == self.saved {
                summary.as_str()
            } else {
                self.note.as_str()
            };
            store::save_lmb_checked(&self.root, &self.cfg, summary, None, || {
                ensure!(
                    file_stamp(&self.root) == self.stamp,
                    "lmb.toml changed outside the launcher"
                );
                before_save()
            })
        })();
        match result {
            Ok(id) => {
                self.saved = self.cfg.clone();
                self.stamp = file_stamp(&self.root);
                if self.cfg == self.saved && self.pending.is_none() {
                    self.save_error = None;
                }
                if id.is_some() {
                    let note = std::mem::take(&mut self.note);
                    // The glass can be seen; no message needed.
                    if note != options::GLASS_NOTE {
                        self.toast(note, id);
                    }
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
        let loaded = store::load_lmb(&self.root);
        self.accept_reloaded_config(loaded);
    }
    fn reload_after_game(&mut self) {
        let loaded = store::reload_after_game(&self.root).or_else(|_| store::load_lmb(&self.root));
        self.accept_reloaded_config(loaded);
    }
    fn accept_reloaded_config(&mut self, loaded: Result<LmbConfig>) {
        match loaded {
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
        self.take_invite();
        self.refresh_developer_mode();
        self.check_external();
        if matches!(self.page, Page::Mods | Page::Home | Page::Achievements) {
            self.refresh_mods();
            self.recheck();
        }
        if matches!(self.page, Page::Home | Page::Tools | Page::Achievements) {
            self.refresh_achievements();
        }
    }
    pub fn check_game_owner(&mut self) -> bool {
        if Instant::now() < self.next_game_probe || !self.live() || self.launch.is_some() {
            return false;
        }
        self.next_game_probe = Instant::now() + Duration::from_millis(750);
        let running = launch::ensure_idle(&self.root).is_err();
        if running == self.game_running {
            return false;
        }
        self.preset_open = false;
        self.open_choice = None;
        if running {
            let had_unsaved =
                self.pending.is_some() || self.cfg != self.saved || self.typing.is_some();
            if had_unsaved {
                let _ = self.commit_edits(false);
                if self.commit().is_err() {
                    self.cfg = self.saved.clone();
                    self.save_error = Some(
                        "Game started before unsaved edits could be written · edit in F10".into(),
                    );
                    self.toast(
                        "Game started · unsaved launcher edits couldn't be written (use F10)"
                            .into(),
                        None,
                    );
                }
            }
            self.game_running = true;
            self.pending = None;
            self.typing = None;
            self.external = false;
            self.recheck();
        } else {
            self.game_running = false;
            self.reload_after_game();
            self.toast("Game closed · Settings reloaded".into(), None);
        }
        true
    }
    pub fn check_external(&mut self) {
        self.check_game_owner();
        if !self.writable() || self.launch.is_some() || file_stamp(&self.root) == self.stamp {
            return;
        }
        if self.pending.is_none() && self.cfg == self.saved && self.typing.is_none() {
            self.reload_cfg();
            self.toast("Reloaded lmb.toml changes".into(), None);
        } else if self.typing.is_none()
            && let Ok(disk) = store::load_lmb(&self.root)
            && !self.cfg.has_rebase_conflict(&self.saved, &disk)
        {
            self.cfg.rebase_document(&self.saved, &disk);
            self.saved = disk;
            self.stamp = file_stamp(&self.root);
            self.external = false;
            self.recheck();
            self.toast("Merged external lmb.toml changes".into(), None);
        } else {
            self.external = true;
        }
    }
    fn active_preset(&self) -> &str {
        let preferred = self
            .settings
            .get("meta", "launcher_preset")
            .and_then(|v| v.as_str());
        if self
            .settings
            .get("meta", "launcher_preset_settings")
            .and_then(|value| value.as_str())
            .is_some_and(|fingerprint| fingerprint != self.settings_fingerprint)
        {
            // Only better ray tracing switched on or off since: still that preset.
            let same = preferred.and_then(|name| self.presets.iter().find(|p| p.name == name)).filter(|preset| {
                let mut doc = self.settings.clone();
                beer_rr::as_preset(&mut doc, preset);
                self.settings.get("meta", "launcher_preset_settings").and_then(|v| v.as_str())
                    == Some(preset_library::settings_fingerprint(&doc).as_str())
            });
            return same.map_or("Custom", |preset| preset.name.as_str());
        }
        if let Some(preset) =
            preferred.and_then(|name| self.presets.iter().find(|p| p.name == name))
        {
            return self.detect(std::slice::from_ref(preset));
        }
        self.detect(&self.presets)
    }
    /// The preset these settings are; one with only better ray tracing switched on or off still is that preset.
    fn detect<'a>(&self, presets: &'a [Preset]) -> &'a str {
        let name = presets::detect_active_preset(&self.settings, presets);
        if name != "Custom" {
            return name;
        }
        presets
            .iter()
            .find(|preset| {
                let mut doc = self.settings.clone();
                beer_rr::as_preset(&mut doc, preset);
                presets::detect_active_preset(&doc, std::slice::from_ref(*preset)) != "Custom"
            })
            .map_or("Custom", |preset| preset.name.as_str())
    }
    fn selected(&self) -> Option<usize> {
        // A new installation has chosen none yet; its plain defaults only look like Series X.
        if !self.cfg.meta.setup_done && self.settings.get("meta", "launcher_preset").is_none() {
            let profile = self.cfg.meta.profile.trim().to_ascii_lowercase();
            if matches!(profile.as_str(), "" | "auto" | "default") {
                return None;
            }
        }
        let name = self.active_preset();
        self.presets.iter().position(|preset| preset.name == name)
    }
    fn recommended(&self) -> usize {
        match preflight::recommended_profile(self.hw.dedicated_mib, self.hw.ram_mib, self.beer_rr_offered()) {
            "ps5-pro" => 0,
            "series-s" => 2,
            "low-spec" | "low-end" => 3,
            "high-end" => 4,
            _ => 1,
        }
    }
    fn apply_template(&mut self, preset: &Preset) -> Result<()> {
        let name = preset_library::display_name(&preset.name);
        self.save_now(&format!("{name} applied"), |cfg| {
            preset_library::apply(cfg, preset);
            Ok(())
        })
    }
    fn preset(&mut self, i: usize) -> Result<()> {
        let preset = self.presets.get(i).context("Preset unavailable")?.clone();
        self.apply_template(&preset)
    }
    fn dropdown(&self, i: usize) -> bool {
        matches!(ROWS[i].key, "fg_backend" | "fg_multiplier" | "latency_mode")
            || (matches!(ROWS[i].kind, Kind::Choice | Kind::Monitor) && !self.side_by_side(i))
    }
    fn guard_for_row(key: &str) -> &[&str] {
        match key {
            "fg_backend" => &["fg"],
            "latency_mode" => &["latency_mode", "frame_warp"],
            "shader_replace" => &["shader_replace.missing"],
            "tree_tessellation" => &["graphics.tree_tessellation"],
            "rt_gi_ultra" => &["rt_gi_ultra"],
            "upscaler" => &["upscaler"],
            "ray_reconstruction" => &["ray_reconstruction"],
            "mfg_unlocker" => &["mfg_unlocker"],
            "dlss_nr" => &["dlss_nr"],
            "hdr" => &["hdr"],
            _ => &[],
        }
    }
    fn visible(&self, i: usize) -> bool {
        ROWS[i].listed() && (self.raw_tweaks || ROWS[i].section != Section::Raw)
    }
    fn overridden(&self, i: usize) -> bool {
        match ROWS[i].source {
            SearchHit::Setting(def) => frontier::override_for(def, &self.cfg.overrides).is_some(),
            SearchHit::RawBlock(_) => false,
        }
    }
    fn enabled(&self, i: usize) -> bool {
        self.writable() && !self.overridden(i)
    }
    fn row_badge(&self, i: usize) -> Option<&'static str> {
        if self.overridden(i) {
            Some("Overridden by [overrides]")
        } else {
            None
        }
    }
    fn pagefile_done(&mut self, outcome: Result<pagefile::FixOutcome, String>) -> Result<()> {
        match outcome.map_err(|reason| anyhow::anyhow!(reason))? {
            pagefile::FixOutcome::Applied(done) => {
                if let (Some(report), Some(commit_mib)) = (&mut self.health, self.hw.pagefile_mib) {
                    let pending =
                        preflight::pagefile_check(commit_mib, self.hw.ram_mib, Some(done));
                    for check in &mut report.checks {
                        if check.id == pending.id {
                            *check = pending.clone();
                        }
                    }
                }
                self.toast(done.summary(), None);
                self.start_health();
            }
            pagefile::FixOutcome::LowDisk(low_disk) => bail!("{}", low_disk.summary()),
            pagefile::FixOutcome::Canceled => {
                self.toast("Canceled — no system changes made.".into(), None)
            }
        }
        Ok(())
    }
    fn beer_rr_offered(&self) -> bool {
        frontier::rtx_capable(&self.hw)
    }
    fn enable_beer_rr(&mut self) -> Result<()> {
        ensure!(self.enabled(rows::index("ray_reconstruction")), "Setting unavailable");
        ensure!(
            self.hw.vendor.is_none() || self.beer_rr_offered(),
            beer_rr::NEEDS_RTX
        );
        let mut note = String::new();
        self.edit(beer_rr::PILL, |cfg| note = beer_rr::enable(cfg))?;
        self.note = note;
        Ok(())
    }
    fn toggle_beer_rr(&mut self) -> Result<()> {
        if self.page == Page::Presets && self.selected() != Some(self.shown_preset()) {
            // Not in use yet: kept until Use is pressed.
            self.preset_rays = Some(!self.shown_rays());
            return Ok(());
        }
        if !beer_rr::is_on(&self.settings) {
            return self.enable_beer_rr();
        }
        // Everything it turned on goes back to what the preset has.
        match self.selected().filter(|i| !beer_rr::in_preset(&self.presets[*i])) {
            Some(i) => {
                let preset = self.presets[i].clone();
                self.edit("Better ray tracing off", |cfg| cfg.edit_document(|doc| beer_rr::as_preset(doc, &preset)))
            }
            None => self.set_row(rows::index("ray_reconstruction"), "off"),
        }
    }
    pub(crate) fn items(&self) -> Vec<Item> {
        let Some(current) = self.page.section() else {
            return vec![];
        };
        let query = self.settings_search.trim();
        let matches = if query.is_empty() {
            Vec::new()
        } else {
            search_settings(query, self.raw_tweaks, SurfaceFilter::Launcher)
        };
        let mut out = Vec::new();
        for section in Section::ALL {
            if query.is_empty()
                && section != current
                && !(current == Section::Advanced && section == Section::Raw)
            {
                continue;
            }
            // Opened, the raw settings are a page of their own.
            if query.is_empty() && self.raw_tweaks && current == Section::Advanced && section == Section::Advanced {
                continue;
            }
            let matched = ROWS
                .iter()
                .enumerate()
                .filter(|(i, row)| {
                    row.section == section
                        && self.visible(*i)
                        && (query.is_empty()
                            || matches.iter().any(|hit| match (*hit, row.source) {
                                (SearchHit::Setting(a), SearchHit::Setting(b)) => a.id == b.id,
                                (SearchHit::RawBlock(a), SearchHit::RawBlock(b)) => a.key == b.key,
                                _ => false,
                            }))
                })
                .map(|(i, _)| i)
                .collect::<Vec<_>>();
            if (!query.is_empty() && !matched.is_empty()) || section == Section::Raw {
                out.push(Item::Head(section));
            }
            let mut matched = matched;
            let mut last = "";
            if query.is_empty() && section != Section::Raw {
                matched.sort_by_key(|i| ROWS[*i].group().1);
            }
            for i in matched {
                let group = ROWS[i].group().0;
                if query.is_empty() && section != Section::Raw && group != last {
                    out.push(Item::Group(group));
                    last = group;
                }
                if self.page == Page::Graphics
                    && ROWS[i].key == "fg_backend"
                    && self.mfg_controls_visible()
                {
                    out.push(Item::MfgUnlocker);
                }
                out.push(Item::Row(i));
                if self.preset_open && matches!(ROWS[i].kind, Kind::Preset) {
                    out.extend((0..self.presets.len()).map(Item::Preset));
                }
                if self.open_choice == Some(i) {
                    out.extend((0..self.choices(i).len()).map(|j| Item::Choice(i, j)));
                }
                out.extend(
                    self.guardrails
                        .iter()
                        .enumerate()
                        .filter(|(_, guard)| {
                            Self::guard_for_row(ROWS[i].key).contains(&guard.id.as_str())
                        })
                        .map(|(index, _)| Item::Guard(index)),
                );
            }
        }
        out
    }
    pub(crate) fn choices(&self, i: usize) -> Vec<(String, String)> {
        if matches!(ROWS[i].kind, Kind::Monitor) {
            return std::iter::once(("primary".into(), "Primary display".into()))
                .chain(
                    self.hw
                        .monitors
                        .iter()
                        .map(|m| (m.index.to_string(), m.display_label())),
                )
                .collect();
        }
        ROWS[i].choices()
    }
    pub(crate) fn value_label(&self, i: usize) -> String {
        let row = ROWS[i];
        if matches!(row.kind, Kind::Preset) {
            return preset_library::display_name(self.active_preset()).into();
        }
        let raw = row.value(&self.settings);
        if matches!(row.kind, Kind::Monitor) {
            return self
                .choices(i)
                .into_iter()
                .find(|(v, _)| v.eq_ignore_ascii_case(&raw))
                .map_or(raw, |(_, label)| label);
        }
        row.label(&raw)
    }
    fn set_row(&mut self, i: usize, v: &str) -> Result<()> {
        let row = ROWS[i];
        ensure!(self.enabled(i) && row.accepts(v), "Setting unavailable");
        let note = format!("{} · {}", row.title, row.label(v));
        self.edit(&note, |cfg| {
            row.set(cfg, v)
        })?;
        let caps = frontier::system_caps(&self.root, &self.hw, &self.cfg);
        let mut also = None;
        self.edit(&note, |cfg| also = frontier::bring_needs(cfg, &caps, row.key))?;
        if let Some(also) = also {
            self.note = format!("{note} · {also}");
        }
        Ok(())
    }
    fn row_activate(&mut self, i: usize, dir: i32, fraction: Option<f32>) -> Result<()> {
        ensure!(
            self.items().contains(&Item::Row(i)) && self.enabled(i),
            "Setting unavailable"
        );
        let row = ROWS[i];
        let current = row.value(&self.settings);
        match row.kind {
            Kind::Toggle => self.set_row(i, if current == "on" { "off" } else { "on" }),
            Kind::Slider { min, max, step, .. } => {
                let current = current.parse::<i64>().unwrap_or(min).clamp(min, max);
                let value = match fraction {
                    Some(f) => options::on_step(min, max, step, f),
                    None => (current + i64::from(dir) * step).clamp(min, max),
                };
                self.set_row(i, &options::slider_text(row.key, value, min))
            }
            Kind::Text => {
                self.typing = Some((i, current));
                self.focus = ROW + i as u32;
                Ok(())
            }
            Kind::Preset => {
                self.preset_open = !self.preset_open;
                if self.preset_open {
                    self.presets = preset_library::discover(&self.root);
                }
                Ok(())
            }
            _ if self.dropdown(i) && dir == 0 => {
                self.open_choice = (self.open_choice != Some(i)).then_some(i);
                Ok(())
            }
            _ => {
                let choices = self.choices(i);
                ensure!(!choices.is_empty(), "Setting unavailable");
                let count = choices.len() as i32;
                let next = match choices
                    .iter()
                    .position(|(v, _)| v.eq_ignore_ascii_case(&current))
                {
                    Some(at) => (at as i32 + dir).rem_euclid(count),
                    None if dir > 0 => 0,
                    None => count - 1,
                } as usize;
                self.set_row(i, &choices[next].0)
            }
        }
    }
    fn commit_edits(&mut self, strict: bool) -> Result<()> {
        let Some((i, typed)) = self.typing.take() else {
            return Ok(());
        };
        if !ROWS[i].accepts(&typed) {
            if strict {
                self.typing = Some((i, typed));
                bail!("Enter a valid value for {}", ROWS[i].title);
            }
            return Ok(());
        }
        if typed != ROWS[i].value(&self.settings) {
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
        self.figure = None;
        if page == Page::Multiplayer {
            self.load_session_fields();
        }
        self.typing = None;
        self.settings_search.clear();
        self.preset_open = false;
        self.open_choice = None;
        self.search_focused = false;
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
            Page::Home | Page::Setup(3) => {
                self.last_session = options::LastSession::read(&self.root);
                PLAY
            }
            Page::Setup(1) => NEXT,
            Page::NativeSetup => self.native_setup_initial_focus(),
            Page::Setup(_) => {
                PRESET
                    + self
                        .selected()
                        .filter(|&i| i < BUILTIN_PRESETS.len())
                        .unwrap_or_else(|| self.recommended()) as u32
            }
            Page::Graphics
            | Page::Display
            | Page::Controls
            | Page::Overlay
            | Page::Experimental
            | Page::PreLaunch => self.first_row(),
            Page::Mods => {
                self.mod_delete_arm = None;
                self.refresh_mods();
                MOD_ADD
            }
            Page::Tools => {
                self.refresh_cache_size();
                SHADERS
            }
            Page::Benchmark => {
                if self.bench.running() {
                    BENCH_STOP
                } else {
                    BENCH_START
                }
            }
            Page::Achievements => {
                self.ach_reset_arm = None;
                self.refresh_mods();
                self.refresh_achievements();
                ACH_FILTER_BASE
            }
            Page::Shader => {
                self.refresh_cache_size();
                CACHE_PICK
            }
            Page::Saves => SAVE_BACKUP,
            Page::Launching => CANCEL,
            Page::Crash => CRASH,
            Page::Snapshots => BACK,
            Page::Versions => VERSION_CHECK,
            Page::Presets => {
                (self.preset_shown, self.preset_rays, self.preset_compare) = (None, None, false);
                PRESET_LIST + self.shown_preset() as u32
            }
            Page::Characters => {
                self.refresh_characters();
                CHAR_UPLOAD
            }
            Page::Health => TOP_HEALTH,
            Page::Look => LOOK_TINT,
            Page::Multiplayer => multiplayer::JOIN,
        };
        self.springs.remove(&900);
        self.until = 0.;
        (self.tip_open, self.row_free) = (false, None);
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
        self.animate || self.holiday_live || self.picture_wait().is_some() || self.figure_wait().is_some() || self.tip_due || self.multi.hosting() || self.polling() || self.until > 0. || !self.resampled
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
            update_progress: None,
            worker: std::thread::Builder::new().spawn(move || work(p))?,
        });
        Ok(())
    }
    fn start_update(
        &mut self,
        label: &'static str,
        work: impl FnOnce(Arc<std::sync::Mutex<updater::UpdateProgress>>) -> Result<Job>
        + Send
        + 'static,
    ) -> Result<()> {
        ensure!(self.task.is_none(), "Wait for the current operation");
        let progress = Arc::new(AtomicUsize::new(0));
        let upd_prog = Arc::new(std::sync::Mutex::new(updater::UpdateProgress {
            stage: updater::UpdateStage::Checking,
            bytes_done: 0,
            bytes_total: None,
            detail: format!("{label}…"),
            ..Default::default()
        }));
        let p = upd_prog.clone();
        self.task = Some(Task {
            label,
            progress,
            update_progress: Some(upd_prog),
            worker: std::thread::Builder::new().spawn(move || work(p))?,
        });
        Ok(())
    }
    /// A job with downloads: they fill the load bar.
    fn start_watched(
        &mut self,
        label: &'static str,
        http: Http,
        work: impl FnOnce(&updater::Watched) -> Result<Job> + Send + 'static,
    ) -> Result<()> {
        self.start_update(label, move |progress| work(&updater::Watched { http, progress }))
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
        self.poll_catalog_carry();
        if self.health_job.as_ref().is_some_and(|j| j.is_finished()) {
            match self.health_job.take().unwrap().join() {
                Ok(Ok(report)) => self.health = Some(report),
                Ok(Err(e)) => self.log(&format!("Health checks failed: {e:#}")),
                Err(_) => self.log("Health checks stopped"),
            }
        }
        if self.update_job.as_ref().is_some_and(|j| j.is_finished()) {
            let manual = std::mem::take(&mut self.update_check_manual);
            match self.update_job.take().unwrap().join() {
                Ok(Ok(updater::UpdateStatus::UpdateAvailable(info))) => {
                    let tag = info.tag.clone();
                    self.update = Some(info);
                    self.update_dismissed = false;
                    self.update_check_state = UpdateCheckState::Available(tag.clone());
                    if manual {
                        self.toast(format!("Update available: {tag}"), None);
                    }
                }
                Ok(Ok(updater::UpdateStatus::UpToDate(ver))) => {
                    self.update = None;
                    let disp = updater::format_display_version(&ver);
                    self.update_check_state = UpdateCheckState::UpToDate(disp.clone());
                    if manual {
                        self.toast(format!("Up to date ({disp})"), None);
                    }
                }
                Ok(Ok(updater::UpdateStatus::Skipped(msg))) => {
                    self.update = None;
                    self.update_check_state = UpdateCheckState::Skipped(msg.clone());
                    if manual {
                        self.toast(msg, None);
                    }
                }
                Ok(Err(e)) => {
                    let err_text = format!("{e:#}");
                    self.log(&format!("Update check failed: {err_text}"));
                    self.update_check_state = UpdateCheckState::Failed(err_text.clone());
                    if manual {
                        self.toast(format!("Update check failed · {err_text}"), None);
                    }
                }
                Err(_) => {
                    self.log("Update check stopped");
                    self.update_check_state = UpdateCheckState::Failed("Check stopped".into());
                    if manual {
                        self.toast("Update check stopped".into(), None);
                    }
                }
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
        self.check_game_owner();
        self.cleanup.poll();
        self.poll_host();
        match self.poll_join()? {
            Action::None => {}
            action => return Ok(action),
        }
        if self
            .mod_delete_arm
            .as_ref()
            .is_some_and(|(_, until)| Instant::now() >= *until)
        {
            self.mod_delete_arm = None;
        }
        self.background_jobs();
        if self.poll_native_setup() {
            return self.request_play();
        }
        self.fetch_needed_mfg();
        self.fetch_needed_nr();
        if !self.external && self.pending.is_some_and(|due| Instant::now() >= due) {
            self.flush()?;
        }
        if let Some(action) = self.poll_launch()? {
            return Ok(action);
        }
        if let Some(action) = self.poll_bench() {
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
            Job::MfgNotYet(e) => self.log(&format!("DLSS frame generation mod not here yet: {e}")),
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
            Job::Heap(r, err) => {
                let msg = match r.state {
                    nv_heap::State::Verified | nv_heap::State::Adequate => format!(
                        "NVIDIA shader heap set to {} MB",
                        r.last_read.unwrap_or(r.target)
                    ),
                    state => format!("NVIDIA shader heap · {state:?}"),
                };
                self.heap = Some(r);
                if let Some(reason) = err {
                    if after.is_some() {
                        self.optional_failed(anyhow::anyhow!(reason));
                        return Ok(Action::None);
                    }
                    return Err(anyhow::anyhow!(reason));
                }
                self.toast(msg, None);
                self.start_health();
            }
            Job::LargePages(outcome) => match outcome {
                Ok(large_pages::EnableOutcome::AlreadyAvailable) => {
                    self.large_pages = large_pages::LargePageStatus::Available;
                    self.large_pages_note = None;
                    self.toast("2 MB Large Pages: Active".into(), None);
                }
                Ok(large_pages::EnableOutcome::EnabledNeedsSignOut) => {
                    self.large_pages_note = Some(LargePageNotice::EnabledNeedsSignOut);
                    self.toast(
                        "Enabled — sign out or reboot Windows once to activate.".into(),
                        None,
                    );
                }
                Ok(large_pages::EnableOutcome::GrantedRebootAndRunAsAdmin) => {
                    self.large_pages_note = Some(LargePageNotice::GrantedRebootAndRunAsAdmin);
                    self.toast(
                        "Granted — reboot once, then launch as Administrator (or use a standard user account)."
                            .into(),
                        None,
                    );
                }
                Ok(large_pages::EnableOutcome::Canceled) => {
                    self.large_pages_note = Some(LargePageNotice::Canceled);
                    self.toast("Canceled — no system changes made.".into(), None);
                }
                Err(reason) => {
                    self.large_pages_note = Some(LargePageNotice::Error(reason.clone()));
                    return Err(anyhow::anyhow!(reason));
                }
            },
            Job::Pagefile(outcome) => self.pagefile_done(outcome)?,
            Job::Updated(r, version) => {
                self.update_dismissed = false;
                self.rollback = updater::available_rollback(&self.root);
                if r.rolled_back {
                    self.reload_cfg();
                }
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
                // A rename opens the launcher again by itself once this one has closed.
                if renamed.is_some() {
                    return Ok(Action::Quit);
                }
                if let Some(exe) = r.relaunch_exe.clone() {
                    return Ok(Action::Restart(exe));
                }
                if r.awaiting_exit {
                    return Ok(Action::Quit);
                }
                self.update = None;
                self.version = updater::installed_version(&self.root);
                self.update_check_state =
                    UpdateCheckState::UpToDate(updater::format_display_version(&self.version));
                self.list_versions();
                if let discover::Inventory::Verified(rel) = discover::discover(&self.root) {
                    self.version = rel.version.clone();
                    self.release = Some(*rel);
                }
                if r.rolled_back {
                    self.toast(
                        format!(
                            "Rolled back {} files · previous version & lmb.toml restored",
                            r.files_updated
                        ),
                        None,
                    );
                } else {
                    self.toast(
                        format!(
                            "Updated {} files · saves and lmb.toml kept · Restart the launcher",
                            r.files_updated
                        ),
                        None,
                    );
                }
            }
            Job::Cache(bytes) => {
                if self.old_cache().is_none() && !self.cfg.meta.old_cache_dir.is_empty() {
                    let _ = self.save_now("Shader cache cleared", |c| {
                        c.meta.old_cache_dir.clear();
                        Ok(())
                    });
                }
                self.refresh_cache_size();
                self.toast(
                    format!("Shader cache cleared · {}", legacy_cache::readable(bytes)),
                    None,
                );
            }
            Job::CacheMoved { dst, bytes } => {
                let raw = dst.to_string_lossy().into_owned();
                let _ = self.save_now("Portable shader cache enabled", |c| {
                    c.meta.cache_dir = raw;
                    Ok(())
                });
                self.refresh_cache_size();
                self.toast(
                    format!(
                        "Moved shader cache ({}) beside launcher",
                        legacy_cache::readable(bytes)
                    ),
                    None,
                );
            }
            Job::OldCache(bytes) => {
                self.cfg.meta.old_cache_dir.clear();
                self.save_quietly("Old shader cache deleted");
                self.toast(
                    format!(
                        "Old shader cache deleted · {}",
                        legacy_cache::readable(bytes)
                    ),
                    None,
                )
            }
            Job::InstallMoved(exe) => return Ok(Action::Restart(exe)),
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
            Job::ViseInstalled(res) => {
                self.refresh_mods();
                self.recheck();
                let mut msg = format!(
                    "VISE v{} installed ({} files)",
                    res.version, res.files_installed
                );
                if res.disabled_mnk {
                    msg.push_str(" · vise-mnk.asi paused for LMB KB&M");
                }
                if res.backed_up_foreign_xinput.is_some() {
                    msg.push_str(" · old xinput backed up");
                }
                self.toast(msg, None);
            }
            Job::ViseChecked(info) => {
                let current = self.mod_inv.vise.version().map(str::to_owned);
                let newer = current.as_deref() != Some(info.version.as_str());
                self.cfg.mods.last_vise_check_epoch = unix_now().max(0) as u64;
                self.save_quietly("Checked VISE release");
                let msg = if newer {
                    format!("VISE v{} available — click Update to install", info.version)
                } else {
                    format!("VISE is up to date (v{})", info.version)
                };
                self.vise_latest = Some(info);
                self.toast(msg, None);
            }
            Job::ModUpdatesChecked(book, results) => self.mod_updates_checked(book, results),
            Job::ModsAllUpdated(book, done) => self.mods_all_updated(book, done),
            Job::ModUpdated(book, k, done) => self.mod_updated(book, k, done),
            Job::ModRolledBack(book, k, was) => self.mod_rolled_back(book, k, was),
            Job::ViseRolledBack(ver) => {
                self.refresh_mods();
                self.recheck();
                self.toast(format!("Rolled back VISE to v{ver}"), None);
            }
            Job::MfgDownloaded(dll) => self.finish_mfg_install(|root| dll.install(root))?,
            Job::ModsImported(sum) => {
                self.refresh_mods();
                self.recheck();
                let msg = if let Some(ver) = &sum.vise_installed_version {
                    format!("Installed VISE v{ver} from archive")
                } else if sum.installed.len() == 1 {
                    let item = &sum.installed[0];
                    format!("Installed {} -> {}", item.name, item.dest_rel)
                } else if !sum.installed.is_empty() {
                    format!("Installed {} mod items", sum.installed.len())
                } else if let Some(w) = sum.warnings.first() {
                    w.clone()
                } else {
                    "Import finished".into()
                };
                self.toast(msg, None);
            }
            Job::CharacterMade(r) => self.character_made(r),
            Job::AchievementsImported(res) => {
                self.refresh_achievements();
                self.toast(res.summary_line(), None);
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
    /// The game has the screen and this window is out of its way.
    pub(crate) fn launch_hides(&self) -> bool {
        self.launch.is_some() || self.game_running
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
        self.game_running = false;
        self.next_game_probe = Instant::now();
        self.reload_after_game();
        self.refresh_achievements();
        let after = if std::mem::take(&mut self.multi.playing) {
            Page::Multiplayer
        } else {
            Page::Home
        };
        match launching::outcome(&self.root, code, started, canceled, self.hw.vendor_name()) {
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
        self.cancel_native_worker();
        self.stop_catalog_carry();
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
        self.refresh_achievements();
        Ok(())
    }
    pub fn choose_cache_dir(&mut self, dir: PathBuf) -> Result<()> {
        let raw = dir.to_str().context("Path encoding")?.trim().to_owned();
        ensure!(
            !raw.contains(['"', '\'', '\r', '\n', '\0']),
            "Select a folder without quotes"
        );
        let path = Path::new(&raw);
        ensure!(
            path.is_absolute() && path.is_dir(),
            "Select an existing folder"
        );
        self.save_now("Shader cache folder saved", |c| {
            c.meta.cache_dir = raw;
            Ok(())
        })?;
        self.refresh_cache_size();
        Ok(())
    }
    pub(crate) fn refresh_cache_size(&mut self) {
        self.cache_bytes = frontier::cache_size_bytes(&self.cache_dir());
    }
    pub(crate) fn is_portable_cache(&self) -> bool {
        let port = frontier::portable_cache_dir(&self.root, &self.cfg);
        !self.cfg.meta.cache_dir.trim().is_empty() && self.cache_dir() == port
    }
    pub fn use_portable_cache(&mut self) -> Result<()> {
        ensure!(self.writable(), "Read only");
        self.carry_settled()?;
        let src = self.cache_dir();
        let dst = frontier::portable_cache_dir(&self.root, &self.cfg);
        if src == dst {
            let raw = dst.to_string_lossy().into_owned();
            if self.cfg.meta.cache_dir.trim() != raw {
                self.save_now("Portable shader cache enabled", |c| {
                    c.meta.cache_dir = raw;
                    Ok(())
                })?;
            }
            self.refresh_cache_size();
            return Ok(());
        }
        let src_bytes = frontier::cache_size_bytes(&src);
        let dst_bytes = frontier::cache_size_bytes(&dst);
        if src_bytes > 0 && dst_bytes == 0 {
            let root = self.root.clone();
            self.start("Moving shader cache", move |_| {
                launch::ensure_idle(&root)?;
                let bytes = frontier::move_cache(&src, &dst)?;
                Ok(Job::CacheMoved { dst, bytes })
            })
        } else {
            fs::create_dir_all(&dst)?;
            let raw = dst.to_string_lossy().into_owned();
            self.save_now("Portable shader cache enabled", |c| {
                c.meta.cache_dir = raw;
                Ok(())
            })?;
            self.refresh_cache_size();
            Ok(())
        }
    }
    fn mfg_controls_visible(&self) -> bool {
        self.live()
            && self.hw.vendor == Some(0x10de)
            && match self.hw.arch_name() {
                "turing" | "ampere" => true,
                "ada" => {
                    self.page == Page::Tools
                        || mfg_unlocker::installed_mfg_unlockers(&self.root)
                            .next()
                            .is_some()
                }
                _ => false,
            }
    }

    fn update_mfg_unlocker<T>(
        &mut self,
        note: &str,
        configure: impl FnOnce(&mut LmbConfig),
        update: impl FnOnce(&Path) -> Result<T>,
    ) -> Result<T> {
        self.require_settings_writer()?;
        self.sync_external_if_clean();
        let prior_cfg = self.cfg.clone();
        let prior_note = std::mem::replace(&mut self.note, note.into());
        let prior_pending = self.pending.take();
        configure(&mut self.cfg);
        let root = self.root.clone();
        let mut updated = None;
        let previous_error = self.save_error.clone();
        let mut update_error = None;
        let saved = self.commit_with(|| match update(&root) {
            Ok(result) => {
                updated = Some(result);
                Ok(())
            }
            Err(e) => {
                update_error = Some(e);
                bail!("Could not update the MFG Unlocker")
            }
        });
        if updated.is_none() {
            self.cfg = prior_cfg;
            self.note = prior_note;
            self.pending = prior_pending;
        }
        self.recheck();
        if let Some(e) = update_error {
            self.save_error = previous_error;
            return Err(e);
        }
        saved?;
        updated.context("Could not update the MFG Unlocker")
    }

    pub fn install_mfg_unlocker_file(&mut self, path: PathBuf) -> Result<()> {
        ensure!(
            self.mfg_controls_visible(),
            "MFG Unlocker setup is unavailable"
        );
        ensure!(!self.busy(), "Wait for the current operation");
        self.finish_mfg_install(|root| mfg_unlocker::install_mfg_unlocker(root, &path))
    }

    fn download_mfg_unlocker(
        &mut self,
        http: Http,
        download: impl FnOnce(&updater::Watched) -> Result<mfg_unlocker::DownloadedUnlocker> + Send + 'static,
    ) -> Result<()> {
        ensure!(
            self.mfg_controls_visible(),
            "MFG Unlocker setup is unavailable"
        );
        self.require_settings_writer()?;
        self.start_watched("Downloading MFG-Unlocker 1.7.3", http, move |net| {
            net.stage(updater::UpdateStage::Downloading, "MFG-Unlocker");
            Ok(Job::MfgDownloaded(download(net)?))
        })
    }

    fn finish_mfg_install(
        &mut self,
        install: impl FnOnce(&Path) -> Result<&'static str>,
    ) -> Result<()> {
        let name = self.update_mfg_unlocker(
            "Configured Streamline frame generation",
            |cfg| {
                cfg.edit_document(|doc| {
                    use larp_settings_core::toml::LmbValue;
                    doc.set("graphics", "fg_backend", "dlss_streamline");
                    if doc
                        .get("graphics", "fg_multiplier")
                        .is_none_or(|value| value.as_str() == Some("off"))
                    {
                        doc.set("graphics", "fg_multiplier", "2x");
                    }
                    if doc
                        .get("graphics", "mfg_unlocker")
                        .and_then(LmbValue::as_str)
                        == Some("off")
                    {
                        doc.set("graphics", "mfg_unlocker", "auto");
                    }
                });
            },
            install,
        )?;
        self.toast(format!("Installed MFG Unlocker · bin\\mfg\\{name}"), None);
        Ok(())
    }

    fn remove_mfg_unlocker_file(&mut self) -> Result<()> {
        ensure!(
            self.mfg_controls_visible(),
            "MFG Unlocker setup is unavailable"
        );
        let removed = self.update_mfg_unlocker(
            "Reset MFG Unlocker to Auto",
            |cfg| {
                if cfg.graphics.mfg_unlocker == "on" {
                    cfg.edit_document(|doc| doc.set("graphics", "mfg_unlocker", "auto"));
                }
            },
            mfg_unlocker::remove_mfg_unlocker,
        )?;
        let message = if removed.is_empty() {
            "No MFG Unlocker DLL found in bin\\mfg".into()
        } else {
            format!("Removed {}", removed.join(" and "))
        };
        self.toast(message, None);
        Ok(())
    }

    pub fn import_preset_file(&mut self, path: PathBuf) -> Result<()> {
        self.require_settings_writer()?;
        let (imported, target) = preset_library::stage_import(&self.root, &path, &self.presets)?;
        if let Err(err) = self.apply_template(&imported.preset) {
            let _ = fs::remove_file(target);
            self.reload_cfg();
            return Err(err);
        }
        let message = if imported.stripped_keys.is_empty() {
            format!("Imported {}", imported.preset.name)
        } else {
            format!("Removed {} from preset", imported.stripped_keys.join(", "))
        };
        self.preset_notice = (!imported.stripped_keys.is_empty()).then(|| message.clone());
        if self.preset_notice.is_some() {
            self.log(&message);
        }
        self.presets.push(imported.preset);
        self.toast(message, self.undo.clone());
        Ok(())
    }
    pub fn export_preset_file(&mut self, path: PathBuf) -> Result<()> {
        let toml_text = larp_settings::preset_io::export_preset_document(
            &self.settings,
            preset_library::display_name(self.active_preset()),
        );
        core::atomic(&path, toml_text.as_bytes()).context("Cannot write preset file")?;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        self.toast(format!("Exported preset · {name}"), None);
        Ok(())
    }
    pub fn toggle_allow_custom_binary(&mut self) -> Result<()> {
        ensure!(self.launch.is_none(), "Close the game first");
        let next = !self.cfg.launcher.allow_custom_binary;
        self.cfg.launcher.allow_custom_binary = next;
        if self.writable() {
            self.save_now(
                if next {
                    "Custom larp.exe hash bypass enabled"
                } else {
                    "Custom larp.exe hash bypass disabled"
                },
                |c| {
                    c.launcher.allow_custom_binary = next;
                    Ok(())
                },
            )?;
        } else {
            let edit = store::preview_lmb(&self.root, &self.cfg)?;
            if let Some(edit) = edit {
                store::save(&self.root, &[edit])?;
            }
            self.saved = self.cfg.clone();
            self.stamp = file_stamp(&self.root);
        }
        match discover::discover(&self.root) {
            discover::Inventory::Verified(rel) => {
                self.version = rel.version.clone();
                self.release = Some(*rel);
                self.banner = None;
            }
            discover::Inventory::ReadOnly(reason) => {
                self.release = None;
                self.banner = Some(reason);
            }
        }
        self.recheck();
        self.toast(
            if next {
                "Custom larp.exe bypass ON (SHA-256 verification skipped)"
            } else {
                "Custom larp.exe bypass OFF (strict verification active)"
            }
            .into(),
            None,
        );
        Ok(())
    }
    pub fn import_saves_from(&mut self, dir: PathBuf) -> Result<()> {
        ensure!(self.writable(), "Read only");
        let root = self.root.clone();
        let tid = saves::import_title_id(&self.title_id(), &dir)?;
        self.start("Importing saves", move |_| {
            Ok(Job::Imported(saves::import_saves(
                &root, &tid, &dir, false,
            )?))
        })
    }
    fn refresh_saves(&mut self) {
        let tid = self.title_id();
        self.save_sources = saves::discover_save_sources(&self.root, &tid, &[]).unwrap_or_default();
        self.backups = saves::list_backups(&self.root, &tid).unwrap_or_default();
    }
    /// The older menu that came with Better Larp up to 2.0.7 is switched off once: the menu is our own now.
    fn retire_menu(&mut self) {
        if !self.writable() || launch::ensure_idle(&self.root).is_err() {
            return;
        }
        let said = match mods::updates::retire_menu(&self.root) {
            Ok(false) => return,
            Ok(true) => "The MB LARP menu is here (F2 or F11) and brings over what you saved. MangoMenu is switched off; Mods switches it on again".into(),
            Err(e) => format!("MangoMenu could not be switched off: {e:#}"),
        };
        self.toast(said, None);
        self.until = self.now() + 20.;
    }
    pub(crate) fn refresh_mods(&mut self) {
        self.mod_inv = mods::inventory::scan(&self.root, &self.cfg, self.local_app_data.as_deref());
        self.mod_upd.book = mods::updates::load(&self.root);
        if self.mod_selected >= self.mod_inv.mods.len() {
            self.mod_selected = self.mod_inv.mods.len().saturating_sub(1);
        }
    }
    pub(crate) fn refresh_achievements(&mut self) {
        let tid = self.title_id();
        self.achievements = achievements::load_snapshot(&self.root, &tid);
        if self.ach_selected >= self.achievements.items.len() {
            self.ach_selected = self.achievements.items.len().saturating_sub(1);
        }
    }
    pub fn import_mods(&mut self, paths: Vec<PathBuf>) -> Result<()> {
        ensure!(self.writable(), "Read only");
        ensure!(!paths.is_empty(), "No files selected");
        let root = self.root.clone();
        let cfg = self.cfg.clone();
        self.start("Importing mods", move |_| {
            Ok(Job::ModsImported(mods::router::import_paths(
                &root, &paths, &cfg,
            )?))
        })
    }
    pub fn install_vise_zip(&mut self, path: PathBuf) -> Result<()> {
        ensure!(self.writable(), "Read only");
        let root = self.root.clone();
        let cfg = self.cfg.clone();
        self.start("Installing VISE", move |_| {
            Ok(Job::ViseInstalled(mods::vise::install_vise_from_zip(
                &root, &path, &cfg,
            )?))
        })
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
    /// Play from Home or from Native Setup. A native install plays only once its setup is
    /// ready; a hosted one asks for the game folder first if it has none.
    fn request_play(&mut self) -> Result<Action> {
        if self.native_setup.play_pending || self.launch.is_some() {
            return Ok(Action::None);
        }
        ensure!(self.task.is_none(), "Wait for the current operation");
        if self.native_install() {
            if self.native_setup.scanning || !self.native_setup.ready_to_play {
                self.show_native_setup(false)?;
                return Ok(Action::None);
            }
        } else {
            ensure!(!self.native_busy(), "Wait for the current operation");
            if self.game.is_none() && self.writable() {
                self.goto(Page::Setup(1));
                return Ok(Action::None);
            }
        }
        if let Some(reason) = &self.banner {
            bail!("{reason}");
        }
        self.commit_edits(false)?;
        self.flush()?;
        if self.defer_play_for_shader_bake() {
            return Ok(Action::None);
        }
        Ok(Action::Play)
    }
    pub(crate) fn crash_fixes(&self) -> Vec<Fix> {
        self.crash
            .as_ref()
            .map(|d| launching::fixes(d, !matches!(self.hw.vendor_name(), "amd" | "intel")))
            .unwrap_or_default()
    }
    fn crash_fix(&mut self, fix: Fix) -> Result<Action> {
        let root = self.root.clone();
        match fix {
            Fix::CleanLaunch => {
                self.save_now("Clean Session enabled", |c| {
                    c.mods.clean_launch = true;
                    Ok(())
                })?;
                self.crash = None;
                self.goto(Page::Home);
                return Ok(Action::Play);
            }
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
        if self.game_running || self.launch.is_some() {
            out.push(Banner {
                text: "Game is running — edit settings in F10 (changes reload automatically when you exit)".into(),
                buttons: vec![],
                alert: false,
            });
        }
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
        if self.cfg.launcher.allow_custom_binary
            || self
                .release
                .as_ref()
                .is_some_and(|r| r.custom_binary_bypass)
        {
            out.push(Banner {
                text: "Custom larp.exe bypass active — binary SHA-256 verification is skipped"
                    .into(),
                buttons: vec![(ALLOW_CUSTOM_EXE, "Disable bypass")],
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
        if let Some(text) = self.carry_status() {
            out.push(Banner {
                text,
                buttons: vec![],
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
        if let Some(u) = &self.update
            && !self.update_dismissed
        {
            let preview = u.notes_preview(84);
            let name = format!("{} {}", core::brand::BUILD, core::brand::shown(&u.tag));
            let text = if preview.is_empty() {
                format!("{name} available")
            } else {
                format!("{name} available · {preview}")
            };
            let mut buttons = Vec::new();
            if u.has_download() {
                buttons.push((UPDATE_APPLY, "Update & Restart"));
            }
            buttons.push((UPDATE_OPEN, "Release Notes"));
            buttons.push((UPDATE_LATER, "Later"));
            out.push(Banner {
                text,
                buttons,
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
        if id != ACH_RESET {
            self.ach_reset_arm = None;
        }
        if !(ROW..TITLE).contains(&id) && !self.external {
            self.flush()?;
        }
        if self.launch.is_some() && id != CANCEL {
            return Ok(Action::None);
        }
        match id {
            NAV..=29 => {
                self.raw_tweaks = false;
                self.goto(PAGES[(id - NAV) as usize])
            }
            HOME_ACHIEVEMENTS_PILL | TOOLS_ACHIEVEMENTS | TOP_ACHIEVEMENTS => self.goto(Achievements),
            VERSION_LIST..=HOME_SHUFFLE | PRESET_LIST..SEGMENT_END | TOP_BENCHMARK..=BENCH_DONT => return self.shell_action(id, dir),
            ACH_FILTER_BASE..=2012 => {
                let idx = (id - ACH_FILTER_BASE) as usize;
                if let Some(&filter) = AchievementFilter::ALL.get(idx) {
                    self.ach_filter = filter;
                    self.scroll = 0.;
                    self.springs.remove(&902);
                }
            }
            ACH_SET_ENABLED => {
                let next = !self.cfg.achievements.enabled;
                self.save_now(
                    if next {
                        "Achievements enabled"
                    } else {
                        "Achievements disabled"
                    },
                    |c| {
                        c.achievements.enabled = next;
                        Ok(())
                    },
                )?;
            }
            ACH_SET_TOASTS => {
                const MODES: [&str; 3] = ["auto", "on", "off"];
                let cur = MODES
                    .iter()
                    .position(|&m| m == self.cfg.achievements.toasts)
                    .unwrap_or(0);
                let step = if dir < 0 { -1isize } else { 1isize };
                let next = MODES[(cur as isize + step).rem_euclid(MODES.len() as isize) as usize];
                let note = format!(
                    "Achievement toasts · {}",
                    achievements_view::toasts_label(next)
                );
                self.save_now(&note, |c| {
                    c.achievements.toasts = next.into();
                    Ok(())
                })?;
            }
            ACH_SET_SOUND => {
                let next = !self.cfg.achievements.sound;
                self.save_now(
                    if next {
                        "Achievement sound on"
                    } else {
                        "Achievement sound muted"
                    },
                    |c| {
                        c.achievements.sound = next;
                        Ok(())
                    },
                )?;
            }
            ACH_SET_VOLUME => {
                let step = if dir < 0 { -10i32 } else { 10i32 };
                let next = (i32::from(self.cfg.achievements.volume) + step).clamp(0, 100) as u8;
                let note = format!("Achievement volume · {next}%");
                self.save_now(&note, |c| {
                    c.achievements.volume = next;
                    Ok(())
                })?;
            }
            ACH_SET_POSITION => {
                const POS: [&str; 4] = ["top_center", "bottom_center", "top_right", "bottom_right"];
                let cur = POS
                    .iter()
                    .position(|&m| m == self.cfg.achievements.position)
                    .unwrap_or(0);
                let step = if dir < 0 { -1isize } else { 1isize };
                let next = POS[(cur as isize + step).rem_euclid(POS.len() as isize) as usize];
                let note = format!(
                    "Achievement position · {}",
                    achievements_view::position_label(next)
                );
                self.save_now(&note, |c| {
                    c.achievements.position = next.into();
                    Ok(())
                })?;
            }
            ACH_SET_HIDE_SECRETS => {
                let next = !self.cfg.achievements.hide_secrets;
                self.save_now(
                    if next {
                        "Secret achievements hidden"
                    } else {
                        "Secret achievements revealed"
                    },
                    |c| {
                        c.achievements.hide_secrets = next;
                        Ok(())
                    },
                )?;
            }
            ACH_SET_PROGRESS_TOASTS => {
                let next = !self.cfg.achievements.progress_toasts;
                self.save_now(
                    if next {
                        "Progress toasts on"
                    } else {
                        "Progress toasts off"
                    },
                    |c| {
                        c.achievements.progress_toasts = next;
                        Ok(())
                    },
                )?;
            }
            ACH_IMPORT => {
                ensure!(self.writable(), "Read only");
                launch::ensure_idle(&root)?;
                let tid = self.title_id();
                let local = self.local_app_data.clone();
                self.start("Importing achievements", move |_| {
                    launch::ensure_idle(&root)?;
                    Ok(Job::AchievementsImported(
                        achievements::import_external_progress(&root, &tid, local.as_deref())?,
                    ))
                })?;
            }
            ACH_RESET => {
                ensure!(self.writable(), "Read only");
                launch::ensure_idle(&root)?;
                if self.ach_reset_armed() {
                    self.ach_reset_arm = None;
                    let tid = self.title_id();
                    let res = achievements::reset_progress_with_backup(&root, &tid)?;
                    self.refresh_achievements();
                    let msg = match res
                        .backup_path
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().into_owned())
                    {
                        Some(name) => format!("Progress reset · backup saved ({name})"),
                        None => "Achievement progress cleared".into(),
                    };
                    self.toast(msg, None);
                } else {
                    self.ach_reset_arm = Some(Instant::now() + Duration::from_secs(5));
                    self.toast(
                        "Click Reset again within 5s to confirm (backup saved)".into(),
                        None,
                    );
                }
            }
            ACH_ITEM_BASE..=2355 => {
                let idx = (id - ACH_ITEM_BASE) as usize;
                if idx < self.achievements.items.len() {
                    self.ach_selected = idx;
                }
            }
            BEER_RR => self.toggle_beer_rr()?,
            HOME_MODS_PILL => self.goto(Mods),
            MOD_CLEAN_LAUNCH => {
                let next = !self.cfg.mods.clean_launch;
                self.save_now(
                    if next {
                        "Clean Session ON · Mods bypassed"
                    } else {
                        "Clean Session OFF · Mods enabled"
                    },
                    |c| {
                        c.mods.clean_launch = next;
                        Ok(())
                    },
                )?;
            }
            MOD_VISE_INSTALL => {
                ensure!(self.writable(), "Read only");
                let http = self.http.clone();
                let cfg = self.cfg.clone();
                let cur_ver = self.mod_inv.vise.version().map(str::to_owned);
                let has_newer = self
                    .vise_latest
                    .as_ref()
                    .is_some_and(|rel| cur_ver.as_deref() != Some(rel.version.as_str()));
                if !self.mod_inv.vise_installed() || has_newer {
                    launch::ensure_idle(&root)?;
                    self.start_watched("Installing VISE", http, move |net| {
                        launch::ensure_idle(&root)?;
                        Ok(Job::ViseInstalled(mods::vise::install_vise_online(&root, &cfg, net, &|stage| net.stage(stage, "VISE"))?))
                    })?;
                } else {
                    self.start("Checking VISE release", move |_| {
                        Ok(Job::ViseChecked(mods::vise::check_latest_vise(
                            &cfg.mods.vise_release_url,
                            &*http,
                        )?))
                    })?;
                }
            }
            MOD_VISE_ROLLBACK => {
                ensure!(self.writable(), "Read only");
                launch::ensure_idle(&root)?;
                let cfg = self.cfg.clone();
                self.start("Rolling back VISE", move |_| {
                    launch::ensure_idle(&root)?;
                    Ok(Job::ViseRolledBack(mods::vise::rollback_vise(&root, &cfg)?))
                })?;
            }
            MOD_VISE_MASTER => {
                ensure!(self.writable(), "Read only");
                let enable = !self.mod_inv.vise_active();
                let on = mods::vise::toggle_vise_master(&root, enable)?;
                self.refresh_mods();
                self.recheck();
                self.toast(
                    if on {
                        "VISE Mod Loader enabled".into()
                    } else {
                        "VISE Mod Loader paused".into()
                    },
                    None,
                );
            }
            MOD_VISE_MENU => {
                ensure!(self.writable(), "Read only");
                let enable = self.mod_inv.vise_menu_enabled != Some(true);
                let on = mods::vise::toggle_vise_menu(&root, enable)?;
                self.refresh_mods();
                self.recheck();
                self.toast(
                    if on {
                        "VISE Trainer Menu (F4) enabled".into()
                    } else {
                        "VISE Trainer Menu (F4) disabled".into()
                    },
                    None,
                );
            }
            MOD_VISE_ZIP => {
                ensure!(self.writable(), "Read only");
                return Ok(Action::PickViseZip);
            }
            TOP_CHARACTERS => self.goto(Page::Characters),
            CHAR_UPLOAD => {
                ensure!(self.writable(), "Close the game first");
                // The file picker always opens; Blender is looked for again once a file is chosen.
                return Ok(Action::PickCharacter);
            }
            CHAR_SHOW..=4931 => self.show_character((id - CHAR_SHOW) as usize),
            CHAR_BRING..=5071 => self.bring_character((id - CHAR_BRING) as usize)?,
            CHAR_DELETE..=5371 => self.delete_character((id - CHAR_DELETE) as usize)?,
            MOD_ADD => {
                ensure!(self.writable(), "Read only");
                return Ok(Action::PickModFiles);
            }
            MOD_OPEN_ROOT => {
                let dir = mods::ensure_mods_dirs(&root)?;
                return Ok(Action::Open(dir));
            }
            MOD_FILTER_BASE..=98 => {
                let idx = (id - MOD_FILTER_BASE) as usize;
                if let Some(&f) = ModFilter::ALL.get(idx) {
                    self.mod_filter = f;
                    self.scroll = 0.;
                }
            }
            MOD_ITEM_BASE..MOD_CONFLICT_FIX => {
                let mod_idx = ((id - MOD_ITEM_BASE) / 4) as usize;
                let slot = (id - MOD_ITEM_BASE) % 4;
                let entry = self
                    .mod_inv
                    .mods
                    .get(mod_idx)
                    .context("Mod no longer present")?
                    .clone();
                self.mod_selected = mod_idx;
                match slot {
                    0 => {
                        // Pointer click selects row; Keyboard/Gamepad Enter/A toggles it directly
                        if self.mode != InputMode::Pointer {
                            ensure!(self.writable(), "Read only");
                            let on = mods::inventory::toggle_mod(&root, &entry)?;
                            self.refresh_mods();
                            self.recheck();
                            self.toast(
                                format!(
                                    "{} {}",
                                    entry.name,
                                    if on { "enabled" } else { "disabled" }
                                ),
                                None,
                            );
                        }
                    }
                    1 => {
                        ensure!(self.writable(), "Read only");
                        let on = mods::inventory::toggle_mod(&root, &entry)?;
                        self.refresh_mods();
                        self.recheck();
                        self.toast(
                            format!("{} {}", entry.name, if on { "enabled" } else { "disabled" }),
                            None,
                        );
                    }
                    2 => return Ok(Action::Reveal(entry.path)),
                    3 => {
                        ensure!(self.writable(), "Read only");
                        if self.mod_delete_armed_for(&entry.id) {
                            self.mod_delete_arm = None;
                            mods::inventory::remove_mod(&root, &entry)?;
                            self.refresh_mods();
                            self.recheck();
                            self.toast(format!("Removed {}", entry.name), None);
                        } else {
                            self.mod_delete_arm =
                                Some((entry.id.clone(), Instant::now() + Duration::from_secs(5)));
                            self.toast(
                                format!("Press Sure? within 5s to remove {}", entry.name),
                                None,
                            );
                        }
                    }
                    _ => {}
                }
            }
            MOD_CONFLICT_FIX..MOD_DIR_SCRIPTS => {
                ensure!(self.writable(), "Read only");
                let c_idx = (id - MOD_CONFLICT_FIX) as usize;
                let conflict = self
                    .mod_inv
                    .conflicts
                    .get(c_idx)
                    .context("Conflict no longer present")?
                    .clone();
                // The click on the fix is the player's yes: a file it deletes is the one it names.
                let approved = conflict.fix.as_ref().and_then(|fix| fix.deletes(&root));
                let note = mods::inventory::resolve_conflict(&root, &conflict, approved.as_deref())?;
                self.toast(note, None);
                self.refresh_mods();
                self.recheck();
            }
            MOD_DIR_SCRIPTS..=MOD_DIR_ROOT => {
                let rel = match id {
                    MOD_DIR_SCRIPTS => "bin/scripts",
                    MOD_DIR_PLUGINS => "bin/plugins",
                    MOD_DIR_STREAM => "bin/mods/stream",
                    _ => "mods",
                };
                let dir = core::inside(&root, Path::new(rel))?;
                fs::create_dir_all(&dir)?;
                return Ok(Action::Open(dir));
            }
            GAME if self.native_install() => self.show_native_setup(true)?,
            GAME if !self.writable() => bail!("Read only"),
            OPEN_NATIVE_SETUP => self.show_native_setup(false)?,
            NATIVE_SETUP_BROWSE_SOURCE..=NATIVE_SETUP_MOVE_INSTALL => {
                return self.activate_native_setup(id);
            }
            BACK if self.page == NativeSetup => self.leave_native_setup()?,
            GAME => self.goto(Setup(1)),
            DEVELOPER => return Ok(Action::DeveloperMode),
            CORE_ISOLATION => return Ok(Action::CoreIsolation),
            NEWS_TAB => return self.shell_action(TOP_VERSIONS, 1),
            HEALTH_TAB => self.goto(Health),
            PAGEFILE_SETTINGS => return Ok(Action::PagefileSettings),
            POWER_SETTINGS => return Ok(Action::PowerSettings),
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
                    let profile = self.cfg.meta.profile.trim().to_ascii_lowercase();
                    let unset = matches!(profile.as_str(), "" | "auto" | "default");
                    if !self.cfg.meta.setup_done
                        && unset
                        && self.settings.get("meta", "launcher_preset").is_none()
                        && self.selected().is_none()
                    {
                        self.preset(self.recommended())?
                    }
                    self.goto(Setup(3))
                }
                _ => {}
            },
            BACK if self.page == Setup(1) && !self.cfg.meta.setup_done => return Ok(Action::Quit),
            BACK => self.goto(match self.page {
                Setup(n) if n > 1 => Setup(n - 1),
                Shader | Saves | Snapshots => Tools,
                _ => Home,
            }),
            mod_updates::LINK..=mod_updates::CHECK_ALL => return self.mod_update_action(id),
            multiplayer::FIELD..=multiplayer::FRESH | multiplayer::MOD..=multiplayer::MOD_LAST => {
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
                } else {
                    return self.request_play();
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
            RAW_TOGGLE => {
                self.raw_tweaks = !self.raw_tweaks;
                self.focus = RAW_TOGGLE;
            }
            CHOICE..TEMPLATE => {
                let row = self.open_choice.context("Setting unavailable")?;
                let value = self
                    .choices(row)
                    .get((id - CHOICE) as usize)
                    .context("Setting unavailable")?
                    .0
                    .clone();
                self.set_row(row, &value)?;
                self.open_choice = None;
                self.focus = ROW + row as u32;
                self.reveal = true;
            }
            TEMPLATE..VERSIONS => {
                let i = (id - TEMPLATE) as usize;
                ensure!(
                    self.preset_open && self.items().contains(&Item::Preset(i)),
                    "Preset unavailable"
                );
                self.preset(i)?;
                self.preset_open = false;
                self.focus = self.first_row();
                self.reveal = true;
            }
            EXT_RELOAD => {
                self.reload_cfg();
                self.toast("Reloaded lmb.toml".into(), None);
            }
            EXT_KEEP => {
                let disk = store::load_lmb(&root)?;
                self.cfg.rebase_document(&self.saved, &disk);
                self.saved = disk;
                self.recheck();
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
                self.carry_settled()?;
                let old = self.old_cache().context("No old shader cache found")?;
                self.start("Deleting old shader cache", move |_| {
                    launch::ensure_idle(&root)?;
                    Ok(Job::OldCache(frontier::remove_old_cache(&old)?))
                })?;
            }
            UPDATE_CHECK => {
                self.start_update_check(true);
            }
            UPDATE_LATER => {
                self.update_dismissed = true;
            }
            UPDATE_SKIP => {
                let tag = self
                    .update
                    .as_ref()
                    .map(|u| u.tag.clone())
                    .context("No update to skip")?;
                let tag_copy = tag.clone();
                self.save_now("Skipped release version", move |c| {
                    c.updates.skipped_version = tag_copy;
                    Ok(())
                })?;
                self.update_dismissed = true;
                self.update = None;
                self.update_check_state = UpdateCheckState::Skipped(format!("Skipped {tag}"));
                self.toast(
                    format!("Skipped {tag} · Newer releases will still notify"),
                    None,
                );
            }
            UPDATE_OPEN => {
                let url = self
                    .update
                    .as_ref()
                    .map(updater::ReleaseInfo::release_page_url)
                    .unwrap_or_else(|| RELEASES.into());
                return Ok(Action::Draft(url));
            }
            UPDATE_APPLY => {
                ensure!(self.writable(), "Read only");
                updater::ensure_idle_for_update(&root)?;
                let info = self.update.clone().context("No update available")?;
                let entry = versions::merge("", vec![], vec![info])
                    .pop()
                    .context("No update package")?;
                // The banner button names the version, so it needs no second press.
                self.armed_version = Some(entry.version.clone());
                self.switch_version(entry)?;
            }
            UPDATE_ROLLBACK => {
                ensure!(self.writable(), "Read only");
                updater::ensure_idle_for_update(&root)?;
                ensure!(
                    updater::available_rollback(&root).is_some(),
                    "No previous update backup available"
                );
                self.start_update("Rolling back previous update", move |_prog| {
                    let report = updater::rollback_previous_update(&root, true)?;
                    Ok(Job::Updated(report, updater::installed_version(&root)))
                })?;
            }
            GUARD..CRASH => {
                let (g, f) = (((id - GUARD) / 4) as usize, ((id - GUARD) % 4) as usize);
                let fix = self
                    .guardrails
                    .get(g)
                    .and_then(|r| r.fixes.get(f))
                    .context("Fix unavailable")?
                    .clone();
                let mut note_override = None;
                self.save_now(&fix.label, |c| {
                    // The click on the fix is the player's yes for a file it deletes.
                    let approved = match &fix.action {
                        frontier::GuardrailFixAction::ModConflictFix(f) => f.deletes(&root),
                        _ => None,
                    };
                    note_override = frontier::apply_guardrail_fix_with_root(&root, c, &fix.action, approved.as_deref())?;
                    Ok(())
                })?;
                self.refresh_mods();
                self.recheck();
                if let Some(msg) = note_override {
                    self.toast(msg, None);
                }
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
            VERSIONS => self.open_versions(),
            MFG_GET if self.writable() => {
                self.start_mfg(true)?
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
            MFG_DOWNLOAD => self.download_mfg_unlocker(Arc::new(updater::WinHttpClient), |net| mfg_unlocker::RELEASE.download(net))?,
            MFG_INSTALL => {
                ensure!(!self.busy(), "Wait for the current operation");
                ensure!(
                    self.mfg_controls_visible(),
                    "MFG Unlocker setup is unavailable"
                );
                self.require_settings_writer()?;
                return Ok(Action::PickMfgUnlocker);
            }
            MFG_REMOVE => {
                ensure!(!self.busy(), "Wait for the current operation");
                self.remove_mfg_unlocker_file()?;
            }
            PRESET_IMPORT if self.writable() => return Ok(Action::PickPresetImport),
            PRESET_EXPORT => {
                let file = format!("lmb-preset-{}.toml", core::nonce());
                self.export_preset_file(root.join(file))?;
            }
            ALLOW_CUSTOM_EXE => self.toggle_allow_custom_binary()?,
            CACHE_PICK if self.writable() => return Ok(Action::PickCache),
            CACHE_PORTABLE if self.writable() => self.use_portable_cache()?,
            CACHE_RESET if self.writable() => {
                self.save_now("Shader cache reset to default", |c| {
                    c.meta.cache_dir.clear();
                    Ok(())
                })?;
                self.refresh_cache_size();
            }
            CACHE_OPEN => {
                let dir = self.cache_dir();
                fs::create_dir_all(&dir)
                    .with_context(|| format!("Cannot open {}", dir.display()))?;
                return Ok(Action::Open(dir));
            }
            CACHE_CLEAR => {
                ensure!(self.writable(), "Read only");
                self.carry_settled()?;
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
                let hw = self.hw.clone();
                self.start("Creating report", move |_| {
                    let canaries = report::runtime_canaries(&root, &libraries);
                    Ok(Job::Report(report::build(report::ReportPlan {
                        root: &root,
                        include_save,
                        version: &version,
                        canaries: &canaries.iter().map(String::as_str).collect::<Vec<_>>(),
                        hardware: Some(&hw),
                    })?))
                })?;
            }
            #[cfg(windows)]
            HEAP => {
                ensure!(self.writable(), "Read only");
                let target = nv_heap::target(self.hw.vendor, self.hw.dedicated_mib)
                    .or_else(|| (self.hw.vendor == Some(0x10de)).then_some(2048));
                let gpu = self.hw.gpu.clone().unwrap_or_else(|| "NVIDIA".into());
                let driver = self
                    .hw
                    .driver_version
                    .clone()
                    .unwrap_or_else(|| "unknown".into());
                let leaf = self
                    .release
                    .as_ref()
                    .and_then(|rel| rel.exe.file_name().and_then(|n| n.to_str()))
                    .unwrap_or("larp.exe")
                    .to_owned();
                let existing = self.heap.clone();
                self.start("Updating NVIDIA profile", move |_| {
                    let dir = nv_heap::profile_dir()?;
                    let mut r = match existing {
                        Some(mut rec) => {
                            rec.reload_from_disk(&dir)?;
                            if let Some(t) = target {
                                rec.repair_target(&dir, t)?;
                            }
                            rec
                        }
                        None => {
                            let t = target.context("NVIDIA GPU required for shader heap fix")?;
                            nv_heap::Record::observe(&dir, &gpu, &driver, &leaf, Some(t), None)?
                        }
                    };
                    let err = r
                        .fix_once(&root, &dir, true)
                        .err()
                        .map(|e| format!("{e:#}"));
                    Ok(Job::Heap(r, err))
                })?
            }
            #[cfg(not(windows))]
            HEAP => bail!("NVIDIA profile tools need Windows"),
            #[cfg(windows)]
            LARGE_PAGES => {
                if self.large_pages == large_pages::LargePageStatus::Available
                    || matches!(
                        self.large_pages_note,
                        Some(
                            LargePageNotice::EnabledNeedsSignOut
                                | LargePageNotice::GrantedRebootAndRunAsAdmin
                        )
                    )
                {
                    return Ok(Action::None);
                }
                self.start("Enabling 2 MB Large Pages", move |_| {
                    Ok(Job::LargePages(
                        large_pages::enable_for_current_user().map_err(|e| format!("{e:#}")),
                    ))
                })?
            }
            #[cfg(not(windows))]
            LARGE_PAGES => bail!("2 MB Large Pages setup requires Windows"),
            #[cfg(windows)]
            PAGEFILE => self.start("Setting the Windows pagefile", move |_| {
                Ok(Job::Pagefile(
                    pagefile::fix_for_this_pc().map_err(|e| format!("{e:#}")),
                ))
            })?,
            #[cfg(not(windows))]
            PAGEFILE => bail!("The pagefile fix requires Windows"),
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
        self.task.is_some() || self.native_busy()
    }
    pub fn finishing(&self) -> bool {
        self.busy() || self.carry_job.is_some()
    }
    pub fn polling(&self) -> bool {
        self.busy()
            || self.native_polling()
            || self.multi.working()
            || self.carry_job.is_some()
            || self.probe.is_some()
            || self.pending.is_some()
            || self.health_job.is_some()
            || self.update_job.is_some()
            || self.releases_job.is_some()
            || self.launch.is_some()
            || self.bench.run.is_some()
            || self.cleanup.pending()
            || self.cleanup.armed()
            || self.mod_delete_arm.is_some()
    }
    pub fn clear_pointer(&mut self, leave: bool) {
        if leave {
            self.pointer_left = self.pointer.take().or(self.pointer_left);
            if self.hover == Some(self.focus) {
                self.focus = 0;
            }
            self.hover = None
        } else {
            self.down = None;
            if let Err(e) = self.drop_slider() {
                self.toast(format!("{e:#}"), None);
            }
        }
    }
    pub fn prepare_close(&mut self) {
        if let Err(e) = self.drop_slider() {
            self.log(&format!("Close: the slider's value was not kept: {e:#}"));
        }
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
        if self.native_install() {
            // The play process verifies the converted files and prepares the launch.
            ensure!(
                self.native_setup.ready_to_play && !self.native_setup.scanning,
                "Complete Native Setup before playing"
            );
            let result = core::native_setup::recorded_source(&self.root)
                .context("Select the source folder in Native Setup")
                .and_then(|source| core::native_setup::require_texture_bake(&self.root, &source));
            if result.is_err() {
                self.native_setup.ready_to_play = false;
                self.show_native_setup(false)?;
            }
            result?;
        } else if let Err(e) = launch::preflight(&self.root, &self.hw) {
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
        if self.page.list() || matches!(self.page, Page::Mods | Page::Characters | Page::Achievements | Page::Presets | Page::Health | Page::Versions) {
            self.scroll = (self.scroll - notches * 132.).clamp(0., self.scroll_max);
        } else if self.page == Page::Snapshots {
            let len = self.snapshots.len();
            if notches < 0. && self.offset + PAGE_SIZE < len {
                self.offset += PAGE_SIZE;
            } else if notches > 0. {
                self.offset = self.offset.saturating_sub(PAGE_SIZE);
            }
        }
    }
    /// Moves the focus to the nearest thing `way` of it; with nothing there a longer page scrolls. `first`: where it
    /// starts when what had it is gone.
    fn steer(&mut self, way: steer::Way, first: u32) {
        let mut things: Vec<(u32, Rect)> = vec![];
        for h in self.hits.iter().filter(|h| h.slot & self.mask != 0 && h.part != Part::Label) {
            // A setting's choices side by side are the mouse's way: left and right on the setting do the same.
            if (SEGMENT..SEGMENT_END).contains(&h.node) {
                continue;
            }
            match things.iter_mut().find(|(id, _)| *id == h.node) {
                Some((_, r)) if h.rect.w * h.rect.h > r.w * r.h => *r = h.rect,
                Some(_) => {}
                None => things.push((h.node, h.rect)),
            }
        }
        let Some(&from) = things.iter().find(|(id, _)| *id == self.focus) else {
            (self.focus, self.lane, self.reveal) = (first, None, true);
            return;
        };
        let r = from.1;
        let lane = match (way.upright(), self.lane) {
            (true, Some((id, x))) if id == self.focus => x,
            (true, _) => r.x + r.w.min(400.) / 2.,
            (false, _) => r.y + r.h / 2.,
        };
        match steer::next(&things, from, way, lane) {
            Some(id) => {
                (self.focus, self.reveal) = (id, true);
                self.lane = way.upright().then_some((id, lane));
            }
            None if way.upright() => self.wheel(if way == steer::Way::Up { 1. } else { -1. }),
            None => {}
        }
    }
    /// The page open now, among those at the side of the settings.
    fn side_page(&self) -> Option<u32> {
        self.hits.iter().filter(|h| h.slot & self.mask != 0 && (NAV..UNDO).contains(&h.node)).map(|h| h.node).find(|id| PAGES.get((id - NAV) as usize) == Some(&self.page))
    }
    /// LT and RT: the section before or after in the settings, about a screenful elsewhere.
    fn leap(&mut self, down: bool) {
        if !self.page.list() {
            self.wheel(if down { -4. } else { 4. });
            return;
        }
        // The first setting of each section.
        let (mut firsts, mut fresh) = (vec![], true);
        let mut at = None;
        for item in self.items() {
            match item {
                Item::Head(_) | Item::Group(_) => fresh = true,
                Item::Row(i) => {
                    let id = ROW + i as u32;
                    if std::mem::take(&mut fresh) {
                        firsts.push(id);
                    }
                    if id == self.focus {
                        at = Some((firsts.len() - 1, firsts.last() == Some(&id)));
                    }
                }
                _ => {}
            }
        }
        let to = match (at, down) {
            (Some((s, _)), true) => s + 1,
            (Some((s, true)), false) => s.saturating_sub(1),
            (Some((s, false)), false) => s,
            (None, true) => 0,
            (None, false) => firsts.len().saturating_sub(1),
        };
        if let Some(&id) = firsts.get(to) {
            (self.focus, self.lane, self.reveal) = (id, None, true);
        }
    }
    fn list_step(&mut self, key: u32) -> bool {
        if self.page == Page::Achievements
            && (ACH_ITEM_BASE..ACH_ITEM_BASE + 256).contains(&self.focus)
        {
            let visible = self.filtered_achievement_indices();
            let cur_idx = (self.focus - ACH_ITEM_BASE) as usize;
            let Some(pos) = visible.iter().position(|&idx| idx == cur_idx) else {
                return false;
            };
            let next_pos = if key == 38 {
                pos.checked_sub(1)
            } else {
                Some(pos + 1).filter(|&n| n < visible.len())
            };
            if let Some(np) = next_pos {
                let next_idx = visible[np];
                self.ach_selected = next_idx;
                self.focus = ACH_ITEM_BASE + next_idx as u32;
                self.reveal = true;
                return true;
            }
            return false;
        }
        if self.page == Page::Mods && (MOD_ITEM_BASE..MOD_CONFLICT_FIX).contains(&self.focus) {
            let visible = self.filtered_mod_indices();
            let cur_idx = ((self.focus - MOD_ITEM_BASE) / 4) as usize;
            let slot = (self.focus - MOD_ITEM_BASE) % 4;
            let Some(pos) = visible.iter().position(|&idx| idx == cur_idx) else {
                return false;
            };
            let next_pos = if key == 38 {
                pos.checked_sub(1)
            } else {
                Some(pos + 1).filter(|&n| n < visible.len())
            };
            if let Some(np) = next_pos {
                let next_idx = visible[np];
                self.mod_selected = next_idx;
                self.focus = MOD_ITEM_BASE + next_idx as u32 * 4 + slot;
                self.reveal = true;
                return true;
            }
            return false;
        }
        // Presets and versions: through the whole list, also what is scrolled out of sight; the right side follows.
        if self.page == Page::Presets && (PRESET_LIST..PRESET_LIST + 100).contains(&self.focus) {
            let order = front::listed(self.presets.len());
            let at = order.iter().position(|i| PRESET_LIST + *i as u32 == self.focus);
            let next = at.and_then(|at| if key == 38 { at.checked_sub(1) } else { Some(at + 1) }).and_then(|n| order.get(n));
            let Some(&next) = next else { return false };
            self.focus = PRESET_LIST + next as u32;
            (self.preset_shown, self.preset_rays, self.reveal) = (Some(next), None, true);
            return true;
        }
        if self.page == Page::Versions && (VERSION_LIST..VERSION_LIST + 100).contains(&self.focus) {
            let at = (self.focus - VERSION_LIST) as usize;
            let next = if key == 38 { at.checked_sub(1) } else { Some(at + 1) }.filter(|n| *n < self.versions.len().min(100));
            let Some(next) = next else { return false };
            self.focus = VERSION_LIST + next as u32;
            (self.version_shown, self.armed_version, self.reveal) = (next, None, true);
            return true;
        }
        if !self.page.list() {
            return false;
        }
        let ids: Vec<u32> = self
            .items()
            .iter()
            .filter_map(|item| match item {
                Item::Row(i) => Some(ROW + *i as u32),
                Item::Head(Section::Raw) => Some(RAW_TOGGLE),
                Item::Preset(i) => Some(TEMPLATE + *i as u32),
                Item::Choice(_, j) => Some(CHOICE + *j as u32),
                Item::Guard(i) if self.writable() && !self.guardrails[*i].fixes.is_empty() => {
                    Some(GUARD + *i as u32 * 4)
                }
                Item::MfgUnlocker if self.writable() && !self.busy() => Some(
                    if mfg_unlocker::installed_mfg_unlockers(&self.root)
                        .next()
                        .is_some()
                    {
                        MFG_INSTALL
                    } else {
                        MFG_DOWNLOAD
                    },
                ),
                Item::Guard(_) | Item::Head(_) | Item::Group(_) | Item::MfgUnlocker => None,
            })
            .collect();
        let Some(at) = ids.iter().position(|id| *id == self.focus) else {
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
            // Past the last setting: the card at the page's end, if it has one.
            None if key == 40 && self.scroll < self.scroll_max && matches!(self.page, Page::Experimental | Page::PreLaunch) => {
                self.scroll = self.scroll_max;
                self.focus = if self.page == Page::PreLaunch { UPDATE_CHECK } else { LARGE_PAGES };
                true
            }
            None => false,
        }
    }
    pub fn input(&mut self, input: Input) -> Result<Action> {
        if let Input::DropFiles(paths) = input {
            let (presets, paths): (Vec<_>, Vec<_>) = paths
                .into_iter()
                .partition(|path| preset_library::is_toml(path));
            for path in presets {
                self.import_preset_file(path)?;
            }
            let (models, paths): (Vec<_>, Vec<_>) = paths
                .into_iter()
                .partition(|path| path.extension().is_some_and(|e| e.eq_ignore_ascii_case("blend")));
            if self.launch.is_none() && let Some(model) = models.into_iter().next() {
                self.goto(Page::Characters);
                self.upload_character(model)?;
            }
            if self.launch.is_none() && !paths.is_empty() {
                if self.page != Page::Mods {
                    self.goto(Page::Mods);
                }
                self.import_mods(paths)?;
            }
            return Ok(Action::None);
        }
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
            Input::Wheel(_) | Input::DropFiles(_) => return Ok(Action::None),
            Input::Move(x, _) if self.drag.is_some() => {
                self.drag_slider(x);
                return Ok(Action::None);
            }
            Input::Move(x, y) => {
                self.hover = hit(x, y).map(|h| h.node);
                if let Some(h) = hit(x, y) {
                    self.focus = h.node;
                }
                return Ok(Action::None);
            }
            Input::Down(x, y) => {
                self.tip_closed = true;
                let h = hit(x, y);
                self.down = h.map(|h| (h.node, h.part));
                if let Some(h) = h.filter(|h| h.part == Part::SliderTrack) {
                    let (node, rect) = (h.node, h.rect);
                    self.take_slider(node, rect, x)?;
                }
                return Ok(Action::None);
            }
            Input::Up(x, _) if self.drag.is_some() => {
                self.down = None;
                self.drag_slider(x);
                self.drop_slider()?;
                return Ok(Action::None);
            }
            Input::Up(x, y) => {
                let h = hit(x, y);
                let pressed = h.filter(|h| Some((h.node, h.part)) == self.down.take());
                let open = self.multi.typing.map(|i| multiplayer::FIELD + i as u32);
                if open.is_some() && pressed.map(|h| h.node) != open {
                    self.commit_session_field();
                }
                if self.mod_upd.typing.is_some() && pressed.map(|h| h.node) != Some(mod_updates::LINK) {
                    self.commit_mod_link();
                }
                if typing_id.is_some() && pressed.is_none_or(|h| Some(h.node) != typing_id) {
                    self.commit_edits(false)?;
                }
                if self.search_focused && pressed.is_none_or(|h| h.node != SETTINGS_SEARCH) {
                    self.search_focused = false;
                }
                let Some(h) = pressed else {
                    return Ok(Action::None);
                };
                self.focus = h.node;
                // A slider row's name only chooses it: the slider is dragged, or moved with the arrows.
                if h.part == Part::Label || (h.part == Part::Row && self.is_slider(h.node)) {
                    return Ok(Action::None);
                }
                if h.node == SETTINGS_SEARCH {
                    self.search_focused = true;
                    return Ok(Action::None);
                }
                if h.node == SETTINGS_SEARCH_CLEAR {
                    self.settings_search.clear();
                    self.search_focused = false;
                    self.scroll = 0.;
                    self.focus = self.first_row();
                    return Ok(Action::None);
                }
                if Some(h.node) == typing_id {
                    if h.part == Part::Value {
                        return Ok(Action::None);
                    }
                    return self.input(Input::Key(if h.part == Part::StepLeft { 37 } else { 39 }));
                }
                let list = (ROW..TITLE).contains(&h.node) && self.dropdown((h.node - ROW) as usize);
                return self.activate(
                    h.node,
                    if h.part == Part::StepLeft { -1 } else if list { 0 } else { 1 },
                    (h.part == Part::SliderTrack)
                        .then(|| ((x - h.rect.x) / h.rect.w).clamp(0., 1.)),
                );
            }
            Input::Search => {
                if self.launch.is_none()
                    && !matches!(self.page, Page::Setup(_) | Page::Launching | Page::Crash)
                {
                    if !self.page.list() {
                        self.goto(Page::Graphics);
                    }
                    self.commit_edits(false)?;
                    self.search_focused = true;
                    self.focus = SETTINGS_SEARCH;
                }
                return Ok(Action::None);
            }
            Input::SelectAll => {
                if self.multi.typing.is_some() {
                    self.multi.all = true;
                }
                return Ok(Action::None);
            }
            Input::Char(c) => {
                if self.mod_link_char(c) {
                    return Ok(Action::None);
                }
                if self.multi.typing.is_some() {
                    self.multi.push(c);
                    return Ok(Action::None);
                }
                if c == '/' && self.typing.is_none() && !self.search_focused {
                    return self.input(Input::Search);
                }
                if let Some((i, s)) = &mut self.typing {
                    let digits = ROWS[*i].key != "extra_ids";
                    if digits {
                        if c.is_ascii_digit() && s.len() < 10 {
                            s.push(c)
                        }
                    } else if (c.is_ascii_alphanumeric() || matches!(c, ',' | ' ')) && s.len() < 256
                    {
                        s.push(c);
                    }
                } else if self.page.list() && self.launch.is_none() {
                    if self.search_focused {
                        if !c.is_control() && self.settings_search.chars().count() < 64 {
                            self.settings_search.push(c);
                            self.scroll = 0.;
                        }
                    } else if c == '/' {
                        self.search_focused = true;
                        self.focus = SETTINGS_SEARCH;
                    } else if c.is_ascii_alphanumeric() {
                        self.search_focused = true;
                        self.focus = SETTINGS_SEARCH;
                        self.settings_search.push(c);
                        self.scroll = 0.;
                    }
                }
                return Ok(Action::None);
            }
            Input::Pad(b) => match b {
                1 => 38,
                2 => 40,
                4 => 37,
                8 => 39,
                TRIGGER_LEFT => 33,
                TRIGGER_RIGHT => 34,
                4096 => 13,
                8192 if self.page == Page::Home
                    || (self.page == Page::Setup(1) && !self.cfg.meta.setup_done) =>
                {
                    self.toast("Press Esc to quit".into(), None);
                    return Ok(Action::None);
                }
                // In a setting left and right change it: B goes to the pages at the side first, then back.
                8192 if self.page.list() && self.typing.is_none() && !self.search_focused && self.open_choice.is_none() && !self.preset_open
                    && (ROW..TITLE).contains(&self.focus)
                    && self.side_page().is_some() =>
                {
                    (self.focus, self.lane) = (self.side_page().unwrap_or(BACK), None);
                    return Ok(Action::None);
                }
                8192 => 27,
                256 | 512 => {
                    if self.launch.is_none() && !matches!(self.page, Page::Setup(_) | Page::Launching | Page::Crash) {
                        let tabs = chrome::TOP.len();
                        let i = self.page.top().unwrap_or(0);
                        if !self.external {
                            self.flush()?;
                        }
                        // Each page is found again as it was left.
                        let (page, focus) = (self.page, self.focus);
                        self.left_at.retain(|(p, _)| *p != page);
                        self.left_at.push((page, focus));
                        self.goto(chrome::TOP[(i + if b == 256 { tabs - 1 } else { 1 }) % tabs].2);
                        if let Some(&(_, focus)) = self.left_at.iter().find(|(p, _)| *p == self.page) {
                            (self.focus, self.reveal) = (focus, true);
                        }
                    }
                    return Ok(Action::None);
                }
                16384 if self.page == Page::Home && self.launch.is_none() => return self.activate(NEWS_TAB, 1, None),
                32768 if self.page == Page::Home && self.launch.is_none() => return self.activate(HOME_CHANGE, 1, None),
                16384 if self.page == Page::Presets => {
                    if self.beer_rr_offered() && self.writable() {
                        return self.activate(BEER_RR, 1, None);
                    }
                    return Ok(Action::None);
                }
                32768 if self.page == Page::Presets => return self.activate(PRESET_COMPARE, 1, None),
                16384 if self.page.list() && (ROW..TITLE).contains(&self.focus) => {
                    return self.activate(ROW_RESET + self.focus - ROW, 1, None);
                }
                32768 if self.page == Page::Mods && self.launch.is_none() => {
                    return self.activate(MOD_ADD, 1, None);
                }
                // Characters: Y uploads a Blender file, X shows the chosen row's character to friends (or stops).
                32768 if self.page == Page::Characters && self.launch.is_none() => {
                    return self.activate(CHAR_UPLOAD, 1, None);
                }
                16384 if self.page == Page::Characters && self.launch.is_none() => {
                    let row = [CHAR_DELETE, CHAR_BRING, CHAR_SHOW].iter().find_map(|&b| (b..b + core::characters::MOST as u32).contains(&self.focus).then(|| self.focus - b));
                    if let Some(i) = row {
                        return self.activate(CHAR_BRING + i, 1, None);
                    }
                    return Ok(Action::None);
                }
                32768 if self.page == Page::Achievements && self.launch.is_none() => {
                    return self.activate(ACH_IMPORT, 1, None);
                }
                16384 if self.page == Page::Mods && self.launch.is_none() => {
                    if (MOD_ITEM_BASE..MOD_CONFLICT_FIX).contains(&self.focus) {
                        let mod_idx = ((self.focus - MOD_ITEM_BASE) / 4) as usize;
                        return self.activate(MOD_ITEM_BASE + mod_idx as u32 * 4 + 3, 1, None);
                    }
                    return self.activate(MOD_OPEN_ROOT, 1, None);
                }
                _ => 0,
            },
            Input::Key(k) => k,
        };
        if self.mod_link_key(key) || self.session_key(key) {
            return Ok(Action::None);
        }
        if let Some((_, s)) = &mut self.typing {
            match key {
                8 => {
                    s.pop();
                }
                27 => self.typing = None,
                13 => self.commit_edits(true)?,
                _ => {}
            }
            return Ok(Action::None);
        }
        if self.search_focused {
            match key {
                8 => {
                    self.settings_search.pop();
                    self.scroll = 0.;
                }
                27 => {
                    self.settings_search.clear();
                    self.search_focused = false;
                    self.scroll = 0.;
                    self.focus = self.first_row();
                }
                13 | 40 => {
                    self.search_focused = false;
                    self.focus = self.first_row();
                    self.reveal = true;
                }
                _ => {}
            }
            return Ok(Action::None);
        }
        self.hover = None;
        self.tip_closed = true;
        if key == 27 {
            if let Some(row) = self.open_choice.take() {
                self.focus = ROW + row as u32;
                self.reveal = true;
                return Ok(Action::None);
            }
            if std::mem::take(&mut self.preset_open) {
                self.focus = ROW + rows::index("profile") as u32;
                self.reveal = true;
                return Ok(Action::None);
            }
            if self.page.list() && !self.settings_search.is_empty() {
                self.settings_search.clear();
                self.scroll = 0.;
                self.focus = self.first_row();
                return Ok(Action::None);
            }
            if self.page == Page::Mods && self.mod_delete_arm.take().is_some() {
                self.toast("Delete canceled".into(), None);
                return Ok(Action::None);
            }
            if self.page == Page::Achievements && self.ach_reset_arm.take().is_some() {
                self.toast("Reset canceled".into(), None);
                return Ok(Action::None);
            }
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
        // Buttons side by side in one item of a list (the MFG Unlocker's, a warning's fixes): up and down go from item
        // to item, left and right from button to button (owner, 2026-12-23: everything with a controller).
        if matches!(key, 37 | 39) {
            let side: Vec<u32> = match self.focus {
                MFG_DOWNLOAD | MFG_INSTALL | MFG_REMOVE => vec![MFG_DOWNLOAD, MFG_INSTALL, MFG_REMOVE],
                f if (GUARD..CRASH).contains(&f) => (0..4).map(|k| GUARD + (f - GUARD) / 4 * 4 + k).collect(),
                _ => vec![],
            };
            let side: Vec<u32> = side.into_iter().filter(|id| ids.contains(id)).collect();
            if let Some(at) = side.iter().position(|id| *id == self.focus) {
                let to = if key == 37 { at.checked_sub(1) } else { Some(at + 1).filter(|n| *n < side.len()) };
                if let Some(to) = to {
                    self.focus = side[to];
                    self.reveal = true;
                }
                return Ok(Action::None);
            }
        }
        if i.is_some()
            && (key == 13
                || key == 32
                || matches!(key, 37 | 39)
                    && ((ROW..TITLE).contains(&self.focus)
                        || matches!(
                            self.focus,
                            LOOK_TINT | ACH_SET_TOASTS | ACH_SET_VOLUME | ACH_SET_POSITION
                        )))
        {
            // Enter opens a list of choices; left and right step through it.
            let dir = match key {
                37 => -1,
                39 => 1,
                _ if (ROW..TITLE).contains(&self.focus) && self.dropdown((self.focus - ROW) as usize) => 0,
                _ => 1,
            };
            return self.activate(self.focus, dir, None);
        }
        if matches!(key, 38 | 40) && self.list_step(key) {
            return Ok(Action::None);
        }
        if let Some(way) = steer::Way::of(key) {
            self.steer(way, ids[0]);
        } else if matches!(key, 33 | 34) {
            self.leap(key == 34);
        } else if key == 9 {
            self.focus = ids[i.map_or(0, |i| (i + 1) % ids.len())];
            self.reveal = true;
        }
        Ok(Action::None)
    }
}

#[derive(Debug, Default)]
pub struct CloseGate {
    closing: bool,
    relaunch: Option<PathBuf>,
}

impl CloseGate {
    pub fn closing(&self) -> bool {
        self.closing
    }

    pub fn request(
        &mut self,
        a: &mut AppState,
        act: Action,
        relaunch: impl FnOnce(&Path) -> Result<()>,
    ) -> bool {
        a.prepare_close();
        if let Action::Restart(exe) = act {
            self.relaunch = Some(exe);
        }
        self.closing = true;
        if a.finishing() {
            a.toast("Finishing operation…".into(), None);
        }
        self.settle(a, relaunch)
    }

    pub fn settle(&mut self, a: &mut AppState, relaunch: impl FnOnce(&Path) -> Result<()>) -> bool {
        if !self.closing || a.finishing() {
            return false;
        }
        match self.relaunch.take().map_or(Ok(()), |exe| relaunch(&exe)) {
            Ok(()) => true,
            Err(e) => {
                self.closing = false;
                a.log(&format!("Action failed: {e:#}"));
                a.toast(format!("{e:#}"), None);
                false
            }
        }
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
