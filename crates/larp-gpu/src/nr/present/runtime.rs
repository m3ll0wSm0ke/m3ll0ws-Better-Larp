//! Finding, checking and owning the openNR build of the DLSS 5 model (adapted from VODKA; see [`super`]).
mod caller;
mod digest;
mod direct;

use super::{Host, Map, OnceLock, succeeded};
use crate::dlss::{CreateFeature, DestroyParams, EvaluateFeature, Ngx, ReleaseFeature};
use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::{AsRawHandle, RawHandle};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Arc;
use windows::Win32::Graphics::Direct3D12::ID3D12GraphicsCommandList;
use windows::core::Interface;

const RUNTIME: &str = "nvngx_dlssnr.dll";
const MISSING: &str = "Put the openNR nvngx_dlssnr.dll into bin\\dlss-nr-compat";
const NO_NGX: &str = "The NVIDIA NGX core is unavailable";
const NOT_LOCAL: &str = "Use absolute local NGX model folders without redirects";
const UNVERIFIED: &str = "Cannot verify all local copies of nvngx_dlssnr.dll";

const BAD_HASH: &str = "bin\\dlss-nr-compat has another nvngx_dlssnr.dll than openNR 310.9.16";
pub(super) const UPDATE: &str = "Update the NVIDIA driver to 610.88 or newer";
pub(super) const OUT_OF_DATE: u32 = 0xBAD0_000C;
const MIN_DRIVER: u32 = 61088;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Card {
    Legacy,
    Ada,
    Blackwell,
}

fn without_mobile_suffix<'a>(model: &'a [&'a str]) -> &'a [&'a str] {
    match model {
        [base @ .., "LAPTOP" | "MOBILE", "GPU"] | [base @ .., "LAPTOP" | "MOBILE"] => base,
        _ => model,
    }
}

// Workstation
// numbers overlap across architectures, so require the full family branding.
fn workstation_card(model: &[&str]) -> Option<Card> {
    match model {
        ["PRO", "6000", "BLACKWELL", "WORKSTATION", "EDITION"]
        | [
            "PRO",
            "6000",
            "BLACKWELL",
            "MAX-Q",
            "WORKSTATION",
            "EDITION",
        ]
        | ["PRO", "4000", "BLACKWELL", "SFF", "EDITION"] => return Some(Card::Blackwell),
        _ => {}
    }
    match without_mobile_suffix(model) {
        [
            "A400" | "A500" | "A1000" | "A2000" | "A3000" | "A4000" | "A4500" | "A5000" | "A5500"
            | "A6000",
        ]
        | ["A1000", "6GB"]
        | ["A2000", "8GB" | "12GB"]
        | ["A3000", "12GB"] => Some(Card::Legacy),
        [
            "2000" | "3000" | "3500" | "4000" | "5000" | "6000",
            "ADA",
            tail @ ..,
        ]
        | ["4000", "SFF", "ADA", tail @ ..]
            if matches!(tail, [] | ["GENERATION"]) =>
        {
            Some(Card::Ada)
        }
        [
            "PRO",
            "500" | "1000" | "2000" | "3000" | "4000" | "4500" | "5000" | "6000",
            "BLACKWELL",
            tail @ ..,
        ] if matches!(tail, [] | ["GENERATION"]) => Some(Card::Blackwell),
        _ => None,
    }
}

fn card(nvidia: bool, wine: bool, name: &str) -> Option<Card> {
    if !nvidia || wine {
        return None;
    }
    let name = name.to_ascii_uppercase();
    let parts: Vec<_> = name
        .trim_end_matches('\0')
        .split_ascii_whitespace()
        .collect();
    let parts = parts.strip_prefix(&["NVIDIA"]).unwrap_or(&parts);
    if let ["RTX", workstation @ ..] = parts {
        return workstation_card(workstation);
    }
    let geforce = parts.iter().position(|word| *word == "GEFORCE")?;
    let ["RTX", model, tail @ ..] = &parts[geforce + 1..] else {
        return None;
    };
    let digits = model
        .strip_suffix("TI")
        .or_else(|| model.strip_suffix('D'))
        .unwrap_or(model);
    match digits.as_bytes() {
        // Preserve eligibility for unusual names, but grant the native 2x
        // exception only to recognizable GeForce models (#3824).
        [b'4', b'0', b'5'..=b'9', b'0']
            if geforce == 0
                && matches!(
                    without_mobile_suffix(tail),
                    [] | ["TI" | "D" | "SUPER"] | ["TI", "SUPER"]
                ) =>
        {
            Some(Card::Ada)
        }
        [b'2'..=b'4', b'0', b'1'..=b'9', b'0'..=b'9'] => Some(Card::Legacy),
        [b'5', b'0', b'1'..=b'9', b'0'..=b'9'] => Some(Card::Blackwell),
        _ => None,
    }
}

fn drive_letter(path: &Path) -> Option<u8> {
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return None;
    };
    match prefix.kind() {
        Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => Some(drive),
        _ => None,
    }
}

// Reject UNC, network drives, SUBST aliases and ambiguous relative locations
// before walking any directories. NGX's global search policy is unchanged.
fn local(path: &Path) -> bool {
    let Some(drive) = drive_letter(path) else {
        return false;
    };
    if !path.has_root()
        || !path.components().skip(2).all(
            |c| matches!(c, Component::Normal(name) if !name.as_encoded_bytes().contains(&b':')),
        )
    {
        return false;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryDosDeviceW(name: *const u16, target: *mut u16, len: u32) -> u32;
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    let name = [u16::from(drive), b':' as u16, 0];
    let mut target = [0u16; 1024];
    // SAFETY: terminated drive name and writable buffer. The first string
    // is the current mapping. Require a direct device, never a path alias.
    let n = unsafe { QueryDosDeviceW(name.as_ptr(), target.as_mut_ptr(), target.len() as u32) };
    let first = target[..n as usize]
        .split(|&c| c == 0)
        .next()
        .unwrap_or_default();
    let device = String::from_utf16_lossy(first);
    if !device
        .strip_prefix(r"\Device\")
        .is_some_and(|s| !s.is_empty() && !s.contains('\\'))
    {
        return false;
    }
    let root = [u16::from(drive), b':' as u16, b'\\' as u16, 0];
    // SAFETY: a terminated drive root. Only removable, fixed or RAM disks.
    matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 6)
}

// Pin every checked component against rename and reparse changes until
// NGX has finished using the search path, including delayed feature loads.
struct LocalCopy {
    _parents: Vec<File>,
    model: File,
}

fn check_component(
    attributes: u32,
    is_directory: bool,
    directory: bool,
) -> Result<(), &'static str> {
    const REPARSE_POINT: u32 = 0x400;
    if attributes & REPARSE_POINT != 0 || is_directory != directory {
        return Err(NOT_LOCAL);
    }
    Ok(())
}

fn open_component(path: &Path, directory: bool) -> Result<Option<File>, &'static str> {
    const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const SHARE_READ: u32 = 1;
    const SHARE_WRITE: u32 = 2;
    let mut options = OpenOptions::new();
    options
        .read(true)
        .share_mode(SHARE_READ)
        .custom_flags(OPEN_REPARSE_POINT | BACKUP_SEMANTICS);
    if directory {
        // Include FILE_LIST_DIRECTORY so the share is enforced even for an
        // ancestor whose attributes alone would need no share. Without
        // FILE_SHARE_DELETE no folder of the path can be moved, deleted or
        // swapped for a link while it is held. FILE_SHARE_WRITE lets other
        // files inside it be renamed: with read alone, no program (the game
        // saving lmb.toml or settings.ini, Explorer) could rename a file in
        // the install folder, its bin, the Desktop, the user folder or C:\
        // for the whole run. The runtime itself stays held read-only.
        options.access_mode(0x81); // FILE_READ_ATTRIBUTES | FILE_LIST_DIRECTORY
        options.share_mode(SHARE_READ | SHARE_WRITE);
    }
    let file = match options.open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(UNVERIFIED),
    };
    let metadata = file.metadata().map_err(|_| UNVERIFIED)?;
    check_component(metadata.file_attributes(), metadata.is_dir(), directory)?;
    Ok(Some(file))
}

fn resolved_path(file: &File) -> Result<PathBuf, &'static str> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFinalPathNameByHandleW(file: isize, path: *mut u16, len: u32, flags: u32) -> u32;
    }
    let mut path = vec![0u16; 32768];
    // SAFETY: live handle and writable UTF-16 buffer. Zero flags request
    // the normalized DOS path of the open file.
    let n = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle() as isize,
            path.as_mut_ptr(),
            path.len() as u32,
            0,
        )
    } as usize;
    if n == 0 || n >= path.len() {
        return Err(UNVERIFIED);
    }
    Ok(std::ffi::OsString::from_wide(&path[..n]).into())
}

fn file_id(file: &File) -> Result<[u64; 3], &'static str> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandleEx(
            file: RawHandle,
            class: i32,
            data: *mut u8,
            size: u32,
        ) -> i32;
    }
    // FILE_ID_INFO contains a volume serial and a 128-bit file ID.
    let mut id = [0u64; 3];
    // SAFETY: FileIdInfo (18), live handle, aligned output of the exact size.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            18,
            id.as_mut_ptr().cast(),
            size_of_val(&id) as u32,
        )
    };
    (ok != 0).then_some(id).ok_or(UNVERIFIED)
}

fn same_location(path: &Path, resolved: &Path) -> bool {
    // The handle uses a verbatim drive prefix even for an ordinary DOS
    // path. Compare the drive and each component, preserving non-UTF8 names.
    let name = |c: Component<'_>| c.as_os_str().to_ascii_lowercase();
    local(resolved)
        && drive_letter(resolved) == drive_letter(path)
        && resolved
            .components()
            .skip(2)
            .map(name)
            .eq(path.components().skip(2).map(name))
}

fn local_copy(dir: &Path) -> Result<Option<LocalCopy>, &'static str> {
    if !local(dir) {
        return Err(NOT_LOCAL);
    }
    // OPEN_REPARSE_POINT protects only the last component of an open.
    // Walk outwards from the drive root, never opening a child of a link.
    let mut parents = Vec::new();
    for parent in dir.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let Some(handle) = open_component(parent, true)? else {
            return Ok(None);
        };
        parents.push(handle);
    }
    let path = dir.join(RUNTIME);
    let Some(model) = open_component(&path, false)? else {
        return Ok(None);
    };
    if !same_location(&path, &resolved_path(&model)?) {
        return Err(NOT_LOCAL);
    }
    Ok(Some(LocalCopy {
        _parents: parents,
        model,
    }))
}

impl LocalCopy {
    fn recheck(&self, path: &Path) -> Result<(), &'static str> {
        let verified = open_component(path, false)?.ok_or(UNVERIFIED)?;
        if file_id(&verified)? != file_id(&self.model)? {
            return Err(UNVERIFIED);
        }
        Ok(())
    }
}

struct Compatibility {
    copy: LocalCopy,
    path: PathBuf,
}

fn compatibility(program: &Path) -> Result<Compatibility, &'static str> {
    // NGX search overrides never select an unsigned runtime.
    let dir = program.join("dlss-nr-compat");
    let copy = local_copy(&dir)?.ok_or(MISSING)?;
    // Hash the pinned file itself. Never reopen by name to read the bytes.
    let hash = digest::sha256(&copy.model).ok_or(UNVERIFIED)?;
    if !digest::allowed(&hash) {
        return Err(BAD_HASH);
    }
    let path = dir.join(RUNTIME);
    copy.recheck(&path)?;
    Ok(Compatibility { copy, path })
}

// NvAPI_SYS_GetDriverAndBranchVersion (nvapi_interface.h). The minimum
// follows the Windows driver gate in OptiScaler-NR-PreSR-MFG #60. Forcing
// direct mode on drivers without Feature 18 support can hang the GPU.
fn driver_version() -> Option<u32> {
    let ptr = crate::nvapi::query_interface(0x2926_AAAD)?;
    let mut version = 0;
    let mut branch = [0u8; 64];
    // SAFETY: NvU32* and NvAPI_ShortString outputs of this query.
    let get: unsafe extern "C" fn(*mut u32, *mut u8) -> i32 = unsafe { std::mem::transmute(ptr) };
    // SAFETY: both outputs have the sizes declared by NVAPI.
    let status = unsafe { get(&mut version, branch.as_mut_ptr()) };
    (status == 0 && version != 0).then_some(version)
}

#[derive(Default, Clone, Copy)]
struct Capabilities {
    available: Option<i32>,
    needs_driver: Option<i32>,
    init_result: Option<u32>,
}

impl Capabilities {
    fn needs_update(self) -> bool {
        self.needs_driver.is_some_and(|v| v != 0) || self.init_result == Some(OUT_OF_DATE)
    }
}

/// Whether this card and driver may use the openNR build.
fn admit(card: Card, driver: Option<u32>, caps: Capabilities) -> Result<(), &'static str> {
    if driver.is_some_and(|v| v < MIN_DRIVER) || caps.needs_update() {
        return Err(UPDATE);
    }
    if card == Card::Blackwell {
        return Err("RTX 50 cards use NVIDIA's own signed model");
    }
    // A missing driver version cannot establish that direct mode is safe.
    driver.ok_or("Cannot verify NVIDIA driver version for openNR")?;
    Ok(())
}

// NGX owns all parameter maps, including those passed to openNR. Never
// destroy one through a feature DLL. Each map has a single owner.
struct Parameters {
    map: Map,
    destroy: DestroyParams,
}

// SAFETY: private maps accessed only under the NGX lock.
unsafe impl Send for Parameters {}
// SAFETY: all map reads, writes and destruction are serialized by that lock.
unsafe impl Sync for Parameters {}

impl Parameters {
    fn new(ngx: &Ngx) -> Result<Self, &'static str> {
        let _held = crate::dlss::lock();
        let mut params = std::ptr::null_mut();
        // SAFETY: the core writes a private capability map.
        let result = unsafe { (ngx.capability)(&mut params) };
        if result == OUT_OF_DATE {
            return Err(UPDATE);
        }
        if !succeeded(result) || params.is_null() {
            return Err("NGX capability query failed");
        }
        Ok(Self {
            map: Map {
                params,
                layout: ngx.layout,
            },
            destroy: ngx.destroy,
        })
    }

    fn probe(&self) -> Capabilities {
        let _held = crate::dlss::lock();
        Capabilities {
            available: self.map.get_i32(c"DLSSNR.Available"),
            needs_driver: self.map.get_i32(c"DLSSNR.NeedsUpdatedDriver"),
            init_result: self
                .map
                .get_i32(c"DLSSNR.FeatureInitResult")
                .map(|v| v as u32),
        }
    }
}

impl Drop for Parameters {
    fn drop(&mut self) {
        let _held = crate::dlss::lock();
        // SAFETY: unique map, destroyed by its allocating core.
        unsafe { (self.destroy)(self.map.params) };
    }
}

#[derive(Debug)]
pub(super) struct Evidence {
    model: String,
    card: Card,
    driver: Option<u32>,
}

impl Evidence {
    pub(super) fn describe(&self) -> String {
        format!(
            "model={:?} card={:?} driver={:?}",
            self.model, self.card, self.driver
        )
    }

    pub(super) fn blocked(&self) -> bool {
        self.conflict(
            super::DIRECT_LEGACY.load(std::sync::atomic::Ordering::Relaxed),
            crate::mfg::external_loaded() || crate::mfg::winmm_proxy_loaded() || crate::mfg::gate_patched(),
            || {
                let wanted = if crate::slfg::live() {
                    crate::dlssfg::asked_count()
                } else {
                    crate::dlssfg::asked_of_dlss()
                };
                dlss_fg_count(wanted, crate::dlssfg::running(), crate::dlssfg::generated_each())
            },
        )
    }

    fn conflict(&self, allow: bool, resident: bool, generated: impl FnOnce() -> u32) -> bool {
        if allow || !resident {
            return false;
        }
        // PR #3790 (@HombaGay420): Ada generates one frame natively even
        // with MFG Unlocker resident. Only higher counts need the unlocker.
        match self.card {
            Card::Legacy => generated() > 0,
            Card::Ada => generated() > 1,
            Card::Blackwell => false,
        }
    }
}

// NR runs before the presenter applies a switch. Cover both sides of it.
fn dlss_fg_count(wanted: u32, running: Option<crate::dlssfg::Generator>, active: u32) -> u32 {
    if running == Some(crate::dlssfg::Generator::Dlss) {
        wanted.max(active)
    } else {
        wanted
    }
}

struct Selection {
    evidence: Evidence,
    compat: Compatibility,
    ngx: &'static Ngx,
}

fn discover(host: &Host) -> Result<Selection, &'static str> {
    let desc = host
        .nr_adapter()
        .ok_or("Cannot identify the selected GPU")?;
    let model = String::from_utf16_lossy(&desc.Description)
        .trim_end_matches('\0')
        .to_owned();
    let card = card(desc.VendorId == 0x10DE, crate::host::on_wine(), &model)
        .ok_or("Requires a GeForce RTX or RTX workstation card on native Windows")?;
    let ngx = crate::dlss::ngx().ok_or(NO_NGX)?;
    let exe = std::env::current_exe().map_err(|_| "Cannot locate the program folder")?;
    let program = exe.parent().ok_or("Cannot locate the program folder")?;
    let driver = driver_version();
    if driver.is_some_and(|v| v < MIN_DRIVER) {
        return Err(UPDATE);
    }
    let caps = Parameters::new(ngx)?.probe();
    admit(card, driver, caps)?;
    let compat = compatibility(program)?;
    tracing::info!(?card, ?driver, ngx_offers = ?caps.available, "DLSS neural rendering: openNR runtime found and checked");
    Ok(Selection {
        evidence: Evidence {
            model,
            card,
            driver,
        },
        compat,
        ngx,
    })
}

fn selection(host: &Host) -> Result<&'static Selection, &'static str> {
    // Keep the checked paths pinned for delayed loads and subsequent toggles.
    // The direct device session, in contrast, lives only until fence retirement.
    static CHECK: OnceLock<Result<Selection, &'static str>> = OnceLock::new();
    CHECK
        .get_or_init(|| discover(host))
        .as_ref()
        .map_err(|e| *e)
}

pub(super) fn check(host: &Host) -> Result<&'static Evidence, &'static str> {
    selection(host).map(|s| &s.evidence)
}

pub(super) struct Calls {
    create: CreateFeature,
    evaluate: EvaluateFeature,
    release: ReleaseFeature,
}

pub(super) struct Backend<Owner = direct::Session> {
    calls: Calls,
    _owner: Owner,
}

impl<Owner> Backend<Owner> {
    fn call<T>(&self, call: impl FnOnce(&Calls) -> T) -> T {
        caller::scoped(|| call(&self.calls))
    }
}

impl Backend {
    // A change of FG while arming the marker is a reversible pause.
    pub(super) fn open(host: &Host) -> Result<Option<Self>, String> {
        let selection = selection(host)?;
        if selection.evidence.blocked() {
            return Ok(None);
        }
        let (calls, owner) = direct::Session::open(&selection.compat, &host.device, selection.ngx)?;
        Ok(Some(Self { calls, _owner: owner }))
    }
}

/// A private map and handle always travel with their creator, including
/// creation failures and resizes when old and new lists overlap.
pub(super) struct Feature<Owner = direct::Session> {
    params: Parameters,
    session: Arc<Backend<Owner>>,
    handle: usize,
}

impl Feature {
    pub(super) fn prepare(
        session: &Arc<Backend>,
        configure: impl FnOnce(&Map),
    ) -> Result<Self, &'static str> {
        let params = Parameters::new(crate::dlss::ngx().ok_or(NO_NGX)?)?;
        if params.probe().needs_update() {
            return Err(UPDATE);
        }
        let _held = crate::dlss::lock();
        configure(&params.map);
        Ok(Self {
            params,
            session: session.clone(),
            handle: 0,
        })
    }

    pub(super) fn create(&mut self, list: &ID3D12GraphicsCommandList) -> u32 {
        let _held = crate::dlss::lock();
        let mut handle = std::ptr::null_mut();
        // SAFETY: open list, live map, feature 18 and writable out pointer.
        let result = self.session.call(|calls| unsafe {
            (calls.create)(
                list.as_raw(),
                super::NGX_FEATURE_NEURAL_RENDERING,
                self.params.map.params,
                &mut handle,
            )
        });
        self.handle = handle as usize;
        result
    }

    pub(super) fn created(&self) -> bool {
        self.handle != 0
    }

    pub(super) fn evaluate(
        &self,
        list: &ID3D12GraphicsCommandList,
        configure: impl FnOnce(&Map),
    ) -> u32 {
        let _held = crate::dlss::lock();
        configure(&self.params.map);
        // SAFETY: feature and map from this session, open list, inputs held
        // through submission and fence retirement by the presenter.
        self.session.call(|calls| unsafe {
            (calls.evaluate)(
                list.as_raw(),
                self.handle as *const c_void,
                self.params.map.params,
                std::ptr::null(),
            )
        })
    }
}

impl<Owner> Drop for Feature<Owner> {
    fn drop(&mut self) {
        if self.handle == 0 {
            return;
        }
        let _held = crate::dlss::lock();
        // SAFETY: our fence has passed the last list naming this feature.
        let result = self
            .session
            .call(|calls| unsafe { (calls.release)(self.handle as _) });
        if !succeeded(result) {
            tracing::warn!(result, "DLSS neural rendering: feature release failed");
        }
        // Lock drops before the map and finally the session reference.
    }
}


/// Whether a file lies where the openNR build belongs, beside this program, and the card is one that needs it.
pub(super) fn installed() -> bool {
    let here = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.join("dlss-nr-compat").join(RUNTIME).is_file()));
    here == Some(true) && matches!(crate::mfg::arch(), crate::mfg::Arch::Ada | crate::mfg::Arch::AmpereTuring)
}

/// The model of the program folder `program`, on `device`: for the test that runs it without a game.
#[cfg(test)]
pub(super) fn open_for_test(device: &windows::Win32::Graphics::Direct3D12::ID3D12Device, program: &Path) -> Result<Arc<Backend>, String> {
    let compat = compatibility(program)?;
    let (calls, owner) = direct::Session::open(&compat, device, crate::dlss::ngx().ok_or(NO_NGX)?)?;
    // Pinned for the run, as `selection` keeps it.
    std::mem::forget(compat);
    Ok(Arc::new(Backend { calls, _owner: owner }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_folder_cannot_move_but_files_in_it_can_be_renamed() {
        let dir = std::env::temp_dir().join(format!("larp-nr-share-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let inner = dir.join("bin");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::write(inner.join("lmb.toml.tmp"), b"new").unwrap();
        std::fs::write(inner.join("lmb.toml"), b"old").unwrap();
        let held = open_component(&inner, true).unwrap().expect("the folder is there");
        // The game saves lmb.toml by renaming a written copy over it.
        std::fs::rename(inner.join("lmb.toml.tmp"), inner.join("lmb.toml")).expect("a file in a held folder can be renamed");
        assert_eq!(std::fs::read(inner.join("lmb.toml")).unwrap(), b"new");
        assert!(std::fs::rename(&inner, dir.join("moved")).is_err(), "a held folder cannot be moved or swapped");
        drop(held);
        std::fs::rename(&inner, dir.join("moved")).expect("once let go it can");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn every_rtx_generation_is_known_by_name() {
        for (name, want) in [
            ("NVIDIA GeForce RTX 2060", Some(Card::Legacy)),
            ("NVIDIA GeForce RTX 3060 Ti", Some(Card::Legacy)),
            ("NVIDIA GeForce RTX 3070 Laptop GPU", Some(Card::Legacy)),
            ("NVIDIA GeForce RTX 4070 Ti SUPER", Some(Card::Ada)),
            ("NVIDIA GeForce RTX 4090", Some(Card::Ada)),
            ("NVIDIA GeForce RTX 5080", Some(Card::Blackwell)),
            ("NVIDIA RTX A4000", Some(Card::Legacy)),
            ("NVIDIA GeForce GTX 1080 Ti", None),
            ("AMD Radeon RX 7900 XTX", None),
        ] {
            assert_eq!(card(true, false, name), want, "{name}");
        }
        assert_eq!(card(false, false, "NVIDIA GeForce RTX 3060 Ti"), None);
        assert_eq!(card(true, true, "NVIDIA GeForce RTX 3060 Ti"), None);
    }

    #[test]
    fn an_old_or_unknown_driver_is_refused() {
        let caps = Capabilities::default();
        assert_eq!(admit(Card::Legacy, Some(62124), caps), Ok(()));
        assert_eq!(admit(Card::Legacy, Some(61000), caps), Err(UPDATE));
        assert!(admit(Card::Ada, None, caps).is_err());
        assert!(admit(Card::Blackwell, Some(62124), caps).is_err());
        let old = Capabilities { needs_driver: Some(1), ..caps };
        assert_eq!(admit(Card::Legacy, Some(62124), old), Err(UPDATE));
    }

    #[test]
    fn it_waits_while_dlss_generates_frames_through_an_unlocker() {
        let of = |card| Evidence { model: String::new(), card, driver: Some(62124) };
        assert!(of(Card::Legacy).conflict(false, true, || 1));
        assert!(!of(Card::Legacy).conflict(false, true, || 0));
        assert!(!of(Card::Legacy).conflict(false, false, || 1));
        assert!(!of(Card::Legacy).conflict(true, true, || 1));
        assert!(!of(Card::Ada).conflict(false, true, || 1));
        assert!(of(Card::Ada).conflict(false, true, || 2));
    }
}
