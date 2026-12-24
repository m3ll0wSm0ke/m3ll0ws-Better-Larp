//! m3ll0w's Better Larp: updates for the player's own mods from their GitHub releases (owner, 2026-12-21).
//!
//! Each mod file (`bin\mods\MangoMenu.asi`) can have a GitHub repository; the newest release's file for it is
//! downloaded, checked against the SHA-256 GitHub gives for it, and put in the mod's folder. What it replaces is kept
//! for one step back; the player's own settings files (`.ini`, `.json`, ...) are never replaced; nothing outside the
//! mod's folder is touched (saves stay where they are). Sources and installed versions:
//! `mods\.versions\updates.json`, beside the VISE updater's rollback.

use super::{pe, safe_rel_path};
use crate::{clean, updater::{HttpClient, UpdateStage}};
use anyhow::{Context, Result, anyhow, bail, ensure};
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
/// Mods whose GitHub home is known (file name, owner/repository, the release file's name when it is another mod's):
/// used until the player sets another.
pub const KNOWN: &[(&str, &str, &str)] = &[
    ("vicehook.dll", "0x000NULL/vicehook", ""),
    ("vicemenu.asi", "0x000NULL/vicehook", "ViceHook"),
    ("unbound.asi", "m3ll0wSm0ke/UNBOUND", ""),
    // Better Larp's MangoMenu (am-not-a-dog's bridge and character creator) comes with each Better Larp release, as a
    // file of its own: Lorkydey's has neither, so an update from there would take the creator away (2026-12-24).
    ("mangomenu.asi", BETTER_LARP, ""),
    ("viper_asi.dll", "viper-community/viper", ""),
];

const BETTER_LARP: &str = "m3ll0wSm0ke/m3ll0ws-Better-Larp";
/// Homes known before, taken as the known one now (the player did not choose them: they were the default).
const MOVED: &[(&str, &str)] = &[("mangomenu.asi", "Lorkydey/MangoMenu")];

fn known(k: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    KNOWN.iter().find(|(n, _, _)| *n == k)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub repo: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub previous: Option<String>,
    /// Found by a GitHub search by name only: used once the player says it is this mod.
    #[serde(default)]
    pub guess: bool,
    /// Searched on GitHub and not found (searched again when the player checks this mod).
    #[serde(default)]
    pub not_found: bool,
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
            .filter(|r| !r.is_empty() && !MOVED.iter().any(|(n, old)| *n == k && r.eq_ignore_ascii_case(old)))
            .or_else(|| known(&k).map(|(_, r, _)| (*r).to_owned()))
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
        entry.guess = false;
        entry.not_found = false;
        Ok(repo)
    }
    /// Whether the mod's repository was only guessed by its name and waits for the player's OK.
    pub fn is_guess(&self, mod_file: &Path) -> bool {
        self.mods.get(&key(mod_file)).is_some_and(|s| s.guess && !s.repo.is_empty())
    }
    pub fn not_found(&self, mod_file: &Path) -> bool {
        self.mods.get(&key(mod_file)).is_some_and(|s| s.not_found) && self.repo(mod_file).is_none()
    }
    /// The player says the guessed repository is this mod.
    pub fn confirm(&mut self, mod_file: &Path) {
        if let Some(s) = self.mods.get_mut(&key(mod_file)) {
            s.guess = false;
        }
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
    parse_latest_for(repo, mod_name, None, json)
}

/// As [`parse_latest`]; `hint` names the release file when the mod comes inside another's (ViceMenu in ViceHook's).
fn parse_latest_for(repo: &str, mod_name: &str, hint: Option<&str>, json: &[u8]) -> Result<Latest> {
    let v: serde_json::Value = serde_json::from_slice(json).context("GitHub's answer is not a release")?;
    let tag = v["tag_name"].as_str().context("The release has no tag")?.trim().to_owned();
    ensure!(!tag.is_empty(), "The release has no tag");
    let page = v["html_url"].as_str().unwrap_or_default().to_owned();
    let assets: Vec<&serde_json::Value> = v["assets"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
    let name_of = |a: &serde_json::Value| a["name"].as_str().unwrap_or_default().to_owned();
    let usable: Vec<&serde_json::Value> =
        assets.iter().copied().filter(|a| ["zip", "asi", "dll"].contains(&ext(&name_of(a)).as_str())).collect();
    let stem = hint.unwrap_or(mod_name.rsplit_once('.').map_or(mod_name, |(s, _)| s)).to_ascii_lowercase();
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

fn github(http: &dyn HttpClient, url: &str) -> Result<Vec<u8>> {
    http.get_bytes_with_headers(url, MAX_RELEASE_JSON, &[("Accept", "application/vnd.github+json")]).map_err(|e| {
        let t = format!("{e:#}");
        if t.contains("403") || t.contains("429") {
            anyhow!("GitHub's limit of checks per hour is reached: try again later")
        } else {
            e
        }
    })
}

/// The newest full release in a release list, else the newest pre-release (some mods only publish betas).
pub fn newest_release(list: &[u8]) -> Result<Vec<u8>> {
    let v: serde_json::Value = serde_json::from_slice(list).context("GitHub's answer is not a release list")?;
    let all: Vec<&serde_json::Value> =
        v.as_array().map(|a| a.iter().filter(|r| !r["draft"].as_bool().unwrap_or(false)).collect()).unwrap_or_default();
    let pick = all.iter().find(|r| !r["prerelease"].as_bool().unwrap_or(false)).or(all.first()).context("No release on GitHub")?;
    Ok(serde_json::to_vec(pick)?)
}

pub fn check(http: &dyn HttpClient, repo: &str, mod_file: &Path) -> Result<Latest> {
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=10");
    let list = github(http, &url).with_context(|| format!("No release of {repo} found on GitHub"))?;
    let release = newest_release(&list).with_context(|| format!("{repo} has no release on GitHub"))?;
    let mod_name = mod_file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let hint = known(&key(mod_file)).map(|(_, _, a)| *a).filter(|a| !a.is_empty());
    parse_latest_for(repo, &mod_name, hint, &release)
}

/// A mod's home found by a GitHub search by its name: `exact` when the release has a file of the mod's own name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub repo: String,
    pub exact: bool,
    pub latest: Latest,
}

/// Searches GitHub for the mod by its name. A repository counts when its newest release has a file of exactly the
/// mod's name (`viper_asi.dll`), or, as a guess for the player to confirm, when the repository has the mod's name
/// and a release file named after it.
pub fn find(http: &dyn HttpClient, mod_file: &Path) -> Result<Option<Found>> {
    let mod_name = mod_file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let stem = mod_name.rsplit_once('.').map_or(mod_name.as_str(), |(s, _)| s).to_owned();
    let q: String = stem.chars().filter(|c| c.is_ascii_alphanumeric() || "-_".contains(*c)).collect();
    ensure!(!q.is_empty(), "{mod_name} has no name to search for");
    let json = github(http, &format!("https://api.github.com/search/repositories?q={q}&per_page=4"))?;
    let v: serde_json::Value = serde_json::from_slice(&json).context("GitHub's search answer cannot be read")?;
    let mut guess = None;
    for item in v["items"].as_array().into_iter().flatten().take(4) {
        let (Some(repo), Some(name)) = (item["full_name"].as_str(), item["name"].as_str()) else { continue };
        if parse_repo(repo).is_err() {
            continue;
        }
        let Ok(latest) = check(http, repo, mod_file) else { continue };
        if latest.asset.eq_ignore_ascii_case(&mod_name) {
            return Ok(Some(Found { repo: repo.to_owned(), exact: true, latest }));
        }
        if guess.is_none() && name.eq_ignore_ascii_case(&stem) {
            guess = Some(Found { repo: repo.to_owned(), exact: false, latest });
        }
    }
    Ok(guess)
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

/// Where a mod's updates come from: its link or a known home; else a GitHub search by its name (once, unless `again`).
/// A search's exact find is used and kept; a guess is kept for the player to confirm.
pub fn source(http: &dyn HttpClient, mod_file: &Path, book: &mut Book, again: bool) -> Result<Option<(String, Option<Latest>)>> {
    if let Some(repo) = book.repo(mod_file) {
        return Ok(Some((repo, None)));
    }
    if book.not_found(mod_file) && !again {
        return Ok(None);
    }
    let entry_key = key(mod_file);
    match find(http, mod_file)? {
        Some(f) => {
            book.mods.insert(entry_key, Source { repo: f.repo.clone(), guess: !f.exact, ..Default::default() });
            Ok(Some((f.repo, Some(f.latest))))
        }
        None => {
            book.mods.insert(entry_key, Source { not_found: true, ..Default::default() });
            Ok(None)
        }
    }
}

/// What one mod's check found.
pub fn check_one(http: &dyn HttpClient, mod_file: &Path, book: &mut Book, again: bool) -> Result<Latest> {
    match source(http, mod_file, book, again)? {
        Some((_, Some(latest))) => Ok(latest),
        Some((repo, None)) => check(http, &repo, mod_file),
        None => bail!("Not found on GitHub: paste its link if it has one"),
    }
}

/// What "Update all mods" did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct AllDone {
    pub updated: Vec<(String, String)>,
    pub current: Vec<String>,
    pub to_confirm: Vec<(String, String)>,
    pub not_found: Vec<String>,
    pub failed: Vec<(String, String)>,
    pub latest: Vec<(String, Result<Latest, String>)>,
}

/// Checks every mod and installs each newer one (checksum, kept settings and one step back as for one mod). A guessed
/// home is only checked: it waits for the player's OK. `idle` is asked before each install (the game must be shut);
/// `say` hears each step with the mod's number and name.
pub fn update_all(
    http: &dyn HttpClient,
    root: &Path,
    files: &[PathBuf],
    book: &mut Book,
    idle: &dyn Fn() -> Result<()>,
    say: &dyn Fn(UpdateStage, usize, &str),
) -> AllDone {
    let mut done = AllDone::default();
    for (at, file) in files.iter().enumerate() {
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        say(UpdateStage::Checking, at + 1, &name);
        let latest = match check_one(http, file, book, false) {
            Ok(l) => l,
            Err(e) => {
                if book.not_found(file) {
                    done.not_found.push(name);
                } else {
                    done.failed.push((name, format!("{e:#}")));
                }
                continue;
            }
        };
        done.latest.push((key(file), Ok(latest.clone())));
        if !is_newer(book.version(file), &latest.version) {
            done.current.push(name);
        } else if book.is_guess(file) {
            done.to_confirm.push((name, latest.repo.clone()));
        } else {
            say(UpdateStage::Downloading, at + 1, &name);
            let r = idle().and_then(|_| download(http, &latest)).and_then(|b| {
                say(UpdateStage::Applying, at + 1, &name);
                install(root, file, &latest, &b, book)
            });
            match r {
                Ok(d) => done.updated.push((name, d.version)),
                Err(e) => done.failed.push((name, format!("{e:#}"))),
            }
        }
    }
    done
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
                // Another mod's program beside it (UNBOUND's zip has ViceHook.dll and ViceMenu.asi, ViceHook's has
                // ViceLua.asi and more) is that mod's to update or to add: never put in with this one.
                let n = rel.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
                if n != mod_name.to_lowercase() && (ext(&n) == "asi" || (ext(&n) == "dll" && known(&n).is_some())) {
                    continue;
                }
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
    let local = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("larp").join("mods"));
    ensure!(
        (dir.starts_with(root) && dir != root) || local.is_some_and(|l| dir.starts_with(l)),
        "{mod_name} is not in a mods folder of this copy"
    );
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

/// The release's own copy of the menu with the character creator, outside the mods folder.
pub const SHIPPED_MENU: &str = "bin/menu/MangoMenu.asi";

/// What became of an installed MangoMenu that is not the release's.
#[derive(Debug, PartialEq, Eq)]
pub enum Menu {
    /// Replaced by the release's; the one before is one step back.
    Replaced,
    /// Left alone: the player linked it to a repository of their own choice.
    Theirs(String),
}

/// A MangoMenu the player had before Better Larp shipped one stays through every update (updates keep the player's
/// mods), and it has no character creator (owner, 2026-12-24). So the launcher looks when it opens: once for each menu
/// that ships, so Roll back stays the player's choice. One that is off or was removed is left like that.
pub fn renew_menu(root: &Path, version: &str) -> Result<Option<Menu>> {
    let Ok(ours) = fs::read(root.join(SHIPPED_MENU)) else { return Ok(None) };
    let seen = root.join("mods").join(".versions").join("menu-seen.txt");
    let sha = format!("{:x}", Sha256::digest(&ours));
    if fs::read_to_string(&seen).is_ok_and(|s| s.trim() == sha) {
        return Ok(None);
    }
    let mut book = load(root);
    let mut out = None;
    for file in ["bin/mods/MangoMenu.asi", "mods/MangoMenu.asi"].map(|f| root.join(f)) {
        if !file.is_file() || fs::read(&file)? == ours {
            continue;
        }
        let repo = book.repo(&file).unwrap_or_default();
        if !repo.eq_ignore_ascii_case(BETTER_LARP) {
            out = Some(Menu::Theirs(repo));
            continue;
        }
        let latest = Latest {
            repo,
            version: version.trim_start_matches(['v', 'V']).to_owned(),
            asset: "MangoMenu.asi".into(),
            url: String::new(),
            size: ours.len() as u64,
            sha256: Some(sha.clone()),
            sums_url: None,
            page: String::new(),
        };
        install(root, &file, &latest, &ours, &mut book)?;
        save(root, &book)?;
        out = Some(Menu::Replaced);
    }
    fs::create_dir_all(seen.parent().context("no versions folder")?)?;
    fs::write(&seen, &sha)?;
    Ok(out)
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

    #[test]
    fn an_older_menu_is_renewed_once_and_the_players_choices_stay() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let (old, new, newer) = (dll(b"lorkydey"), dll(b"creator"), dll(b"creator 2"));
        let file = root.join("bin/mods/MangoMenu.asi");
        fs::create_dir_all(root.join("bin/mods/MangoMenu")).unwrap();
        fs::create_dir_all(root.join("bin/menu")).unwrap();
        fs::write(root.join("bin/mods/MangoMenu/settings.ini"), "a=mine").unwrap();
        fs::write(&file, &old).unwrap();
        assert_eq!(renew_menu(root, "v1.20.5").unwrap(), None, "a release without a menu of its own");
        fs::write(root.join(SHIPPED_MENU), &new).unwrap();
        let mut book = Book::default();
        book.mods.insert("mangomenu.asi".into(), Source { repo: "Lorkydey/MangoMenu".into(), version: Some("1.1.0-beta.25".into()), ..Default::default() });
        save(root, &book).unwrap();
        assert_eq!(renew_menu(root, "v1.20.5").unwrap(), Some(Menu::Replaced));
        assert!(fs::read(&file).unwrap() == new);
        assert_eq!(fs::read_to_string(root.join("bin/mods/MangoMenu/settings.ini")).unwrap(), "a=mine");
        assert_eq!(load(root).version(&file), Some("1.20.5"));
        // going back is the player's choice, until another menu ships
        let mut book = load(root);
        roll_back(root, &file, &mut book).unwrap();
        save(root, &book).unwrap();
        assert!(fs::read(&file).unwrap() == old);
        assert_eq!(renew_menu(root, "v1.20.5").unwrap(), None);
        assert!(fs::read(&file).unwrap() == old);
        fs::write(root.join(SHIPPED_MENU), &newer).unwrap();
        // linked by the player to another repository: theirs
        let mut book = load(root);
        book.set_repo(&file, "someone/MangoFork").unwrap();
        save(root, &book).unwrap();
        assert_eq!(renew_menu(root, "v1.20.6").unwrap(), Some(Menu::Theirs("someone/MangoFork".into())));
        assert!(fs::read(&file).unwrap() == old);
        assert_eq!(renew_menu(root, "v1.20.6").unwrap(), None, "said once");
        // removed or off: stays so
        fs::remove_file(&file).unwrap();
        fs::remove_file(root.join("mods/.versions/menu-seen.txt")).unwrap();
        assert_eq!(renew_menu(root, "v1.20.6").unwrap(), None);
        assert!(!file.exists());
    }

    #[test]
    fn mangomenu_comes_from_better_larp_even_where_lorkydeys_was_kept() {
        let mango = Path::new("bin/mods/MangoMenu.asi");
        let mut book = Book::default();
        assert_eq!(book.repo(mango).as_deref(), Some(BETTER_LARP));
        // a book from before, holding the old default home
        book.mods.insert("mangomenu.asi".into(), Source { repo: "Lorkydey/MangoMenu".into(), version: Some("1.1.0-beta.24".into()), ..Default::default() });
        assert_eq!(book.repo(mango).as_deref(), Some(BETTER_LARP));
        assert!(is_newer(book.version(mango), "1.20.2"), "the first Better Larp MangoMenu replaces Lorkydey's");
        // one the player links on purpose stays theirs
        book.set_repo(mango, "github.com/someone/MangoFork").unwrap();
        assert_eq!(book.repo(mango).as_deref(), Some("someone/MangoFork"));
        // the release's own MangoMenu.asi is chosen over the Better Larp zip
        let json = release("v1.20.2", &[("Better-Larp-2.0.2.zip", b"z"), ("MangoMenu.asi", b"m"), ("mangomenu-character-creator.patch", b"p")]);
        let latest = parse_latest(BETTER_LARP, "MangoMenu.asi", &json).unwrap();
        assert_eq!((latest.asset.as_str(), latest.version.as_str()), ("MangoMenu.asi", "1.20.2"));
    }

    fn list(releases: &[(&str, bool, &[(&str, &[u8])])]) -> Vec<u8> {
        let all: Vec<serde_json::Value> = releases
            .iter()
            .map(|(tag, pre, assets)| {
                let mut r: serde_json::Value = serde_json::from_slice(&release(tag, assets)).unwrap();
                r["prerelease"] = (*pre).into();
                r
            })
            .collect();
        serde_json::to_vec(&all).unwrap()
    }
    fn releases_url(repo: &str) -> String {
        format!("https://api.github.com/repos/{repo}/releases?per_page=10")
    }

    #[test]
    fn a_full_release_wins_and_a_mod_with_only_betas_gets_its_newest_beta() {
        let (a, b) = (dll(b"a"), dll(b"b"));
        let mixed = list(&[("v2.0-beta", true, &[("Menu.asi", &b)]), ("v1.5", false, &[("Menu.asi", &a)])]);
        let betas = list(&[("v1.1.0-beta.25", true, &[("Menu.asi", &b)]), ("v1.1.0-beta.24", true, &[("Menu.asi", &a)])]);
        let http = Http(BTreeMap::from([(releases_url("o/full"), mixed), (releases_url("o/betas"), betas)]));
        assert_eq!(check(&http, "o/full", Path::new("Menu.asi")).unwrap().version, "1.5");
        assert_eq!(check(&http, "o/betas", Path::new("Menu.asi")).unwrap().version, "1.1.0-beta.25");
    }

    #[test]
    fn another_mods_program_in_the_zip_is_never_put_in() -> Result<()> {
        // As UNBOUND's release: its ASI with ViceHook.dll, ViceMenu.asi and a new settings file beside it.
        let (unb, hook, menu) = (dll(b"unbound"), dll(b"hook"), dll(b"menu"));
        let z = zip(&[("UNBOUND-0.6/mods/UNBOUND.asi", &unb), ("UNBOUND-0.6/mods/ViceHook.dll", &hook),
            ("UNBOUND-0.6/mods/ViceMenu.asi", &menu), ("UNBOUND-0.6/mods/UNBOUND/data.txt", b"d")]);
        let files = files_of("UNBOUND.asi", "UNBOUND-0.6.zip", &z)?;
        let names: Vec<String> = files.iter().map(|(p, _)| p.to_string_lossy().replace('\\', "/")).collect();
        assert_eq!(names, ["UNBOUND.asi", "UNBOUND/data.txt"]);
        // ViceMenu comes in ViceHook's release: found by the hint, only its own file taken.
        let vz = zip(&[("bin/ViceHook.dll", &hook), ("bin/ViceMenu.asi", &menu), ("bin/ViceLua.asi", &unb)]);
        let rel = list(&[("v0.28.1", false, &[("ViceHook-0.28.1-windows-x64.zip", &vz), ("ViceHook-loader-0.28.1-x64.zip", b"l")])]);
        let http = Http(BTreeMap::from([(releases_url("0x000NULL/vicehook"), rel)]));
        let l = check(&http, "0x000NULL/vicehook", Path::new("bin/mods/ViceMenu.asi"))?;
        assert_eq!(l.asset, "ViceHook-0.28.1-windows-x64.zip");
        let files = files_of("ViceMenu.asi", &l.asset, &vz)?;
        assert_eq!(files.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>(), [PathBuf::from("ViceMenu.asi")]);
        Ok(())
    }

    #[test]
    fn update_all_updates_linked_mods_finds_new_ones_and_asks_before_a_guess() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        let mods = root.join("bin/mods");
        fs::create_dir_all(&mods)?;
        let (old, new) = (dll(b"old"), dll(b"new"));
        let names = ["Linked.asi", "Exact.dll", "Guessed.asi", "Nowhere.asi", "Current.asi"];
        for n in names {
            fs::write(mods.join(n), &old)?;
        }
        let mut book = Book::default();
        book.set_repo(&mods.join("Linked.asi"), "me/linked")?;
        book.set_repo(&mods.join("Current.asi"), "me/current")?;
        book.mods.get_mut("current.asi").unwrap().version = Some("2.0".into());
        let search = |items: &[(&str, &str)]| {
            let i: Vec<_> = items.iter().map(|(f, n)| serde_json::json!({"full_name": f, "name": n})).collect();
            serde_json::to_vec(&serde_json::json!({"items": i})).unwrap()
        };
        let s = |q: &str| format!("https://api.github.com/search/repositories?q={q}&per_page=4");
        let http = Http(BTreeMap::from([
            (releases_url("me/linked"), list(&[("v1.1", false, &[("Linked.asi", &new)])])),
            (releases_url("me/current"), list(&[("v2.0", false, &[("Current.asi", &new)])])),
            // Exact: a repository of another name whose release has a file named exactly as the mod.
            (s("Exact"), search(&[("x/unrelated", "unrelated"), ("frame/work", "work")])),
            (releases_url("frame/work"), list(&[("v0.3", false, &[("Exact.dll", &new), ("core.dll", &new)])])),
            // Guess: a repository of the mod's name with a zip named after it.
            (s("Guessed"), search(&[("someone/Guessed", "Guessed")])),
            (releases_url("someone/Guessed"), list(&[("v1.0", false, &[("Guessed-v1.0-win64.zip", &zip(&[("Guessed.asi", &new)]))])])),
            (s("Nowhere"), search(&[])),
            ("https://github.com/o/m/releases/download/v1.1/Linked.asi".into(), new.clone()),
            ("https://github.com/o/m/releases/download/v0.3/Exact.dll".into(), new.clone()),
            ("https://github.com/o/m/releases/download/v1.0/Guessed-v1.0-win64.zip".into(), zip(&[("Guessed.asi", &new)])),
        ]));
        let files: Vec<PathBuf> = names.iter().map(|n| mods.join(n)).collect();
        let said = std::cell::RefCell::new(vec![]);
        let done = update_all(&http, root, &files, &mut book, &|| Ok(()), &|s, n, name| said.borrow_mut().push((s, n, name.to_owned())));
        assert!(files.iter().enumerate().all(|(i, f)| said.borrow().iter().any(|(s, n, name)| *s == UpdateStage::Checking && *n == i + 1 && f.ends_with(name))));
        assert_eq!(said.borrow().iter().filter(|s| s.0 == UpdateStage::Applying).count(), done.updated.len());
        assert_eq!(done.updated, [("Linked.asi".to_owned(), "1.1".to_owned()), ("Exact.dll".to_owned(), "0.3".to_owned())], "{done:?}");
        assert_eq!(done.to_confirm, [("Guessed.asi".to_owned(), "someone/Guessed".to_owned())]);
        assert_eq!(done.not_found, ["Nowhere.asi"]);
        assert_eq!(done.current, ["Current.asi"]);
        assert!(done.failed.is_empty(), "{:?}", done.failed);
        assert_eq!(fs::read(mods.join("Exact.dll"))?, new);
        assert_eq!(fs::read(mods.join("Guessed.asi"))?, old, "a guess is never installed without the player's OK");
        assert_eq!(book.repo(&mods.join("Exact.dll")).as_deref(), Some("frame/work"));
        // Once confirmed, the next run updates it; the mod not found is not searched again.
        book.confirm(&mods.join("Guessed.asi"));
        let said = std::cell::RefCell::new(vec![]);
        let done = update_all(&http, root, &files, &mut book, &|| Ok(()), &|s, n, name| said.borrow_mut().push((s, n, name.to_owned())));
        assert!(files.iter().enumerate().all(|(i, f)| said.borrow().iter().any(|(s, n, name)| *s == UpdateStage::Checking && *n == i + 1 && f.ends_with(name))));
        assert_eq!(said.borrow().iter().filter(|s| s.0 == UpdateStage::Applying).count(), done.updated.len());
        assert_eq!(done.updated, [("Guessed.asi".to_owned(), "1.0".to_owned())]);
        assert_eq!(fs::read(mods.join("Guessed.asi"))?, new);
        // The game running stops every install.
        fs::write(mods.join("Linked.asi"), &old)?;
        book.mods.get_mut("linked.asi").unwrap().version = None;
        let done = update_all(&http, root, &files[..1], &mut book, &|| bail!("Close the game first"), &|_, _, _| {});
        assert_eq!(done.failed.len(), 1);
        assert_eq!(fs::read(mods.join("Linked.asi"))?, old);
        Ok(())
    }
}
