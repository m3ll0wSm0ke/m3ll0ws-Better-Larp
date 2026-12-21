//! Passive background release update checker (dynamic `winhttp.dll` FFI, zero new crates)
//! and staged atomic zip updater that strictly preserves `data/` and `lmb.toml`.

use super::*;
use larp_settings::{legacy::parse_engine_version, semver::Version};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The release's own file list; it decides what a version switch may replace or remove.
pub const SUMS: &str = "bin/SHA256SUMS.txt";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseInfo {
    pub tag: String,
    pub version: String,
    pub notes: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub asset_sha256: Option<String>,
    #[serde(default)]
    pub prerelease: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpdateStatus {
    UpToDate(String),
    UpdateAvailable(ReleaseInfo),
    Skipped(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateApplyReport {
    pub files_updated: usize,
    pub awaiting_exit: bool,
    pub preserved_paths: Vec<String>,
    /// The replaced version, when it was kept for rolling back.
    #[serde(default)]
    pub kept_version: Option<String>,
}

pub trait HttpClient {
    fn get_bytes(&self, url: &str, max_bytes: usize) -> Result<Vec<u8>>;
    /// Same as `get_bytes`, counting received MiB in `progress`.
    fn get_with_progress(
        &self,
        url: &str,
        max_bytes: usize,
        _progress: &std::sync::atomic::AtomicUsize,
    ) -> Result<Vec<u8>> {
        self.get_bytes(url, max_bytes)
    }
    /// `len` bytes of the file from `start` on.
    fn get_range(&self, _url: &str, _start: u64, _len: usize) -> Result<Vec<u8>> {
        bail!("This client reads whole files only")
    }
}

/// Zero-dependency HTTP client backed by dynamic `winhttp.dll` FFI on Windows.
pub struct WinHttpClient;

impl HttpClient for WinHttpClient {
    fn get_bytes(&self, url: &str, max_bytes: usize) -> Result<Vec<u8>> {
        self.get_with_progress(url, max_bytes, &Default::default())
    }
    fn get_with_progress(
        &self,
        url: &str,
        max_bytes: usize,
        progress: &std::sync::atomic::AtomicUsize,
    ) -> Result<Vec<u8>> {
        #[cfg(windows)]
        {
            winhttp_get(url, max_bytes, progress, None)
        }
        #[cfg(not(windows))]
        {
            let _ = (url, max_bytes, progress);
            bail!("WinHTTP transport is only available on Windows")
        }
    }
    fn get_range(&self, url: &str, start: u64, len: usize) -> Result<Vec<u8>> {
        ensure!(len > 0, "Empty range");
        #[cfg(windows)]
        {
            let part = winhttp_get(url, len, &Default::default(), Some((start, start + len as u64 - 1)))?;
            ensure!(part.len() == len, "The download stopped early");
            Ok(part)
        }
        #[cfg(not(windows))]
        {
            let _ = (url, start);
            bail!("WinHTTP transport is only available on Windows")
        }
    }
}

#[cfg(windows)]
fn winhttp_get(
    url: &str,
    max_bytes: usize,
    progress: &std::sync::atomic::AtomicUsize,
    range: Option<(u64, u64)>,
) -> Result<Vec<u8>> {
    use std::ffi::c_void;
    use windows::{
        Win32::{
            Foundation::FreeLibrary,
            System::LibraryLoader::{GetProcAddress, LoadLibraryW},
        },
        core::{PCSTR, w},
    };

    type HInternet = *mut c_void;
    const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
    const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
    const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

    #[repr(C)]
    struct UrlComponents {
        dw_struct_size: u32,
        lpsz_scheme: *mut u16,
        dw_scheme_length: u32,
        n_scheme: i32,
        lpsz_host_name: *mut u16,
        dw_host_name_length: u32,
        n_port: u16,
        lpsz_user_name: *mut u16,
        dw_user_name_length: u32,
        lpsz_password: *mut u16,
        dw_password_length: u32,
        lpsz_url_path: *mut u16,
        dw_url_path_length: u32,
        lpsz_extra_info: *mut u16,
        dw_extra_info_length: u32,
    }

    type FnOpen = unsafe extern "system" fn(*const u16, u32, *const u16, *const u16, u32) -> HInternet;
    type FnSetTimeouts = unsafe extern "system" fn(HInternet, i32, i32, i32, i32) -> i32;
    type FnConnect = unsafe extern "system" fn(HInternet, *const u16, u16, u32) -> HInternet;
    type FnOpenRequest = unsafe extern "system" fn(
        HInternet,
        *const u16,
        *const u16,
        *const u16,
        *const u16,
        *const *const u16,
        u32,
    ) -> HInternet;
    type FnSendRequest =
        unsafe extern "system" fn(HInternet, *const u16, u32, *const c_void, u32, u32, usize) -> i32;
    type FnReceiveResponse = unsafe extern "system" fn(HInternet, *mut c_void) -> i32;
    type FnQueryHeaders =
        unsafe extern "system" fn(HInternet, u32, *const u16, *mut c_void, *mut u32, *mut u32) -> i32;
    type FnQueryDataAvailable = unsafe extern "system" fn(HInternet, *mut u32) -> i32;
    type FnReadData = unsafe extern "system" fn(HInternet, *mut c_void, u32, *mut u32) -> i32;
    type FnCloseHandle = unsafe extern "system" fn(HInternet) -> i32;
    type FnCrackUrl = unsafe extern "system" fn(*const u16, u32, u32, *mut UrlComponents) -> i32;

    ensure!(
        url.starts_with("https://"),
        "Updater only permits HTTPS URLs"
    );

    unsafe {
        let hmod = LoadLibraryW(w!("winhttp.dll")).context("Failed to load winhttp.dll")?;
        struct LibGuard(windows::Win32::Foundation::HMODULE);
        impl Drop for LibGuard {
            fn drop(&mut self) {
                unsafe {
                    let _ = FreeLibrary(self.0);
                }
            }
        }
        let _lib = LibGuard(hmod);

        macro_rules! sym {
            ($name:literal, $ty:ty) => {{
                let f = GetProcAddress(hmod, PCSTR(concat!($name, "\0").as_ptr()))
                    .with_context(|| format!("Missing WinHTTP symbol {}", $name))?;
                std::mem::transmute::<_, $ty>(f)
            }};
        }

        let p_open: FnOpen = sym!("WinHttpOpen", FnOpen);
        let p_timeouts: FnSetTimeouts = sym!("WinHttpSetTimeouts", FnSetTimeouts);
        let p_connect: FnConnect = sym!("WinHttpConnect", FnConnect);
        let p_open_req: FnOpenRequest = sym!("WinHttpOpenRequest", FnOpenRequest);
        let p_send: FnSendRequest = sym!("WinHttpSendRequest", FnSendRequest);
        let p_recv: FnReceiveResponse = sym!("WinHttpReceiveResponse", FnReceiveResponse);
        let p_headers: FnQueryHeaders = sym!("WinHttpQueryHeaders", FnQueryHeaders);
        let p_avail: FnQueryDataAvailable = sym!("WinHttpQueryDataAvailable", FnQueryDataAvailable);
        let p_read: FnReadData = sym!("WinHttpReadData", FnReadData);
        let p_close: FnCloseHandle = sym!("WinHttpCloseHandle", FnCloseHandle);
        let p_crack: FnCrackUrl = sym!("WinHttpCrackUrl", FnCrackUrl);

        struct HandleGuard(HInternet, FnCloseHandle);
        impl Drop for HandleGuard {
            fn drop(&mut self) {
                if !self.0.is_null() {
                    unsafe {
                        (self.1)(self.0);
                    }
                }
            }
        }

        let url_w: Vec<u16> = url.encode_utf16().chain(Some(0)).collect();
        let mut host_buf = vec![0u16; 256];
        let mut path_buf = vec![0u16; 2048];
        let mut extra_buf = vec![0u16; 1024];
        let mut comp = UrlComponents {
            dw_struct_size: std::mem::size_of::<UrlComponents>() as u32,
            lpsz_scheme: std::ptr::null_mut(),
            dw_scheme_length: 0,
            n_scheme: 0,
            lpsz_host_name: host_buf.as_mut_ptr(),
            dw_host_name_length: host_buf.len() as u32,
            n_port: 0,
            lpsz_user_name: std::ptr::null_mut(),
            dw_user_name_length: 0,
            lpsz_password: std::ptr::null_mut(),
            dw_password_length: 0,
            lpsz_url_path: path_buf.as_mut_ptr(),
            dw_url_path_length: path_buf.len() as u32,
            lpsz_extra_info: extra_buf.as_mut_ptr(),
            dw_extra_info_length: extra_buf.len() as u32,
        };
        ensure!(
            p_crack(url_w.as_ptr(), 0, 0, &mut comp) != 0,
            "WinHttpCrackUrl failed"
        );
        host_buf.truncate(comp.dw_host_name_length as usize);
        host_buf.push(0);
        let mut full_path = path_buf[..comp.dw_url_path_length as usize].to_vec();
        full_path.extend_from_slice(&extra_buf[..comp.dw_extra_info_length as usize]);
        if full_path.is_empty() {
            full_path.push(b'/' as u16);
        }
        full_path.push(0);

        let ua: Vec<u16> = "Better-Larp-Launcher/1.0\0".encode_utf16().collect();
        let h_session = p_open(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        );
        ensure!(!h_session.is_null(), "WinHttpOpen failed");
        let _g_session = HandleGuard(h_session, p_close);
        let _ = p_timeouts(h_session, 5000, 5000, 10000, 15000);

        let port = if comp.n_port == 0 { 443 } else { comp.n_port };
        let h_conn = p_connect(h_session, host_buf.as_ptr(), port, 0);
        ensure!(!h_conn.is_null(), "WinHttpConnect failed");
        let _g_conn = HandleGuard(h_conn, p_close);

        let verb: Vec<u16> = "GET\0".encode_utf16().collect();
        let h_req = p_open_req(
            h_conn,
            verb.as_ptr(),
            full_path.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        ensure!(!h_req.is_null(), "WinHttpOpenRequest failed");
        let _g_req = HandleGuard(h_req, p_close);

        // A redirect takes the header along.
        let headers: Vec<u16> = range.map_or_else(Vec::new, |(from, to)| {
            format!("Range: bytes={from}-{to}\0").encode_utf16().collect()
        });
        let (header, header_len) =
            if headers.is_empty() { (std::ptr::null(), 0) } else { (headers.as_ptr(), headers.len() as u32 - 1) };
        ensure!(
            p_send(h_req, header, header_len, std::ptr::null(), 0, 0, 0) != 0,
            "WinHttpSendRequest failed"
        );
        ensure!(
            p_recv(h_req, std::ptr::null_mut()) != 0,
            "WinHttpReceiveResponse failed"
        );

        let mut status: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        ensure!(
            p_headers(
                h_req,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                std::ptr::null(),
                (&mut status as *mut u32).cast(),
                &mut status_len,
                std::ptr::null_mut(),
            ) != 0,
            "WinHttpQueryHeaders failed"
        );
        let expected = if range.is_some() { 206 } else { 200 };
        ensure!(status == expected, "Unexpected HTTP status {status}");

        let mut out = Vec::new();
        loop {
            let mut avail: u32 = 0;
            ensure!(
                p_avail(h_req, &mut avail) != 0,
                "WinHttpQueryDataAvailable failed"
            );
            if avail == 0 {
                break;
            }
            let to_read = (avail as usize).min(65536);
            ensure!(
                out.len().saturating_add(to_read) <= max_bytes,
                "Download exceeded limit ({max_bytes} bytes)"
            );
            let mut chunk = vec![0u8; to_read];
            let mut got: u32 = 0;
            ensure!(
                p_read(h_req, chunk.as_mut_ptr().cast(), to_read as u32, &mut got) != 0,
                "WinHttpReadData failed"
            );
            if got == 0 {
                break;
            }
            out.extend_from_slice(&chunk[..got as usize]);
            progress.store(out.len() >> 20, std::sync::atomic::Ordering::Relaxed);
        }
        Ok(out)
    }
}

/// Parse GitHub / Gitea `/releases/latest` JSON payload into `ReleaseInfo`.
pub fn parse_release_json(bytes: &[u8]) -> Result<ReleaseInfo> {
    let v: serde_json::Value = serde_json::from_slice(bytes).context("Invalid release JSON")?;
    release_info(&v)
}

/// Parse a `/releases` list. Drafts and tags that are not versions are skipped.
pub fn parse_release_list(bytes: &[u8]) -> Result<Vec<ReleaseInfo>> {
    let v: Vec<serde_json::Value> =
        serde_json::from_slice(bytes).context("Invalid release list")?;
    Ok(v.iter()
        .filter(|r| r.get("draft").and_then(|d| d.as_bool()) != Some(true))
        .filter_map(|r| release_info(r).ok())
        .collect())
}

/// The update check for people who want pre-releases: GitHub's "latest" address never names one.
pub fn check_with_prereleases(
    current_version: &str,
    list_api: &str,
    client: &dyn HttpClient,
) -> Result<UpdateStatus> {
    let Some(current) = parse_engine_version(current_version) else {
        return Ok(UpdateStatus::Skipped(format!(
            "Unrecognized local version '{current_version}'"
        )));
    };
    let newest = parse_release_list(&client.get_bytes(list_api, 8 << 20)?)?
        .into_iter()
        .filter(|r| {
            matches!(
                larp_settings::legacy::check_engine_version(&r.tag),
                larp_settings::legacy::EngineCompat::V07(_)
            )
        })
        .filter_map(|r| Some((parse_engine_version(&r.tag)?, r)))
        .filter(|(v, _)| *v > current)
        .max_by(|a, b| a.0.cmp(&b.0));
    Ok(match newest {
        Some((_, info)) => UpdateStatus::UpdateAvailable(info),
        None => UpdateStatus::UpToDate(current.to_string()),
    })
}

fn release_info(v: &serde_json::Value) -> Result<ReleaseInfo> {
    let tag = v
        .get("tag_name")
        .and_then(|s| s.as_str())
        .context("Missing tag_name in release JSON")?
        .trim()
        .to_string();
    let ver = parse_engine_version(&tag)
        .with_context(|| format!("Invalid semver tag '{tag}'"))?;
    let notes = v
        .get("body")
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string();

    let mut asset_name = None;
    let mut asset_url = None;
    let mut asset_sha256 = None;
    if let Some(assets) = v.get("assets").and_then(|a| a.as_array()) {
        for asset in assets {
            let name = asset.get("name").and_then(|s| s.as_str()).unwrap_or("");
            let url = asset
                .get("browser_download_url")
                .and_then(|s| s.as_str())
                .unwrap_or("");
            let lower = name.to_ascii_lowercase();
            // The GPL source archive may sit next to the build.
            if lower.ends_with(".zip") && !lower.contains("source") && !url.is_empty() {
                asset_name = Some(name.to_string());
                asset_url = Some(url.to_string());
                asset_sha256 = asset
                    .get("digest")
                    .or_else(|| asset.get("sha256"))
                    .and_then(|s| s.as_str())
                    .map(|s| s.strip_prefix("sha256:").unwrap_or(s).trim().to_ascii_lowercase())
                    .filter(|s| larp_settings::hash(s));
                break;
            }
        }
    }

    Ok(ReleaseInfo {
        tag,
        version: ver.to_string(),
        notes,
        asset_name,
        asset_url,
        asset_sha256,
        prerelease: v.get("prerelease").and_then(|p| p.as_bool()) == Some(true),
    })
}

pub const EXTERNAL_UPDATER_VAR: &str = "RECOMPLAUNCHER";

pub fn startup_check_allowed(external_updater: Option<&std::ffi::OsStr>) -> bool {
    external_updater.is_none_or(|v| v != std::ffi::OsStr::new("1"))
}

/// Passive background update check comparing `current_version` against `release_api`
/// (with automatic `fallback_api` on primary error) using semver.
pub fn check_for_updates(
    current_version: &str,
    release_api: &str,
    fallback_api: Option<&str>,
    client: &dyn HttpClient,
) -> Result<UpdateStatus> {
    let Some(cur_ver) = parse_engine_version(current_version) else {
        return Ok(UpdateStatus::Skipped(format!(
            "Unrecognized local version '{current_version}'"
        )));
    };
    let payload = match client.get_bytes(release_api, 2 << 20) {
        Ok(b) => b,
        Err(primary_err) => {
            if let Some(fb) = fallback_api.filter(|s| !s.trim().is_empty()) {
                client.get_bytes(fb, 2 << 20).with_context(|| {
                    format!("Primary ({primary_err:#}) and fallback release checks failed")
                })?
            } else {
                return Err(primary_err);
            }
        }
    };
    let info = parse_release_json(&payload)?;
    let latest_ver = Version::parse(&info.version)?;
    if latest_ver > cur_ver {
        Ok(UpdateStatus::UpdateAvailable(info))
    } else {
        Ok(UpdateStatus::UpToDate(cur_ver.to_string()))
    }
}

fn is_protected_user_path(rel: &Path) -> bool {
    let Some(first) = rel.components().next() else {
        return true;
    };
    let s = first.as_os_str().to_string_lossy();
    s.eq_ignore_ascii_case("data")
        || s.eq_ignore_ascii_case("lmb.toml")
        || s.eq_ignore_ascii_case("settings-backup")
        || s.eq_ignore_ascii_case("logs")
        || s.eq_ignore_ascii_case("cache")
        || s.eq_ignore_ascii_case(crate::versions::DIR)
        || s.eq_ignore_ascii_case("vimp")
        || is_players_multiplayer_path(rel)
}

/// What the player (or a session) wrote beside the multiplayer programs: names, addresses, the hosted server's settings
/// and keys, and the list of mods to put back. The programs themselves come with a release.
fn is_players_multiplayer_path(rel: &Path) -> bool {
    let mut parts = rel.components().map(|c| c.as_os_str());
    parts.next().is_some_and(|c| c.eq_ignore_ascii_case("multiplayer"))
        && parts.next().is_some_and(|c| {
            ["config.ini", "launcher.json", "mods-installed.txt", "server", "personal"]
                .iter()
                .any(|own| c.eq_ignore_ascii_case(own))
        })
}

/// Mods and artwork: shipped with a release, but the player may change or remove them.
pub(crate) fn is_players_path(rel: &Path) -> bool {
    is_mod_path(rel) || is_artwork_path(rel)
}

fn is_artwork_path(rel: &Path) -> bool {
    let first = rel.components().next();
    first.is_some_and(|c| c.as_os_str().eq_ignore_ascii_case("artwork"))
}

fn is_mod_path(rel: &Path) -> bool {
    let mut parts = rel.components().map(|c| c.as_os_str());
    parts.next().is_some_and(|c| c.eq_ignore_ascii_case("bin"))
        && parts.next().is_some_and(|c| c.eq_ignore_ascii_case("mods"))
}

pub(crate) type Sums = std::collections::BTreeMap<PathBuf, String>;

fn parse_sums(raw: &[u8]) -> Result<Sums> {
    let mut out = Sums::new();
    for line in std::str::from_utf8(raw)?.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let (hash, path) = line.split_once("  ").context("Bad checksum line")?;
        ensure!(larp_settings::hash(hash), "Bad checksum");
        let rel = PathBuf::from(path.trim());
        validate_target(&rel)?;
        out.insert(rel, hash.to_owned());
    }
    Ok(out)
}

/// File list of the installed release, or `None` when it has none.
pub(crate) fn installed_sums(root: &Path) -> Result<Option<Sums>> {
    let path = inside(root, Path::new(SUMS))?;
    if !path.try_exists()? {
        return Ok(None);
    }
    Ok(parse_sums(&read(&path, 1 << 20)?).ok())
}

fn file_sha(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

/// A mod or picture the player edited, added or removed. A version switch leaves it as it is.
fn players_file(root: &Path, rel: &Path, installed: &Sums) -> Result<bool> {
    if !is_players_path(rel) {
        return Ok(false);
    }
    let path = inside(root, rel)?;
    let shipped = installed.get(rel);
    if !path.try_exists()? {
        return Ok(shipped.is_some());
    }
    Ok(shipped.is_none_or(|hash| file_sha(&path).map_or(true, |now| now != *hash)))
}

/// Version named inside a release package; also checks that it is a complete build.
pub(crate) fn package_version(zip_bytes: &[u8]) -> Result<String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes))?;
    let names: Vec<String> = archive.file_names().map(str::to_owned).collect();
    let find = |rel: &str| {
        names
            .iter()
            .find(|n| n.as_str() == rel || n.split_once('/').is_some_and(|(_, r)| r == rel))
            .with_context(|| format!("The package has no {rel}"))
    };
    for rel in [SUMS, "bin/larp.exe", "larp-launcher.exe"] {
        find(rel)?;
    }
    let mut raw = Vec::new();
    archive
        .by_name(find("bin/version.json")?)?
        .take(8192)
        .read_to_end(&mut raw)?;
    let v: serde_json::Value = serde_json::from_slice(&raw)?;
    Ok(v["version"].as_str().context("Missing version")?.to_owned())
}

#[derive(Serialize, Deserialize)]
struct Plan {
    files: Vec<PathBuf>,
    /// Files of the replaced release that the new one no longer has.
    remove: Vec<PathBuf>,
}

/// Verify SHA-256 (if supplied), extract a release `.zip` into a sibling staging folder,
/// and atomically replace files in `root` while STRICTLY preserving `data/` and `lmb.toml`.
pub fn apply_staged_update(
    root: &Path,
    zip_bytes: &[u8],
    expected_sha256: Option<&str>,
) -> Result<UpdateApplyReport> {
    if let Some(expected) = expected_sha256 {
        let actual = format!("{:x}", Sha256::digest(zip_bytes));
        ensure!(
            actual.eq_ignore_ascii_case(expected.trim()),
            "Update SHA-256 mismatch: expected {expected}, got {actual}"
        );
    }

    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes))?;
    // Detect optional single top-level wrapper folder inside the release archive.
    let mut top_dirs = std::collections::BTreeSet::new();
    let mut all_have_top = !archive.is_empty();
    for i in 0..archive.len() {
        let entry = archive.by_index(i)?;
        let Some(rel) = entry.enclosed_name() else {
            bail!("Unsafe path in update archive");
        };
        let mut comps = rel.components();
        match (comps.next(), comps.next()) {
            (Some(std::path::Component::Normal(first)), Some(_)) => {
                top_dirs.insert(first.to_os_string());
            }
            (Some(std::path::Component::Normal(first)), None) if entry.is_dir() => {
                top_dirs.insert(first.to_os_string());
            }
            _ => {
                all_have_top = false;
            }
        }
    }
    let strip_prefix_dir = (all_have_top && top_dirs.len() == 1).then(|| top_dirs.into_iter().next().unwrap());

    let _lock = lock(root, ".launcher-start.lock")?;
    crate::launch::ensure_idle(root)?;
    let pending = inside(root, Path::new(PENDING))?;
    ensure!(
        !pending.try_exists()?,
        "An update is pending. Restart the launcher."
    );
    let stage = tempfile::Builder::new()
        .prefix(".update-stage-")
        .tempdir_in(root)?;
    let files = stage.path().join("files");
    fs::create_dir(&files)?;
    fs::create_dir(stage.path().join("before"))?;
    let mut report = UpdateApplyReport::default();
    let mut paths = Vec::new();
    let mut names = std::collections::BTreeSet::new();
    let installed = installed_sums(root)?.unwrap_or_default();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if !entry.is_file() {
            continue;
        }
        let raw = entry
            .enclosed_name()
            .context("Unsafe path in update archive")?;
        let rel = match &strip_prefix_dir {
            Some(prefix) => raw.strip_prefix(prefix)?,
            None => raw.as_path(),
        };
        if is_protected_user_path(rel) {
            report
                .preserved_paths
                .push(rel.to_string_lossy().into_owned());
            continue;
        }
        validate_target(rel)?;
        let theirs = players_file(root, rel, &installed)?;
        ensure!(
            names.insert(rel.to_string_lossy().replace('\\', "/").to_lowercase()),
            "Duplicate update path"
        );
        let staged = inside(&files, rel)?;
        fs::create_dir_all(staged.parent().context("stage parent")?)?;
        let mut output = fs::File::create_new(&staged)?;
        ensure!(entry.size() <= 256 << 20, "Update file too large");
        let size = entry.size();
        ensure!(
            std::io::copy(&mut (&mut entry).take(size + 1), &mut output)? == size,
            "Incomplete update file"
        );
        output.sync_all()?;
        if theirs {
            report
                .preserved_paths
                .push(rel.to_string_lossy().into_owned());
            continue;
        }
        paths.push(rel.to_owned());
    }
    ensure!(!paths.is_empty(), "No installable files");
    paths.sort();
    let mut remove = Vec::new();
    let sums = inside(&files, Path::new(SUMS))?;
    if sums.try_exists()? {
        let sums = parse_sums(&read(&sums, 1 << 20)?)?;
        for (rel, hash) in &sums {
            let staged = inside(&files, rel)?;
            // A kept version holds these as the player had them; the whole package has its own checksum.
            ensure!(
                is_players_path(rel) ||
                staged.is_file() && file_sha(&staged)? == *hash,
                "The package is damaged: {}",
                rel.display()
            );
        }
        for (rel, hash) in &installed {
            let path = inside(root, rel)?;
            let known = names.contains(&rel.to_string_lossy().replace('\\', "/").to_lowercase());
            let launcher = rel.as_os_str().eq_ignore_ascii_case(crate::OLD_LAUNCHER_EXE)
                || rel.as_os_str().eq_ignore_ascii_case(crate::LAUNCHER_EXE);
            // Only untouched files of the old release go; anything changed is not ours to delete. Pictures always stay:
            // the player may have had the same one before it was shipped.
            if !known && !launcher && !is_artwork_path(rel) && path.is_file() && file_sha(&path)? == *hash {
                preflight_target(&path, false)?;
                remove.push(rel.clone());
            }
        }
    }
    let running = std::env::current_exe()?.canonicalize()?;
    let is_self = |dst: &Path| cfg!(windows) && dst.canonicalize().is_ok_and(|p| p == running);
    for rel in &paths {
        let dst = inside(root, rel)?;
        preflight_target(&dst, is_self(&dst))?;
        report.awaiting_exit |= is_self(&dst);
    }
    atomic(
        &stage.path().join("plan.json"),
        &serde_json::to_vec(&Plan {
            files: paths.clone(),
            remove,
        })?,
    )?;
    fs::rename(stage.path(), &pending)?;
    if report.awaiting_exit {
        #[cfg(windows)]
        if let Err(err) = start_update_helper(root) {
            retain_failed(root, &pending)?;
            return Err(err);
        }
    } else {
        finish_pending(root)?;
        report.files_updated = paths.len();
    }
    Ok(report)
}

const PENDING: &str = ".launcher-update";
#[cfg(windows)]
const HELPER: &str = ".lmb-update-helper.exe";

fn validate_target(rel: &Path) -> Result<()> {
    ensure!(!rel.as_os_str().is_empty() && !is_protected_user_path(rel));
    for component in rel.components() {
        let std::path::Component::Normal(name) = component else {
            bail!("Unsafe update path")
        };
        let name = name.to_str().context("Non-Unicode update path")?;
        ensure!(
            !name.starts_with('.') && !name.ends_with([' ', '.']) && !name.contains([':', '\\']),
            "Reserved update path"
        );
    }
    Ok(())
}

fn preflight_target(dst: &Path, running_image: bool) -> Result<()> {
    if dst.try_exists()? {
        let md = dst.metadata()?;
        ensure!(
            md.is_file() && !md.permissions().readonly(),
            "Cannot replace {}",
            dst.display()
        );
        if !running_image {
            let mut options = fs::OpenOptions::new();
            options.write(true);
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                // GENERIC_WRITE | DELETE. An open handle denying deletion prevents replacement.
                options.access_mode(0x40000000 | 0x00010000);
            }
            let handle = options
                .open(dst)
                .with_context(|| format!("File in use: {}{}", dst.display(), in_use_hint(dst)))?;
            handle
                .try_lock()
                .with_context(|| format!("File locked: {}", dst.display()))?;
        }
    }
    let parent = dst
        .ancestors()
        .skip(1)
        .find(|p| p.exists())
        .context("Missing install folder")?;
    tempfile::NamedTempFile::new_in(parent)
        .with_context(|| format!("Cannot write {}", parent.display()))?;
    Ok(())
}

/// What to close so a busy file can be replaced, for the message the player sees.
fn in_use_hint(dst: &Path) -> &'static str {
    let name = dst.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
    match name.as_str() {
        "vimp-server.exe" | "vimp-tunnel.exe" => {
            " · the multiplayer server is still running: stop hosting on the Multiplayer page, then update again"
        }
        "larp.exe" | "vimp.asi" | "vimp_stream.dll" | "vicehook.dll" => " · close the game, then update again",
        "larp-launcher.exe" | "better-larp-launcher.exe" => {
            " · another launcher window from this folder is open: close it, then update again"
        }
        _ => " · close the program using it, then update again",
    }
}

fn retain_failed(root: &Path, pending: &Path) -> Result<()> {
    fs::rename(pending, root.join(format!(".update-failed-{}", nonce())))?;
    Ok(())
}

fn rollback(root: &Path, pending: &Path, paths: &[PathBuf]) -> Result<()> {
    for rel in paths.iter().rev() {
        let staged = inside(&pending.join("files"), rel)?;
        if staged.try_exists()? {
            continue;
        }
        let dst = inside(root, rel)?;
        let old = inside(&pending.join("before"), rel)?;
        if old.try_exists()? {
            let temp = tempfile::NamedTempFile::new_in(dst.parent().context("destination")?)?;
            fs::copy(&old, temp.path())?;
            temp.as_file().sync_all()?;
            temp.persist(&dst)?;
        } else if dst.try_exists()? {
            fs::remove_file(dst)?;
        }
    }
    Ok(())
}

fn install_files(
    root: &Path,
    pending: &Path,
    paths: &[PathBuf],
    remove: &[PathBuf],
    install: impl Fn(&Path, &Path) -> std::io::Result<()>,
) -> Result<()> {
    for rel in paths {
        let dst = inside(root, rel)?;
        preflight_target(&dst, false)?;
        if dst.try_exists()? {
            let old = inside(&pending.join("before"), rel)?;
            fs::create_dir_all(old.parent().context("backup parent")?)?;
            fs::copy(&dst, &old)?;
            fs::OpenOptions::new().write(true).open(&old)?.sync_all()?;
            let staged = inside(&pending.join("files"), rel)?;
            fs::set_permissions(staged, dst.metadata()?.permissions())?;
        }
    }
    for rel in remove {
        let dst = inside(root, rel)?;
        if dst.try_exists()? {
            let old = inside(&pending.join("before"), rel)?;
            fs::create_dir_all(old.parent().context("backup parent")?)?;
            fs::copy(&dst, &old)?;
            fs::OpenOptions::new().write(true).open(&old)?.sync_all()?;
        }
    }
    atomic(&pending.join("applying"), b"1")?;
    for rel in paths {
        let src = inside(&pending.join("files"), rel)?;
        let dst = inside(root, rel)?;
        fs::create_dir_all(dst.parent().context("install folder")?)?;
        install(&src, &dst).with_context(|| format!("Replace {}", dst.display()))?;
    }
    for rel in remove {
        let dst = inside(root, rel)?;
        if dst.try_exists()? {
            fs::remove_file(&dst).with_context(|| format!("Remove {}", dst.display()))?;
        }
    }
    atomic(&pending.join("committed"), b"1")
}

fn finish_pending(root: &Path) -> Result<()> {
    let pending = inside(root, Path::new(PENDING))?;
    if !pending.try_exists()? {
        return Ok(());
    }
    let raw = read(&pending.join("plan.json"), 4 << 20)?;
    // A plan left by the Larp More Better launcher is a plain file list.
    let plan = match serde_json::from_slice::<Plan>(&raw) {
        Ok(plan) => plan,
        Err(_) => Plan {
            files: serde_json::from_slice(&raw)?,
            remove: vec![],
        },
    };
    let touched = [plan.files.as_slice(), plan.remove.as_slice()].concat();
    for rel in &touched {
        validate_target(rel)?;
    }
    if !pending.join("committed").try_exists()? {
        let result = if pending.join("applying").try_exists()? {
            Err(anyhow::anyhow!("Interrupted update"))
        } else {
            install_files(root, &pending, &plan.files, &plan.remove, |src, dst| {
                fs::rename(src, dst)
            })
        };
        if let Err(err) = result {
            if pending.join("applying").try_exists()? {
                rollback(root, &pending, &touched)
                    .with_context(|| format!("Recovery pending after {err:#}"))?;
            }
            retain_failed(root, &pending)?;
            return Err(err.context("Update stopped. Original installation preserved"));
        }
    }
    let committed = root.join(format!(".update-complete-{}", nonce()));
    fs::rename(pending, &committed)?;
    let _ = fs::remove_dir_all(committed);
    Ok(())
}

#[cfg(windows)]
fn start_update_helper(root: &Path) -> Result<()> {
    let helper = inside(root, Path::new(HELPER))?;
    let exe = std::env::current_exe()?;
    // The helper is a copy of the installed launcher. The downloaded executable is never run here.
    if !helper.try_exists()? || read(&helper, 64 << 20)? != read(&exe, 64 << 20)? {
        atomic(&helper, &read(&exe, 64 << 20)?)?;
    }
    std::process::Command::new(helper)
        .arg("--finish-update")
        .arg(std::process::id().to_string())
        .spawn()?;
    Ok(())
}

#[cfg(windows)]
pub fn finish_after_exit(root: &Path, parent: u32) -> Result<()> {
    use windows::Win32::{Foundation::*, System::Threading::*};
    ensure!(
        std::env::current_exe()?
            .file_name()
            .is_some_and(|n| n == HELPER)
    );
    unsafe {
        match OpenProcess(PROCESS_SYNCHRONIZE, false, parent) {
            Ok(handle) => {
                let wait = WaitForSingleObject(handle, INFINITE);
                CloseHandle(handle)?;
                ensure!(wait == WAIT_OBJECT_0, "Could not wait for launcher exit");
            }
            Err(e) if e.code() == windows::core::HRESULT::from_win32(ERROR_INVALID_PARAMETER.0) => {
            }
            Err(e) => return Err(e.into()),
        }
    }
    let _lock = lock(root, ".launcher-start.lock")?;
    crate::launch::ensure_idle(root)?;
    // Another copy of the launcher from this folder (both names are the same program) or a program it started may
    // still be closing: wait for the files instead of giving the update up on the first busy one. Nothing has been
    // replaced yet, so waiting is safe.
    wait_until_free(root, FREE_TRIES, std::time::Duration::from_secs(1));
    finish_pending(root)
}

/// How many seconds the update helper waits for the files of a pending update to be free.
const FREE_TRIES: u32 = 30;

/// The first file of the pending update that cannot be replaced now (in use, locked), or None when all can.
fn busy_target(root: &Path) -> Option<String> {
    let pending = inside(root, Path::new(PENDING)).ok()?;
    let raw = read(&pending.join("plan.json"), 4 << 20).ok()?;
    let plan = serde_json::from_slice::<Plan>(&raw)
        .or_else(|_| serde_json::from_slice(&raw).map(|files| Plan { files, remove: vec![] }))
        .ok()?;
    plan.files.iter().chain(&plan.remove).find_map(|rel| {
        let dst = inside(root, rel).ok()?;
        preflight_target(&dst, false).err().map(|e| format!("{e:#}"))
    })
}

/// Waits, `tries` times `pause` at most, until every file of the pending update is free. Returns the last problem
/// when one is left (finish_pending then stops with it and keeps the installation as it was).
fn wait_until_free(root: &Path, tries: u32, pause: std::time::Duration) -> Option<String> {
    let mut last = None;
    for attempt in 0..tries {
        last = busy_target(root);
        if last.is_none() {
            return None;
        }
        if attempt + 1 < tries {
            std::thread::sleep(pause);
        }
    }
    last
}

/// Left in the install folder by a folder rename that will reopen the launcher itself (rename.rs). The update helper
/// then does not open the launcher: a launcher running inside the folder would stop the rename, and the rename
/// script would open a second one when it gives up.
pub const RENAME_MARK: &str = ".launcher-rename-pending";

/// Whether the update helper should open the launcher again when it is done: not while an unfinished switch still
/// needs recovering, and not when a folder rename will open it.
pub fn helper_reopens(root: &Path) -> bool {
    !root.join(PENDING).exists() && !root.join(RENAME_MARK).exists()
}

/// Complete or recover an interrupted batch before opening any release files.
pub fn resume_update(root: &Path) -> Result<bool> {
    if !inside(root, Path::new(PENDING))?.try_exists()? {
        #[cfg(windows)]
        if let Ok(helper) = inside(root, Path::new(HELPER)) {
            let _ = fs::remove_file(helper);
        }
        return Ok(false);
    }
    let _lock = lock(root, ".launcher-start.lock")?;
    crate::launch::ensure_idle(root)?;
    #[cfg(windows)]
    start_update_helper(root)?;
    #[cfg(not(windows))]
    finish_pending(root)?;
    Ok(cfg!(windows))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockHttp {
        responses: Map<Result<Vec<u8>, String>>,
    }
    impl HttpClient for MockHttp {
        fn get_bytes(&self, url: &str, _max_bytes: usize) -> Result<Vec<u8>> {
            match self.responses.get(url) {
                Some(Ok(b)) => Ok(b.clone()),
                Some(Err(e)) => bail!("{e}"),
                None => bail!("404 {url}"),
            }
        }
    }

    fn update_archive(paths: &[&str]) -> Result<Vec<u8>> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for rel in paths {
            zip.start_file(
                format!("release/{rel}"),
                zip::write::SimpleFileOptions::default(),
            )?;
            zip.write_all(b"new")?;
        }
        Ok(zip.finish()?.into_inner())
    }

    #[test]
    fn later_readonly_target_preserves_entire_install() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let files = ["bin/larp.exe", "bin/version.json", "larp-launcher.exe"];
        fs::create_dir(root.join("bin"))?;
        for rel in files {
            fs::write(root.join(rel), b"old")?;
        }
        let last = root.join(files[2]);
        let original = last.metadata()?.permissions();
        let mut readonly = original.clone();
        readonly.set_readonly(true);
        fs::set_permissions(&last, readonly)?;
        let result = apply_staged_update(root, &update_archive(&files)?, None);
        fs::set_permissions(last, original)?;
        assert!(result.is_err());
        for rel in files {
            assert_eq!(fs::read(root.join(rel))?, b"old");
        }
        Ok(())
    }

    #[test]
    fn interrupted_batch_restores_replaced_files_and_removes_new_files() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let pending = root.join(PENDING);
        let paths: Vec<PathBuf> = [
            "bin/addon.dll",
            "bin/larp.exe",
            "bin/version.json",
            "larp-launcher.exe",
        ]
        .iter()
        .map(PathBuf::from)
        .collect();
        fs::create_dir(root.join("bin"))?;
        fs::create_dir_all(pending.join("files/bin"))?;
        fs::create_dir(pending.join("before"))?;
        for rel in &paths {
            fs::write(pending.join("files").join(rel), b"new")?;
            if rel != &paths[0] {
                fs::write(root.join(rel), b"original")?;
            }
        }
        atomic(&pending.join("plan.json"), &serde_json::to_vec(&paths)?)?;
        let fault = install_files(root, &pending, &paths, &[], |src, dst| {
            if dst.ends_with("larp-launcher.exe") {
                return Err(std::io::ErrorKind::PermissionDenied.into());
            }
            fs::rename(src, dst)
        });
        assert!(fault.is_err());
        assert_eq!(fs::read(root.join("bin/version.json"))?, b"new");
        assert!(finish_pending(root).is_err());
        assert!(!root.join(&paths[0]).exists());
        for rel in &paths[1..] {
            assert_eq!(fs::read(root.join(rel))?, b"original");
        }
        assert!(!pending.exists());
        assert!(fs::read_dir(root)?.flatten().any(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with(".update-failed-")
        }));
        Ok(())
    }

    #[test]
    fn startup_check_yields_only_to_recomplauncher_one() {
        use std::ffi::OsStr;
        assert_eq!(EXTERNAL_UPDATER_VAR, "RECOMPLAUNCHER");
        assert!(!startup_check_allowed(Some(OsStr::new("1"))));
        for other in ["", "0", "true", "11", " 1"] {
            assert!(startup_check_allowed(Some(OsStr::new(other))), "{other:?}");
        }
        assert!(startup_check_allowed(None));
    }

    #[test]
    fn semver_update_check_and_fallback() -> Result<()> {
        let primary = "https://primary.test/latest";
        let fallback = "https://fallback.test/latest";
        let body = br#"{
            "tag_name": "v0.7.2",
            "body": "Bugfixes and faster prewarm",
            "assets": [
                {"name": "lmb-v0.7.2.zip", "browser_download_url": "https://fallback.test/lmb-v0.7.2.zip"}
            ]
        }"#;
        let client = MockHttp {
            responses: Map::from([
                (primary.into(), Err("timeout".into())),
                (fallback.into(), Ok(body.to_vec())),
            ]),
        };

        let status = check_for_updates("v0.7.0", primary, Some(fallback), &client)?;
        match status {
            UpdateStatus::UpdateAvailable(info) => {
                assert_eq!(info.tag, "v0.7.2");
                assert_eq!(info.version, "0.7.2");
                assert_eq!(info.asset_name.as_deref(), Some("lmb-v0.7.2.zip"));
            }
            other => panic!("expected UpdateAvailable, got {other:?}"),
        }

        let same = check_for_updates("v0.7.2", fallback, None, &client)?;
        assert_eq!(same, UpdateStatus::UpToDate("0.7.2".into()));

        let newer = check_for_updates("v0.7.3", fallback, None, &client)?;
        assert_eq!(newer, UpdateStatus::UpToDate("0.7.3".into()));
        Ok(())
    }

    #[test]
    fn prerelease_check_takes_the_newest_engine_release() -> Result<()> {
        let body = br#"[
            {"tag_name": "launcher-preview-2", "prerelease": true, "assets": []},
            {"tag_name": "v0.7.0-better.3", "prerelease": false, "assets": []},
            {"tag_name": "v0.7.0-better.10", "prerelease": true, "assets": []},
            {"tag_name": "v0.7.0-better.11", "draft": true, "prerelease": true, "assets": []}
        ]"#;
        let client = MockHttp {
            responses: Map::from([("list".into(), Ok(body.to_vec()))]),
        };
        match check_with_prereleases("0.7.0-better.4", "list", &client)? {
            UpdateStatus::UpdateAvailable(r) => {
                assert!(r.prerelease && r.version == "0.7.0-better.10")
            }
            other => panic!("expected an update, got {other:?}"),
        }
        assert_eq!(
            check_with_prereleases("0.7.0-better.10", "list", &client)?,
            UpdateStatus::UpToDate("0.7.0-better.10".into())
        );
        Ok(())
    }

    #[test]
    fn staged_update_verifies_sha256_and_strictly_preserves_data_and_lmb_toml() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        fs::create_dir_all(root.join("data/1234ABCD/saves"))?;
        fs::create_dir_all(root.join("bin"))?;
        fs::write(root.join("lmb.toml"), "[meta]\nprofile = \"ps5-pro\"\n")?;
        fs::write(root.join("data/1234ABCD/saves/slot0.sav"), b"keep-save")?;
        fs::write(root.join("bin/version.json"), br#"{"version":"v0.7.0"}"#)?;

        let mut zip_buf = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut zip_buf);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("lmb-v0.7.2/bin/version.json", opts)?;
            zw.write_all(br#"{"version":"v0.7.2"}"#)?;
            zw.start_file("lmb-v0.7.2/lmb.toml", opts)?;
            zw.write_all(b"SHOULD NOT OVERWRITE")?;
            zw.start_file("lmb-v0.7.2/data/1234ABCD/saves/slot0.sav", opts)?;
            zw.write_all(b"SHOULD NOT OVERWRITE SAVE")?;
            zw.finish()?;
        }
        let zip_bytes = zip_buf.into_inner();
        let good_sha = format!("{:x}", Sha256::digest(&zip_bytes));

        // Bad SHA-256 must be rejected
        assert!(apply_staged_update(root, &zip_bytes, Some(&"0".repeat(64))).is_err());

        // Good SHA-256 updates bin/version.json while strictly preserving lmb.toml and data/
        let report = apply_staged_update(root, &zip_bytes, Some(&good_sha))?;
        assert_eq!(report.files_updated, 1);
        assert_eq!(report.preserved_paths.len(), 2);
        assert_eq!(
            fs::read_to_string(root.join("bin/version.json"))?,
            r#"{"version":"v0.7.2"}"#
        );
        assert_eq!(
            fs::read_to_string(root.join("lmb.toml"))?,
            "[meta]\nprofile = \"ps5-pro\"\n"
        );
        assert_eq!(
            fs::read(root.join("data/1234ABCD/saves/slot0.sav"))?,
            b"keep-save"
        );
        Ok(())
    }

    #[test]
    fn updates_leave_multiplayer_sessions_and_settings_alone() {
        for own in ["vimp/Jay/data/x", "multiplayer/config.ini", "Multiplayer/Server/server.cfg", "multiplayer/launcher.json"] {
            assert!(is_protected_user_path(Path::new(own)), "{own}");
        }
        for shipped in ["multiplayer/vimp.exe", "multiplayer/vimp-server.exe", "multiplayer/client.sha256", "bin/larp.exe"] {
            assert!(!is_protected_user_path(Path::new(shipped)), "{shipped}");
        }
    }
}

#[cfg(all(test, windows))]
mod helper_tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    /// A pending update whose plan replaces `rel`, with the file there in the install.
    fn pending_with(root: &Path, rel: &str) -> Result<()> {
        let pending = root.join(PENDING);
        fs::create_dir_all(pending.join("files"))?;
        fs::create_dir_all(pending.join("before"))?;
        fs::write(pending.join("files").join(rel), b"new")?;
        fs::write(root.join(rel), b"old")?;
        fs::write(pending.join("plan.json"), serde_json::to_vec(&Plan { files: vec![rel.into()], remove: vec![] })?)?;
        Ok(())
    }

    /// Opened with no sharing, as a running program holds its own executable.
    fn hold(path: &Path) -> Result<fs::File> {
        Ok(fs::OpenOptions::new().read(true).share_mode(0).open(path)?)
    }

    #[test]
    fn the_helper_waits_for_a_busy_file_instead_of_giving_up() -> Result<()> {
        let dir = tempfile::tempdir()?;
        pending_with(dir.path(), "larp-launcher.exe")?;
        let held = hold(&dir.path().join("larp-launcher.exe"))?;
        let busy = busy_target(dir.path()).expect("held: busy");
        assert!(busy.contains("File in use") && busy.contains("another launcher window"), "{busy}");
        // Still held after every try: the last problem comes back, and nothing was replaced.
        let left = wait_until_free(dir.path(), 2, std::time::Duration::from_millis(50));
        assert!(left.is_some_and(|l| l.contains("larp-launcher.exe")));
        assert_eq!(fs::read(dir.path().join(PENDING).join("files/larp-launcher.exe"))?, b"new");
        // Let go while the helper waits: it goes on.
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(held);
        });
        assert_eq!(wait_until_free(dir.path(), 20, std::time::Duration::from_millis(100)), None);
        release.join().unwrap();
        finish_pending(dir.path())?;
        assert_eq!(fs::read(dir.path().join("larp-launcher.exe"))?, b"new");
        Ok(())
    }

    #[test]
    fn the_helper_reopens_the_launcher_only_when_no_rename_will() -> Result<()> {
        let dir = tempfile::tempdir()?;
        assert!(helper_reopens(dir.path()));
        fs::write(dir.path().join(RENAME_MARK), b"1")?;
        assert!(!helper_reopens(dir.path()), "the rename script opens it");
        fs::remove_file(dir.path().join(RENAME_MARK))?;
        fs::create_dir(dir.path().join(PENDING))?;
        assert!(!helper_reopens(dir.path()), "an unfinished switch needs recovering first");
        Ok(())
    }

    #[test]
    fn a_busy_file_says_what_to_close() {
        assert!(in_use_hint(Path::new(r"C:\x\multiplayer\vimp-server.exe")).contains("stop hosting"));
        assert!(in_use_hint(Path::new(r"C:\x\bin\larp.exe")).contains("close the game"));
        assert!(in_use_hint(Path::new(r"C:\x\Better-Larp-Launcher.exe")).contains("another launcher window"));
        assert!(in_use_hint(Path::new(r"C:\x\README.txt")).contains("close the program"));
    }
}
