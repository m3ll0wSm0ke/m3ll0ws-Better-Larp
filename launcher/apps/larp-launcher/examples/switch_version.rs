//! Switches an install to another version without the window, for checking release packages.
//! Run: cargo run --release --example switch_version -- <install folder> <version> [--online]
use anyhow::{Context, Result};
use larp_launcher::{
    brand, discover,
    updater::{self, HttpClient, WinHttpClient},
    versions,
};
use std::sync::atomic::{AtomicUsize, Ordering};

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = std::path::absolute(args.first().context("install folder")?)?;
    let wanted = args.get(1).context("version")?;
    let online = if args.iter().any(|a| a == "--online") {
        updater::parse_release_list(&WinHttpClient.get_bytes(brand::LIST_API, 8 << 20)?)?
    } else {
        vec![]
    };
    let current = discover::read_version_manifest(&root)?.version;
    let list = versions::merge(&current, versions::stored(&root), online);
    for e in &list {
        println!(
            "{} current={} kept={} online={}",
            e.version,
            e.current,
            e.stored.is_some(),
            e.online.is_some()
        );
    }
    let entry = list
        .iter()
        .find(|e| e.version == *wanted)
        .context("version not listed")?;
    let mib = AtomicUsize::new(0);
    let report = versions::install(&root, entry, &WinHttpClient, &mib)?;
    println!(
        "{current} -> {} files={} kept={:?} left alone={} downloaded={} MiB",
        discover::read_version_manifest(&root)?.version,
        report.files_updated,
        report.kept_version,
        report.preserved_paths.len(),
        mib.load(Ordering::Relaxed)
    );
    Ok(())
}
