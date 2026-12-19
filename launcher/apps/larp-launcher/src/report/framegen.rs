//! Why frame generation is on or off, for a bug report. Only known words leave the logs: numbers,
//! names from fixed lists and the sentences below, never a line as it was written.

use super::*;

/// What the engine may write, and what it means. The first text is searched for in the engine's log.
const REASONS: &[(&str, &str)] = &[
    ("DLSS Frame Generation is supported on this GPU", "DLSS frame generation is supported here"),
    ("DLSS Frame Generation is not supported here", "DLSS frame generation is refused on this card"),
    ("OS hardware scheduling disabled", "Windows GPU scheduling is off"),
    ("Streamline skipped at startup", "Frame generation was off when the game started; it needs a restart"),
    ("proxy disabled while Reflex 2 Frame Warp is active", "Frame Warp is on, so DLSS frame generation stays off"),
    ("larp's own present stays", "Streamline frame generation could not start"),
    ("slSetD3DDevice failed", "Streamline could not use the graphics device"),
    ("the device hand-over did not complete", "Streamline could not use the graphics device"),
    ("the device was not upgraded", "Streamline could not use the graphics device"),
    ("swap chain could not be made through the proxy", "Streamline could not take over the window"),
    ("frame generation needs a newer driver", "The graphics driver is too old for frame generation"),
    ("frame generation is not available", "NVIDIA reports that frame generation is not available"),
    ("offers no frame generation on this card", "FSR frame generation is not available on this card"),
    ("DLSS Frame Generation switched", "DLSS frame generation was switched on or off in the game"),
    ("FSR frame generation: on", "FSR frame generation was switched on"),
    ("DLSS frame generation: on", "DLSS frame generation was switched on"),
    ("0xbad00004", "The DLSS upscaler failed (0xBAD00004); the MFG unlocker can cause this"),
];

/// A short name such as `paused_no_inputs` or `621.24`.
fn word(v: &str) -> Option<&str> {
    (!v.is_empty()
        && v.len() <= 40
        && v.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-()+".contains(&b)))
    .then_some(v)
}

/// The start of a log, where the engine says what it found, and its end.
fn both_ends(path: &Path) -> Result<String> {
    clean(path)?;
    let mut head = vec![];
    fs::File::open(path)?.take(LOG).read_to_end(&mut head)?;
    let mut text = String::from_utf8_lossy(&head).into_owned();
    if path.metadata()?.len() > LOG {
        text.push('\n');
        text.push_str(&String::from_utf8_lossy(&tail(path)?));
    }
    Ok(text)
}

fn session(log: &str) -> Value {
    let lower = log.to_ascii_lowercase();
    let mut found: Vec<&str> = vec![];
    for (needle, meaning) in REASONS {
        if lower.contains(&needle.to_ascii_lowercase()) && !found.contains(meaning) {
            found.push(meaning);
        }
    }
    // The engine reports its state about once a second.
    let mut states = Map::<u32>::new();
    for line in log.lines() {
        let Some((_, state)) = line.split_once("fg_state ") else {
            continue;
        };
        let get = |key: &str| {
            state
                .split_whitespace()
                .find_map(|w| w.strip_prefix(key)?.strip_prefix('='))
                .and_then(word)
        };
        if let (Some(backend), Some(mult), Some(status)) =
            (get("backend"), get("eff_mult"), get("status"))
            && states.len() < 64
        {
            *states.entry(format!("{backend} {mult}x {status}")).or_default() += 1;
        }
    }
    json!({"found": found, "seconds_by_state": states})
}

pub(super) fn summary(root: &Path, logs: &Path) -> Result<Value> {
    let mut pc = json!({});
    let system = logs.join("system.log");
    clean(&system)?;
    if system.try_exists()? {
        for line in String::from_utf8_lossy(&tail(&system)?).lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let known = ["gpu", "vendor", "arch", "vram_mib", "driver", "ram_mib", "pagefile_mib", "hags"];
            if known.contains(&key) && value.len() <= 80 && value.split(' ').all(|w| word(w).is_some()) {
                pc[key] = value.into();
            }
        }
    }
    let mut settings = json!({});
    if let Ok(cfg) = store::load_lmb(root) {
        let g = &cfg.graphics;
        for (key, value) in [
            ("profile", &cfg.meta.profile),
            ("upscaler", &g.upscaler),
            ("upscaler_mode", &g.upscaler_mode),
            ("frame_generator", &g.frame_generator),
            ("frame_generation", &g.frame_generation),
            ("streamline", &g.streamline),
            ("mfg_unlocker", &g.mfg_unlocker),
            ("frame_warp", &g.frame_warp),
            ("reflex", &g.reflex),
        ] {
            settings[key] = word(value).unwrap_or("other").into();
        }
        settings["frame_rate"] = cfg.display.frame_rate.into();
    }
    let mut sessions = json!({});
    for (name, file) in [("last", "play.log.err"), ("before_last", "play.log.err.prev")] {
        let path = logs.join(file);
        clean(&path)?;
        if path.try_exists()? {
            sessions[name] = session(&both_ends(&path)?);
        }
    }
    let streamline = ["sl.interposer.dll", "sl.dlss_g.dll"]
        .iter()
        .all(|f| root.join("bin/streamline").join(f).is_file());
    Ok(json!({
        "pc": pc,
        "settings": settings,
        "mfg_unlocker_installed": extras::mfg_installed(root),
        "streamline_files": streamline,
        "sessions": sessions,
    }))
}

#[cfg(test)]
#[test]
fn says_why_frame_generation_is_off_and_nothing_private() -> Result<()> {
    let d = tempfile::tempdir()?;
    let root = d.path();
    fs::create_dir(root.join("logs"))?;
    fs::write(
        root.join("logs/system.log"),
        "gpu=NVIDIA GeForce RTX 4060 Ti\ndriver=621.24\nhags=off\narch=C:\\Users\\SECRETNAME\nowner=SECRETNAME\n",
    )?;
    fs::write(
        root.join("logs/play.log.err"),
        "WARN Streamline: DLSS Frame Generation is not supported here: OS hardware scheduling disabled (3) C:\\Users\\SECRETNAME\\x a@b.com\n\
         INFO fg_state backend=fsr req_mult=2 eff_mult=2 status=ok path=C:\\Users\\SECRETNAME\n\
         INFO fg_state backend=fsr req_mult=2 eff_mult=2 status=ok\n\
         INFO fg_state backend=fsr eff_mult=1 status=C:\\SECRETNAME\n",
    )?;
    fs::write(root.join("lmb.toml"), "[meta]\nprofile = \"ps5-pro\"\n[graphics]\nframe_generation = \"2x\"\n")?;
    let path = build(ReportPlan { include_save: false, version: "", root, canaries: &["SECRETNAME"] })?;
    let mut zip = zip::ZipArchive::new(fs::File::open(path)?)?;
    let mut text = String::new();
    zip.by_name("frame-generation.json")?.read_to_string(&mut text)?;
    let v: Value = serde_json::from_str(&text)?;
    assert_eq!(v["pc"]["gpu"], "NVIDIA GeForce RTX 4060 Ti");
    assert_eq!((&v["pc"]["hags"], &v["pc"]["arch"]), (&json!("off"), &Value::Null));
    assert_eq!(v["settings"]["frame_generation"], "2x");
    let last = &v["sessions"]["last"];
    assert!(last["found"].as_array().unwrap().contains(&json!("Windows GPU scheduling is off")));
    assert_eq!(last["seconds_by_state"], json!({"fsr 2x ok": 2}));
    assert!(!text.contains("SECRETNAME"));
    Ok(())
}
