//! Runs Native Setup's "Prepare game files" step without the window (local check tool, not shipped).
//! Run: cargo run --release --example native_prepare -- <install folder> <source game folder>
use anyhow::{Context, Result};
use larp_launcher::native_setup as setup;
use std::sync::atomic::AtomicBool;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = std::path::absolute(args.first().context("install folder")?)?;
    let source = std::path::absolute(args.get(1).context("source game folder")?)?;
    let request = setup::SetupRequest::new(&root, &source);
    let cancel = AtomicBool::new(false);
    let mut last = String::new();
    let report = setup::prepare_core(&request, &setup::ProcessRunner, &cancel, &mut |p| {
        let line = format!("{p:?}");
        if line != last {
            println!("{line}");
            last = line;
        }
    })?;
    println!("DONE {report:?}");
    println!("status {:?}", setup::setup_status(&root));
    Ok(())
}
