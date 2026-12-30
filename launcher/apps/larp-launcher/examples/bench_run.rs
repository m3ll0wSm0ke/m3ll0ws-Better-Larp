//! Runs the launcher's benchmark without its window, for comparing builds and settings:
//! `bench_run <install folder> [full | <measured laps>]`. The game is started by the install's own launcher, as from the tab.
//! Prints each part's numbers; the frame times stay in `benchmark\run\frames.csv`.

use larp_launcher::{benchmark as bench, discover, multiplayer};
use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let root = PathBuf::from(args.next().expect("the install's folder"));
    let how = args.next().unwrap_or_default();
    let choice = if how == "full" { bench::Choice::Full } else { bench::Choice::Drive };
    // The warm-up lap, then so many: the run is stopped at the start of the next.
    let laps = how.to_str().and_then(|a| a.parse::<usize>().ok()).unwrap_or(usize::MAX);
    let hw = discover::hardware();
    bench::make_run(&root, None)?;
    let specs = bench::Specs::of(&hw, "bench_run");
    let at = root.clone();
    let start: bench::StartGame = Box::new(move |req, dir| {
        let mut cmd = std::process::Command::new(at.join("Better-Larp-Launcher.exe"));
        for k in [multiplayer::SERVER, multiplayer::NAME, multiplayer::PASSWORD, multiplayer::MODS] {
            cmd.env_remove(k);
        }
        Ok(cmd
            .env(bench::ENV, dir)
            .envs(req.env())
            .args(["--play", "--hardware"])
            .arg(serde_json::to_string(&hw)?)
            .env("LMB_LAUNCHER_PARENT", "1")
            .current_dir(&at)
            .spawn()?)
    });
    let run = bench::Run::start(&root, choice, specs, start);
    while !run.finished() {
        if matches!(run.phase(), bench::Phase::Part { index, .. } if index > laps) {
            run.stop();
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    match run.phase() {
        bench::Phase::Done(r) => println!("{}", r.text()),
        bench::Phase::Failed(why, r) => {
            if let Some(r) = r {
                println!("{}", r.text());
            }
            if laps == usize::MAX {
                anyhow::bail!("{why}");
            }
        }
        _ => {}
    }
    Ok(())
}
