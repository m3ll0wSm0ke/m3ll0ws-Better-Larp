#[path = "combinatorial_tests.rs"]
mod combinatorial_tests;

use super::*;
use smoke::{click, fixture, frame};
use std::sync::{Mutex, atomic::AtomicBool};

fn app(dir: &Path) -> Result<AppState> {
    let mut a = fixture(dir, None, dir.join("art"))?;
    a.save_now("Setup complete", |c| {
        c.meta.setup_done = true;
        Ok(())
    })?;
    a.goto(Page::Home);
    a.until = 0.;
    frame(&mut a)?;
    Ok(a)
}

fn key(name: &str) -> usize {
    rows::index(name)
}

fn row_id(name: &str) -> u32 {
    ROW + key(name) as u32
}

fn show(a: &mut AppState, name: &str) -> Result<()> {
    a.focus = row_id(name);
    a.reveal = true;
    frame(a)?;
    frame(a)
}

fn parts(a: &AppState, id: u32) -> Vec<Part> {
    a.hits.iter().filter(|h| h.node == id).map(|h| h.part).collect()
}

fn saved(a: &AppState) -> Result<LmbConfig> {
    store::load_lmb(&a.root)
}

fn pixel(a: &AppState, x: f32, y: f32) -> [u8; 4] {
    let img = a.software();
    let i = ((y as u32 * img.width + x as u32) * 4) as usize;
    [img.rgba[i], img.rgba[i + 1], img.rgba[i + 2], img.rgba[i + 3]]
}

fn tab_active(a: &AppState, i: usize) -> bool {
    let r = paint::tab_rects(0., 0.)[i];
    let [red, green, _, _] = pixel(a, r.x + 8., r.y + r.h * 0.5);
    green > 200 && red < 160
}

struct Fake {
    code: Arc<Mutex<Option<i32>>>,
    killed: Arc<AtomicBool>,
}

impl GameProcess for Fake {
    fn try_wait(&mut self) -> Result<Option<i32>> {
        Ok(*self.code.lock().unwrap())
    }
    fn kill(&mut self) -> Result<()> {
        self.killed.store(true, Ordering::SeqCst);
        *self.code.lock().unwrap() = Some(1);
        Ok(())
    }
}

fn launch(a: &mut AppState) -> (Arc<Mutex<Option<i32>>>, Arc<AtomicBool>) {
    let code = Arc::new(Mutex::new(None));
    let killed = Arc::new(AtomicBool::new(false));
    a.begin_launch(Box::new(Fake {
        code: code.clone(),
        killed: killed.clone(),
    }));
    (code, killed)
}

fn poll_now(a: &mut AppState) -> Result<Action> {
    if let Some(l) = &mut a.launch {
        l.next_read = Instant::now();
    }
    a.poll()
}

fn finish_task(a: &mut AppState) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(30);
    while a.busy() {
        ensure!(Instant::now() < deadline, "Task did not finish");
        poll_now(a)?;
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

fn files_under(dir: &Path) -> Result<Vec<(PathBuf, Vec<u8>)>> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(current) = pending.pop() {
        for entry in fs::read_dir(&current)? {
            let path = entry?.path();
            if path.is_dir() {
                pending.push(path);
            } else {
                found.push((path.strip_prefix(dir)?.to_path_buf(), fs::read(&path)?));
            }
        }
    }
    found.sort();
    Ok(found)
}

#[test]
fn save_import_before_a_game_folder_infers_the_title_or_asks_for_the_game() -> Result<()> {
    let d = tempfile::tempdir()?;
    let root = d.path().join("install");
    fs::create_dir_all(&root)?;
    let mut a = app(&root)?;
    fs::remove_dir_all(root.join("data"))?;
    assert_eq!(a.title_id(), "00000000");

    let loose = d.path().join("loose");
    fs::create_dir_all(&loose)?;
    fs::write(loose.join("slot1.sav"), b"loose")?;
    let refused = a.import_saves_from(loose).unwrap_err();
    assert_eq!(
        format!("{refused:#}"),
        "Select your game folder first, then import saves"
    );
    assert!(!a.busy());
    assert!(!root.join("data").exists());

    let old = d.path().join("LarpMoreBetter-v0.6.3");
    let slot = old.join("data/1234abcd/saves/0009000000000001");
    fs::create_dir_all(&slot)?;
    fs::write(slot.join("slot1.sav"), b"old-install")?;
    a.import_saves_from(old)?;
    finish_task(&mut a)?;
    assert_eq!(
        files_under(&root.join("data"))?,
        [(
            PathBuf::from("1234ABCD/saves/0009000000000001/slot1.sav"),
            b"old-install".to_vec()
        )]
    );
    assert_eq!(a.title_id(), "1234ABCD");
    Ok(())
}

fn write_logs(root: &Path, name: &str, body: &str) -> Result<()> {
    fs::create_dir_all(root.join("logs"))?;
    fs::write(root.join("logs").join(name), body)?;
    Ok(())
}

#[test]
fn every_tab_with_tools_highlight_on_every_sub_view() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    assert_eq!(TABS.len(), 6);
    for i in 0..6 {
        assert!(!parts(&a, NAV + i).is_empty(), "tab {i} missing");
    }
    assert!(parts(&a, NAV + 6).is_empty());
    assert!(tab_active(&a, 0) && !tab_active(&a, 4));
    for (id, page) in [
        (NAV + 4, Page::Tools),
        (SHADERS, Page::Shader),
        (BACK, Page::Tools),
        (SAVES, Page::Saves),
        (BACK, Page::Tools),
        (HISTORY, Page::Snapshots),
        (BACK, Page::Tools),
        (VERSIONS, Page::Versions),
        (BACK, Page::Tools),
        (OVERLAY_PAGE, Page::Overlay),
    ] {
        click(&mut a, id)?;
        assert_eq!(a.page, page);
        frame(&mut a)?;
        assert!(tab_active(&a, 4), "Tools tab dark on {page:?}");
        assert!(!tab_active(&a, 0) && !tab_active(&a, 1));
    }
    for (i, page) in PAGES.iter().enumerate() {
        click(&mut a, NAV + i as u32)?;
        assert_eq!(a.page, *page);
        frame(&mut a)?;
        assert!(tab_active(&a, i));
    }
    Ok(())
}

#[test]
fn every_row_is_a_real_lmb_setting() -> Result<()> {
    let base = LmbConfig::default();
    let mut keys = std::collections::HashSet::new();
    for row in ROWS {
        assert!(keys.insert(row.key), "duplicate row {}", row.key);
        assert!(!row.help.is_empty() && !row.title.is_empty());
        let current = (row.get)(&base);
        let next = match row.kind {
            Kind::Toggle => if current == "on" { "off" } else { "on" }.to_string(),
            Kind::Slider { min, max, .. } => {
                if current == min.to_string() { max } else { min }.to_string()
            }
            Kind::Text => "ABCD1234".into(),
            Kind::FrameRate => if current == "144" { "90" } else { "144" }.into(),
            Kind::Monitor => "1".into(),
            Kind::Choice(choices) => choices
                .iter()
                .map(|(v, _)| v.to_string())
                .find(|v| !v.eq_ignore_ascii_case(&current))
                .expect("choice row needs two values"),
        };
        let dir = tempfile::tempdir()?;
        let mut cfg = base.clone();
        (row.set)(&mut cfg, &next);
        assert_ne!(cfg, base, "{} does not change the config", row.key);
        store::save_lmb(dir.path(), &cfg, "test")?;
        let back = store::load_lmb(dir.path())?;
        assert!(
            (row.get)(&back).eq_ignore_ascii_case(&next),
            "{} lost on reload: {} != {next}",
            row.key,
            (row.get)(&back)
        );
        assert_eq!(back, cfg, "{} round trip", row.key);
    }
    Ok(())
}

#[test]
fn motion_blur_sits_with_visuals_and_heat_haze_label_is_searchable() -> Result<()> {
    let heat = ROWS[key("heatwave")];
    assert_eq!(heat.title, "Heat haze / heatwave");
    let visuals: Vec<_> = ROWS
        .iter()
        .filter(|r| r.section == Section::Visuals)
        .map(|r| r.key)
        .collect();
    let at = |k| visuals.iter().position(|v| *v == k).unwrap();
    assert!(at("motion_blur") <= at("heatwave") + 1 && at("depth_of_field") < at("motion_blur"));
    let blur = ROWS[key("motion_blur")];
    let mut cfg = LmbConfig::default();
    assert!(!cfg.graphics.game.contains_key("motion_blur"));
    assert_eq!((blur.get)(&cfg), "1");
    (blur.set)(&mut cfg, "off");
    assert_eq!(cfg.graphics.game["motion_blur"], "off");
    let d = tempfile::tempdir()?;
    store::save_lmb(d.path(), &cfg, "blur")?;
    assert_eq!((blur.get)(&store::load_lmb(d.path())?), "off");
    Ok(())
}

#[test]
fn motion_blur_strength_has_seven_steps_that_round_trip_through_lmb_toml() -> Result<()> {
    let blur = ROWS[key("motion_blur")];
    let steps = [
        ("off", "Off"),
        ("0.25", "25%"),
        ("0.5", "50%"),
        ("0.75", "75%"),
        ("1", "100%"),
        ("1.5", "150%"),
        ("2", "200%"),
    ];
    assert_eq!(blur.choices(), steps);
    let d = tempfile::tempdir()?;
    let mut cfg = LmbConfig::default();
    assert_eq!(blur.label(&(blur.get)(&cfg)), "100%");
    cfg.graphics.game.insert("motion_blur".into(), "on".into());
    assert_eq!(blur.label(&(blur.get)(&cfg)), "100%");
    for (value, text) in &steps[1..] {
        (blur.set)(&mut cfg, value);
        store::save_lmb(d.path(), &cfg, "blur")?;
        let back = store::load_lmb(d.path())?;
        assert_eq!(back, cfg);
        assert_eq!(back.graphics.game["motion_blur"], "on");
        assert_eq!(back.graphics.game["motion_blur_scale"], *value);
        assert_eq!(blur.label(&(blur.get)(&back)), *text);
    }
    (blur.set)(&mut cfg, "1.5");
    (blur.set)(&mut cfg, "off");
    store::save_lmb(d.path(), &cfg, "blur")?;
    let back = store::load_lmb(d.path())?;
    assert_eq!(back.graphics.game["motion_blur"], "off");
    assert_eq!(back.graphics.game["motion_blur_scale"], "1.5");
    assert_eq!(blur.label(&(blur.get)(&back)), "Off");
    let mut fresh = LmbConfig::default();
    (blur.set)(&mut fresh, "off");
    assert!(!fresh.graphics.game.contains_key("motion_blur_scale"));
    for (written, shown) in [("1.0", "100%"), ("0.50", "50%"), ("2.0", "200%"), ("0.6", "0.6")] {
        let mut hand = LmbConfig::default();
        hand.graphics
            .game
            .insert("motion_blur_scale".into(), written.into());
        assert_eq!(blur.label(&(blur.get)(&hand)), shown);
        assert_eq!(hand.graphics.game["motion_blur_scale"], written);
    }
    Ok(())
}

#[test]
fn motion_blur_strength_steps_from_the_graphics_page() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    click(&mut a, NAV + 1)?;
    show(&mut a, "motion_blur")?;
    let i = key("motion_blur");
    assert_eq!(a.value_label(i), "100%");
    a.activate(row_id("motion_blur"), 1, None)?;
    a.flush()?;
    let game = saved(&a)?.graphics.game;
    assert_eq!((game["motion_blur"].as_str(), game["motion_blur_scale"].as_str()), ("on", "1.5"));
    assert_eq!(a.value_label(i), "150%");
    for _ in 0..5 {
        a.activate(row_id("motion_blur"), -1, None)?;
    }
    a.flush()?;
    let game = saved(&a)?.graphics.game;
    assert_eq!((game["motion_blur"].as_str(), game["motion_blur_scale"].as_str()), ("off", "0.25"));
    assert_eq!(a.value_label(i), "Off");
    Ok(())
}

fn section_keys(a: &AppState, section: Section) -> Vec<&'static str> {
    a.items()
        .into_iter()
        .skip_while(|item| *item != Item::Head(section))
        .skip(1)
        .map_while(|item| match item {
            Item::Row(i) => Some(ROWS[i].key),
            _ => None,
        })
        .collect()
}

#[test]
fn graphics_core_is_three_plain_rows_and_the_rest_lives_in_advanced() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    a.hw.vendor = Some(0x10de);
    a.hw.gpu = Some("NVIDIA GeForce RTX 5090".into());
    a.save_now("RR", |c| {
        c.graphics.upscaler = "dlss-rr".into();
        Ok(())
    })?;
    click(&mut a, NAV + 1)?;
    assert!(!a.advanced);
    assert_eq!(
        a.items()[..5],
        [
            Item::Head(Section::Core),
            Item::Row(key("upscaler")),
            Item::Row(key("upscaler_mode")),
            Item::Row(key("frame_generation")),
            Item::Head(Section::Visuals),
        ]
    );
    let titles: Vec<_> = section_keys(&a, Section::Core)
        .iter()
        .map(|k| ROWS[key(k)].title)
        .collect();
    assert_eq!(titles, ["Upscaler", "Upscaling quality", "Frame generation"]);
    let multipliers: Vec<_> = a
        .choices(key("frame_generation"))
        .into_iter()
        .map(|(_, label)| label)
        .collect();
    assert_eq!(multipliers, ["Off", "2×", "3×", "4×", "5×", "6×"]);
    assert_eq!(
        section_keys(&a, Section::Visuals),
        [
            "sharpening",
            "sharpen_mode",
            "depth_of_field",
            "vignette",
            "heatwave",
            "motion_blur",
            "view_distance",
            "movies",
            "ultimate_edition",
            "vice_city_pack",
            "extra_ids",
        ]
    );
    assert_eq!(a.items().last(), Some(&Item::Head(Section::Advanced)));
    assert!(section_keys(&a, Section::Advanced).is_empty());
    for name in ["frame_generator", "rr_mode", "reflex"] {
        assert!(a.row_activate(key(name), 1, None).is_err(), "{name} reachable while collapsed");
    }
    a.focus = ADV_TOGGLE;
    a.reveal = true;
    frame(&mut a)?;
    frame(&mut a)?;
    click(&mut a, ADV_TOGGLE)?;
    let advanced = section_keys(&a, Section::Advanced);
    for name in ["frame_generator", "rr_mode", "reflex"] {
        assert!(advanced.contains(&name), "{name} missing from Advanced");
        assert_eq!(ROWS[key(name)].section, Section::Advanced);
    }
    a.activate(row_id("frame_generator"), 1, None)?;
    a.activate(row_id("rr_mode"), 1, None)?;
    a.activate(row_id("reflex"), 1, None)?;
    a.flush()?;
    let g = saved(&a)?.graphics;
    assert_eq!(
        (g.frame_generator.as_str(), g.rr_mode.as_str(), g.reflex.as_str()),
        ("skodar", "perf", "boost")
    );
    a.save_now("DLSS", |c| {
        c.graphics.upscaler = "dlss".into();
        Ok(())
    })?;
    assert!(!section_keys(&a, Section::Advanced).contains(&"rr_mode"));
    Ok(())
}

#[test]
fn advanced_badge_ignores_preset_owned_values() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    a.hw.vendor = Some(0x10de);
    a.hw.gpu = Some("NVIDIA GeForce RTX 5090".into());
    for preset in 0..PRESETS.len() {
        a.preset(preset)?;
        assert_eq!(a.advanced_changes(), 0, "{}", PRESETS[preset].0);
    }
    a.save_now("Reflex off", |c| {
        c.graphics.reflex = "off".into();
        Ok(())
    })?;
    assert_eq!(a.advanced_changes(), 1);
    Ok(())
}

const HASH_A: &str = "370024dc8f908449370c7dc41b9eb4fa7d3202002e6cbc29071bcbb5be347ecc";
const HASH_B: &str = "b1946ac92492d2347c6235b4d2611184b1946ac92492d2347c6235b4d2611184";

fn ship(a: &mut AppState, version: &str, epoch: Option<&str>, hash: Option<&str>) {
    let r = a.release.as_mut().unwrap();
    r.is_v07 = true;
    r.version = version.into();
    r.version_info = Some(discover::VersionManifest {
        version: version.into(),
        cache_epoch: epoch.map(Into::into),
        shader_hash: hash.map(Into::into),
        ..Default::default()
    });
    a.load_config();
    a.until = 0.;
}

fn notices(a: &AppState) -> Vec<String> {
    a.banners()
        .into_iter()
        .filter(|b| b.buttons.iter().any(|(id, _)| *id == UPDATE_DISMISS))
        .map(|b| b.text)
        .collect()
}

fn pack(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    Ok(fs::write(dir.join("pack.data"), b"cached")?)
}

#[test]
fn same_cache_epoch_or_shader_hash_keeps_the_cache_and_says_so_once() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    let cache = a
        .local_app_data
        .as_ref()
        .unwrap()
        .join("larp-more-better/cache-v07");
    ship(&mut a, "v0.7.0", Some("v070-a"), Some(HASH_A));
    assert!(notices(&a).is_empty() && a.writable() && !a.external);
    let meta = saved(&a)?.meta;
    assert_eq!(
        (meta.cache_epoch.as_str(), meta.shader_hash.as_str(), meta.last_version.as_str()),
        ("v070-a", HASH_A, "v0.7.0")
    );
    assert_eq!((meta.cache_slot.as_str(), meta.old_cache_dir.as_str()), ("", ""));
    assert_eq!(a.cache_dir(), cache);
    pack(&cache)?;

    ship(&mut a, "v0.7.0", Some("v070-a"), Some(HASH_A));
    assert!(notices(&a).is_empty());

    ship(&mut a, "v0.7.1", Some("v070-a"), Some(HASH_B));
    let kept = "Updated to v0.7.1 — saves, settings, and shader cache kept (no recompile needed).";
    assert_eq!(notices(&a), [kept]);
    assert!(a.writable() && a.cache_dir() == cache);
    assert_eq!(saved(&a)?.meta.last_version, "v0.7.0");
    a.load_config();
    a.until = 0.;
    assert_eq!(notices(&a), [kept]);
    frame(&mut a)?;
    click(&mut a, UPDATE_DISMISS)?;
    assert!(notices(&a).is_empty() && !a.external);
    let meta = saved(&a)?.meta;
    assert_eq!(
        (meta.cache_epoch.as_str(), meta.shader_hash.as_str(), meta.last_version.as_str()),
        ("v070-a", HASH_B, "v0.7.1")
    );
    a.load_config();
    assert!(notices(&a).is_empty());

    ship(&mut a, "v0.7.2", Some("v070-b"), Some(HASH_B));
    assert_eq!(
        notices(&a),
        ["Updated to v0.7.2 — saves, settings, and shader cache kept (no recompile needed)."]
    );
    assert_eq!(a.cache_dir(), cache);
    frame(&mut a)?;
    click(&mut a, UPDATE_DISMISS)?;
    let meta = saved(&a)?.meta;
    assert_eq!((meta.cache_epoch.as_str(), meta.cache_slot.as_str()), ("v070-b", ""));
    assert!(cache.join("pack.data").is_file() && a.old_cache().is_none());
    Ok(())
}

#[test]
fn memory_and_prewarm_rows_persist_all_engine_choices() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut app = app(d.path())?;
    for memory in ["on", "auto", "off"] {
        for tier in ["full", "fast", "off"] {
            app.save_now("Memory and shader prewarm", |cfg| {
                (ROWS[key("low_memory")].set)(cfg, memory);
                (ROWS[key("prewarm_tier")].set)(cfg, tier);
                Ok(())
            })?;
            let cfg = saved(&app)?;
            assert_eq!(cfg.graphics.low_memory, memory);
            assert_eq!(cfg.graphics.prewarm_tier, tier);
        }
    }
    Ok(())
}

#[test]
fn new_cache_epoch_rotates_the_default_cache_and_offers_one_click_cleanup() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    let managed = a.local_app_data.as_ref().unwrap().join("larp-more-better");
    let old = managed.join("cache-v07");
    let fresh = managed.join("cache-v070-b");
    ship(&mut a, "v0.7.0", Some("v070-a"), Some(HASH_A));
    pack(&old)?;
    assert_eq!(a.cache_dir(), old);

    ship(&mut a, "v0.7.1", Some("v070-b"), Some(HASH_B));
    let rotated = "New shader version (v070-b) — started a fresh shader cache; old cache can be cleaned up in Tools.";
    assert_eq!(notices(&a), [rotated]);
    assert!(a.writable() && !a.external);
    assert_eq!(a.cache_dir(), fresh);
    assert_eq!(a.old_cache(), Some(old.clone()));
    let meta = saved(&a)?.meta;
    assert_eq!(
        (
            meta.cache_slot.as_str(),
            Path::new(&meta.old_cache_dir),
            meta.cache_epoch.as_str()
        ),
        ("v070-b", old.as_path(), "v070-a")
    );
    assert_eq!(
        frontier::resolved_cache_dir(&a.root, &saved(&a)?, a.local_app_data.as_deref()),
        fresh
    );
    a.load_config();
    a.until = 0.;
    assert_eq!(notices(&a), [rotated]);
    assert_eq!(a.cache_dir(), fresh);
    pack(&fresh)?;
    frame(&mut a)?;
    click(&mut a, UPDATE_DISMISS)?;
    assert!(notices(&a).is_empty());
    let meta = saved(&a)?.meta;
    assert_eq!(
        (meta.cache_epoch.as_str(), meta.last_version.as_str(), meta.cache_slot.as_str()),
        ("v070-b", "v0.7.1", "v070-b")
    );
    a.load_config();
    a.until = 0.;
    assert!(notices(&a).is_empty() && a.cache_dir() == fresh);

    frame(&mut a)?;
    click(&mut a, NAV + 4)?;
    frame(&mut a)?;
    click(&mut a, SHADERS)?;
    frame(&mut a)?;
    click(&mut a, OLD_CACHE)?;
    smoke::wait(&mut a)?;
    assert!(!old.exists(), "old cache left behind");
    assert!(fresh.join("pack.data").is_file(), "active cache touched");
    assert!(saved(&a)?.meta.old_cache_dir.is_empty() && a.old_cache().is_none() && !a.external);
    frame(&mut a)?;
    assert!(parts(&a, OLD_CACHE).is_empty());
    Ok(())
}

#[test]
fn new_cache_epoch_never_moves_a_custom_cache_folder() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    let custom = a.root.join("my shaders");
    fs::create_dir_all(&custom)?;
    ship(&mut a, "v0.7.0", Some("v070-a"), Some(HASH_A));
    a.choose_cache_dir(custom.clone())?;
    a.until = 0.;
    ship(&mut a, "v0.7.1", Some("v070-b"), Some(HASH_B));
    assert_eq!(
        notices(&a),
        ["New shader version (v070-b) — custom shader cache folder kept; shaders recompile on next launch."]
    );
    assert_eq!(a.cache_dir(), custom);
    assert_eq!(saved(&a)?.meta.cache_dir, custom.to_str().unwrap());
    assert!(a.old_cache().is_none());
    frame(&mut a)?;
    click(&mut a, UPDATE_DISMISS)?;
    assert_eq!(saved(&a)?.meta.cache_dir, custom.to_str().unwrap());
    a.save_now("Default cache", |c| {
        c.meta.cache_dir.clear();
        Ok(())
    })?;
    assert_eq!(
        a.cache_dir(),
        a.local_app_data
            .as_ref()
            .unwrap()
            .join("larp-more-better/cache-v070-b")
    );
    Ok(())
}

#[test]
fn old_cache_cleanup_refuses_paths_the_launcher_does_not_own() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    ship(&mut a, "v0.7.0", Some("v070-a"), Some(HASH_A));
    let active = a.cache_dir();
    pack(&active)?;
    let outside = tempfile::tempdir()?;
    pack(&outside.path().join("cache-v07"))?;
    pack(&a.root.join("cache-v06"))?;
    pack(&a.root.join("saves"))?;
    pack(&a.root.join("nested/cache-v07"))?;
    for target in [
        active.clone(),
        outside.path().join("cache-v07"),
        a.root.join("cache-v06"),
        a.root.join("saves"),
        a.root.join("nested/cache-v07"),
        a.root.clone(),
    ] {
        let raw = target.to_str().unwrap().to_owned();
        a.save_now("Hand edit", |c| {
            c.meta.old_cache_dir = raw;
            Ok(())
        })?;
        assert!(a.old_cache().is_none(), "{} offered for deletion", target.display());
        assert!(a.activate(OLD_CACHE, 0, None).is_err());
        assert!(target.join("pack.data").is_file() || target == a.root);
    }
    Ok(())
}

#[test]
fn dlc_dualsense_vodka_and_hdr_dimming() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    click(&mut a, NAV + 1)?;
    for name in ["ultimate_edition", "vice_city_pack"] {
        show(&mut a, name)?;
        click(&mut a, row_id(name))?;
    }
    a.flush()?;
    let s = saved(&a)?;
    assert!(s.addons.ultimate_edition && s.addons.vice_city_pack);
    click(&mut a, NAV + 3)?;
    frame(&mut a)?;
    show(&mut a, "preset")?;
    click(&mut a, row_id("preset"))?;
    show(&mut a, "ds_speaker")?;
    let speaker = a.cfg.controls.ds_speaker;
    click(&mut a, row_id("ds_speaker"))?;
    a.flush()?;
    let s = saved(&a)?;
    assert_eq!(s.controls.preset, "vodka");
    assert_eq!(s.controls.bindings.get("Y").map(String::as_str), Some("F"));
    assert_eq!(s.controls.ds_speaker, !speaker);
    click(&mut a, NAV + 2)?;
    a.save_now("HDR off", |c| {
        c.display.hdr = false;
        Ok(())
    })?;
    show(&mut a, "hdr_peak_nits")?;
    assert_eq!(parts(&a, row_id("hdr_peak_nits")), vec![Part::Label]);
    assert!(a.activate(row_id("hdr_peak_nits"), 1, None).is_err());
    show(&mut a, "hdr_brightness")?;
    assert_eq!(parts(&a, row_id("hdr_brightness")), vec![Part::Label]);
    assert_eq!(a.value_label(key("hdr_brightness")), "1.00×");
    show(&mut a, "hdr")?;
    click(&mut a, row_id("hdr"))?;
    for name in ["hdr_peak_nits", "hdr_brightness"] {
        show(&mut a, name)?;
        assert!(parts(&a, row_id(name)).contains(&Part::SliderTrack));
    }
    a.activate(row_id("hdr_brightness"), 1, None)?;
    assert_eq!(a.value_label(key("hdr_brightness")), "1.05×");
    Ok(())
}

#[test]
fn rc1_graphics_rows_use_native_labels_and_choices() {
    for (name, title) in [
        ("rr_mode", "Ray Reconstruction quality"),
        ("rt_ultra", "Ray tracing quality"),
        ("rt_gi_ultra", "Ultra ray-traced GI"),
        ("streamline", "Frame gen backend"),
        ("dlss_preset", "DLSS model preset"),
        ("sharpen_mode", "Sharpening mode"),
    ] {
        assert_eq!(ROWS[key(name)].title, title);
    }
    assert_eq!(
        ROWS[key("streamline")].choices(),
        [("off", "Auto (Skodar)"), ("on", "NVIDIA Streamline")]
    );
    assert_eq!(
        ROWS[key("dlss_preset")].choices(),
        [("default", "Auto"), ("k", "K"), ("m", "M"), ("l", "L")]
    );
    assert_eq!(ROWS[key("dlss_preset")].label("j"), "J");
    assert_eq!(key("sharpening") + 1, key("sharpen_mode"));
    assert_eq!(
        ROWS[key("sharpen_mode")].choices(),
        [("nis", "NVIDIA NIS"), ("cas", "FidelityFX CAS")]
    );
}

#[test]
fn controller_polish_rows_edit_and_save() -> Result<()> {
    let button_hints = ROWS[key("prompts")];
    let labels: Vec<_> = button_hints.choices().iter().map(|(_, l)| *l).collect();
    assert_eq!(labels, ["Auto", "Xbox", "PlayStation", "Steam", "Keyboard"]);
    assert_eq!(button_hints.label("steam"), "Steam");
    let bind = ROWS[key("pad_first_person")];
    assert_eq!(
        bind.choices(),
        [
            ("off", "Off"),
            ("stick_clicks", "L3 + R3"),
            ("steam_grip", "Steam Right Grip")
        ]
    );
    for (name, title, section) in [
        ("first_person", "First-person mode", Section::Controls),
        ("pad_first_person", "First-Person shortcut", Section::Controls),
        ("ds_touchpad_map", "DualSense touchpad map", Section::DualSense),
        ("pad_chord", "Start + Select F10 chord", Section::Overlay),
    ] {
        let row = ROWS[key(name)];
        assert_eq!((row.title, row.section), (title, section));
    }
    assert!(ROWS[key("pad_chord")].help.contains("lag-free"));

    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    assert!(saved(&a)?.ui.pad_chord);
    click(&mut a, NAV + 3)?;
    frame(&mut a)?;
    assert_eq!(a.value_label(key("pad_first_person")), "Off");
    for name in [
        "prompts",
        "prompts",
        "prompts",
        "first_person",
        "pad_first_person",
        "ds_touchpad_map",
    ] {
        show(&mut a, name)?;
        click(&mut a, row_id(name))?;
    }
    assert!(parts(&a, row_id("pad_chord")).is_empty());
    click(&mut a, NAV + 4)?;
    frame(&mut a)?;
    click(&mut a, OVERLAY_PAGE)?;
    frame(&mut a)?;
    show(&mut a, "pad_chord")?;
    assert!(parts(&a, row_id("first_person")).is_empty());
    click(&mut a, row_id("pad_chord"))?;
    a.flush()?;
    let s = saved(&a)?;
    assert_eq!(s.controls.prompts, "steam");
    assert!(s.controls.first_person && !s.controls.ds_touchpad_map && !s.ui.pad_chord);
    assert_eq!(s.controls.pad_first_person, "stick_clicks");
    let text = fs::read_to_string(d.path().join("lmb.toml"))?;
    for line in [
        "prompts = \"steam\"",
        "first_person = true",
        "pad_first_person = \"stick_clicks\"",
        "ds_touchpad_map = false",
        "pad_chord = false",
    ] {
        assert_eq!(text.lines().filter(|l| *l == line).count(), 1, "{line}");
    }
    Ok(())
}

struct CountingHttp(Arc<AtomicUsize>);

impl updater::HttpClient for CountingHttp {
    fn get_bytes(&self, _url: &str, _max_bytes: usize) -> Result<Vec<u8>> {
        self.0.fetch_add(1, Ordering::SeqCst);
        bail!("offline")
    }
}

#[test]
fn recomplauncher_suppresses_the_startup_update_check() -> Result<()> {
    use std::ffi::OsStr;
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    let calls = Arc::new(AtomicUsize::new(0));
    a.http = Arc::new(CountingHttp(calls.clone()));
    a.smoke = false;
    assert!(a.cfg.ui.check_updates && a.release.is_some() && a.update_job.is_none());
    a.passive_update_check(Some(OsStr::new("1")));
    assert!(a.update_job.is_none());
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    for allowed in [Some(OsStr::new("0")), None] {
        a.passive_update_check(allowed);
        let job = a.update_job.take().context("update check did not start")?;
        assert!(job.join().unwrap().is_err());
    }
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    Ok(())
}

#[test]
fn wheel_scrolls_without_leaving_pointer_mode() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    click(&mut a, NAV + 1)?;
    a.advanced = true;
    frame(&mut a)?;
    assert!(a.scroll_max > 132.);
    a.input(Input::Move(600., 300.))?;
    let focus = a.focus;
    a.input(Input::Wheel(-1.))?;
    assert_eq!(a.mode, InputMode::Pointer);
    assert_eq!(a.scroll, 132.);
    assert_eq!(a.focus, focus);
    a.input(Input::Wheel(3.))?;
    assert_eq!(a.scroll, 0.);
    assert_eq!(a.mode, InputMode::Pointer);
    Ok(())
}

#[test]
fn focus_reloads_external_edits_or_asks() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    let outside = |heatwave: bool| -> Result<()> {
        let mut c = store::load_lmb(d.path())?;
        c.graphics.heatwave = heatwave;
        c.ui.hud_specs = !c.ui.hud_specs;
        store::save_lmb(d.path(), &c, "outside")?;
        Ok(())
    };
    let before = a.cfg.graphics.heatwave;
    outside(!before)?;
    a.check_external();
    assert_eq!(a.cfg.graphics.heatwave, !before);
    assert!(!a.external);
    a.edit("Vignette", |c| c.graphics.vignette = !c.graphics.vignette)?;
    let mine = a.cfg.graphics.vignette;
    outside(before)?;
    a.check_external();
    assert!(a.external && a.banners().iter().any(|b| b.buttons.iter().any(|(id, _)| *id == EXT_RELOAD)));
    assert!(a.flush().is_err());
    a.activate(EXT_KEEP, 1, None)?;
    assert!(!a.external);
    assert_eq!(saved(&a)?.graphics.vignette, mine);
    a.edit("Vignette", |c| c.graphics.vignette = !c.graphics.vignette)?;
    outside(!before)?;
    a.check_external();
    assert!(a.external);
    frame(&mut a)?;
    click(&mut a, EXT_RELOAD)?;
    assert!(!a.external && a.pending.is_none());
    assert_eq!(a.cfg.graphics.vignette, mine);
    assert_eq!(a.cfg.graphics.heatwave, !before);
    Ok(())
}

#[test]
fn typed_values_commit_on_blur_tab_switch_and_play() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    click(&mut a, NAV + 2)?;
    frame(&mut a)?;
    let rate = key("frame_rate");
    a.typing = Some((rate, "144".into()));
    click(&mut a, NAV + 3)?;
    a.flush()?;
    assert_eq!(saved(&a)?.display.frame_rate, 144);
    a.typing = Some((rate, "0".into()));
    a.goto(Page::Home);
    assert_eq!(a.cfg.display.frame_rate, 144);
    frame(&mut a)?;
    click(&mut a, NAV + 1)?;
    a.typing = Some((key("extra_ids"), "ABCD1234,WXYZ9876".into()));
    frame(&mut a)?;
    click(&mut a, NAV + 0)?;
    frame(&mut a)?;
    a.typing = Some((rate, "200".into()));
    assert_eq!(click(&mut a, PLAY)?, Action::Play);
    let s = saved(&a)?;
    assert_eq!(s.display.frame_rate, 200);
    assert_eq!(s.addons.extra_ids, vec!["ABCD1234", "WXYZ9876"]);
    Ok(())
}

#[test]
fn close_flush_logs_and_never_traps() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    a.edit("Vignette", |c| c.graphics.vignette = !c.graphics.vignette)?;
    let mut c = store::load_lmb(d.path())?;
    c.ui.hud_specs = !c.ui.hud_specs;
    store::save_lmb(d.path(), &c, "outside")?;
    a.prepare_close();
    assert!(a.save_error.is_some());
    assert!(fs::read_to_string(d.path().join("logs/launcher.log")).is_ok_and(|l| l.contains("Close: unsaved changes dropped")));
    Ok(())
}

#[test]
fn presets_match_their_cards() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    a.preset(0)?;
    assert_eq!(saved(&a)?.display.frame_rate, 30);
    assert_eq!(a.selected(), Some(0));
    assert!(!a.customized());
    for i in 0..PRESETS.len() {
        a.preset(i)?;
        assert_eq!(saved(&a)?.graphics.frame_generation, "off");
    }
    a.edit("Frame generation", |c| c.graphics.frame_generation = "2x".into())?;
    assert!(a.customized() && a.subtitle().contains("custom changes"));
    a.flush()?;
    let reopened = AppState::open(d.path(), d.path().join("art"), true)?;
    assert_eq!(reopened.selected(), Some(PRESETS.len() - 1), "still highlighted after a restart");
    a.hw.dedicated_mib = Some(6 * 1024);
    let low = a.recommended();
    a.hw.dedicated_mib = Some(32 * 1024);
    assert!(a.recommended() > low);
    Ok(())
}

#[test]
fn vendor_rules_hide_nvidia_only_rows() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    a.hw.vendor = Some(0x1002);
    a.hw.gpu = Some("AMD Radeon RX 7900 XTX".into());
    a.goto(Page::Graphics);
    a.advanced = true;
    let items = a.items();
    for name in ["reflex", "dlss_preset", "dlss_nr", "dlss_nr_intensity", "frame_warp", "streamline", "mfg_unlocker"] {
        assert!(!items.contains(&Item::Row(key(name))), "{name} visible on AMD");
    }
    assert!(!a.choices(key("upscaler")).iter().any(|(v, _)| v.starts_with("dlss")));
    assert!(!a.choices(key("frame_generator")).iter().any(|(v, _)| v == "dlss"));
    a.hw.vendor = Some(0x10de);
    a.hw.gpu = Some("NVIDIA GeForce RTX 5090".into());
    a.save_now("DLSS", |c| {
        c.graphics.upscaler = "dlss".into();
        Ok(())
    })?;
    assert!(!a.items().contains(&Item::Row(key("rr_mode"))));
    a.save_now("RR", |c| {
        c.graphics.upscaler = "dlss-rr".into();
        Ok(())
    })?;
    let items = a.items();
    assert!(items.contains(&Item::Row(key("rr_mode"))) && items.contains(&Item::Row(key("reflex"))));
    Ok(())
}

#[test]
fn frame_warp_conflict_offers_both_fixes() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    a.save_now("Conflict", |c| {
        c.graphics.frame_warp = "on".into();
        c.graphics.frame_generation = "2x".into();
        c.graphics.frame_warp_with_fg = false;
        Ok(())
    })?;
    click(&mut a, NAV + 1)?;
    frame(&mut a)?;
    let hit = |id| a.hits.iter().find(|hit| hit.node == id).unwrap().rect;
    let (disable, bypass) = (hit(GUARD), hit(GUARD + 1));
    assert_eq!((disable.x, disable.w), (bypass.x, bypass.w));
    assert!(disable.bottom() < bypass.y);
    for (button, fg, bypass) in [(GUARD, "off", false), (GUARD + 1, "2x", true)] {
        click(&mut a, button)?;
        let fixed = saved(&a)?;
        assert_eq!(fixed.graphics.frame_generation, fg);
        assert_eq!(fixed.graphics.frame_warp_with_fg, bypass);
        assert!(!a.warp_conflict());
        frame(&mut a)?;
        click(&mut a, UNDO)?;
        frame(&mut a)?;
        assert!(a.warp_conflict());
    }
    assert!(!a.items().contains(&Item::Warp));
    a.focus = ADV_TOGGLE;
    a.reveal = true;
    frame(&mut a)?;
    click(&mut a, ADV_TOGGLE)?;
    a.focus = WARP_FG_OFF;
    a.reveal = true;
    frame(&mut a)?;
    frame(&mut a)?;
    assert!(a.items().contains(&Item::Warp));
    click(&mut a, WARP_BYPASS)?;
    assert!(saved(&a)?.graphics.frame_warp_with_fg && !a.warp_conflict());
    Ok(())
}

#[test]
fn launching_hides_on_window_ready_and_restores_on_exit() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    let (code, _) = launch(&mut a);
    assert_eq!(a.page, Page::Launching);
    frame(&mut a)?;
    assert!(parts(&a, NAV).is_empty() && !parts(&a, CANCEL).is_empty());
    assert!(a.edit("Blocked", |c| c.graphics.vignette = false).is_err());
    write_logs(d.path(), "prewarm-progress.json", r#"{"phase":"compiling_shaders","done":5,"total":10,"message":"Pipelines"}"#)?;
    assert_eq!(poll_now(&mut a)?, Action::None);
    let l = a.launch.as_ref().unwrap();
    assert_eq!(l.fraction(), Some(0.5));
    assert_eq!(l.phase(), "Compiling shaders");
    frame(&mut a)?;
    write_logs(d.path(), "prewarm-progress.json", r#"{"phase":"window_ready","done":10,"total":10}"#)?;
    assert_eq!(poll_now(&mut a)?, Action::Hide);
    assert_eq!(poll_now(&mut a)?, Action::None);
    let mut c = store::load_lmb(d.path())?;
    c.graphics.heatwave = !a.cfg.graphics.heatwave;
    store::save_lmb(d.path(), &c, "in game")?;
    *code.lock().unwrap() = Some(0);
    assert_eq!(poll_now(&mut a)?, Action::Restore);
    assert_eq!(a.page, Page::Home);
    assert!(a.launch.is_none());
    assert_eq!(a.cfg.graphics.heatwave, c.graphics.heatwave);
    assert!(!a.external);
    Ok(())
}

#[test]
fn launching_stays_while_the_last_step_has_only_just_finished() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    let _ = launch(&mut a);
    // Finished cache step, no window_ready, game window not proven: do not hide yet.
    write_logs(d.path(), "prewarm-progress.json", r#"{"phase":"loading_cache","done":5,"total":5,"pid":0}"#)?;
    assert_eq!(poll_now(&mut a)?, Action::None);
    assert!(a.launch.as_ref().is_some_and(|l| !l.hidden));
    assert!(!larp_launcher::launch::process_has_visible_window(0));
    Ok(())
}

#[test]
fn cancel_stops_the_supervisor() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    let (_, killed) = launch(&mut a);
    frame(&mut a)?;
    click(&mut a, CANCEL)?;
    assert!(killed.load(Ordering::SeqCst));
    assert_eq!(poll_now(&mut a)?, Action::Restore);
    assert_eq!(a.page, Page::Home);
    assert!(a.crash.is_none() && a.launch_error.is_none());
    Ok(())
}

#[test]
fn crash_page_decodes_device_removed_with_hashes() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    let (code, _) = launch(&mut a);
    let exit = 0x887A0005_u32 as i32;
    write_logs(d.path(), "session.json", &format!(r#"{{"start":{},"exit_code":{exit},"pending":false}}"#, unix_now()))?;
    write_logs(d.path(), "pipelines-in-flight.txt", "0123456789abcdef\nfedcba9876543210\n")?;
    *code.lock().unwrap() = Some(exit);
    assert_eq!(poll_now(&mut a)?, Action::Restore);
    assert_eq!(a.page, Page::Crash);
    let diag = a.crash.clone().unwrap();
    assert_eq!(diag.code_hex, "0x887A0005");
    assert_eq!(diag.faulting_pipelines.len(), 2);
    let fixes = a.crash_fixes();
    assert_eq!(
        fixes.iter().map(Fix::label).collect::<Vec<_>>(),
        [
            "Fix NVIDIA Shader Heap",
            "Skip Faulting Shader(s)",
            "Switch to x86-64-v3",
            "Clear Shader Cache",
            "Restore Last Working Settings",
            "Create Bug Report Zip",
            "Dismiss"
        ]
    );
    assert!(fixes[0].recommended(&diag) && fixes[1].recommended(&diag));
    assert!(!fixes[2].recommended(&diag));
    frame(&mut a)?;
    for i in 0..fixes.len() as u32 {
        assert!(!parts(&a, CRASH + i).is_empty());
    }
    click(&mut a, CRASH + 1)?;
    assert!(a.message.contains("2 shader pipeline"), "{}", a.message);
    frame(&mut a)?;
    click(&mut a, CRASH + 6)?;
    assert_eq!(a.page, Page::Home);
    Ok(())
}

#[test]
fn crash_page_offers_v3_for_illegal_instruction() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    let (code, _) = launch(&mut a);
    let exit = 0xC000001D_u32 as i32;
    write_logs(d.path(), "session.json", &format!(r#"{{"start":{},"exit_code":{exit},"pending":false}}"#, unix_now()))?;
    *code.lock().unwrap() = Some(exit);
    poll_now(&mut a)?;
    assert_eq!(a.page, Page::Crash);
    let diag = a.crash.clone().unwrap();
    let fixes = a.crash_fixes();
    assert!(!fixes.iter().any(|f| matches!(f, Fix::Skip(_))));
    let v3 = fixes.iter().position(|f| *f == Fix::V3).unwrap();
    assert!(fixes[v3].recommended(&diag) && !fixes[0].recommended(&diag));
    frame(&mut a)?;
    click(&mut a, CRASH + v3 as u32)?;
    assert!(a.message.contains("x86-64-v3"));
    a.input(Input::Key(27))?;
    assert_eq!(a.page, Page::Home);
    Ok(())
}

#[test]
fn launcher_failure_without_receipt_shows_banner() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    write_logs(d.path(), "session.json", r#"{"start":1,"exit_code":1,"pending":false}"#)?;
    write_logs(d.path(), "play.log.err", "old\nCould not start the game: Select target executable\n\n")?;
    let (code, _) = launch(&mut a);
    *code.lock().unwrap() = Some(1);
    poll_now(&mut a)?;
    assert_eq!(a.page, Page::Home);
    assert!(a.crash.is_none());
    let reason = a.launch_error.clone().unwrap();
    assert_eq!(reason, "Could not start the game: Select target executable");
    frame(&mut a)?;
    click(&mut a, LAUNCH_DISMISS)?;
    assert!(a.launch_error.is_none());
    Ok(())
}

#[test]
fn migration_tree_and_quarantine_banners() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    a.save_now("Tree", |c| {
        c.graphics.tree_tessellation_enabled = true;
        Ok(())
    })?;
    a.migration = Some(migrate::MigrationReport {
        migrated: true,
        tree_tess_carryover: true,
        ..Default::default()
    });
    frame(&mut a)?;
    let texts: Vec<_> = a.banners().iter().flat_map(|b| b.buttons.iter().map(|(_, t)| *t)).collect();
    assert!(texts.contains(&"Reset tree_tessellation_enabled to Off"));
    click(&mut a, TREE_FIX)?;
    assert!(!saved(&a)?.graphics.tree_tessellation_enabled);
    frame(&mut a)?;
    click(&mut a, MIG_DISMISS)?;
    assert!(a.banners().is_empty());
    let sr = d.path().join("bin/shader-replace");
    fs::create_dir_all(&sr)?;
    fs::write(sr.join("b1.dxil"), b"old")?;
    let release = a.release.as_mut().unwrap();
    release.is_v07 = true;
    release.version = "v0.7.0-ux-preview".into();
    fs::write(
        sr.join("MANIFEST.json"),
        r#"{"release":"v0.7.0-ux-preview","version":"v0.7.0-ux-preview","compat_version":"v0.7.0","files":{"b1.dxil":"fixture"}}"#,
    )?;
    a.load_config();
    assert!(a.quarantine.is_none() && sr.join("b1.dxil").is_file());
    fs::write(
        sr.join("MANIFEST.json"),
        r#"{"release":"v0.6.3","files":{"b1.dxil":"fixture"}}"#,
    )?;
    a.load_config();
    assert_eq!(a.page, Page::Home);
    let notice = a.quarantine.clone().context("quarantine banner")?;
    assert!(!sr.join("b1.dxil").exists());
    let banner = &a.banners()[0];
    assert!(banner.text.contains(&notice.quarantined_to.display().to_string()));
    a.until = 0.;
    frame(&mut a)?;
    click(&mut a, QUAR_RESTORE)?;
    assert!(sr.join("b1.dxil").is_file() && a.quarantine.is_none());
    Ok(())
}

struct ListHttp;

impl updater::HttpClient for ListHttp {
    fn get_bytes(&self, _url: &str, _max_bytes: usize) -> Result<Vec<u8>> {
        Ok(br#"[
            {"tag_name": "v0.7.0-better.91", "prerelease": true, "assets": []},
            {"tag_name": "v0.7.0-better.90", "prerelease": false, "assets": []}
        ]"#
        .to_vec())
    }
}

#[test]
fn release_list_arrives_by_itself_and_prereleases_are_a_choice() -> Result<()> {
    let listed = |a: &AppState, v: &str| a.versions.iter().any(|e| e.version == v);
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    a.http = Arc::new(ListHttp);
    a.smoke = false;
    a.mfg_tried = true;
    a.cfg.ui.check_updates = false;
    a.fetch_releases();
    // The window only polls while something is pending.
    let end = Instant::now() + Duration::from_secs(10);
    while a.releases_job.is_some() {
        assert!(a.polling() && Instant::now() < end, "the answer is never picked up");
        a.poll()?;
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(a.releases_status, "");
    assert!(listed(&a, "0.7.0-better.90") && !listed(&a, "0.7.0-better.91"));
    a.toggle_prereleases()?;
    assert!(listed(&a, "0.7.0-better.91"));
    assert!(store::load_lmb(d.path())?.ui.prereleases, "kept after reopening");
    a.toggle_prereleases()?;
    assert!(!listed(&a, "0.7.0-better.91"));
    Ok(())
}

#[test]
fn update_banner_offers_preserving_update_or_download() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    a.update = Some(updater::ReleaseInfo {
        tag: "v0.7.1".into(),
        version: "0.7.1".into(),
        notes: String::new(),
        asset_name: None,
        asset_url: None,
        asset_sha256: None,
        prerelease: false,
    });
    frame(&mut a)?;
    assert_eq!(
        click(&mut a, UPDATE_OPEN)?,
        Action::Draft(format!("{RELEASES}/tag/v0.7.1"))
    );
    a.update.as_mut().unwrap().asset_url = Some("https://example.invalid/lmb.zip".into());
    frame(&mut a)?;
    assert!(a.banners().iter().any(|b| b.buttons == vec![(UPDATE_APPLY, "Update & preserve saves/lmb.toml")]));
    Ok(())
}

#[test]
fn setup_lists_titles_and_recommends_for_vram() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = fixture(d.path(), None, d.path().join("art"))?;
    a.goto(Page::Setup(1));
    a.hw.dedicated_mib = Some(8 * 1024);
    frame(&mut a)?;
    assert!(!parts(&a, BROWSE).is_empty());
    click(&mut a, NEXT)?;
    assert_eq!(a.page, Page::Setup(2));
    assert_eq!(a.focus, PRESET + a.recommended() as u32);
    frame(&mut a)?;
    click(&mut a, NEXT)?;
    assert_eq!(a.page, Page::Setup(3));
    assert_eq!(a.selected(), Some(a.recommended()));
    frame(&mut a)?;
    click(&mut a, DONE)?;
    assert!(saved(&a)?.meta.setup_done && a.page == Page::Home);
    Ok(())
}

#[test]
fn tools_open_files_and_folders() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    click(&mut a, NAV + 4)?;
    frame(&mut a)?;
    let Action::Open(path) = click(&mut a, LMB_FILE)? else {
        bail!("lmb.toml not opened")
    };
    assert!(path.ends_with("lmb.toml") && path.is_file());
    assert!(matches!(click(&mut a, LOGS)?, Action::Open(p) if p.ends_with("logs")));
    click(&mut a, SHADERS)?;
    frame(&mut a)?;
    let Action::Open(cache) = click(&mut a, CACHE_OPEN)? else {
        bail!("cache folder not opened")
    };
    assert_eq!(cache, a.cache_dir());
    Ok(())
}

#[test]
fn snapshots_show_time_and_summary_not_ids() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    a.preset(0)?;
    a.preset(4)?;
    click(&mut a, NAV + 4)?;
    frame(&mut a)?;
    click(&mut a, HISTORY)?;
    assert!(!a.snapshots.is_empty());
    frame(&mut a)?;
    let snap = a.snapshots[0].clone();
    assert!(!snap.display_time.is_empty() && !snap.display_time.contains(&snap.id));
    click(&mut a, RESTORE)?;
    assert!(a.message.contains("restored"));
    Ok(())
}

fn on_graphics(dir: &Path) -> Result<AppState> {
    let mut a = app(dir)?;
    click(&mut a, NAV + 1)?;
    frame(&mut a)?;
    Ok(a)
}

fn first_row_rect(a: &AppState) -> Result<(u32, Rect)> {
    let id = a.first_row();
    let r = a
        .hits
        .iter()
        .find(|h| h.node == id && h.part != Part::Label)
        .context("first row hit")?
        .rect;
    Ok((id, r))
}

#[test]
fn disabled_row_click_only_focuses_and_stale_frame_is_rejected() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    a.save_now("HDR off", |c| {
        c.display.hdr = false;
        Ok(())
    })?;
    click(&mut a, NAV + 2)?;
    let name = HDR_DETAIL[3];
    show(&mut a, name)?;
    let id = row_id(name);
    let r = a
        .hits
        .iter()
        .find(|h| h.node == id && h.part == Part::Label)
        .context("dimmed row label")?
        .rect;
    let (x, y) = (r.x + r.w / 2., r.y + r.h / 2.);
    let bytes = fs::read(d.path().join("lmb.toml"))?;
    let snapshots = store::snapshots(d.path())?;
    let value = (ROWS[key(name)].get)(&a.cfg);
    a.input(Input::Down(x, y))?;
    a.input(Input::Up(x, y))?;
    assert_eq!(a.focus, id);
    assert_eq!((ROWS[key(name)].get)(&a.cfg), value);
    assert!(a.pending.is_none());
    assert_eq!(fs::read(d.path().join("lmb.toml"))?, bytes);
    assert_eq!(store::snapshots(d.path())?, snapshots);
    a.focus = NAV;
    a.hits.restamp(Default::default());
    a.input(Input::Move(x + 1., y))?;
    assert_eq!(a.focus, NAV);
    Ok(())
}

#[test]
fn stationary_mouse_does_not_steal_focus() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = on_graphics(d.path())?;
    let (_, r) = first_row_rect(&a)?;
    let still = Input::Move(r.x + 3., r.y + 3.);
    a.input(still)?;
    for input in [Input::Key(40), Input::Pad(2)] {
        a.input(input)?;
        let previous = (a.mode, a.focus, a.hover);
        assert_ne!(a.mode, InputMode::Pointer);
        a.input(still)?;
        assert_eq!(previous, (a.mode, a.focus, a.hover));
    }
    Ok(())
}

#[test]
fn first_move_after_leave_preserves_keyboard_and_pad() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = on_graphics(d.path())?;
    let (id, r) = first_row_rect(&a)?;
    let (x, y) = (r.x + 5., r.y + 5.);
    for input in [Input::Pad(2), Input::Key(40)] {
        a.clear_pointer(true);
        a.input(input)?;
        let before = (a.mode, a.focus, a.hover);
        a.input(Input::Move(x, y))?;
        assert_eq!(a.pointer, Some((x, y)));
        assert_eq!((a.mode, a.focus, a.hover), before);
        a.input(Input::Move(x + 1., y))?;
        assert_eq!((a.mode, a.focus), (InputMode::Pointer, id));
        a.clear_pointer(true);
        a.input(input)?;
        a.input(Input::Down(x, y))?;
        assert_eq!(a.mode, InputMode::Pointer);
        a.input(Input::Up(x, y))?;
        frame(&mut a)?;
    }
    Ok(())
}

#[test]
fn fork_without_release_is_read_only() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = AppState::open(d.path(), d.path().join("art"), true)?;
    frame(&mut a)?;
    assert!(!a.writable());
    assert!(!a.hits.iter().any(|h| (PRESET..NAV).contains(&h.node)));
    assert!(a.preset(3).is_err());
    assert!(!d.path().join("lmb.toml").exists());
    Ok(())
}

#[test]
fn coalesced_edits_write_one_snapshot_and_undo_restores_it() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = on_graphics(d.path())?;
    let before = fs::read(d.path().join("lmb.toml"))?;
    let count = store::snapshots(d.path())?.len();
    let (id, _) = first_row_rect(&a)?;
    for _ in 0..3 {
        click(&mut a, id)?;
        frame(&mut a)?;
    }
    assert_eq!(store::snapshots(d.path())?.len(), count);
    a.pending = Some(Instant::now());
    a.poll()?;
    assert_eq!(store::snapshots(d.path())?.len(), count + 1);
    assert_ne!(fs::read(d.path().join("lmb.toml"))?, before);
    a.activate(UNDO, 1, None)?;
    assert_eq!(saved(&a)?, LmbConfig::parse(std::str::from_utf8(&before)?)?);
    Ok(())
}

#[test]
fn probe_failure_and_steam_consent_never_block_play() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = fixture(d.path(), None, d.path().join("art"))?;
    a.probe = Some(std::thread::spawn(|| bail!("Driver unavailable")));
    assert!(!a.busy());
    a.first_steam = false;
    a.goto(Page::Setup(3));
    assert_eq!(a.activate(PLAY, 1, None)?, Action::Play);
    while !a.probe.as_ref().unwrap().is_finished() {
        std::thread::yield_now()
    }
    a.poll()?;
    assert!(a.heap_status.contains("Driver unavailable"));
    assert!(!a.close_steam);
    a.activate(CONSENT, 1, None)?;
    assert!(a.close_steam);
    a.steam.clear();
    a.first_steam = true;
    a.goto(Page::Setup(3));
    a.activate(PLAY, 1, None)?;
    assert!(a.message.contains("Tools") && !a.first_steam && !a.close_steam);
    Ok(())
}

#[test]
fn setup_saves_resolvable_folder_or_exact_exe() -> Result<()> {
    let d = tempfile::tempdir()?;
    let root = d.path();
    let mut a = fixture(root, None, root.join("art"))?;
    let dir = root.join("title");
    fs::create_dir(&dir)?;
    let exe = dir.join("selected.exe");
    fs::write(&exe, [])?;
    for mode in ["single", "ambiguous", "manifest"] {
        if mode == "ambiguous" {
            fs::write(dir.join("helper.exe"), [])?;
        }
        if mode == "manifest" {
            fs::write(
                dir.join("MicrosoftGame.config"),
                r#"<Game><Executable Name="selected.exe"/></Game>"#,
            )?;
        }
        let expected = if mode == "ambiguous" { &exe } else { &dir };
        a.goto(Page::Setup(1));
        a.choose(exe.clone())?;
        assert_eq!(PathBuf::from(saved(&a)?.meta.game_dir), *expected, "{mode}");
        assert_eq!(a.game.as_ref(), Some(&exe), "{mode}");
        a.activate(NEXT, 1, None)?;
        assert_eq!(a.page, Page::Setup(2));
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn open_lmb_rejects_links() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    let real = d.path().join("elsewhere.toml");
    fs::rename(d.path().join("lmb.toml"), &real)?;
    std::os::unix::fs::symlink(&real, d.path().join("lmb.toml"))?;
    a.goto(Page::Tools);
    assert!(a.activate(LMB_FILE, 1, None).is_err());
    Ok(())
}

#[test]
fn developer_mode_probe_is_read_only() {
    let mode = developer_mode();
    assert_eq!(mode, developer_mode());
    #[cfg(not(windows))]
    assert_eq!(mode, None);
}

#[test]
#[ignore = "requires verified runtime in LARP_V06_ROOT"]
fn verified_runtime_edits_and_preflight() -> Result<()> {
    let d = tempfile::tempdir()?;
    let root = d.path();
    let source = PathBuf::from(std::env::var_os("LARP_V06_ROOT").context("v0.6.0 root")?);
    drop(fixture(root, Some(&source), root.join("art"))?);
    let mut a = AppState::open(root, root.join("art"), false)?;
    assert!(a.writable() && !a.smoke);
    a.goto(Page::Display);
    frame(&mut a)?;
    let slider = key("hdr_paper_white");
    a.save_now("HDR on", |c| {
        c.display.hdr = true;
        Ok(())
    })?;
    for _ in 0..10 {
        a.activate(ROW + slider as u32, 1, None)?;
    }
    a.flush()?;
    a.preflight()?;
    let lock = core::lock(root, ".launcher-start.lock")?;
    assert!(a.preflight().is_err());
    drop(lock);
    fs::remove_file(root.join("title.exe"))?;
    assert!(a.preflight().is_err() && a.page == Page::Setup(1));
    Ok(())
}

fn type_into(a: &mut AppState, field: u32, text: &str) -> Result<()> {
    click(a, multiplayer::FIELD + field)?;
    for c in text.chars() {
        a.input(Input::Char(c))?;
    }
    frame(a)
}

fn shot(a: &AppState, name: &str) -> Result<()> {
    if let Some(out) = std::env::var_os("LMB_SHOT") {
        larp_ui::soft::write_png(&a.software(), &PathBuf::from(out).join(name))?;
    }
    Ok(())
}

#[test]
fn multiplayer_page_joins_with_an_invite() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    click(&mut a, NAV + 5)?;
    frame(&mut a)?;
    assert!(parts(&a, multiplayer::JOIN).is_empty(), "not installed: nothing to press");
    fs::create_dir_all(a.root.join("multiplayer"))?;
    fs::write(a.root.join("multiplayer/vimp.exe"), b"fixture")?;
    frame(&mut a)?;
    assert!(click(&mut a, multiplayer::JOIN).is_err(), "no name and address yet");
    type_into(&mut a, 0, "Jay")?;
    // Typing an invite, then straight to Join: both fields are filled, and the password is on no disk.
    type_into(&mut a, 1, "100.64.0.5:7788 HUNTER2222")?;
    // The session program here is a stand-in that cannot look, so the test says what a look would bring.
    let visit = |set: &str, missing| core::multiplayer::Visit::pretend(core::multiplayer::Shared {
        set: set.into(),
        mods: vec!["MangoMenu.asi".into(), "UNBOUND.asi".into()],
        files: 2,
        size: 25 << 20,
        missing,
    });
    let found = |a: &AppState, set: &str, missing| -> Result<multiplayer::Found> {
        Ok(multiplayer::Found { request: a.multi.asked()?, visit: visit(set, missing) })
    };
    assert_eq!(click(&mut a, multiplayer::JOIN)?, Action::None);
    assert!(a.polling() && a.multi.joining().is_some());
    frame(&mut a)?;
    shot(&a, "multiplayer_join.png")?;
    assert_eq!(click(&mut a, multiplayer::JOIN)?, Action::None);
    assert!(a.multi.joining().is_none(), "pressed again: cancelled");
    // No mods: straight into the game.
    let f = found(&a, "", 0)?;
    assert_eq!(a.found(f)?, Action::Play);
    let saved = fs::read_to_string(a.root.join("multiplayer/launcher.json"))?;
    assert!(saved.contains("100.64.0.5:7788") && saved.contains("Jay"), "{saved}");
    assert!(!saved.contains("HUNTER"), "{saved}");
    // A join code, pasted with the words around it.
    let r = a.take_session().context("no session")?;
    let host = format!("MP-{}", "abcdefghjkmnpqrstuwxyz1345".repeat(2));
    for _ in 0.."100.64.0.5:7788".len() {
        click(&mut a, multiplayer::FIELD + 1)?;
        a.input(Input::Key(8))?;
    }
    type_into(&mut a, 1, &format!("come play: {host}-OTHERWORD2"))?;
    // Pressing Join takes the address from the invite; pressed again, it stops looking.
    assert_eq!(click(&mut a, multiplayer::JOIN)?, Action::None);
    frame(&mut a)?;
    click(&mut a, multiplayer::JOIN)?;
    // Mods never seen before: asked first, and a no changes nothing.
    let set = "ab".repeat(32);
    let f = found(&a, &set, 0)?;
    assert_eq!(a.found(f)?, Action::None);
    frame(&mut a)?;
    shot(&a, "multiplayer_mods.png")?;
    assert!(parts(&a, multiplayer::JOIN).is_empty());
    click(&mut a, multiplayer::DECLINE)?;
    frame(&mut a)?;
    assert!(a.multi.offer.is_none() && a.multi.prefs.trusted.is_empty() && a.take_session().is_none());
    let f = found(&a, &set, 0)?;
    a.found(f)?;
    frame(&mut a)?;
    assert_eq!(click(&mut a, multiplayer::ACCEPT)?, Action::Play);
    assert_eq!(a.take_session().context("no session")?.mods, core::multiplayer::Mods::Host(set.clone()));
    // The same mods again: no question. Others: asked again.
    let f = found(&a, &"cd".repeat(32), 0)?;
    assert_eq!(a.found(f)?, Action::None);
    frame(&mut a)?;
    click(&mut a, multiplayer::DECLINE)?;
    frame(&mut a)?;
    let f = found(&a, &set, 0)?;
    assert_eq!(a.found(f)?, Action::Play);
    frame(&mut a)?;
    shot(&a, "multiplayer_code.png")?;
    let by_code = a.take_session().context("no session")?;
    assert_eq!((&by_code.server, by_code.password.as_str()), (&host, "OTHERWORD2"));
    assert!(!fs::read_to_string(a.root.join("multiplayer/launcher.json"))?.contains("OTHERWORD"));
    assert_eq!(
        (r.server.as_str(), r.name.as_str(), r.password.as_str()),
        ("100.64.0.5:7788", "Jay", "HUNTER2222")
    );
    // The next plain PLAY is not a session.
    click(&mut a, NAV)?;
    frame(&mut a)?;
    assert_eq!(click(&mut a, PLAY)?, Action::Play);
    assert!(a.take_session().is_none());
    // Escape leaves a field, not the page; what was typed stays.
    click(&mut a, NAV + 5)?;
    a.multi.mods = ["FullBodyDismemberment.dll", "MangoMenu.asi", "UNBOUND.asi", "ViceMenu.asi"].map(String::from).into();
    frame(&mut a)?;
    click(&mut a, multiplayer::MOD + 3)?;
    frame(&mut a)?;
    shot(&a, "multiplayer_my_mods.png")?;
    assert!(!a.multi.mod_on("ViceMenu.asi") && a.multi.mod_on("MangoMenu.asi"));
    assert_eq!(core::multiplayer::Prefs::load(&a.root).mods_off, ["ViceMenu.asi"]);
    click(&mut a, multiplayer::MOD + 3)?;
    frame(&mut a)?;
    assert!(a.multi.mod_on("ViceMenu.asi"));
    type_into(&mut a, 0, "x")?;
    a.input(Input::Key(27))?;
    assert_eq!(a.page, Page::Multiplayer);
    assert_eq!((a.multi.typing, a.multi.shown(0).as_str()), (None, "Jayx"));
    Ok(())
}

/// The page while a real server runs. Needs `LMB_TEST_VIMP`, as multiplayer.rs's own tests.
#[cfg(windows)]
#[test]
#[ignore = "needs the built multiplayer mod"]
fn multiplayer_page_hosts() -> Result<()> {
    let vimp = PathBuf::from(std::env::var("LMB_TEST_VIMP")?);
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    fs::create_dir_all(a.root.join("multiplayer"))?;
    for f in ["vimp.exe", "vimp-server.exe"] {
        fs::copy(vimp.join(f), a.root.join("multiplayer").join(f))?;
    }
    click(&mut a, NAV + 5)?;
    frame(&mut a)?;
    type_into(&mut a, 0, "Jay")?;
    click(&mut a, multiplayer::HOST)?;
    let start = Instant::now();
    while !a.multi.host.as_ref().is_some_and(|h| h.status().online) {
        a.poll()?;
        ensure!(a.multi.hosting(), "{}", a.message);
        ensure!(start.elapsed() < Duration::from_secs(20), "the server never answered");
        std::thread::sleep(Duration::from_millis(50));
    }
    // Pictures show made-up addresses, never this PC's.
    a.multi.addresses = vec![
        ("Over Tailscale", [100, 64, 0, 5].into()),
        ("Same network", [192, 168, 1, 20].into()),
    ];
    assert!(click(&mut a, multiplayer::CODE).is_err(), "no code yet");
    let host = format!("MP-{}", "abcdefghjkmnpqrstuwxyz1345".repeat(2));
    a.multi.host.as_ref().unwrap().set_code(core::multiplayer::Code::Ready(host.clone()));
    frame(&mut a)?;
    shot(&a, "multiplayer_host.png")?;
    let password = a.multi.host.as_ref().unwrap().password.clone();
    assert_eq!(click(&mut a, multiplayer::CODE)?, Action::Copy(format!("{host}-{password}")));
    let invite = format!("100.64.0.5:7788 {password}");
    assert_eq!(click(&mut a, multiplayer::INVITE)?, Action::Copy(invite));
    assert_eq!(click(&mut a, multiplayer::OWN)?, Action::Play);
    let r = a.take_session().context("no session")?;
    assert_eq!((r.server.as_str(), &r.password), ("127.0.0.1:7788", &password));
    frame(&mut a)?;
    click(&mut a, multiplayer::HOST)?;
    assert!(!a.multi.hosting());
    Ok(())
}

#[test]
fn home_tabs_do_not_share_a_number_with_the_multiplayer_page() {
    // Owner 2026-12-20: What's new / System health took 88-89 once, and typing on Multiplayer went to the tab.
    for id in [NEWS_TAB, HEALTH_TAB] {
        assert!(!(multiplayer::FIELD..=multiplayer::DECLINE).contains(&id), "{id}");
        assert!(!(multiplayer::MOD..=multiplayer::MOD_LAST).contains(&id), "{id}");
    }
}
