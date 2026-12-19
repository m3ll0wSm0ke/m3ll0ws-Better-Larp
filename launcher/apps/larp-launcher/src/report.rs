mod framegen;
mod save;
use super::*;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::{Value, json};
use std::io::{Cursor, Seek, SeekFrom};
const LOG: u64 = 2 << 20;
const ZIP: usize = 16 << 20;
pub fn decode(code: u32) -> &'static str {
    match code {
        0x887a0006 => "Graphics device hung. Try a clean session without frame generation or mods.",
        0xc0000005 => "Access violation. Try the last working settings.",
        1 => "Generic exit 1. Verify signed files and check Windows Security for matching events.",
        0 => "Clean exit",
        _ => "Unclassified exit",
    }
}
fn code(s: &str) -> Option<u32> {
    if let Some(v) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(v, 16).ok()
    } else {
        s.parse::<i32>()
            .map(|n| n as u32)
            .ok()
            .or_else(|| s.parse().ok())
    }
}
pub fn issue_url(build: &str, crash: u32) -> Result<String> {
    ensure!(
        build.len() <= 48
            && build
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-".contains(&b))
            && larp_settings::legacy::parse_engine_version(build).is_some()
    );
    let title = format!("Launch problem {build}");
    let body = format!("Build {build}\nExit 0x{crash:08X}\n{}", decode(crash));
    let s = format!(
        "{}?title={}&body={}",
        crate::brand::ISSUES,
        utf8_percent_encode(&title, NON_ALPHANUMERIC),
        utf8_percent_encode(&body, NON_ALPHANUMERIC)
    );
    ensure!(s.len() <= 1800);
    Ok(s)
}
/// Whitelist grammar. Paths, arguments and other unsupported fields never enter the archive.
fn sanitize(raw: &[u8]) -> (String, Option<u32>) {
    let mut out = String::new();
    let mut crash = None;
    for line in String::from_utf8_lossy(raw).lines() {
        let mut words = line.split_whitespace();
        let Some(event) = words.next() else { continue };
        let mut clean = String::new();
        match event {
            "fg_boot" | "fg_transition" | "game_ready" | "progress" | "pipeline" | "plugin" => {
                clean.push_str(event);
                for word in words {
                    let Some((k, v)) = word.split_once('=') else {
                        continue;
                    };
                    let valid = match k {
                        "frame" | "shown" | "base" | "interval_us" | "prepared" | "total"
                        | "grace" | "untagged_streak" => v.parse::<u32>().is_ok(),
                        "on" | "tearing" | "vrr" => {
                            matches!(v, "true" | "false" | "confirmed" | "allowed" | "unknown")
                        }
                        "generator" | "backend" => matches!(
                            v,
                            "skodar" | "dlss" | "fsr" | "ditto" | "skodar_sl" | "mvfg" | "off"
                        ),
                        "reason" => matches!(
                            v,
                            "tag_gap"
                                | "focus"
                                | "reset"
                                | "toggle"
                                | "missing_camera"
                                | "api_rejection"
                                | "plain_present"
                        ),
                        "stage" => {
                            matches!(v, "loading" | "shader" | "compile" | "startup" | "gameplay")
                        }
                        _ => false,
                    };
                    if valid && clean.len() < 1024 {
                        clean.push(' ');
                        clean.push_str(word)
                    }
                }
            }
            "exit" | "exit_code" | "exception" => {
                if let Some(n) = words.next().and_then(code) {
                    crash = Some(n);
                    clean = format!("exit 0x{n:08X}")
                }
            }
            _ => {
                if let Some(n) = code(event).filter(|n| matches!(n, 0x887a0006 | 0xc0000005)) {
                    crash = Some(n);
                    clean = format!("exit 0x{n:08X}")
                }
            }
        }
        if !clean.is_empty() && out.len() + clean.len() < LOG as usize {
            out.push_str(&clean);
            out.push('\n')
        }
    }
    (out, crash)
}
fn tail(p: &Path) -> Result<Vec<u8>> {
    clean(p)?;
    let mut f = fs::File::open(p)?;
    let meta = f.metadata()?;
    ensure!(meta.is_file());
    let start = meta.len().saturating_sub(LOG);
    f.seek(SeekFrom::Start(start))?;
    let mut b = vec![];
    f.take(LOG).read_to_end(&mut b)?;
    Ok(b)
}
pub struct ReportPlan<'a> {
    pub include_save: bool,
    pub version: &'a str,
    pub root: &'a Path,
    pub canaries: &'a [&'a str],
}
const STEAM_ACCOUNT: &str = "STEAM_ACCOUNT";
fn include_canary(key: &str, value: &str) -> bool {
    !value.is_empty()
        && (!matches!(key, "USERNAME" | STEAM_ACCOUNT) || value.chars().count() >= 5)
}
fn account_canaries(account: u32) -> Vec<String> {
    let id = account.to_string();
    let mut values = vec![
        (76561197960265728u64 + u64::from(account)).to_string(),
        format!("userdata/{id}"),
        format!("[U:1:{id}]"),
        format!("[U:1:{id}:"),
    ];
    if include_canary(STEAM_ACCOUNT, &id) {
        values.push(id)
    }
    values
}
#[test]
fn short_usernames_keep_path_checks() {
    for name in ["User", "root", "Léa"] {
        assert!(!include_canary("USERNAME", name));
    }
    assert!(include_canary("USERNAME", "Alice"));
    assert!(include_canary("USERPROFILE", r"C:\U"));
    assert!(scan(b"Steam/UserData", &[]).is_ok());
    assert!(scan(b"steam/userdata", &[r"Steam\User"]).is_err());
}
#[test]
fn short_steam_accounts_keep_path_and_steam64_checks() {
    let report = br#"{"launcher":"0.1.0","logical_cpus":24}"#;
    for account in [0, 7, 42, 9999] {
        let owned = account_canaries(account);
        let canaries: Vec<_> = owned.iter().map(String::as_str).collect();
        assert!(!owned.contains(&account.to_string()));
        assert!(scan(report, &canaries).is_ok(), "{account}");
        let path = format!(r"Steam\UserData\{account}\config");
        assert!(scan(path.as_bytes(), &canaries).is_err(), "{account}");
        let steam64 = (76561197960265728u64 + u64::from(account)).to_string();
        assert!(scan(steam64.as_bytes(), &canaries).is_err(), "{account}");
        for steam3 in [
            format!("[U:1:{account}]"),
            format!("[u:1:{account}]"),
            format!("[U:1:{account}:1]"),
        ] {
            assert!(scan(steam3.as_bytes(), &canaries).is_err(), "{steam3}");
        }
    }
    let owned = account_canaries(10000);
    let canaries: Vec<_> = owned.iter().map(String::as_str).collect();
    assert!(scan(report, &canaries).is_ok());
    assert!(scan(b"known_bytes=4100002", &canaries).is_err());
}
#[test]
fn runtime_canaries_read_only_the_supplied_steam_roots() {
    let d = tempfile::tempdir().unwrap();
    let steam = d.path().join("steam");
    for account in ["0", "123456789"] {
        fs::create_dir_all(steam.join("userdata").join(account)).unwrap();
    }
    let root = d.path().join("root");
    let none = runtime_canaries(&root, &[]);
    assert_eq!(none[0], root.to_string_lossy());
    assert!(none.iter().all(|v| !v.contains("userdata") && !v.starts_with("7656119")));
    let found = runtime_canaries(&root, std::slice::from_ref(&steam));
    for expected in [
        steam.to_string_lossy().into_owned(),
        "userdata/0".into(),
        "[U:1:0]".into(),
        "[U:1:0:".into(),
        "76561197960265728".into(),
        "123456789".into(),
        "76561198083722517".into(),
    ] {
        assert!(found.contains(&expected), "{expected}");
    }
}
pub fn runtime_canaries(root: &Path, steam: &[PathBuf]) -> Vec<String> {
    let mut values = vec![root.to_string_lossy().into_owned()];
    for k in ["USERNAME", "USERPROFILE", "COMPUTERNAME"] {
        if let Ok(s) = std::env::var(k)
            && include_canary(k, &s)
        {
            values.push(s)
        }
    }
    for steam in steam {
        values.push(steam.to_string_lossy().into_owned());
        if let Ok(ids) = steam_shortcut::accounts(steam) {
            values.extend(ids.into_iter().flat_map(account_canaries))
        }
    }
    values
}
fn scan(b: &[u8], extra: &[&str]) -> Result<()> {
    let s = std::str::from_utf8(b)?.to_lowercase();
    let canonical = s.replace('\\', "/");
    let user_dir = ["", "users", ""].join("/");
    for needle in [
        "privacy_canary",
        "@",
        "\\\\",
        ":/",
        &user_dir,
        "/home/",
        "bearer ",
        "token=",
    ]
    .into_iter()
    .chain(extra.iter().copied())
    {
        ensure!(
            !needle.is_empty()
                && !s.contains(&needle.to_lowercase())
                && !canonical.contains(&needle.to_lowercase().replace('\\', "/")),
            "report blocked by privacy check"
        )
    }
    Ok(())
}
fn metrics(path: &Path, fields: &[&str]) -> Result<Value> {
    clean(path)?;
    if !path.try_exists()? {
        return Ok(Value::Null);
    }
    let v: Value = parse(&read(path, LOG)?)?;
    let mut out = json!({});
    for k in fields {
        let x = &v[k];
        if x.is_u64() || x.is_boolean() {
            out[k] = x.clone()
        }
    }
    Ok(out)
}
pub fn build(plan: ReportPlan<'_>) -> Result<PathBuf> {
    let root = plan.root;
    clean(root)?;
    let logs = inside(root, Path::new("logs"))?;
    let mut entries = Map::<Vec<u8>>::new();
    let mut crash = None;
    for name in [
        "play.log",
        "play.log.err",
        "system.log",
        "plugins.log",
        "pipelines-in-flight.txt",
        "session.log",
    ] {
        let p = logs.join(name);
        clean(&p)?;
        if !p.try_exists()? {
            continue;
        }
        let (s, n) = sanitize(&tail(&p)?);
        crash = n.or(crash);
        entries.insert(format!("logs/{name}"), s.into_bytes());
    }
    let mut release = json!({"launcher":env!("CARGO_PKG_VERSION")});
    let session = logs.join("session.json");
    clean(&session)?;
    if session.try_exists()? {
        let v: Value = parse(&read(&session, 65536)?)?;
        if let Some(b) = v["build"].as_str().filter(|v| issue_url(v, 1).is_ok()) {
            release["release"] = b.into()
        }
        if let Some(h) = v["sha256"].as_str().filter(|h| larp_settings::hash(h)) {
            release["sha256"] = h.into()
        }
        if let Some(n) = v["exit_code"].as_i64().and_then(|v| code(&v.to_string())) {
            crash = Some(n)
        }
    }
    entries.insert(
        "summary.md".into(),
        format!(
            "# Launch report\n{}\n",
            crash.map_or("No recorded exit code.".into(), |n| format!(
                "0x{n:08X} {}",
                decode(n)
            ))
        )
        .into_bytes(),
    );
    entries.insert("build.json".into(), canonical(&release)?);
    entries.insert("frame-generation.json".into(), canonical(&framegen::summary(root, &logs)?)?);
    entries.insert("system.json".into(),canonical(&json!({"os":std::env::consts::OS,"arch":std::env::consts::ARCH,"logical_cpus":std::thread::available_parallelism().ok().map(|n|n.get())}))?);
    entries.insert(
        "cache-summary.json".into(),
        canonical(&metrics(
            &logs.join("cache-status.json"),
            &["known_bytes", "prepared", "total", "complete", "elapsed_ms"],
        )?)?,
    );
    entries.insert(
        "pacing.json".into(),
        canonical(&metrics(
            &logs.join("pacing.json"),
            &["base", "shown", "interval_us"],
        )?)?,
    );
    entries.insert(
        "settings.diff.json".into(),
        canonical(&metrics(
            &logs.join("settings.diff.json"),
            &["vsync", "no_tearing", "frame_rate", "sync_interval"],
        )?)?,
    );
    let blocked = if plan.include_save {
        save::load(root, &mut entries)?;
        Some(save::patterns(plan.canaries)?)
    } else {
        None
    };
    ensure!(entries.len() < u16::MAX as usize, "Too many report files");
    ensure!(
        entries.values().map(Vec::len).sum::<usize>() <= ZIP,
        "Report exceeds 16 MiB"
    );
    let check = |name: &str, data: &[u8]| {
        if name.starts_with("save/") {
            let patterns = blocked.as_ref().context("Unexpected save entry")?;
            save::scan(name.as_bytes(), patterns)?;
            save::scan(data, patterns)
        } else {
            scan(data, plan.canaries)
        }
    };
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in entries {
        check(&name, &data)?;
        zip.start_file(
            name,
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated),
        )?;
        zip.write_all(&data)?
    }
    let bytes = zip.finish()?.into_inner();
    ensure!(bytes.len() <= ZIP, "Report exceeds 16 MiB");
    let mut archive = zip::ZipArchive::new(Cursor::new(&bytes))?;
    for i in 0..archive.len() {
        let mut b = vec![];
        let mut entry = archive.by_index(i)?;
        entry.read_to_end(&mut b)?;
        check(entry.name(), &b)?
    }
    let dir = root.join("reports");
    clean(&dir)?;
    fs::create_dir_all(&dir)?;
    let now = time::OffsetDateTime::now_utc();
    let timestamp = format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        now.year(),
        now.month() as u8,
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    );
    let version = [
        plan.version,
        release["release"].as_str().unwrap_or(""),
        env!("CARGO_PKG_VERSION"),
    ]
    .into_iter()
    .filter_map(|v| v.split('-').next())
    .map(|v| v.trim_start_matches('v'))
    .find(|v| {
        !v.is_empty()
            && v.len() <= 32
            && v.split('.')
                .all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit()))
    })
    .context("Missing build version")?;
    let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
    tmp.write_all(&bytes)?;
    tmp.as_file().sync_all()?;
    for i in 0..100 {
        let suffix = if i == 0 {
            String::new()
        } else {
            format!("-{i}")
        };
        let path = dir.join(format!(
            "larp-bug-report-v{version}-{timestamp}{suffix}.zip"
        ));
        match tmp.persist_noclobber(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => tmp = e.file,
            Err(e) => return Err(e.into()),
        }
    }
    bail!("Too many reports in one second")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn codes() {
        assert!(decode(0x887a0006).contains("hung"));
        assert!(decode(code("-1073741819").unwrap()).contains("Access violation"));
        assert!(decode(1).starts_with("Generic"));
        assert!(issue_url("v0.6.0", 1).unwrap().len() <= 1800);
        assert!(issue_url("user@host", 1).is_err())
    }
    #[test]
    fn privacy() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        fs::create_dir(root.join("logs")).unwrap();
        fs::write(
            root.join("logs/play.log"),
            b"fg_boot base=60 C:\\Users\\PRIVACY_CANARY\\title\nemail=a@b.com\nexit 1",
        )
        .unwrap();
        assert!(
            build(ReportPlan {
                include_save: false,
                version: "",
                root,
                canaries: &["base=60"]
            })
            .is_err()
        );
        assert!(!root.join("reports").exists());
        let p = build(ReportPlan {
            include_save: false,
            version: "",
            root,
            canaries: &["a@b.com"],
        })
        .unwrap();
        assert!(p.metadata().unwrap().len() < ZIP as u64)
    }
    #[test]
    fn bounded_tail() {
        let f = tempfile::NamedTempFile::new().unwrap();
        f.as_file().set_len(3 << 20).unwrap();
        assert_eq!(tail(f.path()).unwrap().len(), LOG as usize)
    }
    #[cfg(unix)]
    #[test]
    fn reject_link() {
        let d = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink("/tmp", d.path().join("logs")).unwrap();
        assert!(
            build(ReportPlan {
                include_save: false,
                version: "",
                root: d.path(),
                canaries: &[]
            })
            .is_err()
        )
    }
}

#[test]
fn extra_canaries() {
    assert_eq!(code("0X887A0006"), Some(0x887a0006));
    assert!(scan(b"Steam/UserData/42", &[r"STEAM\userdata"]).is_err());
    assert!(scan(br"sTeAm\DATA", &["steam/data"]).is_err())
}
