//! Optional add-ons a release may not contain, downloaded from their author on request.
use crate::{atomic, discover::Hardware, frontier, inside, nvidia, updater::HttpClient};
use larp_settings::lmb_config::LmbConfig;
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
};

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

/// DLSS frame generation is asked for on an RTX 20 or 30, which only runs it with the unlocker.
pub fn needs_mfg(c: &LmbConfig, gpu: Option<&str>) -> bool {
    let g = &c.graphics;
    let gpu = gpu.unwrap_or_default().to_ascii_uppercase();
    let model = gpu.split("GEFORCE RTX").nth(1).unwrap_or_default().trim_start();
    (model.starts_with("20") || model.starts_with("30"))
        && model.bytes().take_while(u8::is_ascii_digit).count() == 4
        && g.frame_generation != "off"
        && g.frame_generator == "dlss"
        && g.mfg_unlocker != "off"
        && g.streamline != "off"
        && g.frame_warp == "off"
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

/// The DLSS 5 model is NVIDIA's (the openNR build is clshortfuse's of it), so it is not redistributed here. The launcher
/// takes it from the release VODKA takes it from too, and of that zip of 745 MB only the one file the card needs.
const NR_URL: &str = "https://github.com/ShyVortex/dlss-unlocked/releases/download/NR-v0.10.11/dlss-unlocked-standalone-NR-v0.10.11.zip";
const NR_PART: usize = 8 << 20;

/// A deflated file inside a zip on a server.
struct Member {
    name: &'static str,
    /// Where its local header starts.
    at: u64,
    packed: u64,
    size: u64,
    sha256: &'static str,
    to: &'static str,
}

/// RTX 20, 30 and 40.
const NR_OPEN: Member = Member {
    name: "nvngx_dlssnr.dll",
    at: 6_628_021,
    packed: 192_378_673,
    size: 276_162_560,
    sha256: nvidia::OPEN_NR_SHA256,
    to: "bin/dlss-nr-compat/nvngx_dlssnr.dll",
};
/// RTX 50, signed by NVIDIA.
const NR_SIGNED: Member = Member {
    name: "OptiScaler/streamline/nvngx_dlssnr.dll",
    at: 546_782_155,
    packed: 182_609_524,
    size: 266_424_944,
    sha256: "2bc19bc09a7b89dd44f73e2ac0108fcc586e2154bdd0830f242f4f040e28789f",
    to: "bin/dlssnr/nvngx_dlssnr.dll",
};

fn nr_member(hw: &Hardware) -> Option<&'static Member> {
    match hw.arch_name() {
        "turing" | "ampere" | "ada" => Some(&NR_OPEN),
        "blackwell" => Some(&NR_SIGNED),
        _ => None,
    }
}

/// DLSS 5 is on, the card can run it and its file is not there.
pub fn needs_nr(root: &Path, c: &LmbConfig, hw: &Hardware) -> bool {
    c.graphics.dlss_nr && nr_member(hw).is_some() && !frontier::dlss_nr_ready(root, &c.graphics.dlss_nr_build, hw)
}

/// Downloads the model's file, counting MiB in `progress`. It appears under its name only whole and checked.
pub fn get_nr(root: &Path, hw: &Hardware, http: &dyn HttpClient, progress: &AtomicUsize) -> Result<()> {
    let member = nr_member(hw).context("DLSS 5 needs a GeForce RTX card")?;
    get_member(root, NR_URL, member, http, progress)
}

fn get_member(root: &Path, url: &str, m: &Member, http: &dyn HttpClient, progress: &AtomicUsize) -> Result<()> {
    let path = inside(root, Path::new(m.to))?;
    ensure!(!path.try_exists()?, "The DLSS 5 file is already there");
    let dir = path.parent().context("parent")?;
    fs::create_dir_all(dir)?;
    let head = http.get_range(url, m.at, 30 + m.name.len())?;
    let word = |at: usize| u64::from(u16::from_le_bytes([head[at], head[at + 1]]));
    ensure!(
        head.len() == 30 + m.name.len()
            && head.starts_with(b"PK\x03\x04")
            && word(8) == 8
            && word(26) == m.name.len() as u64
            && &head[30..] == m.name.as_bytes(),
        "The DLSS 5 download is not the expected file"
    );
    let from = m.at + 30 + word(26) + word(28);
    let parts = Parts { http, url, next: from, end: from + m.packed, part: Vec::new(), read: 0, progress, done: 0 };
    let mut unpacked = flate2::read::DeflateDecoder::new(parts).take(m.size + 1);
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    let mut hash = Sha256::new();
    let mut size = 0u64;
    let mut piece = vec![0u8; 1 << 20];
    loop {
        let n = unpacked.read(&mut piece)?;
        if n == 0 {
            break;
        }
        hash.update(&piece[..n]);
        file.write_all(&piece[..n])?;
        size += n as u64;
    }
    ensure!(
        size == m.size && format!("{:x}", hash.finalize()) == m.sha256,
        "The downloaded DLSS 5 file is not the expected file"
    );
    file.as_file().sync_all()?;
    file.persist_noclobber(&path)?;
    Ok(())
}

/// A stretch of a file on a server, read part by part: the whole of it never sits in memory.
struct Parts<'a> {
    http: &'a dyn HttpClient,
    url: &'a str,
    next: u64,
    end: u64,
    part: Vec<u8>,
    read: usize,
    progress: &'a AtomicUsize,
    done: usize,
}

impl Read for Parts<'_> {
    fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
        if self.read == self.part.len() {
            let len = (self.end - self.next).min(NR_PART as u64) as usize;
            if len == 0 {
                return Ok(0);
            }
            let mut tries = 0;
            self.part = loop {
                match self.http.get_range(self.url, self.next, len) {
                    Ok(part) if part.len() == len => break part,
                    Ok(_) => return Err(std::io::Error::other("The download stopped early")),
                    Err(e) if tries == 4 => return Err(std::io::Error::other(format!("{e:#}"))),
                    Err(_) => {
                        tries += 1;
                        std::thread::sleep(std::time::Duration::from_secs(if cfg!(test) { 0 } else { tries }));
                    }
                }
            };
            self.next += len as u64;
            self.read = 0;
            self.done += len;
            self.progress.store(self.done >> 20, Relaxed);
        }
        let n = to.len().min(self.part.len() - self.read);
        to[..n].copy_from_slice(&self.part[self.read..self.read + n]);
        self.read += n;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct Serve(Vec<u8>);
    impl HttpClient for Serve {
        fn get_bytes(&self, url: &str, _: usize) -> Result<Vec<u8>> {
            assert_eq!(url, MFG_URL);
            Ok(self.0.clone())
        }
    }

    /// Serves parts of a file; every other request fails once.
    struct Ranges(Vec<u8>, Cell<u32>);
    impl HttpClient for Ranges {
        fn get_bytes(&self, _: &str, _: usize) -> Result<Vec<u8>> {
            anyhow::bail!("only parts are asked for")
        }
        fn get_range(&self, _: &str, start: u64, len: usize) -> Result<Vec<u8>> {
            self.1.set(self.1.get() + 1);
            ensure!(self.1.get() % 2 == 1, "connection lost");
            Ok(self.0[start as usize..start as usize + len].to_vec())
        }
    }

    #[test]
    fn the_dlss5_file_is_cut_out_of_the_zip_and_checked() -> Result<()> {
        let model: Vec<u8> = (0..3_000_000u32).flat_map(|i| i.wrapping_mul(2_654_435_761).to_le_bytes()).collect();
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let deflated = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("other.dll", deflated)?;
        zip.write_all(b"not this one")?;
        zip.start_file("model.dll", deflated)?;
        zip.write_all(&model)?;
        let zip = zip.finish()?.into_inner();
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&zip))?;
        let (at, packed) = {
            let f = archive.by_name("model.dll")?;
            (f.header_start(), f.compressed_size())
        };
        assert!(packed as usize > NR_PART, "more than one part");
        let sha: &'static str = Box::leak(format!("{:x}", Sha256::digest(&model)).into_boxed_str());
        let member = Member { name: "model.dll", at, packed, size: model.len() as u64, sha256: sha, to: "bin/x/model.dll" };
        let d = tempfile::tempdir()?;
        let progress = AtomicUsize::new(0);
        let http = Ranges(zip, Cell::new(0));
        get_member(d.path(), "u", &member, &http, &progress)?;
        assert!(fs::read(d.path().join(member.to))? == model);
        assert_eq!(progress.load(Relaxed), packed as usize >> 20);
        assert!(get_member(d.path(), "u", &member, &http, &progress).is_err(), "already there");

        for wrong in [
            Member { sha256: MFG_SHA256, to: "bin/y/model.dll", ..member },
            Member { size: member.size - 1, to: "bin/y/model.dll", ..member },
            Member { name: "other.dll", to: "bin/y/model.dll", ..member },
        ] {
            http.1.set(0);
            assert!(get_member(d.path(), "u", &wrong, &http, &progress).is_err());
            assert_eq!(fs::read_dir(d.path().join("bin/y"))?.count(), 0, "nothing half done is left");
        }
        Ok(())
    }

    #[test]
    fn each_card_gets_its_own_dlss5_file_only_when_it_is_on() -> Result<()> {
        let d = tempfile::tempdir()?;
        let card = |name: &str| Hardware { vendor: Some(0x10de), gpu: Some(name.into()), ..Default::default() };
        let mut c = LmbConfig::default();
        assert!(!needs_nr(d.path(), &c, &card("NVIDIA GeForce RTX 3060 Ti")), "DLSS 5 is off");
        c.graphics.dlss_nr = true;
        for (name, to) in [
            ("NVIDIA GeForce RTX 2070", Some(NR_OPEN.to)),
            ("NVIDIA GeForce RTX 3060 Ti", Some(NR_OPEN.to)),
            ("NVIDIA GeForce RTX 4080 SUPER", Some(NR_OPEN.to)),
            ("NVIDIA GeForce RTX 5070", Some(NR_SIGNED.to)),
            ("NVIDIA GeForce GTX 1080", None),
            ("AMD Radeon RX 7900 XTX", None),
        ] {
            let hw = card(name);
            assert_eq!(nr_member(&hw).map(|m| m.to), to, "{name}");
            assert_eq!(needs_nr(d.path(), &c, &hw), to.is_some(), "{name}");
        }
        for (name, m) in [("NVIDIA GeForce RTX 3060 Ti", &NR_OPEN), ("NVIDIA GeForce RTX 5070", &NR_SIGNED)] {
            let path = d.path().join(m.to);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(&path, b"model")?;
            assert!(!needs_nr(d.path(), &c, &card(name)), "{name}");
        }
        Ok(())
    }

    /// The real download, 190 MB: `cargo test --release -- --ignored the_real_dlss5_files`.
    #[test]
    #[ignore = "downloads both files"]
    fn the_real_dlss5_files_arrive() -> Result<()> {
        let d = tempfile::tempdir_in(std::env::var("LARP_NR_TEST_DIR")?)?;
        for m in [&NR_OPEN, &NR_SIGNED] {
            let start = std::time::Instant::now();
            get_member(d.path(), NR_URL, m, &crate::updater::WinHttpClient, &AtomicUsize::new(0))?;
            println!("{} in {:.0?}", m.to, start.elapsed());
        }
        Ok(())
    }

    #[test]
    fn only_rtx_20_and_30_with_dlss_frame_generation_need_the_unlocker() {
        let mut c = LmbConfig::default();
        c.graphics.frame_generator = "dlss".into();
        let card = Some("NVIDIA GeForce RTX 3060 Ti");
        assert!(!needs_mfg(&c, card), "frame generation is off");
        c.graphics.frame_generation = "2x".into();
        assert!(needs_mfg(&c, card));
        assert!(needs_mfg(&c, Some("NVIDIA GeForce RTX 2080 Laptop GPU")));
        for other in ["NVIDIA GeForce RTX 4070", "NVIDIA GeForce RTX 5090", "NVIDIA GeForce GTX 1080", "AMD Radeon RX 7900 XTX", "NVIDIA RTX 3000 Ada"] {
            assert!(!needs_mfg(&c, Some(other)), "{other}");
        }
        assert!(!needs_mfg(&c, None));
        c.graphics.mfg_unlocker = "off".into();
        assert!(!needs_mfg(&c, card));
        c.graphics.mfg_unlocker = "auto".into();
        c.graphics.frame_generator = "fsr".into();
        assert!(!needs_mfg(&c, card));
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
