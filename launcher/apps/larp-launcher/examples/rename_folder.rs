//! Starts the folder rename the way the launcher does after an update, then exits (so the script's
//! wait for this process ends at once). For checking it in a throwaway folder.
//! Run: cargo run --release --example rename_folder -- <install folder> <version id>
use anyhow::{Context, Result};

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = std::path::absolute(args.first().context("install folder")?)?;
    let version = args.get(1).context("version id, such as 0.7.0-better.5")?;
    match larp_launcher::rename::schedule(&root, version)? {
        Some(new) => println!("rename to {} starts when this program ends", new.display()),
        None => println!("nothing to rename"),
    }
    Ok(())
}
