//! m3ll0w's Better Larp: updates for the player's own mods from their GitHub releases (owner, 2026-12-21).
//!
//! Each mod file (`bin\mods\MangoMenu.asi`) can have a GitHub repository; the newest release's file for it is
//! downloaded, checked against the SHA-256 GitHub gives for it, and put in the mod's folder. What it replaces is kept
//! for one step back; the player's own settings files (`.ini`, `.json`, ...) are never replaced; nothing outside the
//! mod's folder is touched (saves stay where they are). Sources and installed versions:
//! `mods\.versions\updates.json`, beside the VISE updater's rollback.

use super::{pe, safe_rel_path};
use crate::{clean, updater::HttpClient};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    cmp::Ordering,
    collections::BTreeMap,
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
};

pub const MAX_ASSET_BYTES: usize = 200 << 20;
const MAX_RELEASE_JSON: usize = 4 << 20;
const MAX_FILES: usize = 2000;
const MAX_EXTRACTED: u64 = 512 << 20;
/// The player's own settings in a mod's folder: an update never replaces one that is already there.
const KEPT: &[&str] = &["ini", "cfg", "json", "toml", "yaml", "yml"];
/// Mods whose GitHub home is known (file name, owner/repository): offered until the player sets another.
pub const KNOWN: &[(&str, &str)] = &[("vicehook.dll", "0x000NULL/vicehook"), ("unbound.asi", "m3ll0wSm0ke/UNBOUND")];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub repo: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub previous: Option<String>,
}

/// Every mod's source and installed version.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Book {
    #[serde(default)]
    pub mods: BTreeMap<String, Source>,
}

fn key(mod_file: &Path) -> String {
    mod_file.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub fn book_path(root: &Path) -> PathBuf {
    root.join("mods").join(".versions").join("updates.json")
}

fn backup_dir(root: &Path, mod_file: &Path) -> PathBuf {
    root.join("mods").join(".versions").join("mod-updates").join(key(mod_file))
}

pub fn load(root: &Path) -> Book {
    fs::read(book_path(root)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save(root: &Path, book: &Book) -> Result<()> {
    let path = book_path(root);
    fs::create_dir_all(path.parent().unwrap())?;
    clean(&path)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(book)?)?;
    fs::rename(&tmp, &path)?;
    Ok(())
}

impl Book {
    /// The mod's repository: the player's, else a known one.
    pub fn repo(&self, mod_file: &Path) -> Option<String> {
        let k = key(mod_file);
        self.mods
            .get(&k)
            .map(|s| s.repo.clone())
            .filter(|r| !r.is_empty())
            .or_else(|| KNOWN.iter().find(|(n, _)| *n == k).map(|(_, r)| (*r).to_owned()))
    }
    pub fn version(&self, mod_file: &Path) -> Option<&str> {
        self.mods.get(&key(mod_file)).and_then(|s| s.version.as_deref())
    }
    /// Sets the mod's repository from a link; another repository forgets the version it knew.
    pub fn set_repo(&mut self, mod_file: &Path, link: &str) -> Result<String> {
        let repo = parse_repo(link)?;
        let entry = self.mods.entry(key(mod_file)).or_default();
        if !entry.repo.eq_ignore_ascii_case(&repo) {
            *entry = Source { repo: repo.clone(), ..Default::default() };
        }
        Ok(repo)
    }
}

/// `owner/repo` from `https://github.com/owner/repo/...`, `github.com/owner/repo` or `owner/repo`.
pub fn parse_repo(link: &str) -> Result<String> {
    let mut t = link.trim();
    for p in ["https://", "http://", "www.", "github.com/"] {
        t = t.strip_prefix(p).unwrap_or(t);
    }
    let mut parts = t.split('/').filter(|s| !s.is_empty());
    let (Some(owner), Some(repo)) = (parts.next(), parts.next()) else {
        bail!("Paste the mod's GitHub link, like https://github.com/owner/mod");
    };
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    let ok = |s: &str, max: usize| {
        !s.is_empty() && s.len() <= max && s != "." && s != ".." && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    ensure!(ok(owner, 39) && ok(repo, 100) && !owner.contains('.'), "That is not a GitHub repository link: {link}");
    Ok(format!("{owner}/{repo}"))
}

/// The newest release's file for one mod.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Latest {
    pub repo: String,
    pub version: String,
    pub asset: String,
    pub url: String,
    pub size: u64,
    pub sha256: Option<String>,
    pub sums_url: Option<String>,
    pub page: String,
}

fn ext(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

/// Words in an asset's name that say nothing about which program it is.
fn plain_word(w: &str) -> bool {
    w.is_empty()
        || w.trim_start_matches(['v', 'V']).bytes().all(|b| b.is_ascii_digit())
        || ["windows", "win", "win64", "x64", "amd64", "release", "zip", "asi", "dll"].contains(&w.to_ascii_lowercase().as_str())
}

/// Picks the release's file for `mod_name` (`MangoMenu.asi`): one named as the mod, else the zip, ASI or DLL named after
/// it with the fewest other words (`ViceHook-0.28.1-windows-x64.zip`, not `ViceHook-loader-0.28.1-x64.zip`).
pub fn parse_latest(repo: &str, mod_name: &str, json: &[u8]) -> Result<Latest> {
    let v: serde_json::Value = serde_json::from_slice(json).context("GitHub's answer is not a release")?;
    let tag = v["tag_name"].as_str().context("The release has no tag")?.trim().to_owned();
    ensure!(!tag.is_empty(), "The release has no tag");
    let page = v["html_url"].as_str().unwrap_or_default().to_owned();
    let assets: Vec<&serde_json::Value> = v["assets"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
    let name_of = |a: &serde_json::Value| a["name"].as_str().unwrap_or_default().to_owned();
    let usable: Vec<&serde_json::Value> =
        assets.iter().copied().filter(|a| ["zip", "asi", "dll"].contains(&ext(&name_of(a)).as_str())).collect();
    let stem = mod_name.rsplit_once('.').map_or(mod_name, |(s, _)| s).to_ascii_lowercase();
    let chosen = if let Some(a) = usable.iter().find(|a| name_of(a).eq_ignore_ascii_case(mod_name)) {
        *a
    } else {
        let named: Vec<&serde_json::Value> =
            usable.iter().copied().filter(|a| name_of(a).to_ascii_lowercase().contains(&stem)).collect();
        let pool = if named.is_empty() && usable.len() == 1 { usable.clone() } else { named };
        let extra = |a: &serde_json::Value| {
            let n = name_of(a).to_ascii_lowercase().replace(&stem, " ");
            n.split(['-', '_', '.', ' ']).filter(|w| !plain_word(w)).count()
        };
        let best = pool.iter().map(|a| extra(a)).min().with_context(|| {
            format!("The newest release of {repo} ({tag}) has no file for {mod_name}")
        })?;
        let fits: Vec<&serde_json::Value> = pool.into_iter().filter(|a| extra(a) == best).collect();
        ensure!(
            fits.len() == 1,
            "The newest release of {repo} has several files that could be {mod_name}: {}",
            fits.iter().map(|a| name_of(a)).collect::<Vec<_>>().join(", ")
        );
        fits[0]
    };
    let asset = name_of(chosen);
    let url = chosen["browser_download_url"].as_str().unwrap_or_default().to_owned();
    ensure!(url.starts_with("https://github.com/"), "The release's file is not on GitHub: {url}");
    let sha256 = chosen["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase);
    let sums_url = assets
        .iter()
        .find(|a| name_of(a).eq_ignore_ascii_case(&format!("{asset}.sha256")))
        .and_then(|a| a["browser_download_url"].as_str())
        .filter(|u| u.starts_with("https://github.com/"))
        .map(str::to_owned);
    Ok(Latest {
        repo: repo.to_owned(),
        version: tag.trim_start_matches(['v', 'V']).to_owned(),
        asset,
        url,
        size: chosen["size"].as_u64().unwrap_or(0),
        sha256,
        sums_url,
        page,
    })
}

pub fn check(http: &dyn HttpClient, repo: &str, mod_file: &Path) -> Result<Latest> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let json = http
        .get_bytes_with_headers(&url, MAX_RELEASE_JSON, &[("Accept", "application/vnd.github+json")])
        .with_context(|| format!("No release of {repo} found on GitHub"))?;
    parse_latest(repo, &mod_file.file_name().unwrap_or_default().to_string_lossy(), &json)
}

fn numbers(v: &str) -> Vec<u64> {
    v.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).filter_map(|s| s.parse().ok()).collect()
}

/// Whether `latest` is newer than what is installed; a version not known is offered the update.
pub fn is_newer(installed: Option<&str>, latest: &str) -> bool {
    let Some(have) = installed else {
        return true;
    };
    let (a, b) = (numbers(latest), numbers(have));
    if a.is_empty() || b.is_empty() {
        return !latest.eq_ignore_ascii_case(have);
    }
    let n = a.len().max(b.len());
    let at = |v: &Vec<u64>, i: usize| v.get(i).copied().unwrap_or(0);
    (0..n).map(|i| at(&a, i).cmp(&at(&b, i))).find(|o| *o != Ordering::Equal) == Some(Ordering::Greater)
}

fn hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// The release's file, checked against its SHA-256 (GitHub's own, else the release's `<file>.sha256`).
pub fn download(http: &dyn HttpClient, latest: &Latest) -> Result<Vec<u8>> {
    ensure!(latest.size as usize <= MAX_ASSET_BYTES, "{} is too large ({} MB)", latest.asset, latest.size >> 20);
    let want = match (&latest.sha256, &latest.sums_url) {
        (Some(h), _) => h.clone(),
        (None, Some(url)) => {
            let text = http.get_bytes(url, 64 << 10)?;
            let text = String::from_utf8_lossy(&text);
            let h = text.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
            ensure!(h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()), "{}'s checksum file is not a SHA-256", latest.asset);
            h
        }
        (None, None) => bail!("GitHub gives no checksum for {}: update it by hand", latest.asset),
    };
    let bytes = http.get_bytes(&latest.url, MAX_ASSET_BYTES)?;
    ensure!(hex(&bytes) == want, "{} does not match its checksum: nothing was changed", latest.asset);
    Ok(bytes)
}

/// The files of the release, as paths in the mod's folder.
fn files_of(mod_name: &str, asset: &str, bytes: &[u8]) -> Result<Vec<(PathBuf, Vec<u8>)>> {
    let mod_ext = ext(mod_name);
    match ext(asset).as_str() {
        "asi" | "dll" => {
            ensure!(ext(asset) == mod_ext, "{asset} is not a .{mod_ext} file");
            pe::validate_x64_dll_bytes(bytes).with_context(|| format!("{asset} is not a 64-bit Windows DLL"))?;
            Ok(vec![(PathBuf::from(mod_name), bytes.to_vec())])
        }
        "zip" => {
            let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).context("The release's zip cannot be read")?;
            ensure!(zip.len() <= MAX_FILES, "The release's zip has too many files");
            let mut main: Option<PathBuf> = None;
            for i in 0..zip.len() {
                let e = zip.by_index(i)?;
                let Some(p) = e.enclosed_name() else { continue };
                if !e.is_dir()
                    && p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(mod_name))
                    && main.as_ref().is_none_or(|m| p.components().count() < m.components().count())
                {
                    main = Some(p.to_path_buf());
                }
            }
            let main = main.with_context(|| format!("The release's zip has no {mod_name}"))?;
            let base = main.parent().map(Path::to_path_buf).unwrap_or_default();
            let mut out = Vec::new();
            let mut total = 0u64;
            for i in 0..zip.len() {
                let mut e = zip.by_index(i)?;
                if e.is_dir() {
                    continue;
                }
                let Some(p) = e.enclosed_name() else { bail!("The release's zip has an unsafe path") };
                let Ok(rel) = p.strip_prefix(&base) else { continue };
                let rel = safe_rel_path(rel)?;
                total += e.size();
                ensure!(total <= MAX_EXTRACTED, "The release's zip is too large unpacked");
                let mut data = Vec::with_capacity(e.size() as usize);
                e.read_to_end(&mut data)?;
                // The mod's own file keeps the name the player has (the zip may write it in other letters).
                let rel = if rel == main.strip_prefix(&base).unwrap_or(&main) { PathBuf::from(mod_name) } else { rel };
                out.push((rel, data));
            }
            let main_bytes = &out.iter().find(|(r, _)| r == Path::new(mod_name)).context("no main file")?.1;
            pe::validate_x64_dll_bytes(main_bytes).with_context(|| format!("{mod_name} in the zip is not a 64-bit Windows DLL"))?;
            Ok(out)
        }
        other => bail!("{asset}: .{other} files are not installed"),
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Undo {
    version: Option<String>,
    replaced: Vec<PathBuf>,
    created: Vec<PathBuf>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Done {
    pub version: String,
    pub written: usize,
    pub kept: Vec<String>,
}

fn write_file(dst: &Path, data: &[u8]) -> Result<()> {
    if let Some(d) = dst.parent() {
        fs::create_dir_all(d)?;
    }
    clean(dst)?;
    let tmp = dst.with_file_name(format!("{}.update-tmp", dst.file_name().unwrap_or_default().to_string_lossy()));
    fs::write(&tmp, data)?;
    fs::rename(&tmp, dst).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })?;
    Ok(())
}

/// Puts the release's files in the mod's folder; what they replace goes to the one-step-back copy. A failure puts
/// back what was already changed.
pub fn install(root: &Path, mod_file: &Path, latest: &Latest, bytes: &[u8], book: &mut Book) -> Result<Done> {
    let mod_name = mod_file.file_name().context("no mod file")?.to_string_lossy().into_owned();
    let dir = mod_file.parent().context("no mod folder")?.to_path_buf();
    ensure!(dir.starts_with(root) && dir != root, "{mod_name} is not in a mods folder of this copy");
    let files = files_of(&mod_name, &latest.asset, bytes)?;
    let back = backup_dir(root, mod_file);
    if back.exists() {
        clean(&back)?;
        fs::remove_dir_all(&back)?;
    }
    fs::create_dir_all(&back)?;
    let mut undo = Undo { version: book.version(mod_file).map(str::to_owned), ..Default::default() };
    let mut kept = Vec::new();
    let result = (|| -> Result<()> {
        for (rel, data) in &files {
            let dst = dir.join(rel);
            if dst.is_file() {
                if KEPT.contains(&ext(&rel.to_string_lossy()).as_str()) {
                    kept.push(rel.to_string_lossy().into_owned());
                    continue;
                }
                if fs::read(&dst)? == *data {
                    continue;
                }
                let saved = back.join(rel);
                fs::create_dir_all(saved.parent().unwrap())?;
                fs::copy(&dst, &saved)?;
                undo.replaced.push(rel.clone());
            } else {
                undo.created.push(rel.clone());
            }
            write_file(&dst, data).with_context(|| format!("{} could not be replaced (is the game running?)", rel.display()))?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        let _ = put_back(&dir, &back, &undo);
        let _ = fs::remove_dir_all(&back);
        return Err(e);
    }
    fs::write(back.join("undo.json"), serde_json::to_vec_pretty(&undo)?)?;
    let written = undo.replaced.len() + undo.created.len();
    let src = book.mods.entry(key(mod_file)).or_default();
    if src.repo.is_empty() {
        src.repo = latest.repo.clone();
    }
    src.previous = undo.version.clone();
    src.version = Some(latest.version.clone());
    Ok(Done { version: latest.version.clone(), written, kept })
}

fn put_back(dir: &Path, back: &Path, undo: &Undo) -> Result<()> {
    for rel in &undo.replaced {
        write_file(&dir.join(rel), &fs::read(back.join(rel))?)?;
    }
    for rel in &undo.created {
        let p = dir.join(rel);
        if p.is_file() {
            clean(&p)?;
            fs::remove_file(p)?;
        }
    }
    Ok(())
}

pub fn can_roll_back(root: &Path, mod_file: &Path) -> bool {
    backup_dir(root, mod_file).join("undo.json").is_file()
}

/// Back to what the last update replaced. Returns the version it was, if known.
pub fn roll_back(root: &Path, mod_file: &Path, book: &mut Book) -> Result<Option<String>> {
    let back = backup_dir(root, mod_file);
    let undo: Undo = serde_json::from_slice(&fs::read(back.join("undo.json")).context("There is no earlier version kept")?)?;
    let dir = mod_file.parent().context("no mod folder")?;
    put_back(dir, &back, &undo)?;
    clean(&back)?;
    fs::remove_dir_all(&back)?;
    let src = book.mods.entry(key(mod_file)).or_default();
    src.version = undo.version.clone();
    src.previous = None;
    Ok(undo.version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    struct Http(BTreeMap<String, Vec<u8>>);
    impl HttpClient for Http {
        fn get_bytes(&self, url: &str, _max: usize) -> Result<Vec<u8>> {
            self.0.get(url).cloned().with_context(|| format!("404 {url}"))
        }
    }

    fn dll(tag: &[u8]) -> Vec<u8> {
        pe::synthetic_pe(0x8664, true, tag)
    }

    fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        let mut z = zip::ZipWriter::new(&mut buf);
        for (n, d) in files {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(d).unwrap();
        }
        z.finish().unwrap();
        buf.into_inner()
    }

    fn release(tag: &str, assets: &[(&str, &[u8])]) -> Vec<u8> {
        let a: Vec<_> = assets
            .iter()
            .map(|(n, d)| {
                serde_json::json!({"name": n, "size": d.len(), "digest": format!("sha256:{}", hex(d)),
                    "browser_download_url": format!("https://github.com/o/m/releases/download/{tag}/{n}")})
            })
            .collect();
        serde_json::to_vec(&serde_json::json!({"tag_name": tag, "html_url": "https://github.com/o/m/releases", "assets": a})).unwrap()
    }

    #[test]
    fn github_links_of_every_usual_shape_give_the_repository() {
        for link in ["https://github.com/0x000NULL/vicehook", "github.com/0x000NULL/vicehook/releases", " 0x000NULL/vicehook.git ", "https://www.github.com/0x000NULL/vicehook/"] {
            assert_eq!(parse_repo(link).unwrap(), "0x000NULL/vicehook", "{link}");
        }
        for bad in ["", "vicehook", "https://example.com/../x", "a b/c", "o/.."] {
            assert!(parse_repo(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_release_file_named_after_the_mod_with_fewest_other_words_is_chosen() {
        let names = [
            "ViceHook-0.28.1-windows-x64.zip", "ViceHook-0.28.1-windows-x64.zip.sha256", "ViceHook-loader-0.28.1-x64.zip",
            "ViceHook-dotnet-0.28.1-x64.zip", "ViceHook-conformance-0.28.1-x64.zip", "garage-1.2.0.zip", "vicehook-bundle.json",
        ];
        let assets: Vec<(&str, &[u8])> = names.iter().map(|n| (*n, b"x".as_slice())).collect();
        let l = parse_latest("0x000NULL/vicehook", "ViceHook.dll", &release("v0.28.1", &assets)).unwrap();
        assert_eq!((l.asset.as_str(), l.version.as_str()), ("ViceHook-0.28.1-windows-x64.zip", "0.28.1"));
        assert!(l.sha256.is_some() && l.sums_url.is_some());
        // A file named as the mod wins; a single file is taken; two equal fits are refused.
        let l = parse_latest("o/m", "Menu.asi", &release("1.2", &[("Menu.asi", b"a"), ("Menu-1.2.zip", b"b")])).unwrap();
        assert_eq!(l.asset, "Menu.asi");
        assert_eq!(parse_latest("o/m", "Menu.asi", &release("1.2", &[("release.zip", b"a")])).unwrap().asset, "release.zip");
        assert!(parse_latest("o/m", "Menu.asi", &release("1.2", &[("Menu-a.zip", b"a"), ("Menu-b.zip", b"b")])).is_err());
        assert!(parse_latest("o/m", "Menu.asi", &release("1.2", &[])).is_err());
    }

    #[test]
    fn versions_compare_by_their_numbers() {
        assert!(is_newer(Some("0.17.0"), "0.28.1"));
        assert!(is_newer(Some("1.9"), "1.10"));
        assert!(!is_newer(Some("1.10.0"), "1.10"));
        assert!(!is_newer(Some("2.0"), "1.9.9"));
        assert!(is_newer(None, "1.0"));
        assert!(is_newer(Some("beta"), "gamma") && !is_newer(Some("beta"), "Beta"));
    }

    #[test]
    fn a_file_that_does_not_match_its_checksum_is_never_installed() {
        let good = dll(b"new");
        let json = release("1.1", &[("Menu.asi", &good)]);
        let l = parse_latest("o/m", "Menu.asi", &json).unwrap();
        let ok = Http(BTreeMap::from([(l.url.clone(), good.clone())]));
        assert_eq!(download(&ok, &l).unwrap(), good);
        let bad = Http(BTreeMap::from([(l.url.clone(), dll(b"evil"))]));
        assert!(download(&bad, &l).unwrap_err().to_string().contains("checksum"));
        let none = Latest { sha256: None, sums_url: None, ..l };
        assert!(download(&ok, &none).unwrap_err().to_string().contains("no checksum"));
    }

    #[test]
    fn an_asi_update_replaces_it_keeps_the_old_one_and_rolls_back() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        let mods = root.join("bin/mods");
        fs::create_dir_all(&mods)?;
        let file = mods.join("Menu.asi");
        fs::write(&file, dll(b"old"))?;
        fs::create_dir_all(root.join("data/1234ABCD"))?;
        fs::write(root.join("data/1234ABCD/save0"), b"save")?;
        let new = dll(b"new");
        let l = parse_latest("o/m", "Menu.asi", &release("v1.1", &[("Menu.asi", &new)]))?;
        let mut book = Book::default();
        book.set_repo(&file, "https://github.com/o/m")?;
        let done = install(root, &file, &l, &new, &mut book)?;
        assert_eq!((done.version.as_str(), done.written), ("1.1", 1));
        assert_eq!(fs::read(&file)?, new);
        assert_eq!(book.version(&file), Some("1.1"));
        assert!(can_roll_back(root, &file));
        save(root, &book)?;
        assert_eq!(load(root), book);
        assert_eq!(roll_back(root, &file, &mut book)?, None);
        assert_eq!(fs::read(&file)?, dll(b"old"));
        assert_eq!(book.version(&file), None);
        assert!(!can_roll_back(root, &file));
        assert_eq!(fs::read(root.join("data/1234ABCD/save0"))?, b"save", "saves are never touched");
        Ok(())
    }

    #[test]
    fn a_zip_update_fills_the_mods_folder_but_keeps_the_players_settings() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        let mods = root.join("bin/mods");
        fs::create_dir_all(mods.join("Menu"))?;
        let file = mods.join("Menu.asi");
        fs::write(&file, dll(b"old"))?;
        fs::write(mods.join("Menu/outfits.ini"), b"mine")?;
        fs::write(mods.join("Menu/peds.txt"), b"old list")?;
        let new = dll(b"new");
        let z = zip(&[
            ("Menu-1.2/README.md", b"read me"),
            ("Menu-1.2/mods/MENU.ASI", &new),
            ("Menu-1.2/mods/Menu/outfits.ini", b"theirs"),
            ("Menu-1.2/mods/Menu/peds.txt", b"new list"),
            ("Menu-1.2/mods/Menu/banner.png", b"png"),
        ]);
        let l = parse_latest("o/m", "Menu.asi", &release("1.2", &[("Menu-1.2.zip", &z)]))?;
        let mut book = Book::default();
        let done = install(root, &file, &l, &z, &mut book)?;
        assert_eq!(done.kept, [Path::new("Menu").join("outfits.ini").to_string_lossy()]);
        assert_eq!(fs::read(&file)?, new);
        assert_eq!(fs::read(mods.join("Menu/outfits.ini"))?, b"mine");
        assert_eq!(fs::read(mods.join("Menu/peds.txt"))?, b"new list");
        assert!(mods.join("Menu/banner.png").is_file() && !mods.join("README.md").exists(), "only the files beside the mod");
        assert_eq!(book.repo(&file).as_deref(), Some("o/m"));
        roll_back(root, &file, &mut book)?;
        assert_eq!(fs::read(&file)?, dll(b"old"));
        assert_eq!(fs::read(mods.join("Menu/peds.txt"))?, b"old list");
        assert!(!mods.join("Menu/banner.png").exists());
        Ok(())
    }

    #[test]
    fn a_failed_update_puts_back_what_it_changed() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        let mods = root.join("bin/mods");
        fs::create_dir_all(&mods)?;
        let file = mods.join("Menu.asi");
        fs::write(&file, dll(b"old"))?;
        // A folder where a file of the release goes: that write fails after Menu.asi was replaced.
        fs::create_dir_all(mods.join("Menu/data.bin"))?;
        let new = dll(b"new");
        let z = zip(&[("Menu.asi", &new), ("Menu/data.bin", b"x")]);
        let l = parse_latest("o/m", "Menu.asi", &release("2.0", &[("Menu.zip", &z)]))?;
        let mut book = Book::default();
        assert!(install(root, &file, &l, &z, &mut book).is_err());
        assert_eq!(fs::read(&file)?, dll(b"old"));
        assert_eq!(book.version(&file), None);
        assert!(!can_roll_back(root, &file));
        Ok(())
    }

    #[test]
    fn known_mods_have_their_github_home_until_the_player_sets_another() {
        let mut book = Book::default();
        let hook = Path::new("bin/mods/ViceHook.dll");
        assert_eq!(book.repo(hook).as_deref(), Some("0x000NULL/vicehook"));
        assert_eq!(book.repo(Path::new("bin/mods/Other.asi")), None);
        book.set_repo(hook, "github.com/me/hook").unwrap();
        assert_eq!(book.repo(hook).as_deref(), Some("me/hook"));
    }
}
