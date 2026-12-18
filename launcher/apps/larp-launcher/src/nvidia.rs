use super::*;
use larp_settings::lmb_config::LmbConfig;

fn find_in_dirs(root: &Path, dirs: &[&str], leaf: &str) -> Result<Option<PathBuf>> {
    for dir in dirs {
        let p = inside(root, &Path::new(dir).join(leaf))?;
        if p.try_exists()? {
            return Ok(Some(p));
        }
    }
    Ok(None)
}

fn fg_active(fg: &str) -> bool {
    matches!(
        fg.trim().to_ascii_lowercase().as_str(),
        "2x" | "3x" | "4x" | "5x" | "6x"
    )
}

/// Gate NVIDIA Authenticode verification strictly to when NVIDIA DLSS / DLSS-RR / Streamline FG
/// is actually enabled. Searches BOTH `bin/dlss` and `bin/streamline` for `nvngx_dlss.dll` /
/// `nvngx_dlssg.dll` (supporting 66.5 MB deduplication), and searches `bin/dlssnr/<build>`,
/// `bin/dlssnr`, and `bin/dlss` for `nvngx_dlssnr.dll`.
pub fn check_v07(root: &Path, cfg: &LmbConfig, hw: &discover::Hardware) -> Result<()> {
    let is_nvidia = hw.vendor_name() == "nvidia" || hw.vendor.is_none();
    if !is_nvidia {
        return Ok(());
    }
    let up = cfg.graphics.upscaler.to_ascii_lowercase();
    let gen_name = cfg.graphics.frame_generator.to_ascii_lowercase();
    let fg_on = fg_active(&cfg.graphics.frame_generation);
    let warp_on = cfg.graphics.frame_warp.eq_ignore_ascii_case("on");
    let streamline_enabled = fg_on
        && !warp_on
        && gen_name == "dlss"
        && cfg.graphics.streamline != "off";

    if streamline_enabled {
        for leaf in [
            "sl.interposer.dll",
            "sl.common.dll",
            "sl.dlss_g.dll",
            "sl.pcl.dll",
            "sl.reflex.dll",
        ] {
            let path = inside(root, &Path::new("bin/streamline").join(leaf))?;
            verify(&path, false).with_context(|| format!("invalid {leaf}"))?;
        }
        // nvngx_dlssg.dll may reside in bin/streamline OR deduplicated in bin/dlss
        let dlssg = find_in_dirs(root, &["bin/streamline", "bin/dlss"], "nvngx_dlssg.dll")?
            .context("Missing nvngx_dlssg.dll in bin/streamline or bin/dlss")?;
        verify(&dlssg, true).context("invalid nvngx_dlssg.dll")?;
    }

    if up.starts_with("dlss") {
        let dlss = find_in_dirs(root, &["bin/dlss", "bin/streamline"], "nvngx_dlss.dll")?
            .context("Missing nvngx_dlss.dll in bin/dlss or bin/streamline")?;
        verify(&dlss, true).context("invalid nvngx_dlss.dll")?;
    }
    if up == "dlss-rr" {
        let dlssd = find_in_dirs(root, &["bin/dlss", "bin/streamline"], "nvngx_dlssd.dll")?
            .context("Missing nvngx_dlssd.dll in bin/dlss or bin/streamline")?;
        verify(&dlssd, true).context("invalid nvngx_dlssd.dll")?;
    }
    if cfg.graphics.dlss_nr {
        let build = match cfg.graphics.dlss_nr_build.as_str() {
            "fp8" => "fp8",
            "fp16" => "fp16",
            _ if hw.arch_name() == "blackwell" => "fp8",
            _ => "fp16",
        };
        let sub = format!("bin/dlssnr/{build}");
        if let Some(nr) = find_in_dirs(root, &[&sub, "bin/dlssnr", "bin/dlss"], "nvngx_dlssnr.dll")?
        {
            verify(&nr, true).context("invalid nvngx_dlssnr.dll")?;
        }
    }
    Ok(())
}

/// Legacy v0.6 verification path, now gated on NVIDIA FG / DLSS actually being enabled
/// and supporting deduplicated `bin/dlss` + `bin/streamline` lookups.
pub fn check(
    root: &Path,
    game: &Map<String>,
    env: &Map<String>,
    hw: &discover::Hardware,
) -> Result<()> {
    let is_nvidia = hw.vendor_name() == "nvidia" || hw.vendor.is_none();
    if !is_nvidia {
        return Ok(());
    }
    let gen_name = env
        .get("LARP_FRAME_GENERATOR")
        .or_else(|| game.get("frame_generator"))
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let fg_val = env
        .get("LARP_FRAME_GENERATION")
        .or_else(|| game.get("frame_generation"))
        .map(String::as_str)
        .unwrap_or("off");
    let streamline_needed = fg_active(fg_val)
        && env
            .get("LARP_FG_BACKEND")
            .is_some_and(|s| s == "streamline")
        && gen_name != "skodar";
    if streamline_needed {
        for leaf in [
            "sl.interposer.dll",
            "sl.common.dll",
            "sl.dlss_g.dll",
            "sl.pcl.dll",
            "sl.reflex.dll",
        ] {
            let path = inside(root, &Path::new("bin/streamline").join(leaf))?;
            verify(&path, false).with_context(|| format!("invalid {leaf}"))?;
        }
        let dlssg = find_in_dirs(root, &["bin/streamline", "bin/dlss"], "nvngx_dlssg.dll")?
            .context("Missing nvngx_dlssg.dll")?;
        verify(&dlssg, true).context("invalid nvngx_dlssg.dll")?;
    }
    let up = env
        .get("LARP_UPSCALER")
        .or_else(|| game.get("upscaler"))
        .map(|v| v.to_ascii_lowercase())
        .unwrap_or_default();
    if up.starts_with("dlss") {
        let dlss = find_in_dirs(root, &["bin/dlss", "bin/streamline"], "nvngx_dlss.dll")?
            .context("Missing nvngx_dlss.dll")?;
        verify(&dlss, true).context("invalid nvngx_dlss.dll")?;
    }
    if up == "dlss-rr" {
        let dlssd = find_in_dirs(root, &["bin/dlss", "bin/streamline"], "nvngx_dlssd.dll")?
            .context("Missing nvngx_dlssd.dll")?;
        verify(&dlssd, true).context("invalid nvngx_dlssd.dll")?;
    }
    Ok(())
}

fn verify(p: &Path, nvidia: bool) -> Result<()> {
    use std::io::{Seek, SeekFrom};
    let mut f = fs::File::open(p)?;
    let mut header = [0u8; 64];
    f.read_exact(&mut header)?;
    ensure!(&header[..2] == b"MZ");
    let offset = u32::from_le_bytes(header[60..64].try_into()?) as u64;
    ensure!(offset >= 64);
    f.seek(SeekFrom::Start(offset))?;
    let mut nt = [0u8; 176];
    f.read_exact(&mut nt)?;
    ensure!(&nt[..6] == b"PE\0\0\x64\x86" && nt[23] & 0x20 != 0 && nt[24..26] == [11, 2]);
    if nvidia {
        let offset = u32::from_le_bytes(nt[168..172].try_into()?) as u64;
        let size = u32::from_le_bytes(nt[172..176].try_into()?) as u64;
        ensure!(offset > 0 && size >= 8 && offset + size <= f.metadata()?.len());
        #[cfg(windows)]
        signer(p)?;
    }
    Ok(())
}
#[cfg(windows)]
fn signer(p: &Path) -> Result<()> {
    use windows::{
        Win32::{
            Foundation::HWND,
            Security::{Cryptography::*, WinTrust::*},
        },
        core::{HSTRING, PCWSTR},
    };
    let name = HSTRING::from(p);
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as _,
        pcwszFilePath: PCWSTR(name.as_ptr()),
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as _,
        dwUIChoice: WTD_UI_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    };
    unsafe {
        let ok = WinVerifyTrust(
            HWND::default(),
            &mut action,
            (&mut data as *mut WINTRUST_DATA).cast(),
        ) == 0;
        let result = (|| -> Result<()> {
            ensure!(ok, "Authenticode verification failed");
            let provider = WTHelperProvDataFromStateData(data.hWVTStateData);
            ensure!(!provider.is_null());
            let signer = WTHelperGetProvSignerFromChain(provider, 0, false, 0);
            ensure!(!signer.is_null());
            let cert = WTHelperGetProvCertFromChain(signer, 0)
                .as_ref()
                .context("signer certificate")?;
            let mut buf = [0u16; 256];
            let len = CertGetNameStringW(
                cert.pCert,
                CERT_NAME_SIMPLE_DISPLAY_TYPE,
                0,
                None,
                Some(&mut buf),
            ) as usize;
            ensure!(
                len > 1
                    && String::from_utf16(&buf[..len - 1])?
                        .eq_ignore_ascii_case("NVIDIA Corporation"),
                "expected NVIDIA Corporation"
            );
            Ok(())
        })();
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(
            HWND::default(),
            &mut action,
            (&mut data as *mut WINTRUST_DATA).cast(),
        );
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsigned() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("nvngx_dlssg.dll");
        assert!(verify(&f, true).is_err());
        fs::write(&f, b"MZinvalid").unwrap();
        assert!(verify(&f, true).is_err())
    }

    #[test]
    fn pins_executables_only() {
        let l = larp_settings::legacy::load().unwrap();
        assert_eq!(l.index.files.len(), 2);
        assert!(l.index.files.keys().all(|p| p.ends_with(".exe")));
    }

    #[test]
    fn skips_streamline_check_on_amd_or_when_fg_off() -> Result<()> {
        let d = tempfile::tempdir()?;
        let mut cfg = LmbConfig::default();
        cfg.graphics.upscaler = "fsr".into();
        cfg.graphics.frame_generation = "off".into();
        // No bin/streamline or bin/dlss at all -> succeeds!
        let amd = discover::Hardware {
            vendor: Some(0x1002),
            gpu: Some("AMD Radeon RX 7900 XTX".into()),
            ..Default::default()
        };
        check_v07(d.path(), &cfg, &amd)?;
        let nv = discover::Hardware {
            vendor: Some(0x10de),
            gpu: Some("NVIDIA GeForce RTX 4090".into()),
            ..Default::default()
        };
        check_v07(d.path(), &cfg, &nv)?;
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn different_publisher() {
        let os = std::env::var_os("SystemRoot").unwrap();
        let dll = PathBuf::from(os).join("System32/kernel32.dll");
        verify(&dll, false).unwrap();
        assert!(signer(&dll).is_err())
    }
}
