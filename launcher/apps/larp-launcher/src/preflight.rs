//! Windows runtime hygiene, preflight health checks (`logs/system.log`),
//! VRAM-aware profile recommendation, and post-crash decoder (`pipelines-in-flight.txt`).

use super::*;
use larp_settings::lmb_config::LmbConfig;
use serde::{Deserialize, Serialize};

pub const MIN_NVIDIA_DRIVER: (u32, u32) = (621, 1);
pub const MIN_NV_HEAP_MIB: u32 = 1024;
pub const MIN_PAGEFILE_MIB: u64 = 24_576; // 24 GB

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HealthSeverity {
    Ok,
    Warning,
    Critical,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthCheck {
    pub id: String,
    pub title: String,
    pub severity: HealthSeverity,
    pub detail: String,
    pub action: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthReport {
    pub checks: Vec<HealthCheck>,
    pub system_log: String,
}

/// Recommend an initial quality profile based on GPU dedicated VRAM (MiB):
/// - `<= 6656` (6 GB) -> `"low-end"`
/// - `<= 8704` (8 GB) -> `"series-s"`
/// - `<= 12800` (12 GB) -> `"series-x"`
/// - `<= 18432` (16 GB) -> `"ps5-pro"`
/// - `> 18432` (20-24+ GB) -> `"high-end"`
pub fn recommended_profile_for_vram(vram_mib: Option<usize>) -> &'static str {
    match vram_mib {
        Some(v) if v > 0 && v <= 6656 => "low-end",
        Some(v) if v > 0 && v <= 8704 => "series-s",
        Some(v) if v > 0 && v <= 12800 => "series-x",
        Some(v) if v > 0 && v <= 18432 => "ps5-pro",
        Some(v) if v > 18432 => "high-end",
        _ => "series-x",
    }
}

/// Returns `true` if the NVIDIA driver string parses to a version strictly below `621.01`.
pub fn is_nvidia_driver_outdated(driver: &str) -> bool {
    discover::parse_driver_version(driver).is_some_and(|v| v < MIN_NVIDIA_DRIVER)
}

/// Write `HKCU\Software\Microsoft\DirectX\UserGpuPreferences` (`GpuPreference=2;`)
/// for `larp.exe`, `larp-znver5.exe`, and `larp-alderlake.exe` so hybrid laptops
/// always select the high-performance dGPU.
pub fn ensure_gpu_preference(exe_paths: &[PathBuf]) -> Result<usize> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::{
            Win32::System::Registry::*,
            core::{HSTRING, w},
        };
        let mut hkey = HKEY::default();
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                w!("Software\\Microsoft\\DirectX\\UserGpuPreferences"),
                Some(0),
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut hkey,
                None,
            )
        };
        if status.is_err() {
            return Ok(0);
        }
        let val_w: Vec<u16> = "GpuPreference=2;\0".encode_utf16().collect();
        let val_bytes =
            unsafe { std::slice::from_raw_parts(val_w.as_ptr().cast::<u8>(), val_w.len() * 2) };
        let mut written = 0usize;
        for exe in exe_paths {
            if !exe.is_absolute() {
                continue;
            }
            let name_w: Vec<u16> = exe.as_os_str().encode_wide().chain(Some(0)).collect();
            let name = HSTRING::from_wide(&name_w[..name_w.len() - 1]);
            let r = unsafe { RegSetValueExW(hkey, &name, Some(0), REG_SZ, Some(val_bytes)) };
            if r.is_ok() {
                written += 1;
            }
        }
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        Ok(written)
    }
    #[cfg(not(windows))]
    {
        let _ = exe_paths;
        Ok(0)
    }
}

/// Register `larp*.exe` in `HKCU\System\GameConfigStore\Children` so Windows Game Mode
/// and Ryzen 9 X3D dual-CCD core parking treat the game process properly.
pub fn ensure_game_bar_registration(exe_paths: &[PathBuf]) -> Result<usize> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::{
            Win32::System::Registry::*,
            core::{HSTRING, w},
        };
        let mut registered = 0usize;
        for exe in exe_paths {
            let Some(leaf) = exe.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !exe.is_absolute() {
                continue;
            }
            let subkey = format!(
                "System\\GameConfigStore\\Children\\LmbLauncher-{}",
                leaf.replace('.', "_")
            );
            let mut hkey = HKEY::default();
            let st = unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    &HSTRING::from(&subkey),
                    Some(0),
                    None,
                    REG_OPTION_NON_VOLATILE,
                    KEY_SET_VALUE,
                    None,
                    &mut hkey,
                    None,
                )
            };
            if st.is_err() {
                continue;
            }
            let exe_w: Vec<u16> = exe.as_os_str().encode_wide().chain(Some(0)).collect();
            let exe_bytes =
                unsafe { std::slice::from_raw_parts(exe_w.as_ptr().cast::<u8>(), exe_w.len() * 2) };
            let flags: u32 = 0x11;
            let flags_bytes = flags.to_le_bytes();
            let ok1 = unsafe {
                RegSetValueExW(
                    hkey,
                    w!("MatchedExeFullPath"),
                    Some(0),
                    REG_SZ,
                    Some(exe_bytes),
                )
            }
            .is_ok();
            let ok2 = unsafe {
                RegSetValueExW(
                    hkey,
                    w!("Flags"),
                    Some(0),
                    REG_DWORD,
                    Some(&flags_bytes),
                )
            }
            .is_ok();
            unsafe {
                let _ = RegCloseKey(hkey);
            }
            if ok1 && ok2 {
                registered += 1;
            }
        }
        Ok(registered)
    }
    #[cfg(not(windows))]
    {
        let _ = exe_paths;
        Ok(0)
    }
}

/// Collect all runtime executable paths present under `<root>/bin/` for registry registration.
pub fn runtime_exe_paths(root: &Path) -> Vec<PathBuf> {
    ["larp.exe", "larp-znver5.exe", "larp-alderlake.exe"]
        .into_iter()
        .map(|leaf| root.join("bin").join(leaf))
        .filter(|p| p.is_file())
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RamSmbiosInfo {
    pub memory_type: u8,
    pub configured_mhz: u32,
}

impl RamSmbiosInfo {
    pub fn likely_missing_xmp(&self) -> bool {
        match self.memory_type {
            // DDR4 (0x1A): base JEDEC 2133 MT/s
            0x1A => self.configured_mhz > 0 && self.configured_mhz <= 2133,
            // DDR5 (0x22): base JEDEC 4800 MT/s
            0x22 => self.configured_mhz > 0 && self.configured_mhz <= 4800,
            _ => false,
        }
    }
}

/// Parse SMBIOS raw table data (`RSMB` payload, after 8-byte `RawSMBIOSData` header) for
/// Type 17 Memory Device entries to inspect configured DRAM speed.
pub fn parse_smbios_ram(smbios_table: &[u8]) -> Option<RamSmbiosInfo> {
    let mut i = 0usize;
    let mut best: Option<RamSmbiosInfo> = None;
    while i + 4 <= smbios_table.len() {
        let kind = smbios_table[i];
        let len = smbios_table[i + 1] as usize;
        if len < 4 || i + len > smbios_table.len() {
            break;
        }
        if kind == 17 && len >= 0x17 {
            let size_field = u16::from_le_bytes([smbios_table[i + 0x0C], smbios_table[i + 0x0D]]);
            if size_field > 0 && size_field != 0xFFFF {
                let mem_type = smbios_table[i + 0x12];
                let speed = u16::from_le_bytes([smbios_table[i + 0x15], smbios_table[i + 0x16]]) as u32;
                let configured = if len >= 0x22 {
                    let c = u16::from_le_bytes([smbios_table[i + 0x20], smbios_table[i + 0x21]]) as u32;
                    if c > 0 && c != 0xFFFF { c } else { speed }
                } else {
                    speed
                };
                if configured > 0 && configured != 0xFFFF {
                    let info = RamSmbiosInfo {
                        memory_type: mem_type,
                        configured_mhz: configured,
                    };
                    if best.is_none_or(|b| info.configured_mhz > b.configured_mhz) {
                        best = Some(info);
                    }
                }
            }
        }
        // Skip string-set terminator (double NUL)
        let mut next = i + len;
        while next + 1 < smbios_table.len() {
            if smbios_table[next] == 0 && smbios_table[next + 1] == 0 {
                next += 2;
                break;
            }
            next += 1;
        }
        if next <= i {
            break;
        }
        i = next;
    }
    best
}

#[cfg(windows)]
fn query_smbios_ram() -> Option<RamSmbiosInfo> {
    use windows::Win32::System::SystemInformation::*;
    const RSMB: FIRMWARE_TABLE_PROVIDER = FIRMWARE_TABLE_PROVIDER(0x52534D42); // 'RSMB'
    unsafe {
        let len = GetSystemFirmwareTable(RSMB, 0, None) as usize;
        if len <= 8 || len > (1 << 20) {
            return None;
        }
        let mut buf = vec![0u8; len];
        let got = GetSystemFirmwareTable(RSMB, 0, Some(&mut buf)) as usize;
        if got <= 8 {
            return None;
        }
        parse_smbios_ram(&buf[8..got])
    }
}

#[cfg(not(windows))]
fn query_smbios_ram() -> Option<RamSmbiosInfo> {
    None
}

/// Run preflight health checks (NVIDIA driver `< 621.01`, NVIDIA shader heap `< 1024 MB`,
/// Windows pagefile `< 24 GB`, HAGS off with FG, RAM XMP/EXPO speed, Developer Mode with FG)
/// and atomically write `logs/system.log` so `report.rs` automatically includes it.
pub fn run_health_checks(
    root: &Path,
    cfg: &LmbConfig,
    hw: &discover::Hardware,
    nv_heap_mib: Option<u32>,
) -> Result<HealthReport> {
    let mut checks = Vec::new();
    let vendor = hw.vendor_name();
    let fg_on = matches!(
        cfg.graphics.frame_generation.as_str(),
        "2x" | "3x" | "4x" | "5x" | "6x"
    );

    // 1. NVIDIA driver check (< 621.01)
    if vendor == "nvidia" {
        match hw.driver_version.as_deref() {
            Some(ver) if is_nvidia_driver_outdated(ver) => {
                checks.push(HealthCheck {
                    id: "driver.nvidia".into(),
                    title: format!("Outdated NVIDIA driver ({ver})"),
                    severity: HealthSeverity::Warning,
                    detail: format!(
                        "NVIDIA driver {ver} is older than the recommended 621.01. Update to avoid Device Removed crashes and DLSS/RT bugs."
                    ),
                    action: Some("Update NVIDIA driver to 621.01+".into()),
                });
            }
            Some(ver) => {
                checks.push(HealthCheck {
                    id: "driver.nvidia".into(),
                    title: format!("NVIDIA driver {ver}"),
                    severity: HealthSeverity::Ok,
                    detail: format!("Driver {ver} meets the recommendation (621.01 or newer)."),
                    action: None,
                });
            }
            None => {}
        }

        // 2. NVIDIA shader heap check (< 1024 MB)
        match nv_heap_mib {
            Some(mb) if mb < MIN_NV_HEAP_MIB => {
                checks.push(HealthCheck {
                    id: "nvidia.shader_heap".into(),
                    title: format!("NVIDIA shader heap too small ({mb} MiB)"),
                    severity: HealthSeverity::Warning,
                    detail: format!(
                        "Current NVIDIA shader heap is {mb} MiB (< {MIN_NV_HEAP_MIB} MiB). Increase it to prevent 0x887A0005 Device Removed crashes."
                    ),
                    action: Some("Fix NVIDIA shader heap".into()),
                });
            }
            Some(mb) => {
                checks.push(HealthCheck {
                    id: "nvidia.shader_heap".into(),
                    title: format!("NVIDIA shader heap {mb} MiB"),
                    severity: HealthSeverity::Ok,
                    detail: format!("Shader heap ({mb} MiB) is adequate."),
                    action: None,
                });
            }
            None => {}
        }
    }

    // 3. Windows pagefile / commit limit check (< 24 GB)
    if let Some(pf) = hw.pagefile_mib {
        if pf < MIN_PAGEFILE_MIB {
            checks.push(HealthCheck {
                id: "system.pagefile".into(),
                title: format!("Low commit limit ({:.1} GB)", pf as f64 / 1024.0),
                severity: HealthSeverity::Warning,
                detail: format!(
                    "Windows can hand out only RAM plus pagefile ({} MiB here). Compiling the game's shaders needs about 24 GB of it, or the game can crash with out-of-memory. Open, then Advanced, Virtual memory: set a 16 to 32 GB pagefile and reboot once.",
                    pf
                ),
                action: Some("Increase Windows pagefile to >= 24 GB".into()),
            });
        } else {
            checks.push(HealthCheck {
                id: "system.pagefile".into(),
                title: format!("Commit limit {:.1} GB", pf as f64 / 1024.0),
                severity: HealthSeverity::Ok,
                detail: format!("Total commit limit ({pf} MiB) meets 24 GB recommendation."),
                action: None,
            });
        }
    }

    // 4. HAGS check when FG is enabled
    if fg_on && hw.hags_enabled == Some(false) {
        checks.push(HealthCheck {
            id: "windows.hags".into(),
            title: "Hardware-accelerated GPU scheduling (HAGS) is Off".into(),
            severity: HealthSeverity::Warning,
            detail: "Frame Generation requires Windows Hardware-accelerated GPU scheduling (HAGS) to be enabled.".into(),
            action: Some("Enable HAGS in Windows Graphics Settings".into()),
        });
    }

    // 5. Developer Mode check when FG is enabled
    if fg_on && hw.developer_mode == Some(false) {
        checks.push(HealthCheck {
            id: "windows.developer_mode".into(),
            title: "Windows Developer Mode is Off".into(),
            severity: HealthSeverity::Warning,
            detail: "Windows Developer Mode is recommended when running Frame Generation.".into(),
            action: Some("Open Windows Developer Settings".into()),
        });
    }

    // 6. RAM XMP / EXPO SMBIOS speed check
    let ram_info = query_smbios_ram();
    if let Some(ram) = ram_info
        && ram.likely_missing_xmp()
    {
        checks.push(HealthCheck {
            id: "system.ram_xmp".into(),
            title: format!("RAM running at base JEDEC speed ({} MT/s)", ram.configured_mhz),
            severity: HealthSeverity::Warning,
            detail: "Memory appears to be running at stock JEDEC speed without XMP/EXPO enabled, which reduces CPU frame times.".into(),
            action: Some("Enable XMP/EXPO in BIOS".into()),
        });
    }

    // 7. Windows Core Isolation (VBS / Memory Integrity). A report only: the launcher never changes it.
    if hw.hvci_enabled == Some(true) || hw.vbs_enabled == Some(true) {
        let title = if hw.hvci_enabled == Some(true) {
            "Memory Integrity (Core Isolation) is on"
        } else {
            "Virtualization-Based Security (VBS) is on"
        };
        checks.push(HealthCheck {
            id: "windows.vbs_hvci".into(),
            title: title.into(),
            severity: HealthSeverity::Warning,
            detail: "This Windows security feature can cost some CPU frame rate in heavy DX12 games. It protects your PC, so leaving it on is fine; only change it in Windows Security if you understand the trade-off. The launcher never changes it.".into(),
            action: Some("Open Windows Core Isolation Settings".into()),
        });
    }

    // 8. Windows Power Saver plan
    if hw.power_saver_active == Some(true) {
        checks.push(HealthCheck {
            id: "windows.power_plan".into(),
            title: "Windows power plan is Power Saver".into(),
            severity: HealthSeverity::Warning,
            detail: "Power Saver holds the CPU's boost clocks back and adds stutter. Balanced or High performance plays better.".into(),
            action: Some("Open Windows Power Settings".into()),
        });
    }

    // Build logs/system.log
    let on_off = |value: Option<bool>| value.map_or("unknown", |b| if b { "on" } else { "off" });
    let mut log = String::new();
    log.push_str(&format!(
        "gpu={}\nvendor={}\narch={}\nvram_mib={}\ndriver={}\nram_mib={}\npagefile_mib={}\nhags={}\ndev_mode={}\nrecommended_profile={}\nvbs={}\nhvci={}\npower_saver={}\n",
        hw.gpu.as_deref().unwrap_or("unknown"),
        vendor,
        hw.arch_name(),
        hw.dedicated_mib.unwrap_or(0),
        hw.driver_version.as_deref().unwrap_or("unknown"),
        hw.ram_mib,
        hw.pagefile_mib.unwrap_or(0),
        hw.hags_enabled
            .map(|b| if b { "on" } else { "off" })
            .unwrap_or("unknown"),
        hw.developer_mode
            .map(|b| if b { "on" } else { "off" })
            .unwrap_or("unknown"),
        recommended_profile_for_vram(hw.dedicated_mib),
        on_off(hw.vbs_enabled),
        on_off(hw.hvci_enabled),
        on_off(hw.power_saver_active),
    ));
    if let Some(ram) = ram_info {
        log.push_str(&format!(
            "smbios_ram_type=0x{:02X} configured_mhz={}\n",
            ram.memory_type, ram.configured_mhz
        ));
    }
    for m in &hw.monitors {
        log.push_str(&format!(
            "monitor[{}]={} {}x{}@{}Hz primary={} hdr={}\n",
            m.index, m.device, m.width, m.height, m.refresh, m.primary, m.hdr_capable
        ));
    }
    for c in &checks {
        log.push_str(&format!("check[{}] {:?}: {}\n", c.id, c.severity, c.title));
    }

    let logs_dir = inside(root, Path::new("logs"))?;
    fs::create_dir_all(&logs_dir)?;
    atomic(&logs_dir.join("system.log"), log.as_bytes())?;

    Ok(HealthReport {
        checks,
        system_log: log,
    })
}

// ---------------------------------------------------------------------------
// Crash Decoder & 1-Click Remediation API
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CrashAction {
    SkipFaultingShaders(Vec<String>),
    SwitchToV3Cpu,
    FixNvidiaHeap,
    ClearShaderCache,
    CreateBugReport,
    RestoreLastSettings,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrashDiagnosis {
    pub exit_code: u32,
    pub code_hex: String,
    pub title: String,
    pub summary: String,
    pub faulting_pipelines: Vec<String>,
    pub actions: Vec<CrashAction>,
}

/// Parse 16-hex shader pipeline hashes from `logs/pipelines-in-flight.txt`.
pub fn parse_pipelines_in_flight(text: &str) -> Vec<String> {
    static HEX16: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)\b(?:0x)?([0-9a-f]{16})\b").unwrap());
    let mut hashes = Vec::new();
    for cap in HEX16.captures_iter(text) {
        let h = cap[1].to_ascii_lowercase();
        if !hashes.contains(&h) {
            hashes.push(h);
        }
    }
    hashes
}

/// Decode a non-zero game exit code and inspect `logs/pipelines-in-flight.txt`
/// to produce an actionable recovery card for Stage 2 UI.
pub fn decode_crash(exit_code: i32, root: &Path) -> CrashDiagnosis {
    let code = exit_code as u32;
    let code_hex = format!("0x{code:08X}");

    let faulting_pipelines = inside(root, Path::new("logs/pipelines-in-flight.txt"))
        .ok()
        .and_then(|p| read(&p, 256 << 10).ok())
        .map(|b| parse_pipelines_in_flight(&String::from_utf8_lossy(&b)))
        .unwrap_or_default();

    let (title, summary, mut actions) = match code {
        0x887A0005 | 0x887A0006 => (
            "GPU Device Removed / Hung (DXGI)".to_string(),
            "The GPU driver reset or timed out. Check your NVIDIA shader heap (>= 1024 MiB) and GPU driver (>= 621.01), or clear the shader cache.".to_string(),
            vec![
                CrashAction::FixNvidiaHeap,
                CrashAction::ClearShaderCache,
                CrashAction::CreateBugReport,
            ],
        ),
        0xC0000409 => (
            "Stack Buffer Overrun (0xC0000409)".to_string(),
            "The runtime exited with STATUS_STACK_BUFFER_OVERRUN. This is often caused by conflicting overlays, outdated drivers, or a corrupted shader cache.".to_string(),
            vec![
                CrashAction::ClearShaderCache,
                CrashAction::RestoreLastSettings,
                CrashAction::CreateBugReport,
            ],
        ),
        0xC000001D => (
            "CPU Instruction Set Mismatch (0xC000001D)".to_string(),
            "An illegal CPU instruction was encountered (commonly AVX-512/hybrid ISA mismatch). Switch to the universal x86-64-v3 binary (larp.exe).".to_string(),
            vec![CrashAction::SwitchToV3Cpu, CrashAction::CreateBugReport],
        ),
        0x4E4F4350 => (
            "Unsupported CPU (NOCP / Missing AVX2+FMA)".to_string(),
            "This CPU does not advertise required x86-64-v3 (AVX2/FMA) features needed by the runtime.".to_string(),
            vec![CrashAction::CreateBugReport],
        ),
        0xC0000005 => (
            "Access Violation (0xC0000005)".to_string(),
            "The game crashed with a memory access violation. Try clearing the shader cache or restoring your last working settings.".to_string(),
            vec![
                CrashAction::ClearShaderCache,
                CrashAction::RestoreLastSettings,
                CrashAction::CreateBugReport,
            ],
        ),
        _ => (
            format!("Game exited unexpectedly ({code_hex})"),
            "The game closed with a non-zero exit code. Review logs or create a problem report.".to_string(),
            vec![
                CrashAction::ClearShaderCache,
                CrashAction::RestoreLastSettings,
                CrashAction::CreateBugReport,
            ],
        ),
    };

    if !faulting_pipelines.is_empty() {
        actions.insert(0, CrashAction::SkipFaultingShaders(faulting_pipelines.clone()));
    }

    CrashDiagnosis {
        exit_code: code,
        code_hex,
        title,
        summary,
        faulting_pipelines,
        actions,
    }
}

/// 1-click remediation: append faulting pipeline hashes into `lmb.toml` `[overrides]`
/// `LARP_SKIP_PIPELINES` without clobbering existing entries.
pub fn apply_skip_pipelines(root: &Path, hashes: &[String]) -> Result<Vec<String>> {
    let mut cfg = store::load_lmb(root)?;
    let mut merged: Vec<String> = cfg
        .overrides
        .get("LARP_SKIP_PIPELINES")
        .map(|s| {
            s.split(',')
                .map(|x| x.trim().to_ascii_lowercase())
                .filter(|x| !x.is_empty())
                .collect()
        })
        .unwrap_or_default();
    for h in hashes {
        let norm = h.trim().to_ascii_lowercase();
        if !norm.is_empty() && !merged.contains(&norm) {
            merged.push(norm);
        }
    }
    if !merged.is_empty() {
        cfg.overrides
            .insert("LARP_SKIP_PIPELINES".into(), merged.join(","));
        store::save_lmb(root, &cfg, "Skipped faulting shader pipeline(s)")?;
    }
    Ok(merged)
}

/// 1-click remediation: force universal `x86-64-v3` binary (`larp.exe`) in `lmb.toml` `[overrides]`.
pub fn apply_force_v3(root: &Path) -> Result<()> {
    let mut cfg = store::load_lmb(root)?;
    cfg.overrides
        .insert("LARP_CPU_VARIANT".into(), "x86-64-v3".into());
    store::save_lmb(root, &cfg, "Forced x86-64-v3 CPU binary")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vram_auto_preset_thresholds() {
        assert_eq!(recommended_profile_for_vram(Some(6144)), "low-end");
        assert_eq!(recommended_profile_for_vram(Some(6656)), "low-end");
        assert_eq!(recommended_profile_for_vram(Some(8192)), "series-s");
        assert_eq!(recommended_profile_for_vram(Some(8704)), "series-s");
        assert_eq!(recommended_profile_for_vram(Some(12288)), "series-x");
        assert_eq!(recommended_profile_for_vram(Some(16384)), "ps5-pro");
        assert_eq!(recommended_profile_for_vram(Some(24576)), "high-end");
        assert_eq!(recommended_profile_for_vram(None), "series-x");
    }

    #[test]
    fn driver_threshold_and_health_checks_write_system_log() -> Result<()> {
        assert!(is_nvidia_driver_outdated("572.42"));
        assert!(is_nvidia_driver_outdated("621.00"));
        assert!(!is_nvidia_driver_outdated("621.01"));
        assert!(!is_nvidia_driver_outdated("625.10"));
        assert!(is_nvidia_driver_outdated("32.0.15.7242"));
        assert!(!is_nvidia_driver_outdated("32.0.16.2101"));

        let d = tempfile::tempdir()?;
        let root = d.path();
        let mut cfg = LmbConfig::default();
        cfg.graphics.frame_generation = "2x".into();
        let hw = discover::Hardware {
            vendor: Some(0x10de),
            gpu: Some("NVIDIA GeForce RTX 4080".into()),
            dedicated_mib: Some(16384),
            driver_version: Some("572.42".into()),
            ram_mib: 32768,
            pagefile_mib: Some(16384),
            hags_enabled: Some(false),
            developer_mode: Some(false),
            ..Default::default()
        };
        let report = run_health_checks(root, &cfg, &hw, Some(512))?;
        assert!(
            report
                .checks
                .iter()
                .any(|c| c.id == "driver.nvidia" && c.severity == HealthSeverity::Warning)
        );
        assert!(
            report
                .checks
                .iter()
                .any(|c| c.id == "nvidia.shader_heap" && c.severity == HealthSeverity::Warning)
        );
        assert!(
            report
                .checks
                .iter()
                .any(|c| c.id == "system.pagefile" && c.severity == HealthSeverity::Warning)
        );
        assert!(
            report
                .checks
                .iter()
                .any(|c| c.id == "windows.hags" && c.severity == HealthSeverity::Warning)
        );
        assert!(root.join("logs/system.log").is_file());
        Ok(())
    }

    #[test]
    fn crash_decoder_handles_all_codes_and_pipelines_in_flight() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        fs::create_dir_all(root.join("logs"))?;
        fs::write(
            root.join("logs/pipelines-in-flight.txt"),
            "slot 0: 0x0ae87df57872cddb (PS)\nslot 1: A9F81CB27F8ACF70\n",
        )?;

        let dxgi = decode_crash(0x887A0005u32 as i32, root);
        assert_eq!(dxgi.code_hex, "0x887A0005");
        assert_eq!(
            dxgi.faulting_pipelines,
            vec!["0ae87df57872cddb", "a9f81cb27f8acf70"]
        );
        assert!(matches!(
            dxgi.actions[0],
            CrashAction::SkipFaultingShaders(_)
        ));
        assert!(dxgi.actions.contains(&CrashAction::FixNvidiaHeap));

        let stack = decode_crash(0xC0000409u32 as i32, root);
        assert!(stack.title.contains("Stack Buffer Overrun"));

        let isa = decode_crash(0xC000001Du32 as i32, root);
        assert!(isa.actions.contains(&CrashAction::SwitchToV3Cpu));

        // 1-click remediations persist cleanly into lmb.toml
        apply_skip_pipelines(root, &dxgi.faulting_pipelines)?;
        apply_force_v3(root)?;
        let saved = store::load_lmb(root)?;
        assert_eq!(
            saved.overrides["LARP_SKIP_PIPELINES"],
            "0ae87df57872cddb,a9f81cb27f8acf70"
        );
        assert_eq!(saved.overrides["LARP_CPU_VARIANT"], "x86-64-v3");
        Ok(())
    }

    #[test]
    fn smbios_type17_ram_speed_parsing() {
        // Minimal valid SMBIOS Type 17 record (len=0x22) for DDR5 @ 4800 MT/s
        let mut rec = vec![0u8; 0x24];
        rec[0] = 17;
        rec[1] = 0x22;
        rec[0x0C..0x0E].copy_from_slice(&16384u16.to_le_bytes()); // 16 GB stick
        rec[0x12] = 0x22; // DDR5
        rec[0x15..0x17].copy_from_slice(&4800u16.to_le_bytes());
        rec[0x20..0x22].copy_from_slice(&4800u16.to_le_bytes());
        // double NUL terminator already at 0x22, 0x23
        let info = parse_smbios_ram(&rec).unwrap();
        assert_eq!(info.configured_mhz, 4800);
        assert!(info.likely_missing_xmp());
    }
}
