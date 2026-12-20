use super::*;
use std::collections::BTreeSet;

const F10_LOCKS: [(&str, &str); 10] = [
    ("LARP_DLSS_PRESET", "m"),
    ("LARP_FG_BACKEND", "streamline"),
    ("LARP_RT_ULTRA", "crisp"),
    ("LARP_HDR", "1"),
    ("LARP_FRAME_WARP", "on"),
    ("LARP_DLSS_NR", "1"),
    ("LARP_MFG_UNLOCKER", "1"),
    ("LARP_CONTROLS", "vodka"),
    ("LARP_PROMPTS", "steam"),
    ("LARP_DS_TRIGGERS", "0"),
];

fn unlocked(vars: &larp_settings::Map<String>) {
    for (key, _) in F10_LOCKS {
        assert!(
            !vars.contains_key(key),
            "normal settings locked F10 via {key}"
        );
    }
}

fn installation(root: &Path) -> Result<()> {
    fs::create_dir_all(root.join("bin"))?;
    fs::write(root.join("bin/version.json"), br#"{"version":"v0.7.0"}"#)?;
    fs::write(root.join("bin/larp.exe"), b"non-executable fixture")?;
    fs::write(root.join("title.exe"), [])?;
    Ok(())
}

fn open(root: &Path) -> Result<AppState> {
    let app = AppState::open(root, root.join("art"), true)?;
    ensure!(app.writable(), "{:?}", app.banner);
    Ok(app)
}

fn configured_app(root: &Path, hw: &discover::Hardware) -> Result<AppState> {
    installation(root)?;
    let mut cfg = LmbConfig::default();
    cfg.meta.setup_done = true;
    fs::write(root.join("lmb.toml"), cfg.serialize())?;
    let mut a = open(root)?;
    a.refresh_display(hw.clone())?;
    assert_eq!(a.page, Page::Home);
    Ok(a)
}

fn visit(a: &mut AppState, id: u32, page: Page) -> Result<()> {
    click(a, id)?;
    assert_eq!(a.page, page);
    frame(a)
}

fn click_part(a: &mut AppState, id: u32, part: Part, fraction: f32) -> Result<()> {
    let r = a
        .hits
        .iter()
        .find(|h| h.node == id && h.part == part)
        .with_context(|| format!("{part:?} missing for hit {id} on {:?}", a.page))?
        .rect;
    let (x, y) = (r.x + r.w * fraction, r.y + r.h * 0.5);
    assert_eq!(
        a.hits
            .test(x, y, a.displayed, a.mask)
            .map(|h| (h.node, h.part)),
        Some((id, part)),
        "covered control on {:?}",
        a.page,
    );
    a.input(Input::Move(x, y))?;
    a.input(Input::Down(x, y))?;
    assert_eq!(a.input(Input::Up(x, y))?, Action::None);
    Ok(())
}

fn enter_value(a: &mut AppState, value: &str) -> Result<()> {
    let length = a
        .typing
        .as_ref()
        .context("text field never opened")?
        .1
        .len();
    for _ in 0..length {
        a.input(Input::Key(8))?;
    }
    for c in value.chars() {
        a.input(Input::Char(c))?;
    }
    a.input(Input::Key(13))?;
    Ok(())
}

fn assert_saved(a: &mut AppState) -> Result<LmbConfig> {
    a.flush()?;
    let disk = saved(a)?;
    assert_eq!(disk, a.cfg);
    Ok(disk)
}

#[derive(Clone, Copy)]
enum ChoiceInput {
    Click(Part),
    Slide(f32),
    Type(&'static str),
    Custom,
}

fn row_choices(a: &AppState, i: usize) -> Vec<(ChoiceInput, String)> {
    let row = ROWS[i];
    match row.kind {
        Kind::Slider { min, max, step, .. } => (min..=max)
            .step_by(step as usize)
            .map(|value| {
                // Stay just inside the endpoint hit rectangles.
                let fraction = ((value - min) as f32 / (max - min) as f32).clamp(0.001, 0.999);
                (ChoiceInput::Slide(fraction), value.to_string())
            })
            .collect(),
        Kind::Text => vec![
            (
                ChoiceInput::Type("ab12cd34, WXYZ9876"),
                "AB12CD34,WXYZ9876".into(),
            ),
            (ChoiceInput::Type(""), String::new()),
        ],
        _ => {
            let domain = a.choices(i);
            let expected_domain: Vec<_> = match row.kind {
                Kind::Monitor => vec!["primary", "1", "2"],
                _ => row.choices().iter().map(|(v, _)| *v).collect(),
            };
            assert_eq!(
                domain.iter().map(|(v, _)| v.as_str()).collect::<Vec<_>>(),
                expected_domain,
            );
            let current = (row.get)(&a.cfg);
            let start = domain
                .iter()
                .position(|(v, _)| *v == current)
                .map_or(0, |at| at + 1);
            let part = if matches!(row.kind, Kind::Toggle) {
                Part::Toggle
            } else {
                Part::StepRight
            };
            let mut choices: Vec<_> = domain
                .iter()
                .cycle()
                .skip(start)
                .take(domain.len())
                .map(|(value, _)| {
                    if value == "custom" {
                        (ChoiceInput::Custom, "173".into())
                    } else {
                        (ChoiceInput::Click(part), value.clone())
                    }
                })
                .collect();
            if matches!(row.kind, Kind::FrameRate) {
                choices.extend(["1", "1000"].map(|value| (ChoiceInput::Custom, value.to_owned())));
            }
            choices
        }
    }
}

fn reveal_control(a: &mut AppState, i: usize) -> Result<()> {
    a.until = 0.;
    a.focus = ROW + i as u32;
    a.reveal = true;
    frame(a)
}

fn try_choice(a: &mut AppState, i: usize, input: ChoiceInput, expected: &str) -> Result<()> {
    let id = ROW + i as u32;
    reveal_control(a, i)?;
    match input {
        ChoiceInput::Click(part) => click_part(a, id, part, 0.5),
        ChoiceInput::Slide(fraction) => click_part(a, id, Part::SliderTrack, fraction),
        ChoiceInput::Type(input) => {
            click_part(a, id, Part::Value, 0.5)?;
            enter_value(a, input)
        }
        ChoiceInput::Custom => {
            let part = if expected == "173" {
                Part::StepRight
            } else {
                Part::StepLeft
            };
            for _ in 0..a.choices(i).len() {
                click_part(a, id, part, 0.5)?;
                if a.typing.is_some() {
                    break;
                }
            }
            enter_value(a, expected)
        }
    }
}

fn exercise_rows(a: &mut AppState, indices: &[usize], host: &frontier::Host) -> Result<usize> {
    let choices: Vec<_> = indices.iter().map(|&i| row_choices(a, i)).collect();
    let mut count = 0;
    // Coalesce independent edits just as the launcher does during rapid input.
    // At each checkpoint the file contains one tested choice from each active row.
    for step in 0..choices.iter().map(Vec::len).max().unwrap_or(0) {
        let batch: Vec<_> = indices
            .iter()
            .zip(&choices)
            .filter_map(|(&i, choices)| {
                choices
                    .get(step)
                    .map(|(input, expected)| (i, *input, expected))
            })
            .collect();
        for &(i, input, expected) in &batch {
            try_choice(a, i, input, expected)
                .with_context(|| format!("{} -> {expected}", ROWS[i].key))?;
        }
        let disk = assert_saved(a)?;
        for &(i, _, expected) in &batch {
            assert_eq!((ROWS[i].get)(&disk), *expected, "{}", ROWS[i].key);
        }
        unlocked(&frontier::v07_env(&a.root, &disk, host)?.0);
        count += batch.len();
    }
    Ok(count)
}

fn enable_conditional_rows(
    a: &mut AppState,
    i: usize,
    value: &str,
    host: &frontier::Host,
) -> Result<()> {
    reveal_control(a, i)?;
    let part = if matches!(ROWS[i].kind, Kind::Toggle) {
        Part::Toggle
    } else {
        Part::StepRight
    };
    for _ in 0..a.choices(i).len() {
        if (ROWS[i].get)(&a.cfg) == value {
            break;
        }
        click_part(a, ROW + i as u32, part, 0.5)?;
    }
    let disk = assert_saved(a)?;
    assert_eq!((ROWS[i].get)(&disk), value);
    unlocked(&frontier::v07_env(&a.root, &disk, host)?.0);
    Ok(())
}

#[test]
fn exhaustive_every_tab_every_row_every_choice_persists_through_lmb_toml() -> Result<()> {
    let start = Instant::now();
    let dir = tempfile::tempdir()?;
    let hw = GPU_PROFILES[3].hardware();
    let host = frontier::Host {
        gpu: hw.clone(),
        ..Default::default()
    };
    let mut a = configured_app(dir.path(), &hw)?;
    frame(&mut a)?;
    visit(&mut a, NAV, Page::Home)?;
    for (index, (name, _, _)) in PRESETS.iter().enumerate() {
        click(&mut a, PRESET + index as u32)?;
        assert_eq!(assert_saved(&mut a)?.meta.profile, *name);
        frame(&mut a)?;
    }
    assert_eq!(click(&mut a, PLAY)?, Action::Play);
    assert!(a.launch.is_none());

    assert_eq!(
        rows::RESOLUTIONS
            .iter()
            .skip(1)
            .map(|(v, _)| *v)
            .collect::<Vec<_>>(),
        frontier::RESOLUTION_WHITELIST,
    );
    let mut visited = BTreeSet::new();
    let mut choices = 0;
    for (nav, page) in [
        (NAV + 1, Page::Graphics),
        (NAV + 2, Page::Display),
        (NAV + 3, Page::Controls),
        (NAV + 4, Page::Tools),
    ] {
        visit(&mut a, nav, page)?;
        if page == Page::Graphics {
            a.focus = ADV_TOGGLE;
            a.reveal = true;
            frame(&mut a)?;
            click(&mut a, ADV_TOGGLE)?;
            assert!(a.advanced);
        }
        if page == Page::Tools {
            visit(&mut a, SHADERS, Page::Shader)?;
            let path = a.root.join("custom-shader-store");
            fs::create_dir(&path)?;
            assert_eq!(click(&mut a, CACHE_PICK)?, Action::PickCache);
            a.choose_cache_dir(path.clone())?;
            assert_eq!(Path::new(&assert_saved(&mut a)?.meta.cache_dir), path);
            frame(&mut a)?;
            click(&mut a, CACHE_RESET)?;
            assert!(assert_saved(&mut a)?.meta.cache_dir.is_empty());
            visit(&mut a, BACK, Page::Tools)?;
            visit(&mut a, SAVES, Page::Saves)?;
            assert_eq!(click(&mut a, SAVE_PICK)?, Action::PickSave);
            visit(&mut a, BACK, Page::Tools)?;
            visit(&mut a, HISTORY, Page::Snapshots)?;
            visit(&mut a, BACK, Page::Tools)?;
            visit(&mut a, OVERLAY_PAGE, Page::Overlay)?;
        }
        let mut independent = Vec::new();
        for (i, row) in ROWS.iter().enumerate() {
            if !a.sections().contains(&row.section) {
                continue;
            }
            assert!(visited.insert(row.key));
            match row.key {
                "upscaler" | "hdr" => {
                    choices += exercise_rows(&mut a, &[i], &host)?;
                    let wanted = if row.key == "upscaler" {
                        "dlss-rr"
                    } else {
                        "on"
                    };
                    enable_conditional_rows(&mut a, i, wanted, &host)?;
                }
                "frame_pacing" | "frame_rate" | "vsync" => {
                    // Pacing edits can change the other two display settings.
                    choices += exercise_rows(&mut a, &[i], &host)?;
                }
                _ => independent.push(i),
            }
        }
        choices += exercise_rows(&mut a, &independent, &host)?;
    }
    assert_eq!(visited.len(), ROWS.len());
    let expected = assert_saved(&mut a)?;
    let mut reopened = open(dir.path())?;
    assert_eq!(reopened.cfg, expected);
    for row in ROWS {
        assert_eq!(
            (row.get)(&reopened.cfg),
            (row.get)(&expected),
            "{}",
            row.key
        );
    }
    unlocked(&frontier::v07_env(&reopened.root, &reopened.cfg, &host)?.0);

    let mut explicit = expected;
    for (key, value) in F10_LOCKS {
        explicit.overrides.insert(key.into(), value.into());
    }
    fs::write(reopened.root.join("lmb.toml"), explicit.serialize())?;
    reopened.activated();
    assert_eq!(reopened.cfg, explicit);
    let (vars, _) = frontier::v07_env(&reopened.root, &reopened.cfg, &host)?;
    for (key, value) in F10_LOCKS {
        assert_eq!(vars[key], value, "explicit override {key}");
    }
    eprintln!(
        "{} setting rows, {choices} UI choices in {:.2?}",
        visited.len(),
        start.elapsed()
    );
    Ok(())
}

struct GpuProfile {
    name: &'static str,
    vendor: u32,
    gib: usize,
    driver: Option<&'static str>,
    display: (u32, u32, u32),
    preset: &'static str,
}

const GPU_PROFILES: [GpuProfile; 7] = [
    GpuProfile {
        name: "GeForce RTX 2060",
        vendor: 0x10de,
        gib: 6,
        driver: Some("617.42"),
        display: (1920, 1080, 60),
        preset: "low-end",
    },
    GpuProfile {
        name: "GeForce RTX 4060 Laptop GPU",
        vendor: 0x10de,
        gib: 8,
        driver: Some("621.47"),
        display: (2560, 1600, 165),
        preset: "series-s",
    },
    GpuProfile {
        name: "GeForce RTX 4070 SUPER",
        vendor: 0x10de,
        gib: 12,
        driver: Some("621.01"),
        display: (2560, 1080, 144),
        preset: "series-x",
    },
    GpuProfile {
        name: "GeForce RTX 5080",
        vendor: 0x10de,
        gib: 16,
        driver: Some("621.47"),
        display: (3440, 1440, 175),
        preset: "ps5-pro",
    },
    GpuProfile {
        name: "GeForce RTX 4090",
        vendor: 0x10de,
        gib: 24,
        driver: Some("621.47"),
        display: (3840, 2160, 120),
        preset: "high-end",
    },
    GpuProfile {
        name: "Radeon RX 7900 XT",
        vendor: 0x1002,
        gib: 16,
        driver: None,
        display: (2560, 1440, 144),
        preset: "ps5-pro",
    },
    GpuProfile {
        name: "Intel Arc B580",
        vendor: 0x8086,
        gib: 12,
        driver: None,
        display: (1920, 1080, 120),
        preset: "series-x",
    },
];

impl GpuProfile {
    fn hardware(&self) -> discover::Hardware {
        let (width, height, refresh) = self.display;
        let hdr = self.gib >= 16;
        let mut monitors = vec![discover::MonitorInfo {
            index: 1,
            device: r"\\.\DISPLAY1".into(),
            name: "Primary".into(),
            width,
            height,
            refresh,
            primary: true,
            hdr_capable: hdr,
        }];
        if self.name == "GeForce RTX 5080" {
            monitors.push(discover::MonitorInfo {
                index: 2,
                device: r"\\.\DISPLAY2".into(),
                name: "Secondary".into(),
                width: 1920,
                height: 1080,
                refresh: 60,
                primary: false,
                hdr_capable: false,
            });
        }
        discover::Hardware {
            vendor: Some(self.vendor),
            gpu: Some(self.name.into()),
            dedicated_mib: Some(self.gib * 1024),
            driver_version: self.driver.map(str::to_owned),
            ram_mib: 32 * 1024,
            monitors,
            ..Default::default()
        }
    }
}

fn is_neural_rendering_guardrail(guard: &frontier::Guardrail) -> bool {
    guard
        .fixes
        .iter()
        .any(|fix| fix.action == frontier::GuardrailFixAction::DisableDlssNr)
}

#[test]
fn neural_rendering_is_offered_on_nvidia_only_and_its_warnings_show() -> Result<()> {
    // On a page that lists the advanced rows it is there on NVIDIA, and nowhere on AMD. Its warnings show on both:
    // a config copied from an NVIDIA PC can be put right.
    fn assert_offered(a: &AppState, nvidia: bool, enabled: bool) {
        let advanced = a.items().contains(&Item::Row(key("rt_gi_ultra")));
        assert_eq!(a.items().contains(&Item::Row(key("dlss_nr"))), nvidia && advanced);
        if nvidia {
            assert_eq!(a.guardrails.iter().any(is_neural_rendering_guardrail), enabled);
            return;
        }
        for item in a.items() {
            if let Item::Row(i) = item {
                let row = ROWS[i];
                assert!(
                    !row.key.starts_with("dlss_nr")
                        && !row.title.contains("DLSS 5")
                        && !row.title.contains("Neural Rendering"),
                    "{} visible on {:?} with Advanced set to {}",
                    row.title,
                    a.page,
                    a.advanced
                );
            }
        }
        assert_eq!(a.guardrails.iter().any(is_neural_rendering_guardrail), enabled);
    }

    for vendor in [0x10de, 0x1002] {
        let gpu = GPU_PROFILES.iter().find(|gpu| gpu.vendor == vendor).unwrap();
        let dir = tempfile::tempdir()?;
        let mut a = configured_app(dir.path(), &gpu.hardware())?;
        for enabled in [false, true] {
            a.goto(Page::Home);
            a.advanced = false;
            a.save_now("Settings updated", |cfg| {
                cfg.graphics.dlss_nr = enabled;
                Ok(())
            })?;
            let runtime_guards = frontier::evaluate_guardrails(&a.root, &a.cfg, &a.hw);
            assert_eq!(
                runtime_guards.iter().any(is_neural_rendering_guardrail),
                enabled
            );
            frame(&mut a)?;
            assert_offered(&a, vendor == 0x10de, enabled);
            for (i, page) in PAGES.into_iter().enumerate().skip(1) {
                visit(&mut a, NAV + i as u32, page)?;
                assert_offered(&a, vendor == 0x10de, enabled);
                if page == Page::Graphics {
                    a.focus = ADV_TOGGLE;
                    a.reveal = true;
                    frame(&mut a)?;
                    click(&mut a, ADV_TOGGLE)?;
                    frame(&mut a)?;
                    assert!(a.advanced);
                    assert!(a.items().contains(&Item::Row(key("rt_gi_ultra"))));
                    assert_offered(&a, vendor == 0x10de, enabled);
                }
            }
        }
    }
    Ok(())
}

#[test]
fn neural_rendering_config_survives_launcher_save_and_reaches_runtime() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    installation(root)?;
    let dll_dir = root.join("bin/dlssnr/fp16");
    fs::create_dir_all(&dll_dir)?;
    fs::write(dll_dir.join("nvngx_dlssnr.dll"), [])?;
    fs::write(
        root.join("lmb.toml"),
        r#"[meta]
setup_done = true

[graphics]
dlss_nr = true
dlss_nr_build = "fp16"
dlss_nr_intensity = 25
dlss_nr_structure = 55
dlss_nr_tone = 35
dlss_nr_skin = 45

[overrides]
LARP_DLSS_NR = "1"
LARP_DLSS_NR_BUILD = "fp16"
LARP_DLSS_NR_INTENSITY = "0.25"
LARP_DLSS_NR_STRUCTURE = "0.55"
LARP_DLSS_NR_TONE = "0.35"
LARP_DLSS_NR_SKIN = "0.45"
"#,
    )?;

    let mut a = open(root)?;
    a.preset(2)?;
    let mut cfg = open(root)?.cfg;
    assert_eq!(cfg.meta.profile, PRESETS[2].0);
    let g = &cfg.graphics;
    assert!(g.dlss_nr);
    assert_eq!(g.dlss_nr_build, "fp16");
    assert_eq!(g.dlss_nr_intensity, 25);
    assert_eq!(g.dlss_nr_structure, 55);
    assert_eq!(g.dlss_nr_tone, 35);
    assert_eq!(g.dlss_nr_skin, 45);

    let host = frontier::Host {
        gpu: GPU_PROFILES[3].hardware(),
        ..Default::default()
    };
    let (vars, _) = frontier::v07_env(root, &cfg, &host)?;
    assert_eq!(Path::new(&vars["LARP_DLSS_NR_PATH"]), dll_dir);
    for (key, value) in [
        ("LARP_DLSS_NR", "1"),
        ("LARP_DLSS_NR_BUILD", "fp16"),
        ("LARP_DLSS_NR_INTENSITY", "0.25"),
        ("LARP_DLSS_NR_STRUCTURE", "0.55"),
        ("LARP_DLSS_NR_TONE", "0.35"),
        ("LARP_DLSS_NR_SKIN", "0.45"),
    ] {
        assert_eq!(vars[key], value);
    }
    cfg.overrides.clear();
    let (vars, _) = frontier::v07_env(root, &cfg, &host)?;
    unlocked(&vars);
    assert_eq!(Path::new(&vars["LARP_DLSS_NR_PATH"]), dll_dir);
    Ok(())
}

const MATRIX_ROWS: [&str; 20] = [
    "resolution",
    "frame_pacing",
    "vsync",
    "hdr",
    "upscaler",
    "frame_generator",
    "frame_generation",
    "streamline",
    "mfg_unlocker",
    "frame_warp",
    "rt_gi_ultra",
    "movies",
    "preset",
    "prompts",
    "xess_fg",
    "hdr_brightness",
    "sharpening",
    "sharpen_mode",
    "pad_first_person",
    "dlss_preset",
];

fn pairwise_cases<const N: usize>(levels: [usize; N]) -> BTreeSet<[usize; N]> {
    // Each column is x + k*y modulo a prime, with y as the final possible column.
    // Any two columns enumerate every residue pair before mapping to real choices.
    const PRIME: usize = 31;
    assert!(N <= PRIME + 1 && levels.iter().all(|&n| (2..=PRIME).contains(&n)));
    let mut cases = BTreeSet::new();
    for x in 0..PRIME {
        for y in 0..PRIME {
            cases.insert(std::array::from_fn(|k| {
                let residue = if k == PRIME { y } else { (x + k * y) % PRIME };
                residue % levels[k]
            }));
        }
    }
    for left in 0..N {
        for right in left + 1..N {
            let pairs: BTreeSet<_> = cases.iter().map(|c| (c[left], c[right])).collect();
            assert_eq!(
                pairs.len(),
                levels[left] * levels[right],
                "axes {left} and {right}"
            );
        }
    }
    assert!(cases.len() >= 200);
    cases
}

fn verify_matrix_case(
    a: &mut AppState,
    cfg: &LmbConfig,
    gpu: &GpuProfile,
    case: usize,
) -> Result<()> {
    use frontier::{GuardrailFixAction, GuardrailSeverity};
    let root = a.root.clone();
    let file = root.join("lmb.toml");
    // Every permutation arrives as an external F10 edit. The varying comment length
    // also distinguishes updates on filesystems with coarse modification times.
    let serialized = cfg.serialize();
    assert_eq!(&LmbConfig::parse(&serialized)?, cfg);
    fs::write(
        &file,
        format!(
            "# {}\n{serialized}",
            " ".repeat(8192 - serialized.len() + case)
        ),
    )?;
    a.activated();
    assert_eq!(&a.cfg, cfg, "F10 focus reload, case {case}");
    assert!(!a.external);
    assert_eq!(
        a.value_label(key("prompts")),
        ROWS[key("prompts")].label(&cfg.controls.prompts)
    );

    let hw = &a.hw;
    let g = &cfg.graphics;
    let host = frontier::Host {
        gpu: hw.clone(),
        ..Default::default()
    };
    let (vars, warnings) = frontier::v07_env(&root, cfg, &host)?;
    unlocked(&vars);
    assert!(!vars.contains_key("LARP_HDR_BRIGHTNESS"));
    assert!(!vars.contains_key("LARP_SHARPEN_MODE"));
    assert!(!vars.contains_key("LARP_PAD_FIRST_PERSON"));
    let title = a.game.as_deref().context("fixture title")?;
    let argv = launch::args_v07(&root, title, cfg)?;
    assert!(
        argv.windows(2)
            .any(|p| p[0] == "--console" && p[1] == cfg.effective_console())
    );
    assert!(
        argv.windows(2)
            .any(|p| p[0] == "--config" && Path::new(&p[1]) == file)
    );
    assert!(!vars.contains_key("LARP_VSYNC"));
    let owned = cfg.owned_addon_ids();
    assert_eq!(
        vars.get("LARP_OWNED").cloned(),
        (!owned.is_empty()).then(|| owned.join(","))
    );
    assert!(!vars.contains_key("LARP_FRAME_PACING") && !vars.contains_key("LARP_FRAME_PACING_FPS"));
    assert_eq!(
        vars.contains_key("LARP_FRAME_RATE"),
        cfg.display.frame_pacing == "auto_vrr"
    );
    if cfg.display.frame_pacing == "auto_vrr" {
        let cap: u32 = vars["LARP_FRAME_RATE"].parse()?;
        assert!((1..gpu.display.2).contains(&cap));
    }
    if g.frame_generator == "skodar" && g.mfg_unlocker == "auto" {
        assert_ne!(vars.get("LARP_MFG_UNLOCKER").map(String::as_str), Some("1"));
        assert_ne!(
            vars.get("LARP_FG_BACKEND").map(String::as_str),
            Some("streamline")
        );
    }

    let findings = frontier::evaluate_guardrails(&root, cfg, hw);
    assert_eq!(a.guardrails, findings);
    let warp = findings.iter().find(|g| g.id == "fg.warp");
    assert_eq!(a.warp_conflict(), warp.is_some());
    assert_eq!(
        warp.is_some(),
        g.frame_warp == "on"
            && (g.frame_generation != "off" || g.xess_fg == "on")
            && !g.frame_warp_with_fg
    );
    if let Some(warp) = warp {
        assert_eq!(warp.severity, GuardrailSeverity::Conflict);
        assert_eq!(warp.fixes.len(), 2);
        for (fix, expected) in warp.fixes.iter().zip([
            GuardrailFixAction::DisableFg,
            GuardrailFixAction::EnableFrameWarpWithFg,
        ]) {
            assert_eq!(fix.action, expected);
            let mut fixed = cfg.clone();
            frontier::apply_guardrail_fix(&mut fixed, &fix.action);
            assert_eq!(fixed.graphics.frame_warp, "on");
            match expected {
                GuardrailFixAction::DisableFg => {
                    assert_eq!(fixed.graphics.frame_generation, "off");
                    assert_eq!(fixed.graphics.xess_fg, "off");
                }
                _ => {
                    assert!(fixed.graphics.frame_warp_with_fg);
                    assert_eq!(fixed.graphics.frame_generation, g.frame_generation);
                }
            }
            let (fixed_vars, fixed_warnings) = frontier::v07_env(&root, &fixed, &host)?;
            unlocked(&fixed_vars);
            assert!(!fixed_warnings.iter().any(|w| w.starts_with("fg.warp:")));
        }
    }
    for (id, expected) in [
        ("vram.rt_gi_ultra", gpu.gib < 12 && g.rt_gi_ultra),
        ("vram.dlss_nr", gpu.gib < 12 && g.dlss_nr),
        (
            "vram.fg_multi",
            gpu.gib < 12 && matches!(g.frame_generation.as_str(), "3x" | "4x" | "5x" | "6x"),
        ),
        ("movies.off", g.movies == "off"),
    ] {
        let warning = findings.iter().find(|f| f.id == id);
        assert_eq!(warning.is_some(), expected, "{id}");
        if let Some(warning) = warning {
            assert_eq!(warning.severity, GuardrailSeverity::Warning);
            assert!(warnings.iter().any(|w| w.starts_with(&format!("{id}:"))));
            if id == "movies.off" {
                assert!(warning.title.contains("in-game TVs"));
            }
        }
    }

    let effective = frontier::effective_resolution(cfg, hw).context("matrix resolution")?;
    if cfg.effective_console() == "series-s" {
        assert!(
            !frontier::is_ultrawide(&effective),
            "{effective} on Series S"
        );
    }
    if cfg.display.resolution == "match_monitor" && gpu.display == (2560, 1600, 165) {
        assert_eq!(effective, "2560x1440");
    }
    assert!(!g.game.contains_key("resolution"));

    for restored in [false, true] {
        let mut next = cfg.clone();
        next.set_frame_pacing("manual");
        next.display.vsync = restored;
        next.set_frame_pacing("auto_vrr");
        assert!(!next.display.vsync && next.display.vsync_before_auto == restored);
        next.apply_profile(&cfg.meta.profile)?;
        assert_eq!(next.display.frame_pacing, "manual");
        assert_eq!(next.display.vsync, restored);
    }

    assert_eq!(PRESETS[a.recommended()].0, gpu.preset);
    let health = preflight::run_health_checks(&root, cfg, hw, None)?;
    let driver = health.checks.iter().find(|c| c.id == "driver.nvidia");
    assert_eq!(
        driver.map(|c| c.severity),
        gpu.driver.map(|v| if v == "617.42" {
            preflight::HealthSeverity::Warning
        } else {
            preflight::HealthSeverity::Ok
        })
    );
    if gpu.vendor != 0x10de {
        for name in NVIDIA_ONLY.into_iter().chain(["mfg_unlocker"]) {
            assert!(
                !a.items().contains(&Item::Row(key(name))),
                "{name} visible on {}",
                gpu.name
            );
        }
        for name in ["upscaler", "frame_generator"] {
            assert!(
                !a.choices(key(name))
                    .iter()
                    .any(|(v, _)| v.starts_with("dlss"))
            );
        }
        assert!(!root.join("bin/streamline/sl.interposer.dll").exists());
        assert!(!vars.contains_key("LARP_STREAMLINE_DIR"));
    }
    Ok(())
}

#[test]
fn pairwise_combinatorial_matrix_across_six_gpu_profiles() -> Result<()> {
    let start = Instant::now();
    let rows = MATRIX_ROWS.map(|name| ROWS[key(name)]);
    let domains = rows.map(|row| match row.kind {
        Kind::Slider { min, max, step, .. } => {
            (min..=max).step_by(step as usize).map(|value| value.to_string()).collect()
        }
        _ => row.choices().iter().map(|(value, _)| value.to_string()).collect::<Vec<_>>(),
    });
    let mut levels = [0; MATRIX_ROWS.len() + 5];
    levels[..5].copy_from_slice(&[GPU_PROFILES.len(), PRESETS.len(), 8, 2, 2]);
    for (level, domain) in levels[5..].iter_mut().zip(&domains) {
        *level = domain.len();
    }
    let cases = pairwise_cases(levels);
    let mut fixtures = Vec::new();
    for gpu in &GPU_PROFILES {
        let dir = tempfile::tempdir()?;
        let mut app = configured_app(dir.path(), &gpu.hardware())?;
        app.goto(Page::Graphics);
        app.advanced = true;
        if gpu.name == "GeForce RTX 4090" {
            fs::create_dir(dir.path().join("bin/mfg"))?;
            fs::write(dir.path().join("bin/mfg/MFGUnlocker.dll"), b"fixture")?;
            fs::write(dir.path().join("bin/winmm.dll"), b"fixture")?;
        }
        fixtures.push((dir, app));
    }
    for (i, case) in cases.iter().enumerate() {
        let [gpu, profile, addons, bypass, dlss_nr, values @ ..] = *case;
        let mut cfg = LmbConfig::default();
        cfg.meta.setup_done = true;
        cfg.meta.cache_dir = fixtures[gpu]
            .1
            .root
            .join("fixture-shader-store")
            .display()
            .to_string();
        cfg.apply_profile(PRESETS[profile].0)?;
        cfg.addons.ultimate_edition = addons & 1 != 0;
        cfg.addons.vice_city_pack = addons & 2 != 0;
        if addons & 4 != 0 {
            cfg.addons.extra_ids = vec!["ABCDEF12".into()];
        }
        cfg.graphics.frame_warp_with_fg = bypass == 1;
        cfg.graphics.dlss_nr = dlss_nr == 1;
        cfg.graphics
            .game
            .insert("resolution".into(), "1920x1080".into());
        for ((row, domain), level) in rows.iter().zip(&domains).zip(values) {
            let expected = &domain[level];
            (row.set)(&mut cfg, expected);
            assert_eq!(&(row.get)(&cfg), expected, "matrix axis {}", row.key);
        }
        verify_matrix_case(&mut fixtures[gpu].1, &cfg, &GPU_PROFILES[gpu], i + 1)
            .with_context(|| format!("case {} on {}: {case:?}", i + 1, GPU_PROFILES[gpu].name))?;
    }
    // Run the normal preflight gate with legacy NVIDIA settings from an external
    // edit and no Streamline DLLs. Linux preflight has no registry side effects.
    #[cfg(not(windows))]
    for (_, a) in fixtures.iter().filter(|(_, a)| !a.nvidia()) {
        let mut cfg = a.cfg.clone();
        cfg.graphics.upscaler = "dlss-rr".into();
        cfg.graphics.frame_generator = "dlss".into();
        cfg.graphics.frame_generation = "3x".into();
        cfg.graphics.streamline = "on".into();
        cfg.graphics.frame_warp = "off".into();
        fs::write(a.root.join("lmb.toml"), cfg.serialize())?;
        launch::preflight(&a.root, &a.hw)?;
    }
    eprintln!(
        "{} pairwise permutations across {} GPU profiles in {:.2?}",
        cases.len(),
        GPU_PROFILES.len(),
        start.elapsed()
    );
    Ok(())
}

#[test]
fn fluxer_preset_switch_never_clobbers_user_display_addons_audio_visuals_or_controls() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    let mut a = configured_app(dir.path(), &GPU_PROFILES[3].hardware())?;
    a.save_now("User preferences", |c| {
        c.display.monitor = "2".into();
        c.graphics.vignette = false;
        c.graphics.depth_of_field = false;
        c.graphics.heatwave = false;
        c.graphics.game.insert("motion_blur".into(), "off".into());
        c.graphics
            .game
            .insert("motion_blur_scale".into(), "0.75".into());
        c.graphics.movies = "intro".into();
        c.addons.ultimate_edition = true;
        c.addons.vice_city_pack = true;
        c.controls.ds_speaker = false;
        c.controls.ds_police_radio = false;
        c.apply_controls_preset("vodka");
        c.controls.prompts = "steam".into();
        c.meta.cache_dir = r"D:\CustomCache".into();
        Ok(())
    })?;
    for (resolution, presets) in [
        ("3440x1440", &[3, 2, 4, 1][..]),
        ("2560x1440", &[0, 1, 2, 3, 4][..]),
    ] {
        a.save_now("User resolution", |c| {
            c.set_resolution(resolution);
            Ok(())
        })?;
        let prefs = saved(&a)?;
        for &preset in presets {
            let before = saved(&a)?;
            frame(&mut a)?;
            click(&mut a, PRESET + preset as u32)?;
            let after = saved(&a)?;
            assert_eq!(after.meta.profile, PRESETS[preset].0);
            assert_eq!(after.display.resolution, resolution);
            let effective = if after.effective_console() == "series-s" && resolution == "3440x1440"
            {
                "2560x1440"
            } else {
                resolution
            };
            assert_eq!(
                frontier::effective_resolution(&after, &a.hw).as_deref(),
                Some(effective)
            );
            assert_eq!(after.display.monitor, prefs.display.monitor);
            assert_eq!(after.meta.cache_dir, prefs.meta.cache_dir);
            assert_eq!(after.controls, prefs.controls);
            assert_eq!(after.addons, prefs.addons);
            assert!(
                !after.graphics.vignette
                    && !after.graphics.depth_of_field
                    && !after.graphics.heatwave
            );
            assert_eq!(after.graphics.game["motion_blur"], "off");
            assert_eq!(after.graphics.game["motion_blur_scale"], "0.75");
            assert_eq!(after.graphics.movies, "intro");
            frame(&mut a)?;
            click(&mut a, UNDO)?;
            assert_eq!(a.cfg, before);
            assert_eq!(saved(&a)?, before);
            frame(&mut a)?;
            click(&mut a, PRESET + preset as u32)?;
        }
    }
    assert_eq!(open(dir.path())?.cfg, a.cfg);
    Ok(())
}

#[test]
fn fluxer_hdr_peak_1300_and_paper_white_persist_unlocked() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let hw = GPU_PROFILES[3].hardware();
    let mut a = configured_app(dir.path(), &hw)?;
    frame(&mut a)?;
    visit(&mut a, NAV + 2, Page::Display)?;
    show(&mut a, "hdr")?;
    if !a.cfg.display.hdr {
        click(&mut a, row_id("hdr"))?;
    }
    show(&mut a, "hdr_tonemap")?;
    for _ in 0..2 {
        click_part(&mut a, row_id("hdr_tonemap"), Part::StepRight, 0.5)?;
        if a.cfg.display.hdr_tonemap == "renodrt" {
            break;
        }
    }
    for (name, nits) in [("hdr_peak_nits", 1300), ("hdr_paper_white", 250)] {
        show(&mut a, name)?;
        let Kind::Slider { min, max, .. } = ROWS[key(name)].kind else {
            panic!("{name} lost its slider");
        };
        click_part(
            &mut a,
            row_id(name),
            Part::SliderTrack,
            (nits - min) as f32 / (max - min) as f32,
        )?;
    }
    let disk = assert_saved(&mut a)?;
    let reopened = open(dir.path())?;
    assert_eq!(reopened.cfg, disk);
    assert!(reopened.cfg.display.hdr);
    assert_eq!(reopened.cfg.display.hdr_peak_nits, 1300);
    assert_eq!(reopened.cfg.display.hdr_paper_white, 250);
    assert_eq!(reopened.cfg.display.hdr_tonemap, "renodrt");
    unlocked(
        &frontier::v07_env(
            &reopened.root,
            &reopened.cfg,
            &frontier::Host {
                gpu: hw,
                ..Default::default()
            },
        )?
        .0,
    );
    Ok(())
}

#[test]
fn fluxer_quoted_paths_and_semicolon_comments_in_env_and_lmb_toml() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    installation(root)?;
    fs::write(
        root.join("env.ini"),
        r#"LARP_CACHE_DIR = "E:\My Cache" ; user comment"#,
    )?;
    let a = open(root)?;
    let migrated = saved(&a)?;
    assert_eq!(migrated.meta.cache_dir, r"E:\My Cache");
    assert!(!migrated.overrides.contains_key("LARP_CACHE_DIR"));
    fs::write(
        root.join("lmb.toml"),
        "[meta]\ncache_dir = \"E:\\My Cache\" ; comment\n",
    )?;
    assert_eq!(open(root)?.cfg.meta.cache_dir, r"E:\My Cache");
    Ok(())
}

#[test]
fn fluxer_dirty_v053_v060_folder_migration_preserves_saves_and_quarantines_shaders() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    installation(root)?;
    let stale_options = [
        ("_console", "x"),
        ("launcher_pacing", "manual"),
        ("dynamic_depth_bias", "on"),
        ("dlc_ultimate_edition", "on"),
        ("launcher_language", "en"),
        ("nv_vsync", "1"),
        ("vibrance", "0.5"),
        ("dark_edges", "off"),
        ("lumasharpen", "on"),
    ];
    let mut options = String::from("[launcher]\nlauncher_setup = 1\n");
    for (key, value) in stale_options {
        options.push_str(&format!("{key} = {value}\n"));
    }
    fs::write(root.join("options.ini"), &options)?;
    let data = root.join("data/7952987A");
    let saves = data.join("saves");
    fs::create_dir_all(&saves)?;
    let save_files: [(&str, &[u8]); 2] = [
        ("slot0.sav", b"\x00\xffslot0\r\n"),
        ("slot1.sav", b"\x01slot1\x00"),
    ];
    for (file, bytes) in save_files {
        fs::write(saves.join(file), bytes)?;
    }
    fs::write(
        data.join("settings.ini"),
        "[picture]\ntree_tessellation_enabled = on\n",
    )?;
    let shaders = root.join("bin/shader-replace");
    fs::create_dir(&shaders)?;
    fs::write(shaders.join("old.dxil"), b"stale shader override")?;

    let mut a = open(root)?;
    let report = a.migration.as_ref().context("migration notice")?;
    assert!(report.migrated && report.tree_tess_carryover);
    assert_eq!(report.dropped_dead_keys, 8); // Launcher pacing migrates to display.frame_pacing.
    let archive = report.archived_dir.as_ref().context("legacy archive")?;
    assert_eq!(fs::read_to_string(archive.join("options.ini"))?, options);
    assert!(!root.join("options.ini").exists());
    let text = fs::read_to_string(root.join("lmb.toml"))?;
    for (key, _) in stale_options {
        assert!(
            !text
                .lines()
                .any(|line| line.starts_with(&format!("{key} ="))),
            "{key} carried over"
        );
    }
    assert_eq!(a.cfg.display.frame_pacing, "manual");
    assert!(a.cfg.graphics.tree_tessellation_enabled);

    let quarantine = a
        .quarantine
        .as_ref()
        .context("shader quarantine notice")?
        .quarantined_to
        .clone();
    assert!(!shaders.exists());
    assert_eq!(
        fs::read(quarantine.join("old.dxil"))?,
        b"stale shader override"
    );
    assert_eq!(a.page, Page::Home);
    frame(&mut a)?;
    click(&mut a, TREE_FIX)?;
    assert!(!saved(&a)?.graphics.tree_tessellation_enabled);
    assert!(
        !a.banners()
            .iter()
            .any(|b| b.buttons.iter().any(|&(id, _)| id == TREE_FIX))
    );
    frame(&mut a)?;
    click(&mut a, QUAR_RESTORE)?;
    assert!(!quarantine.exists() && a.quarantine.is_none());
    assert_eq!(
        fs::read(shaders.join("old.dxil"))?,
        b"stale shader override"
    );
    for (file, bytes) in save_files {
        assert_eq!(fs::read(saves.join(file))?, bytes);
    }
    Ok(())
}
