use larp_settings::lmb_config::LmbConfig;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Section {
    Core,
    Visuals,
    Advanced,
    Display,
    Hdr,
    Controls,
    DualSense,
    Overlay,
}

impl Section {
    pub(crate) fn title(self) -> &'static str {
        match self {
            Section::Core => "Core",
            Section::Visuals => "Visuals & Add-ons",
            Section::Advanced => "Advanced & Experimental",
            Section::Display => "Display",
            Section::Hdr => "HDR",
            Section::Controls => "Controls",
            Section::DualSense => "DualSense",
            Section::Overlay => "In-Game Overlay & UI",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Kind {
    Choice(&'static [(&'static str, &'static str)]),
    Toggle,
    Slider {
        min: i32,
        max: i32,
        step: i32,
        unit: &'static str,
    },
    Monitor,
    FrameRate,
    Text,
}

#[derive(Clone, Copy)]
pub(crate) struct Row {
    pub key: &'static str,
    pub title: &'static str,
    pub help: &'static str,
    pub section: Section,
    pub kind: Kind,
    pub get: fn(&LmbConfig) -> String,
    pub set: fn(&mut LmbConfig, &str),
}

fn flag(v: bool) -> String {
    if v { "on" } else { "off" }.into()
}

fn on(v: &str) -> bool {
    v == "on"
}

fn num<T: std::str::FromStr + Default>(v: &str) -> T {
    v.trim().parse().unwrap_or_default()
}

pub(crate) const FRAME_RATES: &[(&str, &str)] = &[
    ("0", "Uncapped"),
    ("30", "30 fps"),
    ("40", "40 fps"),
    ("60", "60 fps"),
    ("120", "120 fps"),
    ("144", "144 fps"),
    ("165", "165 fps"),
    ("240", "240 fps"),
    ("custom", "Custom…"),
];

pub(crate) const RESOLUTIONS: &[(&str, &str)] = &[
    ("match_monitor", "Match monitor"),
    ("1280x720", "1280×720"),
    ("1664x936", "1664×936"),
    ("1920x1080", "1920×1080"),
    ("2560x1080", "2560×1080"),
    ("2560x1440", "2560×1440"),
    ("3440x1440", "3440×1440"),
    ("3840x1600", "3840×1600"),
    ("3840x2160", "3840×2160"),
    ("5120x1440", "5120×1440"),
    ("5120x2160", "5120×2160"),
];

const MOTION_BLUR: &[(&str, &str)] = &[
    ("off", "Off"),
    ("0.25", "25%"),
    ("0.5", "50%"),
    ("0.75", "75%"),
    ("1", "100%"),
    ("1.5", "150%"),
    ("2", "200%"),
];

fn motion_blur(c: &LmbConfig) -> String {
    let game = &c.graphics.game;
    if game
        .get("motion_blur")
        .is_some_and(|v| v.eq_ignore_ascii_case("off"))
    {
        return "off".into();
    }
    let Some(raw) = game.get("motion_blur_scale").map(|v| v.trim()) else {
        return "1".into();
    };
    let Ok(scale) = raw.parse::<f32>() else {
        return "1".into();
    };
    MOTION_BLUR
        .iter()
        .find(|(v, _)| v.parse::<f32>().is_ok_and(|step| (step - scale).abs() < 0.001))
        .map_or_else(|| raw.to_string(), |(v, _)| (*v).to_string())
}

const AUTO_ON_OFF: &[(&str, &str)] = &[("auto", "Auto"), ("on", "On"), ("off", "Off")];

pub(crate) const ROWS: &[Row] = &[
    Row {
        key: "upscaler",
        title: "Upscaler",
        help: "Renders a smaller picture and scales it up to raise frame rate. DLSS options need an NVIDIA RTX card.",
        section: Section::Core,
        kind: Kind::Choice(&[
            ("off", "Off"),
            ("dlss", "DLSS"),
            ("dlss-rr", "DLSS RR"),
            ("fsr", "FSR"),
            ("xess", "XeSS"),
            ("dittosr", "DittoSR"),
        ]),
        get: |c| c.graphics.upscaler.clone(),
        set: |c, v| c.graphics.upscaler = v.into(),
    },
    Row {
        key: "upscaler_mode",
        title: "Upscaling quality",
        help: "Quality looks sharper. Performance draws fewer pixels for more speed.",
        section: Section::Core,
        kind: Kind::Choice(&[
            ("ultra-perf", "Ultra Performance"),
            ("perf", "Performance"),
            ("balanced", "Balanced"),
            ("quality", "Quality"),
            ("ultra-quality", "Ultra Quality"),
            ("native", "Native"),
        ]),
        get: |c| c.graphics.upscaler_mode.clone(),
        set: |c, v| c.graphics.upscaler_mode = v.into(),
    },
    Row {
        key: "rr_mode",
        title: "Ray Reconstruction quality",
        help: "Controls Ray Reconstruction detail. Balanced avoids shimmer and flicker on most GPUs.",
        section: Section::Advanced,
        kind: Kind::Choice(&[
            ("perf", "Performance"),
            ("balanced", "Balanced"),
            ("quality", "Quality"),
            ("default", "Default"),
        ]),
        get: |c| c.graphics.rr_mode.clone(),
        set: |c, v| c.graphics.rr_mode = v.into(),
    },
    Row {
        key: "frame_generator",
        title: "Frame gen technology",
        help: "Chooses which technology draws extra frames. Switching to or from Skodar applies on the next start.",
        section: Section::Advanced,
        kind: Kind::Choice(&[
            ("off", "Off"),
            ("dlss", "DLSS"),
            ("skodar", "Skodar"),
            ("xess", "XeSS"),
            ("fsr", "FSR"),
        ]),
        get: |c| c.graphics.frame_generator.clone(),
        set: |c, v| c.graphics.frame_generator = v.into(),
    },
    Row {
        key: "frame_generation",
        title: "Frame generation",
        help: "Adds extra frames for smoother motion. Higher multipliers can add input delay.",
        section: Section::Core,
        kind: Kind::Choice(&[
            ("off", "Off"),
            ("2x", "2×"),
            ("3x", "3×"),
            ("4x", "4×"),
            ("5x", "5×"),
            ("6x", "6×"),
        ]),
        get: |c| c.graphics.frame_generation.clone(),
        set: |c, v| c.graphics.frame_generation = v.into(),
    },
    Row {
        key: "reflex",
        title: "NVIDIA Reflex",
        help: "Reduces input delay. Boost keeps GPU clocks high and can use more power.",
        section: Section::Advanced,
        kind: Kind::Choice(&[("off", "Off"), ("on", "On"), ("boost", "Boost")]),
        get: |c| c.graphics.reflex.clone(),
        set: |c, v| c.graphics.reflex = v.into(),
    },
    Row {
        key: "sharpening",
        title: "Sharpening",
        help: "Makes the upscaled picture look sharper. Higher strength may make edges look harsh.",
        section: Section::Visuals,
        kind: Kind::Choice(&[
            ("off", "Off"),
            ("0.1", "0.1"),
            ("0.2", "0.2"),
            ("0.3", "0.3"),
            ("0.4", "0.4"),
            ("0.5", "0.5"),
            ("0.6", "0.6"),
            ("0.7", "0.7"),
            ("0.8", "0.8"),
            ("0.9", "0.9"),
            ("1", "1.0"),
        ]),
        get: |c| {
            c.graphics
                .game
                .get("upscaler_sharpening")
                .cloned()
                .unwrap_or_else(|| "off".into())
        },
        set: |c, v| {
            c.graphics.game.insert("upscaler_sharpening".into(), v.into());
        },
    },
    Row {
        key: "sharpen_mode",
        title: "Sharpening mode",
        help: "Chooses the sharpening filter for DLSS.",
        section: Section::Visuals,
        kind: Kind::Choice(&[("nis", "NVIDIA NIS"), ("cas", "FidelityFX CAS")]),
        get: |c| c.graphics.sharpen_mode.clone(),
        set: |c, v| c.graphics.sharpen_mode = v.into(),
    },
    Row {
        key: "depth_of_field",
        title: "Depth of field",
        help: "Blurs distant or out-of-focus objects in cutscenes and aiming.",
        section: Section::Visuals,
        kind: Kind::Toggle,
        get: |c| flag(c.graphics.depth_of_field),
        set: |c, v| c.graphics.depth_of_field = on(v),
    },
    Row {
        key: "vignette",
        title: "Vignette (dark edges)",
        help: "Darkens the corners of the screen. Turn off for a brighter, even picture.",
        section: Section::Visuals,
        kind: Kind::Toggle,
        get: |c| flag(c.graphics.vignette),
        set: |c, v| c.graphics.vignette = on(v),
    },
    Row {
        key: "heatwave",
        title: "Heat haze / heatwave",
        help: "Turn off to remove the shimmering haze above hot surfaces.",
        section: Section::Visuals,
        kind: Kind::Toggle,
        get: |c| flag(c.graphics.heatwave),
        set: |c, v| c.graphics.heatwave = on(v),
    },
    Row {
        key: "motion_blur",
        title: "Motion blur",
        help: "Blurs the picture during fast camera and car movement. Lower it or turn it off for a sharper image in motion.",
        section: Section::Visuals,
        kind: Kind::Choice(MOTION_BLUR),
        get: motion_blur,
        set: |c, v| {
            let enabled = v != "off";
            c.graphics
                .game
                .insert("motion_blur".into(), flag(enabled));
            if enabled {
                c.graphics
                    .game
                    .insert("motion_blur_scale".into(), v.into());
            }
        },
    },
    Row {
        key: "view_distance",
        title: "View distance",
        help: "Draws detailed objects farther away. Higher values cost CPU and GPU time.",
        section: Section::Visuals,
        kind: Kind::Choice(&[
            ("0.75", "75%"),
            ("1.00", "100%"),
            ("1.25", "125%"),
            ("1.50", "150%"),
        ]),
        get: |c| c.graphics.view_distance.clone(),
        set: |c, v| c.graphics.view_distance = v.into(),
    },
    Row {
        key: "movies",
        title: "Startup movies",
        help: "Skip intro keeps in-game TVs working. Disable all also turns off TVs in the world.",
        section: Section::Visuals,
        kind: Kind::Choice(&[
            ("intro", "Skip intro (keeps TVs)"),
            ("all", "Play all"),
            ("off", "Disable all (breaks TVs)"),
        ]),
        get: |c| c.graphics.movies.clone(),
        set: |c, v| c.graphics.movies = v.into(),
    },
    Row {
        key: "ultimate_edition",
        title: "Ultimate Edition",
        help: "Turn on if you own the Ultimate Edition so its content unlocks in game.",
        section: Section::Visuals,
        kind: Kind::Toggle,
        get: |c| flag(c.addons.ultimate_edition),
        set: |c, v| c.addons.ultimate_edition = on(v),
    },
    Row {
        key: "vice_city_pack",
        title: "Vice City Pack",
        help: "Turn on if you own the Vice City Pack so its content unlocks in game.",
        section: Section::Visuals,
        kind: Kind::Toggle,
        get: |c| flag(c.addons.vice_city_pack),
        set: |c, v| c.addons.vice_city_pack = on(v),
    },
    Row {
        key: "extra_ids",
        title: "Other add-on IDs",
        help: "Store IDs of other add-ons you own, separated by commas. Saved when you press Enter or leave the field.",
        section: Section::Visuals,
        kind: Kind::Text,
        get: |c| c.addons.extra_ids.join(","),
        set: |c, v| {
            c.addons.extra_ids = v
                .split(',')
                .map(|s| s.trim().to_ascii_uppercase())
                .filter(|s| !s.is_empty())
                .collect()
        },
    },
    Row {
        key: "dlss_preset",
        title: "DLSS model preset",
        help: "Auto selects a DLSS model based on upscaling quality.",
        section: Section::Advanced,
        kind: Kind::Choice(&[("default", "Auto"), ("k", "K"), ("m", "M"), ("l", "L")]),
        get: |c| match c.graphics.dlss_preset.as_str() {
            "" | "auto" | "0" => "default".into(),
            preset => preset.into(),
        },
        set: |c, v| c.graphics.dlss_preset = v.into(),
    },
    Row {
        key: "rt_ultra",
        title: "Ray tracing quality",
        help: "Tunes how reflections and lighting are cleaned up. Default (stock) keeps the game's tuning.",
        section: Section::Advanced,
        kind: Kind::Choice(&[
            ("off", "Default (stock)"),
            ("auto", "Auto"),
            ("crisp", "Crisp"),
            ("max", "Max"),
            ("raw", "Raw"),
            ("rr", "DLSS RR"),
        ]),
        get: |c| c.graphics.rt_ultra.clone(),
        set: |c, v| c.graphics.rt_ultra = v.into(),
    },
    Row {
        key: "rt_gi_ultra",
        title: "Ultra ray-traced GI",
        help: "Unclamps Global Illumination Ultra for less boiling. Uses more VRAM and may add outdoor haze.",
        section: Section::Advanced,
        kind: Kind::Toggle,
        get: |c| flag(c.graphics.rt_gi_ultra),
        set: |c, v| c.graphics.rt_gi_ultra = on(v),
    },
    Row {
        key: "dlss_nr",
        title: "DLSS 5 Neural Rendering (Exp.)",
        help: "Experimental, any RTX card. Relights the picture. Needs DLSS and driver 610.88 or newer. Its file (184 MB) is downloaded by itself. Costs many frames.",
        section: Section::Advanced,
        kind: Kind::Toggle,
        get: |c| flag(c.graphics.dlss_nr),
        set: |c, v| c.graphics.dlss_nr = on(v),
    },
    Row {
        key: "dlss_nr_intensity",
        title: "DLSS 5 strength",
        help: "How much of the DLSS 5 relighting is mixed in, when it is on.",
        section: Section::Advanced,
        kind: Kind::Slider {
            min: 0,
            max: 100,
            step: 5,
            unit: "%",
        },
        get: |c| c.graphics.dlss_nr_intensity.to_string(),
        set: |c, v| c.graphics.dlss_nr_intensity = num(v),
    },
    Row {
        key: "dlss_nr_scale",
        title: "DLSS 5 working size",
        help: "RTX 20 to 40: how large DLSS 5 works. Smaller costs less; the picture keeps its own detail. Auto: 50% under 12 GB.",
        section: Section::Advanced,
        kind: Kind::Choice(&[("auto", "Auto"), ("100", "100%"), ("75", "75%"), ("50", "50%"), ("25", "25%")]),
        get: |c| c.graphics.dlss_nr_scale.clone(),
        set: |c, v| c.graphics.dlss_nr_scale = v.into(),
    },
    Row {
        key: "frame_warp",
        title: "Reflex 2 Frame Warp (Exp.)",
        help: "Experimental. Warps the view with late input. Normally needs frame generation off.",
        section: Section::Advanced,
        kind: Kind::Choice(&[("off", "Off"), ("on", "On")]),
        get: |c| c.graphics.frame_warp.clone(),
        set: |c, v| c.graphics.frame_warp = v.into(),
    },
    Row {
        key: "streamline",
        title: "Frame gen backend",
        help: "Chooses the frame generation backend on the next start. Skodar and Frame Warp take priority over NVIDIA Streamline.",
        section: Section::Advanced,
        kind: Kind::Choice(&[("off", "Auto (Skodar)"), ("on", "NVIDIA Streamline")]),
        get: |c| c.graphics.streamline.clone(),
        set: |c, v| c.graphics.streamline = v.into(),
    },
    Row {
        key: "mfg_unlocker",
        title: "MFG Unlocker",
        help: "Lets RTX 20, 30 and 40 cards use 3× and higher. Auto keeps it off with Skodar and Frame Warp.",
        section: Section::Advanced,
        kind: Kind::Choice(AUTO_ON_OFF),
        get: |c| c.graphics.mfg_unlocker.clone(),
        set: |c, v| c.graphics.mfg_unlocker = v.into(),
    },
    Row {
        key: "xess_fg",
        title: "XeSS frame generation",
        help: "Auto turns it on when the frame generator is XeSS. 3× and 4× need Intel Arc.",
        section: Section::Advanced,
        kind: Kind::Choice(AUTO_ON_OFF),
        get: |c| c.graphics.xess_fg.clone(),
        set: |c, v| c.graphics.xess_fg = v.into(),
    },
    Row {
        key: "low_memory",
        title: "Memory mode",
        help: "Auto trims memory only when needed. On saves 0.5 to 1 GB of RAM for 16 GB PCs; may add slight pop-in.",
        section: Section::Advanced,
        kind: Kind::Choice(AUTO_ON_OFF),
        get: |c| c.graphics.low_memory.clone(),
        set: |c, v| c.graphics.low_memory = v.into(),
    },
    Row {
        key: "prewarm_tier",
        title: "Shader prewarm",
        help: "Full prepares every shader before play for the smoothest game. Fast starts sooner.",
        section: Section::Advanced,
        kind: Kind::Choice(&[("full", "Full"), ("fast", "Fast"), ("off", "Off")]),
        get: |c| c.graphics.prewarm_tier.clone(),
        set: |c, v| c.graphics.prewarm_tier = v.into(),
    },
    Row {
        key: "vram_limit",
        title: "VRAM cap",
        help: "Limits how much video memory the game may use, as a share of your card's total.",
        section: Section::Advanced,
        kind: Kind::Choice(&[
            ("off", "Off"),
            ("80", "80%"),
            ("85", "85%"),
            ("90", "90%"),
            ("95", "95%"),
        ]),
        get: |c| c.graphics.vram_limit.clone(),
        set: |c, v| c.graphics.vram_limit = v.into(),
    },
    Row {
        key: "shader_replace",
        title: "Shader replacements",
        help: "Auto uses bundled replacement shaders that match this release.",
        section: Section::Advanced,
        kind: Kind::Choice(AUTO_ON_OFF),
        get: |c| c.graphics.shader_replace.clone(),
        set: |c, v| c.graphics.shader_replace = v.into(),
    },
    Row {
        key: "ui_half",
        title: "HUD / UI resolution",
        help: "Half uses less video memory but can make text and menus softer.",
        section: Section::Advanced,
        kind: Kind::Choice(&[("default", "Default"), ("half", "Half"), ("off", "Full")]),
        get: |c| c.graphics.ui_half.clone(),
        set: |c, v| c.graphics.ui_half = v.into(),
    },
    Row {
        key: "monitor",
        title: "Monitor",
        help: "Chooses which screen shows the game.",
        section: Section::Display,
        kind: Kind::Monitor,
        get: |c| c.display.monitor.clone(),
        set: |c, v| c.display.monitor = v.into(),
    },
    Row {
        key: "resolution",
        title: "Resolution",
        help: "Match monitor uses your screen's size, clamped to a 16:9 mode the game supports.",
        section: Section::Display,
        kind: Kind::Choice(RESOLUTIONS),
        get: |c| c.display.resolution.clone(),
        set: |c, v| c.set_resolution(v),
    },
    Row {
        key: "window_mode",
        title: "Window mode",
        help: "Borderless fills the screen without a mode switch. Fullscreen takes exclusive control.",
        section: Section::Display,
        kind: Kind::Choice(&[
            ("borderless", "Borderless"),
            ("fullscreen", "Fullscreen"),
            ("windowed", "Windowed"),
        ]),
        get: |c| c.display.window_mode.clone(),
        set: |c, v| c.display.window_mode = v.into(),
    },
    Row {
        key: "frame_pacing",
        title: "Frame pacing",
        help: "Auto VRR caps just under your refresh rate for variable refresh screens and turns VSync off.",
        section: Section::Display,
        kind: Kind::Choice(&[("manual", "Manual"), ("auto_vrr", "Auto VRR")]),
        get: |c| c.display.frame_pacing.clone(),
        set: |c, v| c.set_frame_pacing(v),
    },
    Row {
        key: "frame_rate",
        title: "Frame rate cap",
        help: "Limits frames per second. A lower cap reduces heat and power use.",
        section: Section::Display,
        kind: Kind::FrameRate,
        get: |c| c.display.frame_rate.to_string(),
        set: |c, v| c.display.frame_rate = num(v),
    },
    Row {
        key: "vsync",
        title: "VSync",
        help: "Prevents horizontal tears in motion. It can add input delay.",
        section: Section::Display,
        kind: Kind::Toggle,
        get: |c| flag(c.display.vsync),
        set: |c, v| c.display.vsync = on(v),
    },
    Row {
        key: "no_tearing",
        title: "Disable tearing",
        help: "Stops the screen showing parts of two frames at once.",
        section: Section::Display,
        kind: Kind::Toggle,
        get: |c| flag(c.display.no_tearing),
        set: |c, v| c.display.no_tearing = on(v),
    },
    Row {
        key: "background_fps",
        title: "Background FPS",
        help: "Frame limit while the game is not in focus. Unlimited keeps full speed.",
        section: Section::Display,
        kind: Kind::Choice(&[
            ("0", "Unlimited"),
            ("15", "15 fps"),
            ("30", "30 fps"),
            ("60", "60 fps"),
        ]),
        get: |c| c.display.background_fps.to_string(),
        set: |c, v| c.display.background_fps = num(v),
    },
    Row {
        key: "hdr",
        title: "High dynamic range",
        help: "Shows brighter highlights and more color on HDR screens.",
        section: Section::Hdr,
        kind: Kind::Toggle,
        get: |c| flag(c.display.hdr),
        set: |c, v| c.display.hdr = on(v),
    },
    Row {
        key: "hdr_auto",
        title: "Auto HDR",
        help: "Reads peak brightness from Windows when available.",
        section: Section::Hdr,
        kind: Kind::Toggle,
        get: |c| flag(c.display.hdr_auto),
        set: |c, v| c.display.hdr_auto = on(v),
    },
    Row {
        key: "hdr_tonemap",
        title: "HDR tone mapping",
        help: "RenoDRT keeps highlight color; Game uses the original curve.",
        section: Section::Hdr,
        kind: Kind::Choice(&[("renodrt", "RenoDRT"), ("game", "Game")]),
        get: |c| c.display.hdr_tonemap.clone(),
        set: |c, v| c.display.hdr_tonemap = v.into(),
    },
    Row {
        key: "hdr_peak_nits",
        title: "Peak brightness",
        help: "Set to your screen's peak brightness.",
        section: Section::Hdr,
        kind: Kind::Slider {
            min: 400,
            max: 4000,
            step: 100,
            unit: " nits",
        },
        get: |c| c.display.hdr_peak_nits.to_string(),
        set: |c, v| c.display.hdr_peak_nits = num(v),
    },
    Row {
        key: "hdr_paper_white",
        title: "Paper white",
        help: "Adjusts how bright menus and on-screen details look with HDR on.",
        section: Section::Hdr,
        kind: Kind::Slider {
            min: 80,
            max: 600,
            step: 10,
            unit: " nits",
        },
        get: |c| c.display.hdr_paper_white.to_string(),
        set: |c, v| c.display.hdr_paper_white = num(v),
    },
    Row {
        key: "hdr_brightness",
        title: "HDR brightness",
        help: "Adjusts HDR picture brightness without changing peak brightness.",
        section: Section::Hdr,
        kind: Kind::Slider {
            min: 50,
            max: 200,
            step: 5,
            unit: "%",
        },
        get: |c| ((c.display.hdr_brightness * 100.0).round() as i32).to_string(),
        set: |c, v| c.display.set_hdr_brightness(num::<i32>(v) as f32 / 100.0),
    },
    Row {
        key: "prompts",
        title: "Button prompts",
        help: "Shows button hints for your controller or keyboard.",
        section: Section::Controls,
        kind: Kind::Choice(&[
            ("auto", "Auto"),
            ("xbox", "Xbox"),
            ("playstation", "PlayStation"),
            ("steam", "Steam"),
            ("keys", "Keyboard"),
        ]),
        get: |c| c.controls.prompts.clone(),
        set: |c, v| c.controls.prompts = v.into(),
    },
    Row {
        key: "preset",
        title: "Keyboard & mouse preset",
        help: "Vodka puts Enter Car on F and Interact on E, with a Shift walk and sprint toggle.",
        section: Section::Controls,
        kind: Kind::Choice(&[
            ("default", "Default"),
            ("vodka", "Vodka (F = Enter Car)"),
            ("classic", "Classic"),
        ]),
        get: |c| c.controls.preset.clone(),
        set: |c, v| c.apply_controls_preset(v),
    },
    Row {
        key: "kbm_enabled",
        title: "Mouse & keyboard",
        help: "Lets you play with a mouse and keyboard.",
        section: Section::Controls,
        kind: Kind::Toggle,
        get: |c| flag(c.controls.kbm_enabled),
        set: |c, v| c.controls.kbm_enabled = on(v),
    },
    Row {
        key: "keyboard_driving",
        title: "Keyboard driving",
        help: "Steer vehicles with the keyboard.",
        section: Section::Controls,
        kind: Kind::Toggle,
        get: |c| flag(c.controls.keyboard_driving),
        set: |c, v| c.controls.keyboard_driving = on(v),
    },
    Row {
        key: "mixed_input",
        title: "Mixed input",
        help: "Switch between controller and keyboard without restarting.",
        section: Section::Controls,
        kind: Kind::Toggle,
        get: |c| flag(c.controls.mixed_input),
        set: |c, v| c.controls.mixed_input = on(v),
    },
    Row {
        key: "first_person",
        title: "First-person mode",
        help: "Plays in the first-person camera. F7 also toggles it in game.",
        section: Section::Controls,
        kind: Kind::Toggle,
        get: |c| flag(c.controls.first_person),
        set: |c, v| c.controls.first_person = on(v),
    },
    Row {
        key: "pad_first_person",
        title: "First-Person shortcut",
        help: "Toggles first person from the controller during gameplay.",
        section: Section::Controls,
        kind: Kind::Choice(&[
            ("off", "Off"),
            ("stick_clicks", "L3 + R3"),
            ("steam_grip", "Steam Right Grip"),
        ]),
        get: |c| c.controls.pad_first_person.clone(),
        set: |c, v| c.controls.pad_first_person = v.into(),
    },
    Row {
        key: "ds_haptics",
        title: "Haptics",
        help: "Lets you feel in-game effects through a DualSense controller.",
        section: Section::DualSense,
        kind: Kind::Toggle,
        get: |c| flag(c.controls.ds_haptics),
        set: |c, v| c.controls.ds_haptics = on(v),
    },
    Row {
        key: "ds_haptics_gain",
        title: "Haptics gain",
        help: "Makes haptic effects stronger or softer.",
        section: Section::DualSense,
        kind: Kind::Slider {
            min: -12,
            max: 12,
            step: 1,
            unit: " dB",
        },
        get: |c| c.controls.ds_haptics_gain.to_string(),
        set: |c, v| c.controls.ds_haptics_gain = num(v),
    },
    Row {
        key: "ds_triggers",
        title: "Adaptive triggers",
        help: "Adds resistance to the L2 and R2 triggers.",
        section: Section::DualSense,
        kind: Kind::Toggle,
        get: |c| flag(c.controls.ds_triggers),
        set: |c, v| c.controls.ds_triggers = on(v),
    },
    Row {
        key: "ds_trigger_strength",
        title: "Trigger strength",
        help: "How firm the adaptive triggers feel.",
        section: Section::DualSense,
        kind: Kind::Slider {
            min: 0,
            max: 100,
            step: 5,
            unit: "%",
        },
        get: |c| c.controls.ds_trigger_strength.to_string(),
        set: |c, v| c.controls.ds_trigger_strength = num(v),
    },
    Row {
        key: "ds_trigger_rumble",
        title: "Trigger rumble",
        help: "Vibrates the triggers with weapon fire and engines.",
        section: Section::DualSense,
        kind: Kind::Toggle,
        get: |c| flag(c.controls.ds_trigger_rumble),
        set: |c, v| c.controls.ds_trigger_rumble = on(v),
    },
    Row {
        key: "ds_speaker",
        title: "Controller speaker",
        help: "Plays phone calls and effects through the controller speaker.",
        section: Section::DualSense,
        kind: Kind::Toggle,
        get: |c| flag(c.controls.ds_speaker),
        set: |c, v| c.controls.ds_speaker = on(v),
    },
    Row {
        key: "ds_speaker_gain",
        title: "Speaker gain",
        help: "Makes the controller speaker louder or quieter.",
        section: Section::DualSense,
        kind: Kind::Slider {
            min: -12,
            max: 12,
            step: 1,
            unit: " dB",
        },
        get: |c| c.controls.ds_speaker_gain.to_string(),
        set: |c, v| c.controls.ds_speaker_gain = num(v),
    },
    Row {
        key: "ds_police_radio",
        title: "Police radio",
        help: "Plays police scanner chatter through the controller speaker.",
        section: Section::DualSense,
        kind: Kind::Toggle,
        get: |c| flag(c.controls.ds_police_radio),
        set: |c, v| c.controls.ds_police_radio = on(v),
    },
    Row {
        key: "ds_lightbar",
        title: "Lightbar",
        help: "Lights the controller to match the game.",
        section: Section::DualSense,
        kind: Kind::Toggle,
        get: |c| flag(c.controls.ds_lightbar),
        set: |c, v| c.controls.ds_lightbar = on(v),
    },
    Row {
        key: "ds_touchpad_map",
        title: "DualSense touchpad map",
        help: "Swipe to pan and pinch to zoom on the map with the touchpad.",
        section: Section::DualSense,
        kind: Kind::Toggle,
        get: |c| flag(c.controls.ds_touchpad_map),
        set: |c, v| c.controls.ds_touchpad_map = on(v),
    },
    Row {
        key: "overlay_style",
        title: "In-game menu style",
        help: "Quick Panel keeps the game visible; Full Menu opens every setting. Press F10 in game.",
        section: Section::Overlay,
        kind: Kind::Choice(&[("quick", "Quick Panel"), ("full", "Full Menu")]),
        get: |c| c.ui.overlay_style.clone(),
        set: |c, v| c.ui.overlay_style = v.into(),
    },
    Row {
        key: "pad_chord",
        title: "Start + Select F10 chord",
        help: "Opens the F10 menu with Start + Select. Off keeps Start and Map lag-free.",
        section: Section::Overlay,
        kind: Kind::Toggle,
        get: |c| flag(c.ui.pad_chord),
        set: |c, v| c.ui.pad_chord = on(v),
    },
    Row {
        key: "perf_overlay",
        title: "Performance HUD",
        help: "Shows frame rate and timing on screen. Press F9 in game to cycle.",
        section: Section::Overlay,
        kind: Kind::Choice(&[("off", "Off"), ("mini", "Compact"), ("medium", "Detailed")]),
        get: |c| c.ui.perf_overlay.clone(),
        set: |c, v| c.ui.perf_overlay = v.into(),
    },
    Row {
        key: "hud_specs",
        title: "Show hardware specs on HUD",
        help: "Adds GPU, driver, build and resolution to the performance HUD.",
        section: Section::Overlay,
        kind: Kind::Toggle,
        get: |c| flag(c.ui.hud_specs),
        set: |c, v| c.ui.hud_specs = on(v),
    },
    Row {
        key: "reduce_motion",
        title: "Reduce motion",
        help: "Turns off launcher animations.",
        section: Section::Overlay,
        kind: Kind::Toggle,
        get: |c| flag(c.ui.reduce_motion),
        set: |c, v| c.ui.reduce_motion = on(v),
    },
    Row {
        key: "check_updates",
        title: "Check for updates",
        help: "Checks for a newer release when the launcher opens.",
        section: Section::Overlay,
        kind: Kind::Toggle,
        get: |c| flag(c.ui.check_updates),
        set: |c, v| c.ui.check_updates = on(v),
    },
];

pub(crate) fn index(key: &str) -> usize {
    ROWS.iter()
        .position(|r| r.key == key)
        .unwrap_or_else(|| panic!("unknown row {key}"))
}

impl Row {
    pub(crate) fn choices(&self) -> &'static [(&'static str, &'static str)] {
        match self.kind {
            Kind::Choice(c) => c,
            Kind::FrameRate => FRAME_RATES,
            Kind::Toggle => &[("off", "Off"), ("on", "On")],
            _ => &[],
        }
    }

    pub(crate) fn label(&self, raw: &str) -> String {
        match self.kind {
            Kind::Toggle => if raw == "on" { "On" } else { "Off" }.into(),
            Kind::Slider { .. } if self.key == "hdr_brightness" => {
                format!("{:.2}×", num::<f32>(raw) / 100.0)
            }
            Kind::Slider { unit, .. } => format!("{raw}{unit}"),
            Kind::Choice(_) if self.key == "dlss_preset" && raw == "j" => "J".into(),
            Kind::Choice(_) if self.key == "streamline" && raw == "auto" => "Automatic (legacy)".into(),
            Kind::FrameRate => FRAME_RATES
                .iter()
                .find(|(v, _)| *v == raw)
                .map(|(_, l)| (*l).to_string())
                .unwrap_or_else(|| format!("Custom {raw} fps")),
            Kind::Text => {
                if raw.is_empty() {
                    "None".into()
                } else {
                    raw.into()
                }
            }
            _ => self
                .choices()
                .iter()
                .find(|(v, _)| v.eq_ignore_ascii_case(raw))
                .map(|(_, l)| (*l).to_string())
                .unwrap_or_else(|| raw.to_string()),
        }
    }
}

pub(crate) fn valid_extra_ids(raw: &str) -> bool {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .all(|s| (4..=20).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric()))
}
