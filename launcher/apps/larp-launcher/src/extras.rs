//! Optional add-ons a release may not contain, downloaded from their author on request.
use crate::{atomic, inside, updater::HttpClient};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{fs, io::Read, path::Path, sync::atomic::AtomicUsize};

/// MFG Unlocker by dashdogy (MIT, with Intel-derived parts under Intel's terms, so it is not redistributed here).
const MFG_URL: &str =
    "https://github.com/dashdogy/MFG-Unlocker/releases/download/v1.7.3/MFGUnlocker-v1.7.3.zip";
const MFG_SHA256: &str = "004a22747fd00aa0ea906b5d9a6f2f7ef35578631b7f3849da73cba811cd1222";
const MFG_DLL: &str = "bin/mfg/MFGUnlocker.dll";

pub fn mfg_installed(root: &Path) -> bool {
    [MFG_DLL, "bin/mfg/winmm.dll", "mfg/MFGUnlocker.dll", "mfg/winmm.dll"]
        .iter()
        .any(|rel| root.join(rel).exists())
}

pub fn get_mfg(root: &Path, http: &dyn HttpClient, progress: &AtomicUsize) -> Result<()> {
    ensure!(!mfg_installed(root), "The MFG unlocker is already installed");
    let zip = http.get_with_progress(MFG_URL, 64 << 20, progress)?;
    put_mfg(root, &zip, MFG_SHA256)
}

fn put_mfg(root: &Path, zip: &[u8], expected: &str) -> Result<()> {
    ensure!(
        format!("{:x}", Sha256::digest(zip)) == expected,
        "The downloaded MFG unlocker is not the expected file"
    );
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip))?;
    let mut dll = Vec::new();
    archive
        .by_name("MFGUnlocker.dll")
        .context("The download has no MFGUnlocker.dll")?
        .take(64 << 20)
        .read_to_end(&mut dll)?;
    let path = inside(root, Path::new(MFG_DLL))?;
    fs::create_dir_all(path.parent().context("parent")?)?;
    atomic(&path, &dll)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    struct Serve(Vec<u8>);
    impl HttpClient for Serve {
        fn get_bytes(&self, url: &str, _: usize) -> Result<Vec<u8>> {
            assert_eq!(url, MFG_URL);
            Ok(self.0.clone())
        }
    }

    #[test]
    fn only_the_pinned_unlocker_is_installed_and_nothing_is_overwritten() -> Result<()> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file("MFGUnlocker.dll", zip::write::SimpleFileOptions::default())?;
        zip.write_all(b"dll")?;
        let zip = zip.finish()?.into_inner();
        let d = tempfile::tempdir()?;
        let progress = AtomicUsize::new(0);
        assert!(get_mfg(d.path(), &Serve(zip.clone()), &progress).is_err(), "wrong hash");
        assert!(!mfg_installed(d.path()));

        put_mfg(d.path(), &zip, &format!("{:x}", Sha256::digest(&zip)))?;
        assert_eq!(fs::read(d.path().join(MFG_DLL))?, b"dll");
        assert!(mfg_installed(d.path()));
        assert!(get_mfg(d.path(), &Serve(zip), &progress).is_err(), "already there");
        assert_eq!(fs::read(d.path().join(MFG_DLL))?, b"dll");
        Ok(())
    }
}
