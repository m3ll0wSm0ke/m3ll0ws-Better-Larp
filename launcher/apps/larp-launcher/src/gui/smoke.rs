use super::*;
pub(super) const SPEC: OutputSpec = OutputSpec::new(1280, 800, 1);
pub(super) fn fixture(root: &Path, source: Option<&Path>, art: PathBuf) -> Result<AppState> {
    fs::create_dir_all(root.join("fake-steam/userdata/42/config"))?;
    fs::create_dir_all(root.join("bin"))?;
    fs::create_dir_all(root.join("data/1234ABCD"))?;
    fs::write(root.join("title.exe"), [])?;
    fs::write(
        root.join(core::changelog::FILE),
        "## 1.0\n+ What's new on the Home screen\n+ Better-Larp-Launcher.exe, the launcher's own name\n~ Shown as Better 1.0 everywhere\n~ Glass panels and softer buttons\n! DLSS 5 no longer stays off after changing its Resolution\n! The mod's menu keeps the controller from the game\n",
    )?;
    fs::write(
        root.join("options.ini"),
        b"; preserved\r\nunknown = intact\r\n",
    )?;
    fs::write(
        root.join("data/1234ABCD/settings.ini"),
        b"\xef\xbb\xbf[picture]\r\n; keep me\r\ncustom_flag = 99\r\n",
    )?;
    let l = legacy::load_for(legacy::V06)?;
    if let Some(source) = source {
        let rel = discover::verify(source)?;
        ensure!(legacy::canonical(&rel.version) == legacy::V06);
        for name in l
            .index
            .files
            .keys()
            .chain(std::iter::once(&"bin/version.json".into()))
        {
            if name.starts_with("bin/streamline/") {
                continue;
            }
            let src = core::inside(source, Path::new(name))?;
            let dst = core::inside(root, Path::new(name))?;
            fs::create_dir_all(dst.parent().unwrap())?;
            fs::copy(src, dst)?;
        }
        fs::copy(
            source.join("larp-launcher.exe"),
            root.join("larp-launcher.exe"),
        )?;
    } else {
        fs::write(root.join("larp-launcher.exe"), b"fixture")?;
    }
    let mut app = AppState::open(root, art, true)?;
    if source.is_none() {
        app.version = legacy::V06.to_string();
        app.release = Some(discover::Release {
            exe: root.join("bin/larp.exe"),
            stamp: Default::default(),
            image: None,
            profile_image: None,
            hash: String::new(),
            version: app.version.clone(),
            catalog: l.catalog,
            rules: l.rules,
            paths: l.plan.paths,
            console: "series-x".into(),
            legacy: true,
            is_v07: false,
            cpu_variant: "x86-64-v3".into(),
            version_info: None,
            custom_binary_bypass: false,
            target: discover::LaunchTarget::Hosted,
        });
        app.banner = None;
        app.load_config();
    }
    ensure!(
        legacy::canonical(&app.version) == legacy::V06 && app.writable() && app.game.is_some(),
        "Fixture verification failed"
    );
    Ok(app)
}
#[cfg(test)]
pub(super) fn frame(a: &mut AppState) -> Result<()> {
    a.paint(SPEC)?;
    a.soft_publish();
    Ok(())
}
/// Goes to where a button is, as a player would, if it is not on this page.
fn seek(a: &mut AppState, id: u32) -> Result<()> {
    if a.hits.iter().any(|h| h.node == id) {
        return Ok(());
    }
    let spec = if a.packet.width() > 0 { a.packet.spec() } else { SPEC };
    // One of the other lines on Home, or a card at the end of a settings page.
    for _ in 0..12 {
        if a.page == Page::Home && a.hits.iter().any(|h| h.node == BANNER_NEXT) {
            a.banner_at += 1;
        } else if a.page.list() && a.scroll < a.scroll_max {
            a.scroll = a.scroll_max;
            a.springs.remove(&902);
        } else {
            break;
        }
        a.paint(spec)?;
        a.soft_publish();
        if a.hits.iter().any(|h| h.node == id) {
            return Ok(());
        }
    }
    let on = match id {
        _ if (NAV + 1..=NAV + 6).contains(&id) => Page::Graphics,
        GAME | STEAM if a.page == Page::Home => Page::Tools,
        BEER_RR | PRESET_USE if a.page == Page::Home => Page::Presets,
        _ if (PRESET_LIST..PRESET_LIST + 100).contains(&id) => Page::Presets,
        LOOK_PAGE | RAW_PAGE => Page::Graphics,
        CLEAN | CONFIRM_CLEAN if a.page == Page::Home => Page::Tools,
        HEAP | DEVELOPER | PAGEFILE | PAGEFILE_SETTINGS | POWER_SETTINGS if a.page == Page::Home => Page::Health,
        _ => return Ok(()),
    };
    a.goto(on);
    a.paint(spec)?;
    a.soft_publish();
    Ok(())
}
/// Picks a preset on its page and presses Use.
pub(super) fn use_preset(a: &mut AppState, i: u32) -> Result<()> {
    let spec = if a.packet.width() > 0 { a.packet.spec() } else { SPEC };
    a.goto(Page::Presets);
    a.paint(spec)?;
    a.soft_publish();
    click(a, PRESET_LIST + i)?;
    a.paint(spec)?;
    a.soft_publish();
    if a.selected() != Some(i as usize) {
        click(a, PRESET_USE)?;
    }
    Ok(())
}
pub(super) fn click(a: &mut AppState, id: u32) -> Result<Action> {
    if a.page == Page::Home && (PRESET..PRESET + 5).contains(&id) {
        use_preset(a, id - PRESET)?;
        a.goto(Page::Home);
        a.paint(if a.packet.width() > 0 { a.packet.spec() } else { SPEC })?;
        a.soft_publish();
        return Ok(Action::None);
    }
    seek(a, id)?;
    let r = a
        .hits
        .iter()
        .find(|h| h.node == id && h.part != Part::Label)
        .with_context(|| format!("Missing hit {id} on {:?}", a.page))?
        .rect;
    let (x, y) = (r.x + r.w * 0.5, r.y + r.h * 0.5);
    ensure!(
        a.hits
            .test(x, y, a.displayed, a.mask)
            .is_some_and(|h| h.node == id),
        "Covered hit {id}"
    );
    a.input(Input::Move(x, y))?;
    a.input(Input::Down(x, y))?;
    a.input(Input::Up(x, y))
}
pub(super) fn wait(a: &mut AppState) -> Result<Action> {
    while a.task.as_ref().is_some_and(|t| !t.worker.is_finished()) {
        std::thread::sleep(std::time::Duration::from_millis(10))
    }
    a.poll()
}
fn smoke(source: &Path, out: &Path) -> Result<String> {
    let size = std::env::var("LARP_SMOKE_SIZE").unwrap_or_default();
    let spec = match size.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))) {
        Some((w, h)) => OutputSpec::new(w, h, 1),
        None => SPEC,
    };
    let temp = tempfile::tempdir_in(out)?;
    let root = temp.path();
    let art = std::env::var_os("LARP_SMOKE_ART")
        .map(PathBuf::from)
        .unwrap_or(core::state_dir()?.join("art"));
    let dropin = source.join("bin/version.json").is_file();
    let mut a = fixture(root, dropin.then_some(source), art)?;
    if std::env::var_os("LARP_SMOKE_ART").is_some() {
        ensure!(a.art.join("launcher_hero.png").is_file() && a.art.join("logo.png").is_file());
    }
    #[cfg(windows)]
    let mut surface = crate::window::Surface::new(true)?;
    renderer_contracts()?;
    #[allow(unused_mut)]
    let mut draw = |a: &mut AppState, name: &str| -> Result<()> {
        a.paint(spec)?;
        #[cfg(windows)]
        let img = surface.draw(a, !name.is_empty())?;
        #[cfg(not(windows))]
        let img = {
            a.soft_publish();
            (!name.is_empty()).then(|| a.software())
        };
        ensure!(a.hits.stamp() == a.packet.stamp());
        if !name.is_empty() {
            let img = img.context("Missing frame")?;
            ensure!(
                img.rgba.as_chunks::<4>().0.iter().any(|p| p[1] > 200),
                "Blank output"
            );
            larp_ui::soft::write_png(&img, &out.join(format!("{name}.png")))?;
        }
        Ok(())
    };
    a.goto(Page::Setup(1));
    draw(&mut a, "01_firerun")?;
    if std::env::var_os("LARP_SMOKE_ART").is_some() {
        ensure!(a.custom_art || a.slides.now.as_ref().is_some_and(|p| p.id != 0), "Art decoding failed")
    }
    a.input(Input::Pad(4096))?;
    ensure!(a.page == Page::Setup(2));
    draw(&mut a, "")?;
    click(&mut a, PRESET + 3)?;
    draw(&mut a, "")?;
    click(&mut a, NEXT)?;
    a.first_steam = true;
    draw(&mut a, "08_setup_tools")?;
    a.first_steam = false;
    click(&mut a, DONE)?;
    ensure!(a.page == Page::Home && a.cfg.meta.setup_done);
    draw(&mut a, "02_home")?;
    a.mode = InputMode::Gamepad;
    draw(&mut a, "02b_home_pad")?;
    a.mode = InputMode::Pointer;
    a.hover = Some(PLAY);
    draw(&mut a, "02c_home_pointer")?;
    a.hover = None;
    a.goto(Page::Presets);
    draw(&mut a, "")?;
    let s = BUILTIN_PRESETS.iter().position(|p| p.name == "series_s").context("Series S")? as u32;
    click(&mut a, PRESET_LIST + s)?;
    draw(&mut a, "20_presets")?;
    if a.beer_rr_offered() {
        click(&mut a, BEER_RR)?;
        draw(&mut a, "20b_presets_rays")?;
        ensure!(a.shown_rays() && !beer_rr::is_on(&a.settings), "nothing changes before Use");
    }
    click(&mut a, PRESET_COMPARE)?;
    draw(&mut a, "20c_presets_compare")?;
    click(&mut a, PRESET_USE)?;
    ensure!(a.selected() == Some(s as usize), "Series S is in use");
    ensure!(a.beer_rr_offered() == beer_rr::is_on(&a.settings));
    draw(&mut a, "20d_presets_used")?;
    a.goto(Page::Look);
    draw(&mut a, "21_look")?;
    a.goto(Page::Health);
    draw(&mut a, "22_health")?;
    a.goto(Page::Home);
    draw(&mut a, "")?;
    ensure!(a.input(Input::Key(13))? == Action::Play);
    click(&mut a, PRESET + 4)?;
    ensure!(store::load_lmb(root)?.graphics.frame_generation == "off");
    draw(&mut a, "")?;
    click(&mut a, PRESET)?;
    ensure!(a.active_preset() == "ps5_pro");
    draw(&mut a, "")?;
    click(&mut a, NAV + 1)?;
    draw(&mut a, "03_graphics")?;
    a.tip_now = true;
    a.hover = Some(ROW + rows::index("fg_multiplier") as u32);
    draw(&mut a, "")?;
    draw(&mut a, "03b_graphics_tooltip")?;
    (a.tip_now, a.hover) = (false, None);
    a.hw.vendor = Some(0x10de);
    a.hw.gpu_arch = Some("ada".into());
    a.save_now("Experimental latency", |cfg| {
        cfg.edit_document(|doc| {
            doc.set("graphics", "fg_backend", "fsr");
            doc.set("graphics", "fg_multiplier", "2x");
            doc.set("graphics", "latency_mode", "frame_warp");
        });
        Ok(())
    })?;
    let warp_guard = a
        .guardrails
        .iter()
        .position(|guard| guard.id == "frame_warp")
        .context("Frame Warp conflict missing")?;
    let button = GUARD + warp_guard as u32 * 4;
    a.reveal = true;
    a.focus = button;
    draw(&mut a, "04_graphics_warp")?;
    click(&mut a, button)?;
    ensure!(store::load_lmb(root)?.graphics.frame_generation == "off" && a.undo.is_some());
    draw(&mut a, "")?;
    click(&mut a, NAV + 5)?;
    a.focus = RAW_TOGGLE;
    a.reveal = true;
    draw(&mut a, "")?;
    click(&mut a, RAW_TOGGLE)?;
    draw(&mut a, "05_graphics_advanced")?;
    click(&mut a, NAV + 2)?;
    draw(&mut a, "06_display_hdr")?;
    let rate = rows::index("frame_rate");
    a.typing = Some((rate, "165".into()));
    a.focus = ROW + rate as u32;
    a.mode = InputMode::Keyboard;
    draw(&mut a, "09_custom_cap")?;
    a.input(Input::Key(13))?;
    a.flush()?;
    ensure!(store::load_lmb(root)?.display.frame_rate == 165);
    draw(&mut a, "")?;
    click(&mut a, NAV + 3)?;
    draw(&mut a, "")?;
    // Seed mock mod inventory and exercise Page::Mods (toggle + Clean Launch)
    fs::create_dir_all(root.join("bin/scripts"))?;
    fs::create_dir_all(root.join("bin/plugins"))?;
    fs::create_dir_all(root.join("bin/mods/stream"))?;
    fs::write(root.join("bin/scripts/sprint.luau"), b"print('sprint')\n")?;
    fs::write(root.join("bin/mods/stream/car.ztd"), b"RAGE9STREAM")?;
    click(&mut a, NAV + 7)?;
    ensure!(a.page == Page::Mods);
    a.until = 0.;
    draw(&mut a, "07_mods")?;
    click(&mut a, MOD_CLEAN_LAUNCH)?;
    ensure!(store::load_lmb(root)?.mods.clean_launch);
    click(&mut a, MOD_CLEAN_LAUNCH)?;
    ensure!(!store::load_lmb(root)?.mods.clean_launch);
    draw(&mut a, "")?;
    click(&mut a, MOD_ITEM_BASE + 1)?;
    ensure!(root.join("bin/scripts/disabled/sprint.luau").is_file());
    draw(&mut a, "")?;
    // m3ll0w's Better Larp: a mod with a known GitHub home shows its updates block.
    fs::write(root.join("bin/mods/ViceHook.dll"), b"MZ")?;
    a.refresh_mods();
    a.mod_selected = a.mod_inv.mods.iter().position(|m| m.name.contains("ViceHook")).context("ViceHook.dll is not listed")?;
    draw(&mut a, "07b_mod_updates")?;
    // Under two warnings (a duplicate and a paused VISE) the block still fits.
    let warn = mods::ModConflict {
        id: "mods.needs_vise".into(),
        kind: mods::ConflictKind::NeedsVise,
        severity: mods::ConflictSeverity::Info,
        title: "VISE is paused — scripts & plugins won't load".into(),
        detail: "Turn VISE back ON to load your installed scripts, plugins, and stream assets.".into(),
        fix_label: Some("Enable VISE".into()),
        fix: Some(mods::ConflictFix::EnableVise),
        related_mod_id: None,
    };
    let dup = mods::ModConflict { title: "Duplicate mod 'ViceMenu.asi' in two folders".into(), fix_label: Some("Keep One Copy".into()), fix: Some(mods::ConflictFix::DisableViseMnk), ..warn.clone() };
    a.mod_inv.conflicts = vec![dup, warn];
    draw(&mut a, "07c_mod_updates_two_warnings")?;
    a.refresh_mods();
    click(&mut a, NAV + 8)?;
    ensure!(a.page == Page::Tools);
    a.until = 0.;
    draw(&mut a, "08_tools")?;
    click(&mut a, VERSIONS)?;
    ensure!(a.page == Page::Versions && a.versions.iter().any(|e| e.current));
    let demo = |v: &str, notes: &str| updater::ReleaseInfo {
        tag: format!("v{v}"),
        version: v.into(),
        notes: notes.into(),
        asset_name: None,
        asset_url: Some("https://example.invalid/build.zip".into()),
        asset_sha256: Some("0".repeat(64)),
        prerelease: v.ends_with(".4"),
        html_url: None,
        asset_parts: vec![],
        checksums_url: None,
        total_bytes: None,
        source: None,
    };
    a.version = "0.7.0-better.2".into();
    a.releases = vec![
        demo("0.7.0-better.4", "Example notes of a pre-release"),
        demo("0.7.0-better.3", "Example notes of a newer release"),
        demo("0.7.0-better.2", "Example notes of the installed release"),
        demo("0.7.0-better.1", "Example notes of an older release"),
    ];
    a.list_versions();
    draw(&mut a, "")?;
    click(&mut a, VERSION_LIST + 2)?;
    draw(&mut a, "")?;
    click(&mut a, VERSION + 2)?;
    ensure!(a.task.is_none() && a.armed_version.as_deref() == Some("0.7.0-better.1"));
    draw(&mut a, "11_versions")?;
    click(&mut a, PRERELEASES)?;
    ensure!(a.versions[0].version == "0.7.0-better.4");
    draw(&mut a, "12_versions_prereleases")?;
    click(&mut a, PRERELEASES)?;
    a.version = legacy::V06.to_string();
    click(&mut a, NAV + 8)?;
    ensure!(a.page == Page::Tools && a.armed_version.is_none());
    draw(&mut a, "")?;
    click(&mut a, STEAM)?;
    wait(&mut a)?;
    ensure!(a.installed, "VDF verification");
    let config_dir = root.join("fake-steam/userdata/42/config");
    let bytes = fs::read(config_dir.join("shortcuts.vdf"))?;
    ensure!(
        steam::VdfDoc::parse(&bytes)?.encode() == bytes && bytes.windows(6).any(|b| b == b"--play")
    );
    let grid = config_dir.join("grid");
    ensure!(fs::read_dir(&grid)?.count() == 5);
    for file in fs::read_dir(&grid)? {
        let file = file?.path();
        let dim = image::image_dimensions(&file)?;
        let (slot, _, _, _) = core::art::SLOTS
            .iter()
            .find(|(_, _, w, h)| (*w, *h) == dim)
            .context("Wrong Steam slot")?;
        if a.art.join(format!("{slot}.png")).is_file() {
            ensure!(
                core::read(&file, 32 << 20)?
                    == core::art::render(&[a.art.clone()], slot, dim.0, dim.1)?
            );
        }
    }
    draw(&mut a, "")?;
    click(&mut a, REPORT)?;
    let Action::Reveal(zip) = wait(&mut a)? else {
        bail!("Missing ZIP")
    };
    let archive = zip::ZipArchive::new(fs::File::open(&zip)?)?;
    ensure!(!archive.is_empty() && a.last_report.as_ref() == Some(&zip));
    // Seed offline achievements and exercise Tools -> Achievements -> Home -> Achievements flow
    let tid = a.title_id();
    let mut ach_store = achievements::AchievementStore::for_title(&tid);
    ach_store.merge_entry(1, 100, Some(1_797_494_400), false);
    ach_store.merge_entry(2, 100, None, true);
    ach_store.merge_entry(14, 49, None, false);
    achievements::save_store(root, &tid, &mut ach_store)?;
    a.refresh_achievements();
    draw(&mut a, "")?;
    click(&mut a, TOOLS_ACHIEVEMENTS)?;
    ensure!(a.page == Page::Achievements);
    a.until = 0.;
    draw(&mut a, "achievements")?;
    click(&mut a, ACH_SET_PROGRESS_TOASTS)?;
    ensure!(store::load_lmb(root)?.achievements.progress_toasts);
    click(&mut a, ACH_SET_PROGRESS_TOASTS)?;
    ensure!(!store::load_lmb(root)?.achievements.progress_toasts);
    draw(&mut a, "")?;
    click(&mut a, NAV)?;
    ensure!(a.page == Page::Home);
    draw(&mut a, "")?;
    click(&mut a, TOP_ACHIEVEMENTS)?;
    ensure!(a.page == Page::Achievements);
    a.crash = Some(preflight::decode_crash(0x887A0005_u32 as i32, root, "nvidia"));
    a.goto(Page::Crash);
    draw(&mut a, "10_crash")?;
    // Native Setup (Larp More Better 0.9's page) in our frame: the hardware check still running.
    a.crash = None;
    a.native_backend = Some(Default::default());
    a.native_setup.begin_check(super::native_setup_backend::checking_badges());
    a.goto(Page::NativeSetup);
    draw(&mut a, "11_native_setup")?;
    a.goto(Page::Home);
    if dropin {
        discover::verify(root)?;
    }
    #[cfg(windows)]
    let renderer = surface.name();
    #[cfg(not(windows))]
    let renderer = "soft";
    let result = format!(
        "PASS renderer={renderer} release={} verified_dropin={dropin} art={} logo={} frames={} presets=high-end,ps5-pro warp=fixed custom_cap=165 VDF={} slots=5 ZIP={} entries={} crash=0x887A0005 renderer_contracts=ok",
        a.version,
        a.slides.now.is_some(),
        a.slides.count(),
        a.seq,
        bytes.len(),
        zip.metadata()?.len(),
        archive.len()
    );
    drop(archive);
    drop(a);
    let location = root.to_owned();
    temp.close()?;
    ensure!(!location.exists());
    Ok(result)
}
pub fn run(source: &Path, out: &Path) -> Result<()> {
    core::clean(out)?;
    fs::create_dir_all(out)?;
    let result = smoke(source, out);
    let msg = match &result {
        Ok(s) => s.clone(),
        Err(e) => format!("FAIL {e:#}"),
    };
    core::atomic(&out.join("smoke.txt"), msg.as_bytes())?;
    // A frame the GPU renderer cannot draw sends the launcher to the CPU one for good: that lag must not come back.
    ensure!(!msg.contains("NoScratch"), "a frame needs a blur the launcher's GPU target cannot do: {msg}");
    let cut = super::paint::CUT.with(|c| c.borrow().join("\n"));
    core::atomic(&out.join("cut.txt"), cut.as_bytes())?;
    println!("{msg}");
    result.map(|_| ())
}
#[cfg_attr(test, test)]
fn renderer_contracts() -> Result<()> {
    use larp_ui::{
        primitives::{PacketError, SLOT_ALL},
        views::{HUD_ALPHA, Scene, SceneState, build},
    };
    use larp_ui_d3d12::{
        constants::ResolveConstants,
        frame::FrameCore,
        ring::{TOTAL_BYTES, signal_after_execute},
    };
    let mut text = TextSystem::new();
    let spec = OutputSpec::new(1920, 1080, 1);
    let mut p = FramePacket::with_capacity();
    build(
        Scene::LauncherGraphics,
        &mut p,
        &mut text,
        spec,
        1,
        &SceneState::default(),
    )
    .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    ensure!(
        p.hits()
            .test(1159., 792., p.stamp(), SLOT_ALL)
            .is_some_and(|h| h.part == Part::StepLeft)
    );
    let mut core = FrameCore::new(spec);
    let mut ring = vec![0; TOTAL_BYTES];
    ensure!(core.begin(&p, 0, u64::MAX, &mut []).is_ok());
    ensure!(
        core.uploaded(p.atlas_generation(), p.atlas_revision() - 1)
            .is_ok()
    );
    ensure!(core.begin(&p, SLOT_ALL, 0, &mut ring) == Ok(None));
    ensure!(
        core.uploaded(p.atlas_generation(), p.atlas_revision())
            .is_ok()
    );
    ensure!(matches!(
        core.begin(&p, SLOT_ALL, 0, &mut ring),
        Ok(Some(_))
    ));
    let mut attempts = 0;
    signal_after_execute(
        || {
            attempts += 1;
            attempts == 2
        },
        || {
            ensure!(core.has_pending());
            Ok::<_, anyhow::Error>(())
        },
        || anyhow::anyhow!("Device lost"),
    )?;
    ensure!(core.commit(1).is_ok() && core.displayed_hits().unwrap().0.stamp() == p.stamp());
    let mut broken = FramePacket::with_capacity();
    broken.reset(spec, 2);
    let mut painter = Painter::new(&mut broken, &mut text);
    painter.begin_slot(SLOT_MIDDLE);
    painter.glass(
        Rect::new(2., 2., 40., 40.),
        vd::GLASS_TINT_SHEET,
        [4.; 4],
        0.,
    );
    ensure!(
        broken
            .push_quad(
                *p.quads()
                    .iter()
                    .find(|q| q.kind() == larp_ui::primitives::Kind::Glass)
                    .context("glass")?
            )
            .is_ok()
    );
    broken.finish();
    ensure!(matches!(
        broken.validate(spec),
        Err(PacketError::GlassOutside { .. })
    ));
    let c = ResolveConstants {
        mode: 0,
        paper_white_nits: 200.,
        origin: [u32::MAX, 1],
        size: [4, 4],
        pad: [0; 2],
    };
    ensure!(!c.fits([[4, 4], [16, 16], [16, 16]]));
    ensure!(
        HUD_ALPHA == 255
            && (vd::TEXT_SECONDARY.relative_luminance() + 0.05)
                / (vd::SURFACE_VOID.relative_luminance() + 0.05)
                >= 4.5
    );
    Ok(())
}
#[test]
fn smoke_exercises_all_destinations() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let out = dir.path().join("frames");
    run(dir.path(), &out)?;
    ensure!(
        out.join("achievements.png").is_file(),
        "Missing achievements.png"
    );
    // Screens, smoke.txt and cut.txt.
    ensure!(fs::read_dir(&out)?.count() >= 27);
    Ok(())
}
#[test]
fn idle_title_fixture() {
    if std::env::var_os("LARP_IDLE_FIXTURE").is_some() {
        std::io::stdin().read_line(&mut String::new()).unwrap();
    }
}

#[test]
fn mods_page_smoke_1280_and_1024_has_zero_covered_hits() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let mut a = fixture(root, None, root.join("art"))?;
    fs::create_dir_all(root.join("bin/scripts"))?;
    fs::create_dir_all(root.join("bin/plugins"))?;
    fs::create_dir_all(root.join("bin/mods/stream"))?;
    fs::write(root.join("bin/scripts/nofilter.luau"), b"print('ok')\n")?;
    fs::write(root.join("bin/mods/stream/custom.ztd"), b"STREAM")?;
    a.goto(Page::Mods);
    for (w, h) in [(1280, 800), (1024, 680)] {
        let spec = OutputSpec::new(w, h, 1);
        a.paint(spec)?;
        a.soft_publish();
        let hits: Vec<_> = a
            .hits
            .iter()
            .filter(|hit| hit.part != Part::Label && hit.slot & a.mask != 0)
            .copied()
            .collect();
        ensure!(!hits.is_empty(), "No hits on Page::Mods at {w}x{h}");
        for hit in hits {
            let cx = hit.rect.x + hit.rect.w * 0.5;
            let cy = hit.rect.y + hit.rect.h * 0.5;
            ensure!(
                hit.clip.contains(cx, cy),
                "Clipped hit {} ({:?}) at {w}x{h}",
                hit.node,
                hit.part
            );
            let got = a.hits.test(cx, cy, a.displayed, a.mask);
            ensure!(
                got.is_some_and(|g| g.node == hit.node && g.part == hit.part),
                "Covered or overlapping hit {} ({:?}) at {w}x{h}: got {:?}",
                hit.node,
                hit.part,
                got
            );
        }
    }
    // Now also verify active VISE state (Master toggle, Trainer Menu toggle, Rollback, Conflicts)
    a.mod_inv.vise = mods::ViseStatus::Active {
        version: "0.8.0".into(),
    };
    a.mod_inv.vise_menu_enabled = Some(true);
    a.mod_inv.vise_rollback_version = Some("0.7.1".into());
    a.mod_inv.conflicts.push(mods::ModConflict {
        id: "mods.vise_mnk_collision".into(),
        kind: mods::ConflictKind::ViseMnkCollision,
        severity: mods::ConflictSeverity::Warning,
        title: "vise-mnk.asi conflicts with LMB KB&M".into(),
        detail: "Disable vise-mnk.asi to avoid double input.".into(),
        fix_label: Some("Disable vise-mnk.asi".into()),
        fix: Some(mods::ConflictFix::DisableViseMnk),
        related_mod_id: None,
    });
    for (w, h) in [(1280, 800), (1024, 680)] {
        let spec = OutputSpec::new(w, h, 1);
        a.paint(spec)?;
        a.soft_publish();
        for hit in a
            .hits
            .iter()
            .filter(|hit| hit.part != Part::Label && hit.slot & a.mask != 0)
        {
            let cx = hit.rect.x + hit.rect.w * 0.5;
            let cy = hit.rect.y + hit.rect.h * 0.5;
            ensure!(
                hit.clip.contains(cx, cy),
                "Clipped hit {} at {w}x{h}",
                hit.node
            );
            let got = a.hits.test(cx, cy, a.displayed, a.mask);
            ensure!(
                got.is_some_and(|g| g.node == hit.node && g.part == hit.part),
                "Covered hit {} ({:?}) at {w}x{h}: got {:?}",
                hit.node,
                hit.part,
                got
            );
        }
    }
    Ok(())
}

#[test]
fn achievements_page_smoke_1280_and_1024_has_zero_covered_hits() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let mut a = fixture(root, None, root.join("art"))?;
    let tid = a.title_id();

    let mut st = achievements::AchievementStore::for_title(&tid);
    st.merge_entry(1, 100, Some(1_797_494_400), false);
    st.merge_entry(2, 100, None, true);
    st.merge_entry(14, 49, None, false);
    st.merge_entry(41, 65, None, false);
    achievements::save_store(root, &tid, &mut st)?;

    // Also add an external achievement DLL so the Auto-yield status badge renders
    fs::create_dir_all(root.join("mods"))?;
    let mut pe = vec![0u8; 0x200];
    pe[0] = b'M';
    pe[1] = b'Z';
    pe[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    pe[0x80..0x84].copy_from_slice(b"PE\0\0");
    pe[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
    pe[0x96..0x98].copy_from_slice(&0x2000u16.to_le_bytes());
    fs::write(root.join("mods/Achievements.dll"), &pe)?;

    a.refresh_mods();
    a.refresh_achievements();
    assert!(achievements::detect_external_achievement_mod(&a.mod_inv).is_some());

    let verify_hits = |app: &mut AppState, w: u32, h: u32, png_path: Option<&Path>| -> Result<()> {
        let spec = OutputSpec::new(w, h, 1);
        app.paint(spec)?;
        app.soft_publish();
        if let Some(out) = png_path {
            let img = app.software();
            ensure!(img.width == w && img.height == h);
            image::RgbaImage::from_raw(img.width, img.height, img.rgba)
                .context("software image")?
                .save(out)?;
        }
        let hits: Vec<_> = app
            .hits
            .iter()
            .filter(|hit| hit.part != Part::Label && hit.slot & app.mask != 0)
            .copied()
            .collect();
        ensure!(!hits.is_empty(), "No hits on {:?} at {w}x{h}", app.page);
        for hit in hits {
            let cx = hit.rect.x + hit.rect.w * 0.5;
            let cy = hit.rect.y + hit.rect.h * 0.5;
            ensure!(
                hit.clip.contains(cx, cy),
                "Clipped hit {} ({:?}) on {:?} at {w}x{h}",
                hit.node,
                hit.part,
                app.page
            );
            let got = app.hits.test(cx, cy, app.displayed, app.mask);
            ensure!(
                got.is_some_and(|g| g.node == hit.node && g.part == hit.part),
                "Covered or overlapping hit {} ({:?}) on {:?} at {w}x{h}: got {:?}",
                hit.node,
                hit.part,
                app.page,
                got
            );
        }
        Ok(())
    };

    // Verify Home Trophy pill & Tools Achievements button at both 1280x800 and 1024x680
    for page in [Page::Home, Page::Tools] {
        a.goto(page);
        for (w, h) in [(1280, 800), (1024, 680)] {
            verify_hits(&mut a, w, h, None)?;
        }
    }

    // Verify Page::Achievements at 1280x800 & 1024x680 (and render achievements.png)
    let png_dir = tempfile::tempdir()?;
    a.goto(Page::Achievements);
    for (w, h) in [(1280, 800), (1024, 680)] {
        let out_png = png_dir.path().join(format!("{w}x{h}_achievements.png"));
        verify_hits(&mut a, w, h, Some(&out_png))?;
        ensure!(out_png.is_file() && fs::metadata(&out_png)?.len() > 1024);
    }

    // Verify scrolled mid-list, revealed secrets, Locked filter, and armed Reset confirm
    a.scroll = 265.;
    a.cfg.achievements.hide_secrets = false;
    a.ach_reset_arm = Some(Instant::now() + Duration::from_secs(5));
    for (w, h) in [(1280, 800), (1024, 680)] {
        verify_hits(&mut a, w, h, None)?;
    }
    a.ach_filter = AchievementFilter::Unlocked;
    a.scroll = 0.;
    for (w, h) in [(1280, 800), (1024, 680)] {
        verify_hits(&mut a, w, h, None)?;
    }
    Ok(())
}

#[test]
fn characters_page_lists_reports_and_deletes_with_two_presses() -> Result<()> {
    use larp_launcher::characters::Report;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let mut a = fixture(root, None, root.join("art"))?;
    let shots = std::env::var_os("LARP_TEST_SHOTS").map(PathBuf::from);
    let shot = |a: &mut AppState, name: &str| -> Result<()> {
        for (w, h) in [(1280, 800), (1024, 680)] {
            a.paint(OutputSpec::new(w, h, 1))?;
            a.soft_publish();
            if let Some(d) = &shots {
                larp_ui::soft::write_png(&a.software(), &d.join(format!("{name}-{w}.png")))?;
            }
            for hit in a.hits.iter().filter(|hit| hit.part != Part::Label && hit.slot & a.mask != 0) {
                let (cx, cy) = (hit.rect.x + hit.rect.w * 0.5, hit.rect.y + hit.rect.h * 0.5);
                let got = a.hits.test(cx, cy, a.displayed, a.mask);
                ensure!(!hit.clip.contains(cx, cy) || got.is_some_and(|g| g.node == hit.node), "covered hit {} at {w}x{h}", hit.node);
            }
        }
        Ok(())
    };
    a.goto(Page::Characters);
    shot(&mut a, "empty")?;
    let (list, files) = (root.join("characters/mine"), root.join("cache/stream/characters"));
    fs::create_dir_all(&list)?;
    fs::create_dir_all(&files)?;
    for i in 0..9 {
        let id = format!("0a0b0c0{i}");
        for level in ["", "+hi", "+lo"].into_iter().filter(|_| i != 3) {
            fs::write(files.join(format!("up_{id}_0{level}.zdd")), vec![0; 900_000])?;
        }
        fs::write(list.join(format!("{id}.ini")), format!("name=Test character {i}{}\npieces=1\n{}", if i == 1 { " with a name that is much too long to fit in the row it stands in, by far" } else { "" }, if i == 4 { "from=Ann\n" } else { "" }))?;
        fs::create_dir_all(root.join("characters"))?;
        fs::write(root.join("characters").join(format!("{id}.vchar")), b"v")?;
    }
    a.refresh_characters();
    ensure!(a.characters.len() == 9);
    a.character_report = Some(Report { file: "my model.blend".into(), problems: vec!["These bones were not found: left lower arm, right hand. Names from Mixamo, Rigify, Unreal and the game itself are known.".into(), "The model is 1.00 m tall. Characters are grown-ups between 1.5 and 2.2 m: scale it and apply the scale (Ctrl+A).".into()], ..Default::default() });
    shot(&mut a, "refused")?;
    // One goes to friends; another player's never does, and pressed again it is none.
    ensure!(a.activate(CHAR_BRING + 4, 1, None).is_err() && a.activate(CHAR_BRING + 3, 1, None).is_err());
    a.activate(CHAR_BRING + 1, 1, None)?;
    a.activate(CHAR_BRING + 1, 1, None)?;
    ensure!(a.multi.prefs.character.is_empty());
    a.activate(CHAR_BRING + 2, 1, None)?;
    ensure!(a.multi.prefs.character == "0a0b0c02");
    a.activate(CHAR_DELETE + 2, 1, None)?;
    ensure!(a.characters.len() == 9, "one press must not delete");
    shot(&mut a, "armed")?;
    // (Drawing can take longer here than the four seconds the second press has.)
    a.character_delete_arm = Some(("0a0b0c02".into(), Instant::now() + Duration::from_secs(60)));
    a.activate(CHAR_DELETE + 2, 1, None)?;
    ensure!(a.multi.prefs.character.is_empty(), "a deleted one is not sent");
    ensure!(a.characters.len() == 8 && !list.join("0a0b0c02.ini").exists() && !files.join("up_0a0b0c02_0.zdd").exists());
    a.character_report = Some(Report { file: "my model.blend".into(), made: Some("My model".into()), notes: vec!["The file has scripts or texts in it. They were not run and are left out.".into()], ..Default::default() });
    a.scroll = 9999.;
    shot(&mut a, "ready")?;
    // A controller: Y uploads, X on a row's button shows that one to friends and stops it again.
    a.mode = InputMode::Gamepad;
    a.focus = CHAR_DELETE + 1;
    let one = a.characters[1].id.clone();
    a.input(Input::Pad(16384))?;
    ensure!(a.multi.prefs.character == one, "X shows the chosen row's character");
    a.input(Input::Pad(16384))?;
    ensure!(a.multi.prefs.character.is_empty(), "X again: none");
    let had = a.blender.replace(larp_launcher::characters::Blender { exe: "blender.exe".into(), python: "python.exe".into(), version: (4, 2) });
    ensure!(a.input(Input::Pad(32768))? == Action::PickCharacter, "Y uploads");
    a.blender = had;
    a.scroll = 0.;
    shot(&mut a, "pad")?;
    a.mode = InputMode::Pointer;
    a.blender = None;
    ensure!(a.activate(CHAR_UPLOAD, 1, None)? == Action::PickCharacter, "the picker opens even before Blender is found");
    Ok(())
}

#[test]
fn nine_tabs_fit_the_top_bar_with_mouse_and_pad() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut a = fixture(dir.path(), None, dir.path().join("art"))?;
    a.goto(Page::Benchmark);
    let shots = std::env::var_os("LARP_TEST_SHOTS").map(PathBuf::from);
    for mode in [InputMode::Pointer, InputMode::Gamepad] {
        a.mode = mode;
        for (w, h) in [(1280, 800), (1024, 680)] {
            a.paint(OutputSpec::new(w, h, 1))?;
            a.soft_publish();
            if let Some(d) = &shots {
                larp_ui::soft::write_png(&a.software(), &d.join(format!("topbar-{mode:?}-{w}.png")))?;
            }
            // Every tab pressable, none over another, all inside the bar's glass.
            let tabs: Vec<_> = a.hits.iter().filter(|h| chrome::TOP.iter().any(|t| t.1 == h.node)).copied().collect();
            ensure!(tabs.len() == chrome::TOP.len(), "{} of {} tabs at {w}x{h}", tabs.len(), chrome::TOP.len());
            for t in &tabs {
                let got = a.hits.test(t.rect.x + t.rect.w * 0.5, t.rect.y + t.rect.h * 0.5, a.displayed, a.mask);
                ensure!(got.is_some_and(|g| g.node == t.node), "tab {} covered at {w}x{h}", t.node);
            }
        }
    }
    Ok(())
}
