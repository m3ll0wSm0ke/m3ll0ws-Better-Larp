//! Switching between releases: every version that gets replaced is kept as a package under
//! `versions/`, so rolling back works offline. Saves and `lmb.toml` are never part of a package.

use super::*;
use crate::updater::{self, HttpClient, ReleaseInfo, SUMS, UpdateApplyReport, UpdateStage};
use larp_settings::legacy::{EngineCompat, check_engine_version, parse_engine_version};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub const DIR: &str = "versions";
/// How many replaced versions stay on disk.
pub const KEEP: usize = 3;
const MAX_PACKAGE: u64 = 1 << 30;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stored {
    pub version: String,
    pub sha256: String,
    /// Milliseconds since 1970.
    pub saved_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub version: String,
    pub current: bool,
    pub stored: Option<Stored>,
    pub online: Option<ReleaseInfo>,
}

impl Entry {
    /// A kept copy is always checked against its own hash; a download needs a published one.
    pub fn installable(&self) -> bool {
        !self.current
            && (self.stored.is_some()
                || self
                    .online
                    .as_ref()
                    .is_some_and(|r| r.asset_url.is_some() && (r.asset_sha256.is_some() || r.checksums_url.is_some())))
    }
}

fn plain(tag: &str) -> Option<String> {
    parse_engine_version(tag).map(|v| v.to_string())
}

fn folder(root: &Path, version: &str) -> Result<PathBuf> {
    let name = plain(version).with_context(|| format!("Unknown version '{version}'"))?;
    inside(root, &Path::new(DIR).join(name))
}

pub fn stored(root: &Path) -> Vec<Stored> {
    let Ok(dir) = fs::read_dir(root.join(DIR)) else {
        return vec![];
    };
    let mut out: Vec<Stored> = dir
        .flatten()
        .filter_map(|e| {
            let raw = read(&e.path().join("package.json"), 8192).ok()?;
            let s: Stored = serde_json::from_slice(&raw).ok()?;
            let named = e.file_name().to_str() == plain(&s.version).as_deref();
            (named && e.path().join("package.zip").is_file()).then_some(s)
        })
        .collect();
    out.sort_by_key(|s| std::cmp::Reverse(s.saved_at));
    out
}

/// Releases online and on disk in one list, newest version first.
pub fn merge(current: &str, stored: Vec<Stored>, online: Vec<ReleaseInfo>) -> Vec<Entry> {
    let mut all = BTreeMap::new();
    let mut slot = |tag: &str, put: &dyn Fn(&mut Entry)| {
        if let Some(v) = parse_engine_version(tag) {
            let entry = all.entry(v.clone()).or_insert_with(|| Entry {
                version: v.to_string(),
                current: false,
                stored: None,
                online: None,
            });
            put(entry);
        }
    };
    slot(current, &|e| e.current = true);
    for s in stored {
        slot(&s.version, &|e| e.stored = Some(s.clone()));
    }
    for r in online {
        // Only engines this launcher can start are offered.
        if matches!(check_engine_version(&r.tag), EngineCompat::V08(_) | EngineCompat::V07(_)) {
            slot(&r.tag, &|e| e.online = Some(r.clone()));
        }
    }
    all.into_values().rev().collect()
}

/// Keep the installed version as a package. `Ok(None)` when there is nothing trustworthy to keep:
/// no file list, or files that no longer match it (a damaged install must stay repairable).
pub fn keep_current(root: &Path) -> Result<Option<Stored>> {
    let Some(sums) = updater::installed_sums(root)? else {
        return Ok(None);
    };
    let version = discover::read_version_manifest(root)?.version;
    let dir = folder(root, &version)?;
    let parent = root.join(DIR);
    fs::create_dir_all(&parent)?;
    let stage = tempfile::Builder::new()
        .prefix(".keep-")
        .tempdir_in(&parent)?;
    let zip_path = stage.path().join("package.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create_new(&zip_path)?);
    let options = zip::write::SimpleFileOptions::default().compression_level(Some(1));
    let names = sums
        .iter()
        .map(|(p, h)| (p.clone(), Some(h.as_str())))
        .chain([(PathBuf::from(SUMS), None)]);
    for (rel, expected) in names {
        let path = inside(root, &rel)?;
        // Mods and pictures belong to the player: a changed or removed one does not make the install damaged.
        let is_mod = updater::is_players_path(&rel);
        if !path.try_exists()? {
            if is_mod {
                continue;
            }
            return Ok(None);
        }
        let bytes = read(&path, 256 << 20)?;
        if let Some(expected) = expected
            && !is_mod
            && format!("{:x}", Sha256::digest(&bytes)) != expected
        {
            return Ok(None);
        }
        zip.start_file(rel.to_string_lossy().replace('\\', "/"), options)?;
        zip.write_all(&bytes)?;
    }
    zip.finish()?.sync_all()?;
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(&zip_path)?, &mut hash)?;
    let info = Stored {
        version,
        sha256: format!("{:x}", hash.finalize()),
        saved_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64,
    };
    let settings = root.join("lmb.toml");
    if settings.is_file() {
        fs::copy(&settings, stage.path().join("lmb.toml"))?;
    }
    atomic(
        &stage.path().join("package.json"),
        &serde_json::to_vec_pretty(&info)?,
    )?;
    if dir.try_exists()? {
        clean(&dir)?;
        fs::remove_dir_all(&dir)?;
    }
    fs::rename(stage.path(), &dir)?;
    Ok(Some(info))
}

fn prune(root: &Path, spare: &str) {
    for old in stored(root)
        .into_iter()
        .filter(|s| s.version != spare)
        .skip(KEEP)
    {
        if let Ok(dir) = folder(root, &old.version)
            && clean(&dir).is_ok()
        {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

/// As [`install_watched`], counting only the downloaded MiB in `progress`.
pub fn install(
    root: &Path,
    entry: &Entry,
    client: &dyn HttpClient,
    progress: &std::sync::atomic::AtomicUsize,
) -> Result<UpdateApplyReport> {
    install_watched(root, entry, client, &mut |stage, done, _| {
        if stage == UpdateStage::Downloading {
            progress.store((done >> 20) as usize, std::sync::atomic::Ordering::Relaxed)
        }
    })
}

/// Install `entry` from its kept copy, or download it. The version being replaced is kept first. `watch` hears each step,
/// with the bytes received and the whole size while downloading.
pub fn install_watched(
    root: &Path,
    entry: &Entry,
    client: &dyn HttpClient,
    watch: &mut dyn FnMut(UpdateStage, u64, Option<u64>),
) -> Result<UpdateApplyReport> {
    ensure!(!entry.current, "This version is already installed");
    crate::launch::ensure_idle(root)?;
    let (bytes, sha) = match (&entry.stored, &entry.online) {
        (Some(s), _) => {
            let path = folder(root, &s.version)?.join("package.zip");
            (read(&path, MAX_PACKAGE)?, s.sha256.clone())
        }
        (None, Some(r)) => {
            let url = r.asset_url.as_ref().context("No package in this release")?;
            let sha = match (&r.asset_sha256, &r.checksums_url) {
                (Some(sha), _) => sha.clone(),
                // Larp More Better 0.8 releases may name the package's checksum in SHA256SUMS.txt only.
                (None, Some(sums)) => {
                    let text = client.get_bytes(sums, 2 << 20).context("Could not get SHA256SUMS.txt")?;
                    let text = std::str::from_utf8(&text).context("SHA256SUMS.txt is not text")?;
                    let name = r.asset_name.as_deref().context("No package in this release")?;
                    updater::lookup_sha256(&updater::parse_sha256sums(text)?, name)
                        .context("SHA256SUMS.txt does not list this package, so it cannot be verified")?
                }
                (None, None) => bail!("This release has no checksum, so it cannot be verified"),
            };
            watch(UpdateStage::Downloading, 0, r.total_bytes);
            let bytes = client.get_bytes_with_progress(url, MAX_PACKAGE as usize, &[], &mut |done, total| {
                watch(UpdateStage::Downloading, done, total.or(r.total_bytes))
            })?;
            (bytes, sha)
        }
        _ => bail!("Version not available"),
    };
    watch(UpdateStage::Verifying, 0, None);
    ensure!(
        format!("{:x}", Sha256::digest(&bytes)).eq_ignore_ascii_case(&sha),
        "The package is damaged. Nothing was changed"
    );
    let inside_version = updater::package_version(&bytes)?;
    ensure!(
        plain(&inside_version).as_deref() == Some(entry.version.as_str()),
        "The package holds {inside_version} instead of {}",
        entry.version
    );
    watch(UpdateStage::Applying, 0, None);
    let kept = keep_current(root)?;
    let mut report = updater::apply_staged_update(root, &bytes, Some(&sha))?;
    prune(root, &entry.version);
    report.kept_version = kept.map(|k| k.version);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Offline;
    impl HttpClient for Offline {
        fn get_bytes(&self, _: &str, _: usize) -> Result<Vec<u8>> {
            bail!("offline")
        }
    }
    struct Serve(Vec<u8>);
    impl HttpClient for Serve {
        fn get_bytes(&self, _: &str, _: usize) -> Result<Vec<u8>> {
            Ok(self.0.clone())
        }
    }

    #[test]
    fn releases_from_1_4_on_are_offered_with_the_earlier_ones() {
        let release = |tag: &str| ReleaseInfo {
            tag: tag.into(),
            version: tag.trim_start_matches('v').into(),
            notes: String::new(),
            prerelease: false,
            html_url: None,
            asset_name: None,
            asset_url: None,
            asset_sha256: None,
            asset_parts: vec![],
            checksums_url: None,
            total_bytes: None,
            source: None,
        };
        let list = merge("1.3.0", vec![], ["v1.5.0", "v1.4.0", "v1.3.0", "v0.7.0-better.9.9"].map(release).into());
        let offered: Vec<_> = list.iter().filter(|e| e.online.is_some()).map(|e| e.version.as_str()).collect();
        assert_eq!(offered, ["1.5.0", "1.4.0", "1.3.0", "0.7.0-better.9.9"]);
    }

    fn package(version: &str, files: &[(&str, &str)]) -> Result<Vec<u8>> {
        let manifest = format!("{{\"version\":\"{version}\"}}");
        let mut all = vec![
            ("bin/version.json", manifest.as_str()),
            ("bin/larp.exe", version),
            ("larp-launcher.exe", version),
        ];
        all.extend_from_slice(files);
        let sums: String = all
            .iter()
            .map(|(p, b)| format!("{:x}  {p}\n", Sha256::digest(b.as_bytes())))
            .collect();
        all.push((SUMS, &sums));
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (path, body) in all {
            zip.start_file(
                format!("build/{path}"),
                zip::write::SimpleFileOptions::default(),
            )?;
            zip.write_all(body.as_bytes())?;
        }
        Ok(zip.finish()?.into_inner())
    }

    fn online(version: &str, zip: &[u8]) -> Entry {
        Entry {
            version: version.into(),
            current: false,
            stored: None,
            online: Some(ReleaseInfo {
                tag: format!("v{version}"),
                version: version.into(),
                notes: String::new(),
                asset_name: Some("a.zip".into()),
                asset_url: Some("https://example.invalid/a.zip".into()),
                asset_sha256: Some(format!("{:x}", Sha256::digest(zip))),
                prerelease: false,
                html_url: None,
                asset_parts: vec![],
                checksums_url: None,
                total_bytes: None,
                source: None,
            }),
        }
    }

    fn installed(root: &Path, version: &str, files: &[(&str, &str)]) -> Result<()> {
        updater::apply_staged_update(root, &package(version, files)?, None)?;
        fs::create_dir_all(root.join("data/1234ABCD"))?;
        fs::write(root.join("data/1234ABCD/slot.sav"), b"save")?;
        fs::write(root.join("lmb.toml"), b"[meta]\n")?;
        Ok(())
    }

    fn get(root: &Path, rel: &str) -> String {
        fs::read_to_string(root.join(rel)).unwrap_or_else(|_| "missing".into())
    }

    const ONE: &str = "0.7.0-better.1";
    const TWO: &str = "0.7.0-better.2";

    #[test]
    fn an_update_tells_its_size_and_each_step_for_the_load_bar() -> Result<()> {
        struct Pieces(Vec<u8>);
        impl HttpClient for Pieces {
            fn get_bytes(&self, _: &str, _: usize) -> Result<Vec<u8>> {
                Ok(self.0.clone())
            }
            fn get_bytes_with_progress(&self, _: &str, _: usize, _: &[(&str, &str)], on: &mut dyn FnMut(u64, Option<u64>)) -> Result<Vec<u8>> {
                on(self.0.len() as u64 / 2, None); // a server that does not say the size: the release's own is used
                on(self.0.len() as u64, None);
                Ok(self.0.clone())
            }
        }
        let d = tempfile::tempdir()?;
        let root = d.path();
        installed(root, ONE, &[])?;
        let zip = package(TWO, &[])?;
        let size = zip.len() as u64;
        let mut entry = online(TWO, &zip);
        entry.online.as_mut().unwrap().total_bytes = Some(size);
        let mut seen = vec![];
        install_watched(root, &entry, &Pieces(zip), &mut |s, done, total| seen.push((s, done, total)))?;
        use UpdateStage::*;
        assert_eq!(seen, [
            (Downloading, 0, Some(size)), (Downloading, size / 2, Some(size)), (Downloading, size, Some(size)),
            (Verifying, 0, None), (Applying, 0, None),
        ]);
        Ok(())
    }

    #[test]
    fn update_then_offline_roll_back_restores_the_exact_release() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        installed(root, ONE, &[("bin/old.dll", "old"), ("bin/mods/a.ini", "x=1")])?;
        fs::write(root.join("bin/mods/mine.dll"), b"player mod")?;
        let zip = package(TWO, &[("bin/new.dll", "new"), ("bin/mods/a.ini", "x=2")])?;
        let n = AtomicUsize::new(0);
        let report = install(root, &online(TWO, &zip), &Serve(zip.clone()), &n)?;
        assert_eq!(report.kept_version.as_deref(), Some(ONE));
        assert_eq!(n.load(Ordering::Relaxed), 0);
        assert_eq!(get(root, "bin/larp.exe"), TWO);
        assert_eq!(get(root, "bin/new.dll"), "new");
        assert_eq!(get(root, "bin/old.dll"), "missing");
        assert_eq!(get(root, "bin/mods/a.ini"), "x=2");

        let list = merge(TWO, stored(root), vec![]);
        assert_eq!(list.len(), 2);
        assert!(list[0].current && list[0].version == TWO && !list[0].installable());
        assert!(list[1].installable());
        install(root, &list[1], &Offline, &n)?;
        assert_eq!(get(root, "bin/larp.exe"), ONE);
        assert_eq!(get(root, "bin/old.dll"), "old");
        assert_eq!(get(root, "bin/new.dll"), "missing");
        assert_eq!(get(root, "bin/mods/a.ini"), "x=1");
        assert_eq!(get(root, "bin/mods/mine.dll"), "player mod");
        assert_eq!(get(root, "data/1234ABCD/slot.sav"), "save");
        assert_eq!(get(root, "lmb.toml"), "[meta]\n");
        assert!(stored(root).iter().any(|s| s.version == TWO));
        Ok(())
    }

    #[test]
    fn edited_and_removed_mods_stay_the_players_choice() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        let mods = [("bin/mods/a.ini", "x=1"), ("bin/mods/b.dll", "b1")];
        installed(root, ONE, &mods)?;
        fs::write(root.join("bin/mods/a.ini"), "x=mine")?;
        fs::remove_file(root.join("bin/mods/b.dll"))?;
        let zip = package(TWO, &[("bin/mods/a.ini", "x=2"), ("bin/mods/b.dll", "b2")])?;
        let report = install(root, &online(TWO, &zip), &Serve(zip.clone()), &AtomicUsize::new(0))?;
        assert_eq!(report.kept_version.as_deref(), Some(ONE));
        assert_eq!(get(root, "bin/mods/a.ini"), "x=mine");
        assert_eq!(get(root, "bin/mods/b.dll"), "missing");
        let list = merge(TWO, stored(root), vec![]);
        install(root, &list[1], &Offline, &AtomicUsize::new(0))?;
        assert_eq!(get(root, "bin/larp.exe"), ONE);
        assert_eq!(get(root, "bin/mods/a.ini"), "x=mine");
        assert_eq!(get(root, "bin/mods/b.dll"), "missing");
        Ok(())
    }

    #[test]
    fn pictures_survive_updates_and_rolling_back() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        let (hero, logo, icon) = ("artwork/launcher_hero.png", "artwork/logo.png", "artwork/icon.ico");
        installed(root, ONE, &[])?;
        fs::create_dir_all(root.join("artwork"))?;
        fs::write(root.join(hero), "my cover")?;
        fs::write(root.join(logo), "same logo")?;
        let zip = package(TWO, &[(hero, "new cover"), (logo, "same logo"), (icon, "new icon")])?;
        install(root, &online(TWO, &zip), &Serve(zip.clone()), &AtomicUsize::new(0))?;
        assert_eq!((get(root, hero), get(root, logo)), ("my cover".into(), "same logo".into()));
        assert_eq!(get(root, icon), "new icon");
        let list = merge(TWO, stored(root), vec![]);
        install(root, &list[1], &Offline, &AtomicUsize::new(0))?;
        assert_eq!(get(root, "bin/larp.exe"), ONE);
        assert_eq!((get(root, hero), get(root, logo)), ("my cover".into(), "same logo".into()));
        Ok(())
    }

    #[test]
    fn damaged_or_mislabelled_packages_change_nothing() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        installed(root, ONE, &[])?;
        let zip = package(TWO, &[])?;
        let n = AtomicUsize::new(0);
        assert!(install(root, &online(TWO, &zip), &Serve(zip[..zip.len() / 2].into()), &n).is_err());
        assert!(install(root, &online("0.7.0-better.9", &zip), &Serve(zip.clone()), &n).is_err());
        let mut unsigned = online(TWO, &zip);
        unsigned.online.as_mut().unwrap().asset_sha256 = None;
        assert!(!unsigned.installable());
        assert!(install(root, &unsigned, &Serve(zip), &n).is_err());
        assert_eq!(get(root, "bin/larp.exe"), ONE);
        assert!(stored(root).is_empty());
        Ok(())
    }

    #[test]
    fn tampered_kept_copy_is_refused() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        installed(root, ONE, &[])?;
        let zip = package(TWO, &[])?;
        install(root, &online(TWO, &zip), &Serve(zip.clone()), &AtomicUsize::new(0))?;
        let kept = root.join(DIR).join(ONE).join("package.zip");
        let mut bytes = fs::read(&kept)?;
        bytes[40] ^= 0xff;
        fs::write(&kept, bytes)?;
        let list = merge(TWO, stored(root), vec![]);
        assert!(install(root, &list[1], &Offline, &AtomicUsize::new(0)).is_err());
        assert_eq!(get(root, "bin/larp.exe"), TWO);
        Ok(())
    }

    #[test]
    fn a_damaged_install_is_repairable_but_not_kept() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        installed(root, ONE, &[])?;
        fs::write(root.join("bin/larp.exe"), b"broken")?;
        let zip = package(TWO, &[])?;
        let report = install(root, &online(TWO, &zip), &Serve(zip.clone()), &AtomicUsize::new(0))?;
        assert_eq!(report.kept_version, None);
        assert_eq!(get(root, "bin/larp.exe"), TWO);
        Ok(())
    }

    #[test]
    fn only_the_last_versions_are_kept() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        installed(root, "0.7.0-better.1", &[])?;
        for n in 2..=7 {
            let v = format!("0.7.0-better.{n}");
            let zip = package(&v, &[])?;
            install(root, &online(&v, &zip), &Serve(zip.clone()), &AtomicUsize::new(0))?;
        }
        assert_eq!(stored(root).len(), KEEP);
        assert!(stored(root).iter().any(|s| s.version == "0.7.0-better.6"));
        Ok(())
    }

    #[test]
    fn list_is_newest_first_and_hides_other_engines() {
        let zip = [];
        let pick = |v: &str| online(v, &zip).online.unwrap();
        let list = merge(
            "v0.7.0-better.2",
            vec![],
            vec![pick("0.7.0-better.1"), pick("0.7.0-better.10"), pick("0.9.0")],
        );
        let names: Vec<_> = list.iter().map(|e| e.version.as_str()).collect();
        assert_eq!(names, ["0.7.0-better.10", "0.7.0-better.2", "0.7.0-better.1"]);
    }

    #[test]
    fn one_and_two_point_oh_are_listed_newest_first() {
        let zip = [];
        let pick = |v: &str| online(v, &zip).online.unwrap();
        let list = merge("v0.7.0-better.9.9", vec![], vec![pick("0.7.0-better.9.9"), pick("1.0.0"), pick("0.9.0"), pick("2.0.0")]);
        let names: Vec<_> = list.iter().map(|e| e.version.as_str()).collect();
        assert_eq!(names, ["2.0.0", "1.0.0", "0.7.0-better.9.9"]);
    }
}
