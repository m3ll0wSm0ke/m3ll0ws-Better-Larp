//! One-time v0.6 -> v0.7 `lmb.toml` auto-migrator and stale `bin/shader-replace/` quarantine.

use super::*;
use larp_settings::{
    lmb_config::{ADDON_ULTIMATE_EDITION, ADDON_VICE_CITY_PACK, CANONICAL_GAME_KEYS, LmbConfig},
    store::Ini,
};
use serde::{Deserialize, Serialize};

/// All 61 dead placebo keys from legacy `options.ini` that do nothing in v0.7.0,
/// plus stale internal keys (`_console`, `launcher_*`, `dlc_*`).
pub const DEAD_OPTION_KEYS: &[&str] = &[
    // 9 dead Frontier-only launcher/driver controls
    "launcher_language",
    "updates",
    "system_checks",
    "nv_low_latency",
    "nv_power",
    "nv_shader_cache",
    "nv_smooth_motion",
    "nv_vsync",
    "vram_limit",
    // 52 dead legacy post-FX / video / input / audio / shader-debug options
    "aim_vignette",
    "antilag2",
    "apu_workers",
    "arena_keep",
    "audio_gain",
    "audio_reverb",
    "compile_async",
    "copy_in_place",
    "cpu_qos",
    "d3d12_background",
    "dark_edges",
    "defer_discards",
    "defer_lists",
    "ds_create",
    "ds_full_power",
    "ds_haptics_band",
    "ds_haptics_layers",
    "ds_lightbar_idle",
    "ds_pad",
    "ds_ps5_drive",
    "ds_speed_limiter",
    "ds_touchpad",
    "dsp_thread",
    "dynamic_depth_bias",
    "exec_batch",
    "fg_proxy",
    "first_draw",
    "frame_cap",
    "fsr_fg_version",
    "guards",
    "heap_nonuniform",
    "host_dedupe",
    "input_mix",
    "intel_mesh_rest",
    "interp_f16_fix",
    "kept_auto_cap",
    "lens_flare",
    "letterbox",
    "lumasharpen",
    "memory_saver",
    "mesh_counts",
    "mesh_warm",
    "mouse_confine",
    "opt_window_clip",
    "pad_hides_cursor",
    "plane_composite",
    "precompile",
    "rt_boot_cycle",
    "rt_narrow_barriers",
    "screen_overlay",
    "vibrance",
    "xma_pool",
    // Stale pacing/internal keys
    "frame_pacing",
    "frame_pacing_fps",
    "pacing_fps",
    "max_refresh",
    "desired_fps",
    "pipeline_hold",
];

/// Turns on the add-ons a comma-separated list of store ids names.
fn grant_addons(cfg: &mut LmbConfig, ids: &str) {
    for part in ids.split(',') {
        let id = part.trim().to_ascii_uppercase();
        if id.is_empty() || id == "NONE" {
            continue;
        }
        if id == ADDON_ULTIMATE_EDITION {
            cfg.addons.ultimate_edition = true;
        } else if id == ADDON_VICE_CITY_PACK {
            cfg.addons.vice_city_pack = true;
        } else if !cfg.addons.extra_ids.contains(&id) {
            cfg.addons.extra_ids.push(id);
        }
    }
}

pub fn is_dead_option_key(key: &str) -> bool {
    let lower = key.trim().to_ascii_lowercase();
    DEAD_OPTION_KEYS.contains(&lower.as_str())
        || lower == "_console"
        || (lower.starts_with("dlc_")
            && !matches!(lower.as_str(), "dlc_ultimate_edition" | "dlc_vice_city_pack"))
        || (lower.starts_with("launcher_")
            && !matches!(
                lower.as_str(),
                "launcher_preset"
                    | "launcher_setup"
                    | "launcher_pacing"
                    | "launcher_before_auto"
                    | "launcher_heatwave"
                    | "launcher_prewarm_tier"
                    | "launcher_monitor"
            ))
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrationReport {
    pub migrated: bool,
    pub tree_tess_carryover: bool,
    pub movies_off_warning: bool,
    pub migrated_keys: Vec<String>,
    pub dropped_dead_keys: usize,
    pub archived_dir: Option<PathBuf>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShaderQuarantineNotice {
    pub quarantined_to: PathBuf,
    pub reason: String,
    pub dxil_count: usize,
}

fn timestamp_slug() -> String {
    let now = time::OffsetDateTime::now_utc();
    let fmt =
        time::format_description::parse_borrowed::<2>("[year][month][day]-[hour][minute][second]")
            .unwrap();
    now.format(&fmt)
        .unwrap_or_else(|_| now.unix_timestamp().to_string())
}

fn parse_bool_str(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" => Some(true),
        "0" | "off" | "false" | "no" => Some(false),
        _ => None,
    }
}

/// Parse legacy `env.ini` stripping both `#` and `;` comments outside quotes and unwrapping
/// matching outer `"..."` or `'...'` quotes on hand-edited values.
pub fn parse_legacy_env_ini(text: &str) -> Map<String> {
    let mut out = Map::new();
    for raw in text.strip_prefix('\u{feff}').unwrap_or(text).split(['\r', '\n']) {
        let cleaned = strip_ini_comment(raw).trim();
        if cleaned.is_empty() || cleaned.starts_with('[') {
            continue;
        }
        let Some((k, v)) = cleaned.split_once('=') else {
            continue;
        };
        let k = k.trim();
        if k.is_empty()
            || !k
                .bytes()
                .enumerate()
                .all(|(i, b)| b == b'_' || b.is_ascii_alphabetic() || (i > 0 && b.is_ascii_digit()))
        {
            continue;
        }
        let mut val = v.trim();
        if val.len() >= 2
            && ((val.starts_with('"') && val.ends_with('"'))
                || (val.starts_with('\'') && val.ends_with('\'')))
        {
            val = &val[1..val.len() - 1];
        }
        out.insert(k.to_ascii_uppercase(), val.to_string());
    }
    out
}

fn strip_ini_comment(line: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    for (i, ch) in line.char_indices() {
        match ch {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '#' | ';' if !in_single && !in_double => return &line[..i],
            _ => {}
        }
    }
    line
}

fn read_optional_ini(path: &Path) -> Result<Option<Ini>> {
    clean(path)?;
    if !path.try_exists()? {
        return Ok(None);
    }
    let bytes = read(path, 4 << 20)?;
    Ok(Some(Ini::decode(&bytes)?))
}

fn unique_dir(parent: &Path, base_name: &str) -> PathBuf {
    let candidate = parent.join(base_name);
    if !candidate.exists() {
        return candidate;
    }
    for n in 1..1000 {
        let numbered = parent.join(format!("{base_name}-{n}"));
        if !numbered.exists() {
            return numbered;
        }
    }
    parent.join(format!("{base_name}-{}", nonce()))
}

/// Run the one-time v0.6 -> v0.7 migration if `lmb.toml` does not yet exist.
/// If `lmb.toml` already exists, loads it cleanly without modifying legacy files.
pub fn migrate_if_needed(root: &Path) -> Result<(LmbConfig, MigrationReport)> {
    if inside(root, Path::new("lmb.toml"))?.try_exists()? {
        return existing_config(root);
    }
    let guard = lock(root, ".launcher-start.lock")?;
    crate::launch::ensure_idle(root)?;
    store::recover_for_play(root)?;
    migrate_if_needed_locked(root, &guard)
}

pub(crate) fn migrate_if_needed_locked(
    root: &Path,
    guard: &fs::File,
) -> Result<(LmbConfig, MigrationReport)> {
    if inside(root, Path::new("lmb.toml"))?.try_exists()? {
        return existing_config(root);
    }
    migrate_from_legacy_locked(root, true, guard)
}

fn existing_config(root: &Path) -> Result<(LmbConfig, MigrationReport)> {
    let cfg = store::load_lmb(root)?;
    let mut report = MigrationReport::default();
    if cfg.graphics.tree_tessellation_enabled {
        report.tree_tess_carryover = true;
        report.warnings.push(
                "tree_tessellation_enabled is on; disable it for much better foliage FPS and stability."
                    .into(),
            );
    }
    if cfg.graphics.movies == "off" {
        report.movies_off_warning = true;
        report
            .warnings
            .push("movies = off breaks in-game TVs; switch to movies = intro.".into());
    }
    Ok((cfg, report))
}

/// Explicitly import legacy v0.6 config files into a new `lmb.toml` and optionally archive
/// the legacy config files under `data/migrated-v06-<ts>/` (NEVER touching `data/<id>/saves/`!).
pub fn migrate_from_legacy(root: &Path, archive_old: bool) -> Result<(LmbConfig, MigrationReport)> {
    let guard = lock(root, ".launcher-start.lock")?;
    crate::launch::ensure_idle(root)?;
    store::recover_for_play(root)?;
    migrate_from_legacy_locked(root, archive_old, &guard)
}

fn migrate_from_legacy_locked(
    root: &Path,
    archive_old: bool,
    _guard: &fs::File,
) -> Result<(LmbConfig, MigrationReport)> {
    let mut cfg = LmbConfig::default();
    let mut report = MigrationReport::default();
    let mut to_archive: Vec<(PathBuf, String)> = Vec::new();

    // 1. game-dir.txt
    for (base, rel_label) in [
        (root.to_path_buf(), "game-dir.txt"),
        (
            root.parent().unwrap_or(root).to_path_buf(),
            "parent-game-dir.txt",
        ),
    ] {
        let p = base.join("game-dir.txt");
        if clean(&p).is_ok()
            && p.try_exists().unwrap_or(false)
            && let Ok(bytes) = read(&p, 65536)
            && let Some(line) = bytes.split(|b| matches!(b, 10 | 13)).next()
            && let Ok(text) = std::str::from_utf8(line)
        {
            let cleaned = text
                .trim_start_matches('\u{feff}')
                .trim()
                .trim_matches('"')
                .to_string();
            if !cleaned.is_empty() && cfg.meta.game_dir.is_empty() {
                cfg.meta.game_dir = cleaned;
                report.migrated_keys.push("meta.game_dir".into());
                if base == root {
                    to_archive.push((p, rel_label.into()));
                }
            }
        }
    }

    let title_id = discover::title_id(
        root,
        (!cfg.meta.game_dir.is_empty()).then(|| Path::new(&cfg.meta.game_dir)),
    );

    // 2. options.ini
    let options_path = inside(root, Path::new("options.ini"))?;
    if let Some(ini) = read_optional_ini(&options_path)? {
        to_archive.push((options_path, "options.ini".into()));
        let vals = ini.all_values();
        let mut saw_auto_pacing = false;
        for (raw_k, raw_v) in &vals {
            let k = raw_k.to_ascii_lowercase();
            let v = raw_v.trim();
            if is_dead_option_key(&k) {
                report.dropped_dead_keys += 1;
                if k == "_console" {
                    if v.eq_ignore_ascii_case("s") {
                        cfg.meta.console = "series-s".into();
                        report.migrated_keys.push("meta.console".into());
                    } else if v.eq_ignore_ascii_case("x") {
                        cfg.meta.console = "series-x".into();
                        report.migrated_keys.push("meta.console".into());
                    }
                }
                continue;
            }
            match k.as_str() {
                "console" => {
                    if v.eq_ignore_ascii_case("series-s") || v.eq_ignore_ascii_case("s") {
                        cfg.meta.console = "series-s".into();
                    } else {
                        cfg.meta.console = "series-x".into();
                    }
                    report.migrated_keys.push("meta.console".into());
                }
                "launcher_preset" => {
                    if let Some(p) = LmbConfig::canonical_profile_name(v) {
                        cfg.meta.profile = p.into();
                        report.migrated_keys.push("meta.profile".into());
                    }
                }
                "launcher_setup" => {
                    cfg.meta.setup_done = parse_bool_str(v).unwrap_or(!v.is_empty());
                    report.migrated_keys.push("meta.setup_done".into());
                }
                "monitor" => {
                    if !v.is_empty() && !v.eq_ignore_ascii_case("default") {
                        cfg.display.monitor = v.to_string();
                        report.migrated_keys.push("display.monitor".into());
                    }
                }
                "resolution" => {
                    cfg.set_resolution(v);
                    report.migrated_keys.push("display.resolution".into());
                }
                "display_mode" | "borderless" => {
                    let wm = match v.to_ascii_lowercase().as_str() {
                        "fullscreen" => "fullscreen",
                        "windowed" | "off" | "0" => "windowed",
                        _ => "borderless",
                    };
                    cfg.display.window_mode = wm.into();
                    report.migrated_keys.push("display.window_mode".into());
                }
                "launcher_pacing" => {
                    if v.eq_ignore_ascii_case("auto") || v.eq_ignore_ascii_case("auto_vrr") {
                        cfg.display.frame_pacing = "auto_vrr".into();
                        saw_auto_pacing = true;
                    } else {
                        cfg.display.frame_pacing = "manual".into();
                    }
                    report.migrated_keys.push("display.frame_pacing".into());
                }
                "launcher_before_auto" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.display.vsync_before_auto = b;
                    }
                }
                "vsync" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.display.vsync = b;
                        report.migrated_keys.push("display.vsync".into());
                    }
                }
                "no_tearing" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.display.no_tearing = b;
                        report.migrated_keys.push("display.no_tearing".into());
                    }
                }
                "hdr" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.display.hdr = b;
                        report.migrated_keys.push("display.hdr".into());
                    }
                }
                "hdr_auto" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.display.hdr_auto = b;
                        report.migrated_keys.push("display.hdr_auto".into());
                    }
                }
                "hdr_tonemap" => {
                    let tm = v.to_ascii_lowercase();
                    if matches!(tm.as_str(), "renodrt" | "game") {
                        cfg.display.hdr_tonemap = tm;
                        report.migrated_keys.push("display.hdr_tonemap".into());
                    }
                }
                "hdr_max_nits" | "hdr_peak_nits" => {
                    if let Ok(n) = v.parse::<u32>() {
                        cfg.display.hdr_peak_nits = n.clamp(400, 4000);
                        report.migrated_keys.push("display.hdr_peak_nits".into());
                    }
                }
                "hdr_paper_white" => {
                    if let Ok(n) = v.parse::<u32>() {
                        cfg.display.hdr_paper_white = n.clamp(80, 600);
                        report.migrated_keys.push("display.hdr_paper_white".into());
                    }
                }
                "background_fps" => {
                    if v.eq_ignore_ascii_case("off") {
                        cfg.display.background_fps = 0;
                        report.migrated_keys.push("display.background_fps".into());
                    } else if let Ok(n) = v.parse::<u32>() {
                        cfg.display.background_fps = n;
                        report.migrated_keys.push("display.background_fps".into());
                    }
                }
                "stretch" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.display.stretch = b;
                        report.migrated_keys.push("display.stretch".into());
                    }
                }
                "streamline" => {
                    let s = v.to_ascii_lowercase();
                    if matches!(s.as_str(), "auto" | "on" | "off") {
                        cfg.graphics.streamline = s;
                        report.migrated_keys.push("graphics.streamline".into());
                    }
                }
                "mfg_unlocker" => {
                    let s = v.to_ascii_lowercase();
                    if matches!(s.as_str(), "auto" | "on" | "off") {
                        cfg.graphics.mfg_unlocker = s;
                        report.migrated_keys.push("graphics.mfg_unlocker".into());
                    }
                }
                "xess_fg" => {
                    let s = v.to_ascii_lowercase();
                    if matches!(s.as_str(), "auto" | "on" | "off") {
                        cfg.graphics.xess_fg = s;
                        report.migrated_keys.push("graphics.xess_fg".into());
                    }
                }
                "dlss_preset" => {
                    let s = v.to_ascii_lowercase();
                    if matches!(s.as_str(), "default" | "j" | "k" | "l" | "m") {
                        cfg.graphics.dlss_preset = s;
                        report.migrated_keys.push("graphics.dlss_preset".into());
                    }
                }
                "frame_warp" | "reflex2" => {
                    let on = parse_bool_str(v).unwrap_or(false)
                        || matches!(v.to_ascii_lowercase().as_str(), "native" | "ngx");
                    cfg.graphics.frame_warp = if on { "on" } else { "off" }.into();
                    report.migrated_keys.push("graphics.frame_warp".into());
                }
                "dlss_nr" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.graphics.dlss_nr = b;
                        report.migrated_keys.push("graphics.dlss_nr".into());
                    }
                }
                "dlss_nr_build" => {
                    let s = v.to_ascii_lowercase();
                    cfg.graphics.dlss_nr_build = match s.as_str() {
                        "fp8" => "fp8".into(),
                        "fp16" => "fp16".into(),
                        _ => "auto".into(),
                    };
                    report.migrated_keys.push("graphics.dlss_nr_build".into());
                }
                "dlss_nr_intensity" => {
                    if let Some(fraction) = frontier::legacy_nr_fraction(v) {
                        cfg.graphics.dlss_nr_intensity = (100.0 * fraction).round() as u32;
                        report.migrated_keys.push("graphics.dlss_nr_intensity".into());
                    }
                }
                "dlss_nr_structure" => {
                    if let Some(fraction) = frontier::legacy_nr_fraction(v) {
                        cfg.graphics.dlss_nr_structure = (100.0 * fraction).round() as u32;
                        report.migrated_keys.push("graphics.dlss_nr_structure".into());
                    }
                }
                "dlss_nr_tone" => {
                    if let Some(fraction) = frontier::legacy_nr_fraction(v) {
                        cfg.graphics.dlss_nr_tone = (100.0 * fraction).round() as u32;
                        report.migrated_keys.push("graphics.dlss_nr_tone".into());
                    }
                }
                "dlss_nr_skin" => {
                    if let Some(fraction) = frontier::legacy_nr_fraction(v) {
                        cfg.graphics.dlss_nr_skin = (100.0 * fraction).round() as u32;
                        report.migrated_keys.push("graphics.dlss_nr_skin".into());
                    }
                }
                "rt_ultra" => {
                    let s = v.to_ascii_lowercase();
                    if matches!(s.as_str(), "off" | "auto" | "crisp" | "max" | "raw" | "rr") {
                        cfg.graphics.rt_ultra = s;
                        report.migrated_keys.push("graphics.rt_ultra".into());
                    }
                }
                "rt_gi_ultra" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.graphics.rt_gi_ultra = b;
                        report.migrated_keys.push("graphics.rt_gi_ultra".into());
                    }
                }
                "depth_of_field" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.graphics.depth_of_field = b;
                        report.migrated_keys.push("graphics.depth_of_field".into());
                    }
                }
                "vignette" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.graphics.vignette = b;
                        report.migrated_keys.push("graphics.vignette".into());
                    }
                }
                "launcher_heatwave" | "heatwave" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.graphics.heatwave = b;
                        report.migrated_keys.push("graphics.heatwave".into());
                    }
                }
                "view_distance" => {
                    if matches!(v, "0.75" | "1.00" | "1.25" | "1.50") {
                        cfg.graphics.view_distance = v.to_string();
                        report.migrated_keys.push("graphics.view_distance".into());
                    }
                }
                "movies" => {
                    let m = v.to_ascii_lowercase();
                    if matches!(m.as_str(), "intro" | "all" | "off") {
                        if m == "off" {
                            report.movies_off_warning = true;
                            report.warnings.push(
                                "Migrated movies = off from options.ini; note this breaks in-game TVs (recommend movies = intro)."
                                    .into(),
                            );
                        }
                        cfg.graphics.movies = m;
                        report.migrated_keys.push("graphics.movies".into());
                    }
                }
                "hair_tile_shadows" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.graphics.hair_tile_shadows = b;
                        report.migrated_keys.push("graphics.hair_tile_shadows".into());
                    }
                }
                "rr_rt_blend" => {
                    let s = v.to_ascii_lowercase();
                    if matches!(s.as_str(), "default" | "on" | "off") {
                        cfg.graphics.rr_rt_blend = s;
                        report.migrated_keys.push("graphics.rr_rt_blend".into());
                    }
                }
                "aniso_16" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.graphics.aniso_16 = b;
                        report.migrated_keys.push("graphics.aniso_16".into());
                    }
                }
                "weather_fix" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.graphics.weather_fix = b;
                        report.migrated_keys.push("graphics.weather_fix".into());
                    }
                }
                "ui_half" => {
                    let s = v.to_ascii_lowercase();
                    if matches!(s.as_str(), "default" | "half" | "off") {
                        cfg.graphics.ui_half = s;
                        report.migrated_keys.push("graphics.ui_half".into());
                    }
                }
                "low_memory" => {
                    let s = v.to_ascii_lowercase();
                    if matches!(s.as_str(), "auto" | "on" | "off") {
                        cfg.graphics.low_memory = s;
                        report.migrated_keys.push("graphics.low_memory".into());
                    }
                }
                "launcher_prewarm_tier" | "prewarm_tier" => {
                    let s = match v.to_ascii_lowercase().as_str() {
                        "essential" | "fast" => "fast",
                        "off" | "0" => "off",
                        _ => "full",
                    };
                    cfg.graphics.prewarm_tier = s.into();
                    report.migrated_keys.push("graphics.prewarm_tier".into());
                }
                "shader_replace" => {
                    let s = v.to_ascii_lowercase();
                    if matches!(s.as_str(), "auto" | "on" | "off") {
                        cfg.graphics.shader_replace = s;
                        report.migrated_keys.push("graphics.shader_replace".into());
                    }
                }
                "stream_budget" => {
                    if let Ok(n) = v.parse::<u32>() {
                        cfg.graphics.stream_budget = n;
                        report.migrated_keys.push("graphics.stream_budget".into());
                    }
                }
                "card_budget" => {
                    if let Ok(n) = v.parse::<u32>() {
                        cfg.graphics.card_budget = n;
                        report.migrated_keys.push("graphics.card_budget".into());
                    }
                }
                "kbm_controls" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.controls.kbm_enabled = b;
                        report.migrated_keys.push("controls.kbm_enabled".into());
                    }
                }
                "pad_first_person" => {
                    if cfg.controls.set_pad_first_person(v) {
                        report.migrated_keys.push("controls.pad_first_person".into());
                    }
                }
                "mixed_input" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.controls.mixed_input = b;
                        report.migrated_keys.push("controls.mixed_input".into());
                    }
                }
                "prompts" => {
                    let s = v.to_ascii_lowercase();
                    if matches!(s.as_str(), "auto" | "xbox" | "playstation" | "steam" | "keys") {
                        cfg.controls.prompts = s;
                        report.migrated_keys.push("controls.prompts".into());
                    }
                }
                "ds_haptics" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.controls.ds_haptics = b;
                        report.migrated_keys.push("controls.ds_haptics".into());
                    }
                }
                "ds_haptics_gain" => {
                    if let Ok(n) = v.parse::<i32>() {
                        cfg.controls.ds_haptics_gain = n;
                        report.migrated_keys.push("controls.ds_haptics_gain".into());
                    }
                }
                "ds_triggers" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.controls.ds_triggers = b;
                        report.migrated_keys.push("controls.ds_triggers".into());
                    }
                }
                "ds_trigger_strength" => {
                    if let Ok(n) = v.parse::<u32>() {
                        cfg.controls.ds_trigger_strength = n.min(100);
                        report
                            .migrated_keys
                            .push("controls.ds_trigger_strength".into());
                    }
                }
                "ds_trigger_rumble" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.controls.ds_trigger_rumble = b;
                        report.migrated_keys.push("controls.ds_trigger_rumble".into());
                    }
                }
                "ds_speaker" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.controls.ds_speaker = b;
                        report.migrated_keys.push("controls.ds_speaker".into());
                    }
                }
                "ds_speaker_gain" => {
                    if let Ok(n) = v.parse::<i32>() {
                        cfg.controls.ds_speaker_gain = n;
                        report.migrated_keys.push("controls.ds_speaker_gain".into());
                    }
                }
                "ds_police_radio" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.controls.ds_police_radio = b;
                        report.migrated_keys.push("controls.ds_police_radio".into());
                    }
                }
                "ds_lightbar" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.controls.ds_lightbar = b;
                        report.migrated_keys.push("controls.ds_lightbar".into());
                    }
                }
                "owned_addons" => {
                    grant_addons(&mut cfg, v);
                    report.migrated_keys.push("addons".into());
                }
                "dlc_ultimate_edition" | "dlc_vice_city_pack" => {
                    if parse_bool_str(v) == Some(true) {
                        let addon = if k == "dlc_ultimate_edition" {
                            ADDON_ULTIMATE_EDITION
                        } else {
                            ADDON_VICE_CITY_PACK
                        };
                        grant_addons(&mut cfg, addon);
                        report.migrated_keys.push("addons".into());
                    }
                }
                "frame_rate" => {
                    if let Ok(n) = v.parse::<u32>() {
                        cfg.display.frame_rate = n;
                        report.migrated_keys.push("display.frame_rate".into());
                    }
                }
                _ => {
                    // Unrecognized legacy option key — drop safely and count as dropped.
                    report.dropped_dead_keys += 1;
                }
            }
        }
        if saw_auto_pacing {
            cfg.display.vsync = false;
        }
    }

    // 3. env.ini -> [overrides] (and extract LARP_CACHE_DIR -> meta.cache_dir)
    let env_path = inside(root, Path::new("env.ini"))?;
    if clean(&env_path).is_ok() && env_path.try_exists()? {
        let bytes = read(&env_path, 4 << 20)?;
        let text = String::from_utf8_lossy(&bytes);
        let parsed = parse_legacy_env_ini(&text);
        to_archive.push((env_path, "env.ini".into()));
        for (k, v) in parsed {
            if k == "LARP_CACHE_DIR" && !v.is_empty() {
                cfg.meta.cache_dir = v;
                report.migrated_keys.push("meta.cache_dir".into());
            } else if k.eq_ignore_ascii_case("LARP_OWNED") {
                grant_addons(&mut cfg, &v);
                report.migrated_keys.push("addons".into());
            } else {
                cfg.overrides.insert(k.clone(), v);
                report.migrated_keys.push(format!("overrides.{k}"));
            }
        }
    }

    // 4. data/<title_id>/settings.ini
    let settings_rel = discover::settings_rel(&title_id);
    let settings_path = inside(root, Path::new(&settings_rel))?;
    if let Some(ini) = read_optional_ini(&settings_path)? {
        to_archive.push((settings_path, format!("{title_id}-settings.ini")));
        for (raw_k, raw_v) in ini.all_values() {
            let k = raw_k.to_ascii_lowercase();
            let v = raw_v.trim();
            if v.is_empty() || v.eq_ignore_ascii_case("default") {
                continue;
            }
            match k.as_str() {
                "resolution" => {
                    if cfg.display.resolution == "match_monitor" {
                        cfg.set_resolution(v);
                        report.migrated_keys.push("display.resolution".into());
                    }
                }
                "borderless" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.display.window_mode = if b { "borderless" } else { "windowed" }.into();
                        report.migrated_keys.push("display.window_mode".into());
                    }
                }
                "frame_rate" => {
                    if v.eq_ignore_ascii_case("unlimited") {
                        cfg.display.frame_rate = 0;
                    } else if let Ok(n) = v.parse::<u32>() {
                        cfg.display.frame_rate = n;
                    }
                    report.migrated_keys.push("display.frame_rate".into());
                }
                "upscaler" => {
                    cfg.graphics.upscaler = v.to_ascii_lowercase();
                    report.migrated_keys.push("graphics.upscaler".into());
                }
                "upscaler_mode" => {
                    cfg.graphics.upscaler_mode = match v.to_ascii_lowercase().as_str() {
                        "performance" => "perf".into(),
                        "ultra-performance" => "ultra-perf".into(),
                        other => other.to_string(),
                    };
                    report.migrated_keys.push("graphics.upscaler_mode".into());
                }
                "rr_mode" => {
                    cfg.graphics.rr_mode = match v.to_ascii_lowercase().as_str() {
                        "performance" => "perf".into(),
                        other => other.to_string(),
                    };
                    report.migrated_keys.push("graphics.rr_mode".into());
                }
                "frame_generator" => {
                    cfg.graphics.frame_generator = v.to_ascii_lowercase();
                    report.migrated_keys.push("graphics.frame_generator".into());
                }
                "frame_generation" => {
                    cfg.graphics.frame_generation = v.to_ascii_lowercase();
                    report.migrated_keys.push("graphics.frame_generation".into());
                }
                "reflex" => {
                    cfg.graphics.reflex = v.to_ascii_lowercase();
                    report.migrated_keys.push("graphics.reflex".into());
                }
                "vram_limit" => {
                    cfg.graphics.vram_limit = v.to_ascii_lowercase();
                    report.migrated_keys.push("graphics.vram_limit".into());
                }
                "depth_of_field" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.graphics.depth_of_field = b;
                        report.migrated_keys.push("graphics.depth_of_field".into());
                    }
                }
                "first_person" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.controls.first_person = b;
                        report.migrated_keys.push("controls.first_person".into());
                    }
                }
                "tree_tessellation_enabled" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.graphics.tree_tessellation_enabled = b;
                        if b {
                            report.tree_tess_carryover = true;
                            report.warnings.push(
                                "Detected carried-over tree_tessellation_enabled = true from v0.6 settings.ini; turning it off is strongly recommended."
                                    .into(),
                            );
                        }
                        report
                            .migrated_keys
                            .push("graphics.tree_tessellation_enabled".into());
                    }
                }
                "hdr_peak_nits" => {
                    if let Ok(n) = v.parse::<u32>() {
                        cfg.display.hdr_peak_nits = n.clamp(400, 4000);
                        report.migrated_keys.push("display.hdr_peak_nits".into());
                    }
                }
                "overlay_style" => {
                    cfg.ui.overlay_style = match v.to_ascii_lowercase().as_str() {
                        "quick" => "quick".into(),
                        _ => "full".into(),
                    };
                    report.migrated_keys.push("ui.overlay_style".into());
                }
                "pad_first_person" => {
                    if cfg.controls.set_pad_first_person(v) {
                        report.migrated_keys.push("controls.pad_first_person".into());
                    }
                }
                "hdr_vignette" => {
                    cfg.graphics
                        .game
                        .insert("hdr_vignette".into(), v.to_string());
                    report
                        .migrated_keys
                        .push("graphics.game.hdr_vignette".into());
                    if v.parse::<f64>() == Ok(0.0) {
                        cfg.graphics.vignette = false;
                        report.migrated_keys.push("graphics.vignette".into());
                    }
                }
                "sync_interval" | "desired_fps" => {
                    // Drop legacy sync_interval / desired_fps self-conflict traps.
                    report.dropped_dead_keys += 1;
                }
                other => {
                    if !CANONICAL_GAME_KEYS.contains(&other) {
                        cfg.graphics.game.insert(other.into(), v.to_string());
                        report.migrated_keys.push(format!("graphics.game.{other}"));
                    }
                }
            }
        }
    }

    // 5. data/<title_id>/menu_style.ini
    let menu_path = inside(root, Path::new(&format!("data/{title_id}/menu_style.ini")))?;
    if let Some(ini) = read_optional_ini(&menu_path)? {
        to_archive.push((menu_path, format!("{title_id}-menu_style.ini")));
        for (raw_k, raw_v) in ini.all_values() {
            let k = raw_k.to_ascii_lowercase();
            let v = raw_v.trim();
            match k.as_str() {
                "mfg_unlocker" => {
                    if let Some(b) = parse_bool_str(v)
                        && cfg.graphics.mfg_unlocker == "auto"
                    {
                        cfg.graphics.mfg_unlocker = if b { "on" } else { "off" }.into();
                        report.migrated_keys.push("graphics.mfg_unlocker".into());
                    }
                }
                "corner" | "panel_corner" => {
                    cfg.ui.panel_corner = v.to_ascii_lowercase();
                    report.migrated_keys.push("ui.panel_corner".into());
                }
                "opacity" | "panel_opacity" => {
                    if let Ok(n) = v.parse::<u32>() {
                        cfg.ui.panel_opacity = n.min(100);
                        report.migrated_keys.push("ui.panel_opacity".into());
                    }
                }
                "scale" | "panel_scale" => {
                    if let Ok(n) = v.parse::<u32>() {
                        cfg.ui.panel_scale = n.clamp(50, 150);
                        report.migrated_keys.push("ui.panel_scale".into());
                    }
                }
                "color" | "panel_color" => {
                    cfg.ui.panel_color = v.to_ascii_lowercase();
                    report.migrated_keys.push("ui.panel_color".into());
                }
                "style" | "overlay_style" => {
                    cfg.ui.overlay_style = if v.eq_ignore_ascii_case("quick") {
                        "quick".into()
                    } else {
                        "full".into()
                    };
                    report.migrated_keys.push("ui.overlay_style".into());
                }
                "overlay_pad_chord" | "pad_chord" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.ui.pad_chord = b;
                        report.migrated_keys.push("ui.pad_chord".into());
                    }
                }
                _ => {}
            }
        }
    }

    // 6. data/<title_id>/controls.ini
    let controls_path = inside(root, Path::new(&format!("data/{title_id}/controls.ini")))?;
    if let Some(ini) = read_optional_ini(&controls_path)? {
        to_archive.push((controls_path, format!("{title_id}-controls.ini")));
        for (raw_k, raw_v) in ini.all_values() {
            let k = raw_k.to_ascii_lowercase();
            let v = raw_v.trim();
            match k.as_str() {
                "enabled" | "kbm_enabled" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.controls.kbm_enabled = b;
                        report.migrated_keys.push("controls.kbm_enabled".into());
                    }
                }
                "keyboard_driving" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.controls.keyboard_driving = b;
                        report.migrated_keys.push("controls.keyboard_driving".into());
                    }
                }
                "pad_first_person" => {
                    if cfg.controls.set_pad_first_person(v) {
                        report.migrated_keys.push("controls.pad_first_person".into());
                    }
                }
                "sensitivity" => {
                    if let Ok(f) = v.parse::<f32>()
                        && f.is_finite()
                    {
                        cfg.controls.sensitivity = f;
                        report.migrated_keys.push("controls.sensitivity".into());
                    }
                }
                "invert_y" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.controls.invert_y = b;
                        report.migrated_keys.push("controls.invert_y".into());
                    }
                }
                "native_aim" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.controls.native_aim = b;
                        report.migrated_keys.push("controls.native_aim".into());
                    }
                }
                "menu_mouse" => {
                    if let Some(b) = parse_bool_str(v) {
                        cfg.controls.menu_mouse = b;
                        report.migrated_keys.push("controls.menu_mouse".into());
                    }
                }
                _ => {}
            }
        }
    }

    // 7. bindings.ini
    let bindings_path = inside(root, Path::new("bindings.ini"))?;
    if let Some(ini) = read_optional_ini(&bindings_path)? {
        to_archive.push((bindings_path, "bindings.ini".into()));
        for raw_line in ini.text().lines() {
            let line = strip_ini_comment(raw_line).trim();
            if line.is_empty() || line.starts_with('[') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                let k = k.trim();
                let v = v.trim();
                if !k.is_empty() && !v.is_empty() {
                    cfg.controls.bindings.insert(k.to_string(), v.to_string());
                    report.migrated_keys.push(format!("controls.bindings.{k}"));
                }
            }
        }
    }

    if to_archive.is_empty() {
        // Fresh install — nothing to migrate yet.
        return Ok((cfg, report));
    }

    report.migrated = true;
    if let Some(edit) = store::preview_lmb(root, &cfg)? {
        store::save_locked_with_summary(
            root,
            &[edit],
            Some("Migrated v0.6 settings to lmb.toml".into()),
        )?;
    }

    if archive_old {
        let data_dir = inside(root, Path::new("data"))?;
        fs::create_dir_all(&data_dir)?;
        let archive_dir = unique_dir(&data_dir, &format!("migrated-v06-{}", timestamp_slug()));
        fs::create_dir_all(&archive_dir)?;
        for (src, archive_name) in to_archive {
            // Double-check we NEVER touch anything inside saves/
            if src
                .components()
                .any(|c| c.as_os_str().eq_ignore_ascii_case("saves"))
            {
                continue;
            }
            if src.is_file() {
                let dst = archive_dir.join(archive_name);
                if fs::rename(&src, &dst).is_err() {
                    fs::copy(&src, &dst)?;
                    let _ = fs::remove_file(&src);
                }
            }
        }
        report.archived_dir = Some(archive_dir);
    }

    Ok((cfg, report))
}

/// Inspect `bin/shader-replace/` for stale `.dxil` files from an overwrite over v0.5.x/v0.6.x.
/// If any `.dxil` exists without a valid `MANIFEST.json` matching `expected_release` (e.g. `"v0.7.0"`)
/// or with unlisted `.dxil` files, quarantines `bin/shader-replace` to `bin/shader-replace.old-<ts>/`.
pub fn check_and_quarantine_shader_replace(
    root: &Path,
    expected_release: &str,
) -> Result<Option<ShaderQuarantineNotice>> {
    let sr_dir = inside(root, Path::new("bin/shader-replace"))?;
    if !sr_dir.try_exists()? || !sr_dir.is_dir() {
        return Ok(None);
    }

    let mut dxil_files = Vec::new();
    for entry in fs::read_dir(&sr_dir)? {
        let entry = entry?;
        if entry.file_type()?.is_file()
            && entry
                .path()
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("dxil"))
        {
            dxil_files.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    if dxil_files.is_empty() {
        return Ok(None);
    }

    let manifest_path = sr_dir.join("MANIFEST.json");
    let reason: Option<String> = if !manifest_path.is_file() {
        Some(format!(
            "Found {} .dxil shader override(s) without a current MANIFEST.json (likely left over from an older release).",
            dxil_files.len()
        ))
    } else {
        match read(&manifest_path, 1 << 20).and_then(|b| parse::<serde_json::Value>(&b)) {
            Err(_) => Some("bin/shader-replace/MANIFEST.json is invalid JSON.".into()),
            Ok(v) => {
                let rel = v.get("release").and_then(|r| r.as_str()).unwrap_or("");
                let compatible = |tag: &str| {
                    matches!(
                        larp_settings::legacy::check_engine_version(tag),
                        larp_settings::legacy::EngineCompat::V07(_)
                    )
                };
                let version = v.get("version").and_then(|tag| tag.as_str()).unwrap_or(rel);
                let compat = v
                    .get("compat_version")
                    .and_then(|tag| tag.as_str())
                    .unwrap_or(version);
                if !compatible(expected_release)
                    || !compatible(version)
                    || !compatible(compat)
                    || (!rel.is_empty() && !compatible(rel))
                {
                    Some(format!(
                        "bin/shader-replace/MANIFEST.json targets '{rel}' instead of '{expected_release}'."
                    ))
                } else if let Some(files) = v.get("files").and_then(|f| f.as_object()) {
                    let unlisted: Vec<&str> = dxil_files
                        .iter()
                        .map(String::as_str)
                        .filter(|name| !files.contains_key(*name))
                        .collect();
                    if !unlisted.is_empty() {
                        Some(format!(
                            "Found {} unlisted .dxil file(s) in bin/shader-replace (e.g. {}).",
                            unlisted.len(),
                            unlisted[0]
                        ))
                    } else {
                        None
                    }
                } else {
                    Some("bin/shader-replace/MANIFEST.json is missing a 'files' object.".into())
                }
            }
        }
    };

    let Some(reason) = reason else {
        return Ok(None);
    };

    let bin_dir = inside(root, Path::new("bin"))?;
    let quarantined_to = unique_dir(&bin_dir, &format!("shader-replace.old-{}", timestamp_slug()));
    fs::rename(&sr_dir, &quarantined_to)?;

    Ok(Some(ShaderQuarantineNotice {
        quarantined_to,
        reason,
        dxil_count: dxil_files.len(),
    }))
}

/// 1-click Restore API for a previously quarantined `bin/shader-replace.old-<ts>/` folder.
pub fn restore_quarantined_shader_replace(root: &Path, quarantined_dir: &Path) -> Result<()> {
    let bin_dir = inside(root, Path::new("bin"))?;
    clean(quarantined_dir)?;
    let canon_bin = bin_dir.canonicalize()?;
    let canon_q = quarantined_dir.canonicalize()?;
    ensure!(
        canon_q.parent() == Some(canon_bin.as_path()),
        "Quarantined folder must be inside bin/"
    );
    ensure!(
        canon_q
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("shader-replace.old-")),
        "Unexpected quarantined shader-replace folder name"
    );
    let target = inside(root, Path::new("bin/shader-replace"))?;
    if target.try_exists()? {
        let displaced = unique_dir(&bin_dir, &format!("shader-replace.displaced-{}", timestamp_slug()));
        fs::rename(&target, &displaced)?;
    }
    fs::rename(quarantined_dir, &target)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_dlc_switches_and_env_owned_ids_migrate_into_addons() -> Result<()> {
        for live in ["dlc_ultimate_edition", "DLC_Vice_City_Pack"] {
            assert!(!is_dead_option_key(live), "{live}");
        }
        for dead in ["dlc_old", "dlc_", "dlc_vice_city_pack_2"] {
            assert!(is_dead_option_key(dead), "{dead}");
        }
        for (options, env, ultimate, vice_city, extras) in [
            (
                "owned_addons = none\ndlc_vice_city_pack = on\n",
                "LARP_CUSTOM_FLAG = hello\n",
                false,
                true,
                vec![],
            ),
            (
                "owned_addons = none\ndlc_ultimate_edition = on\ndlc_vice_city_pack = off\n",
                "",
                true,
                false,
                vec![],
            ),
            (
                "dlc_vice_city_pack = on\n",
                "LARP_OWNED = 9pn4llbr8rch, custom77\nLARP_CUSTOM_FLAG = hello\n",
                true,
                true,
                vec!["CUSTOM77"],
            ),
            (
                "owned_addons = 9PLVSSH8849X\n",
                "LARP_OWNED =\n",
                false,
                true,
                vec![],
            ),
            (
                "dlc_ultimate_edition = off\ndlc_vice_city_pack = 0\n",
                "larp_owned = \"9PLVSSH8849X\"\n",
                false,
                true,
                vec![],
            ),
        ] {
            let d = tempfile::tempdir()?;
            let root = d.path();
            fs::write(root.join("options.ini"), options)?;
            if !env.is_empty() {
                fs::write(root.join("env.ini"), env)?;
            }
            let (cfg, report) = migrate_from_legacy(root, false)?;
            let case = format!("options={options:?} env={env:?}");
            assert_eq!(cfg.addons.ultimate_edition, ultimate, "{case}");
            assert_eq!(cfg.addons.vice_city_pack, vice_city, "{case}");
            assert_eq!(cfg.addons.extra_ids, extras, "{case}");
            assert!(
                !cfg.overrides
                    .keys()
                    .any(|key| key.eq_ignore_ascii_case("LARP_OWNED")),
                "{case}"
            );
            assert_eq!(
                cfg.overrides.get("LARP_CUSTOM_FLAG").map(String::as_str),
                env.contains("LARP_CUSTOM_FLAG").then_some("hello"),
                "{case}"
            );
            assert!(report.migrated_keys.iter().any(|k| k == "addons"), "{case}");
            let mut owned = Vec::new();
            if ultimate {
                owned.push(ADDON_ULTIMATE_EDITION.to_owned());
            }
            if vice_city {
                owned.push(ADDON_VICE_CITY_PACK.to_owned());
            }
            owned.extend(extras.iter().map(|id| id.to_string()));
            assert_eq!(cfg.owned_addon_ids(), owned, "{case}");
        }
        Ok(())
    }

    #[test]
    fn migrates_legacy_v06_strips_dead_keys_and_preserves_saves() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        let game = root.join("Title");
        fs::create_dir_all(&game)?;
        fs::write(
            game.join("MicrosoftGame.config"),
            "<Game><TitleId>1234ABCD</TitleId></Game>",
        )?;
        fs::write(root.join("game-dir.txt"), format!("\"{}\"\r\n", game.display()))?;
        fs::write(
            root.join("options.ini"),
            "\
_console = x
launcher_preset = PS5 Pro
launcher_setup = 1
hdr = on
hdr_tonemap = game
movies = off
ds_speaker = off
ds_police_radio = off
owned_addons = 9PN4LLBR8RCH, CUSTOM99
; dead placebo keys
nv_vsync = 0x60925292
lumasharpen = on
vibrance = 0.5
aim_vignette = off
dark_edges = off
screen_overlay = off
vram_limit = 80
updates = off
precompile = on
ds_touchpad = on
launcher_language = en
dlc_old = 1
",
        )?;
        fs::write(
            root.join("env.ini"),
            "# comment\n; semi comment\nLARP_CACHE_DIR = \"D:\\Games\\Cache\" ; inline\nLARP_CUSTOM_FLAG = 'hello' # note\n",
        )?;
        let title_data = root.join("data/1234ABCD");
        let saves = title_data.join("saves/0009000000000001");
        fs::create_dir_all(&saves)?;
        fs::write(saves.join("slot0.sav"), b"precious save data")?;
        fs::write(
            title_data.join("settings.ini"),
            "[picture]\nupscaler = dlss-rr\ntree_tessellation_enabled = on\ntexture_quality = ultra\nsync_interval = 2\nfirst_person = on\n",
        )?;
        fs::write(
            title_data.join("controls.ini"),
            "enabled = 1\nkeyboard_driving = 1\nsensitivity = 1.5\n",
        )?;
        fs::write(root.join("bindings.ini"), "Y = F\nX = E\n")?;

        let (cfg, report) = migrate_if_needed(root)?;
        assert!(report.migrated);
        assert!(report.tree_tess_carryover);
        assert!(report.movies_off_warning);
        assert!(report.dropped_dead_keys >= 12);
        assert!(report.archived_dir.as_ref().is_some_and(|p| p.is_dir()));

        assert_eq!(cfg.meta.profile, "ps5-pro");
        assert_eq!(cfg.meta.cache_dir, r"D:\Games\Cache");
        assert!(cfg.display.hdr);
        assert_eq!(cfg.display.hdr_tonemap, "game");
        assert_eq!(cfg.graphics.movies, "off");
        assert!(cfg.graphics.tree_tessellation_enabled);
        assert_eq!(cfg.graphics.game["texture_quality"], "ultra");
        assert!(!cfg.graphics.game.contains_key("sync_interval"));
        assert!(cfg.controls.first_person && !cfg.graphics.game.contains_key("first_person"));
        assert_eq!(cfg.controls.pad_first_person, "off");
        assert!(!cfg.controls.ds_speaker);
        assert!(!cfg.controls.ds_police_radio);
        assert!(cfg.controls.keyboard_driving);
        assert_eq!(cfg.controls.bindings["Y"], "F");
        assert!(cfg.addons.ultimate_edition);
        assert_eq!(cfg.addons.extra_ids, vec!["CUSTOM99"]);
        assert_eq!(cfg.overrides["LARP_CUSTOM_FLAG"], "hello");

        // Saves must be 100% untouched!
        assert_eq!(fs::read(saves.join("slot0.sav"))?, b"precious save data");
        // Legacy files archived away from root
        assert!(!root.join("options.ini").exists());
        assert!(!root.join("env.ini").exists());
        assert!(root.join("lmb.toml").is_file());

        // Second call loads existing lmb.toml without re-migrating
        let (cfg2, report2) = migrate_if_needed(root)?;
        assert!(!report2.migrated);
        assert_eq!(cfg2, cfg);
        Ok(())
    }

    #[test]
    fn migration_preserves_only_explicit_shortcut_choices() -> Result<()> {
        for (legacy, expected) in [
            ("", "off"),
            ("pad_first_person = default", "off"),
            ("pad_first_person = stick_clicks", "stick_clicks"),
            ("pad_first_person = Off", "off"),
            ("pad_first_person = steam_grip", "steam_grip"),
        ] {
            let d = tempfile::tempdir()?;
            let root = d.path();
            let title_id = discover::title_id(root, None);
            let controls = root.join("data").join(title_id).join("controls.ini");
            fs::create_dir_all(controls.parent().unwrap())?;
            fs::write(&controls, format!("enabled = 1\n{legacy}\n"))?;

            let (cfg, report) = migrate_if_needed(root)?;
            assert!(report.migrated);
            assert_eq!(cfg.controls.pad_first_person, expected);
            assert_eq!(store::load_lmb(root)?.controls.pad_first_person, expected);
        }
        Ok(())
    }

    #[test]
    fn migration_keeps_the_pad_chord_on_unless_the_menu_turned_it_off() -> Result<()> {
        for (legacy, expected, recorded) in [
            ("", true, false),
            ("overlay_pad_chord = maybe", true, false),
            ("overlay_pad_chord = 0", false, true),
            ("overlay_pad_chord = 1", true, true),
            ("overlay_pad_chord = off", false, true),
            ("overlay_pad_chord = false", false, true),
            ("pad_chord = 0", false, true),
        ] {
            let d = tempfile::tempdir()?;
            let root = d.path();
            let title_id = discover::title_id(root, None);
            let menu = root.join("data").join(title_id).join("menu_style.ini");
            fs::create_dir_all(menu.parent().unwrap())?;
            fs::write(&menu, format!("style = quick\n{legacy}\n"))?;

            let (cfg, report) = migrate_if_needed(root)?;
            assert!(report.migrated);
            assert_eq!(cfg.ui.pad_chord, expected, "{legacy:?}");
            assert_eq!(store::load_lmb(root)?.ui.pad_chord, expected, "{legacy:?}");
            assert_eq!(
                report.migrated_keys.iter().any(|k| k == "ui.pad_chord"),
                recorded,
                "{legacy:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn shader_replace_quarantine_and_restore() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        let sr = root.join("bin/shader-replace");
        fs::create_dir_all(&sr)?;
        fs::write(sr.join("abc123.dxil"), b"stale")?;

        // Missing MANIFEST.json -> quarantined
        let notice = check_and_quarantine_shader_replace(root, "v0.7.0")?.unwrap();
        assert_eq!(notice.dxil_count, 1);
        assert!(!sr.exists());
        assert!(notice.quarantined_to.join("abc123.dxil").is_file());

        // 1-click restore brings it back
        restore_quarantined_shader_replace(root, &notice.quarantined_to)?;
        assert!(sr.join("abc123.dxil").is_file());
        assert!(!notice.quarantined_to.exists());

        // Valid v0.7.0 manifest listing the .dxil -> NOT quarantined
        fs::write(
            sr.join("MANIFEST.json"),
            r#"{"schema":1,"release":"v0.7.0","files":{"abc123.dxil":"sha"}}"#,
        )?;
        assert!(check_and_quarantine_shader_replace(root, "v0.7.0")?.is_none());

        for good in ["v0.7.0-ux-preview", "v0.7.0-rc1", "v0.7.1"] {
            let manifest = serde_json::json!({"schema":1,"release":good,"version":good,
                "compat_version":"v0.7.0","files":{"abc123.dxil":"sha"}});
            fs::write(sr.join("MANIFEST.json"), serde_json::to_vec(&manifest)?)?;
            assert!(check_and_quarantine_shader_replace(root, "v0.7.0-ux-preview")?.is_none());
        }
        let stale = serde_json::json!({"release":"v0.6.3","files":{"abc123.dxil":"sha"}});
        fs::write(sr.join("MANIFEST.json"), serde_json::to_vec(&stale)?)?;
        let stale = check_and_quarantine_shader_replace(root, "v0.7.0-ux-preview")?.unwrap();
        restore_quarantined_shader_replace(root, &stale.quarantined_to)?;
        fs::write(
            sr.join("MANIFEST.json"),
            r#"{"release":"v0.7.0","files":{"abc123.dxil":"sha"}}"#,
        )?;

        // Unlisted stale .dxil alongside valid manifest -> quarantined!
        fs::write(sr.join("old_v06.dxil"), b"stale2")?;
        let notice2 = check_and_quarantine_shader_replace(root, "v0.7.0")?.unwrap();
        assert_eq!(notice2.dxil_count, 2);
        assert!(notice2.reason.contains("unlisted"));
        Ok(())
    }
}
