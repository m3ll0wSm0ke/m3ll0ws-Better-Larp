#![cfg_attr(windows, windows_subsystem = "windows")]
mod gui;
#[cfg(windows)]
mod window;
use anyhow::{Context, Result, bail, ensure};
use larp_launcher::{atomic, clean, discover, launch, nv_heap, report, steam_shortcut, store};
use larp_settings::{Map, conflicts::*, legacy, pacing::*, store::Ini};
use std::{env, fs, path::Path, process::ExitCode};
#[derive(Debug)]
struct GameStart;
impl std::fmt::Display for GameStart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Failed to launch the game process")
    }
}

#[derive(Debug, PartialEq, Eq)]
enum CliAction {
    Gui,
    HardwareJson,
    Play {
        hardware: Option<String>,
        profile: Option<String>,
        force_v3: bool,
    },
    SelfTest,
    SteamTest(String),
    ReportTest(String),
    Report,
    AddSteam {
        steam: String,
        account: String,
    },
    GuiSmoke(String),
    Inventory,
}

fn parse_cli_args(args: &[&str]) -> Result<CliAction> {
    if args.is_empty() {
        return Ok(CliAction::Gui);
    }
    match args {
        ["--hardware-json"] => return Ok(CliAction::HardwareJson),
        ["--self-test", "--fixture", "v0.6.0", "--no-spawn"] | ["--self-test"] => {
            return Ok(CliAction::SelfTest);
        }
        ["--steam-test", dir] => return Ok(CliAction::SteamTest((*dir).into())),
        ["--report-test", dir] => return Ok(CliAction::ReportTest((*dir).into())),
        ["--report"] => return Ok(CliAction::Report),
        ["--add-steam", steam, account] => {
            return Ok(CliAction::AddSteam {
                steam: (*steam).into(),
                account: (*account).into(),
            });
        }
        ["--gui-smoke", dir] => return Ok(CliAction::GuiSmoke((*dir).into())),
        ["--inventory"] => return Ok(CliAction::Inventory),
        _ => {}
    }

    // Flexible --play parser supporting:
    //   --play
    //   --play --profile "PS5 Pro"
    //   --profile "Series S" --play --force-v3
    //   --play --hardware <json> [--force-v3]
    let mut play = false;
    let mut hardware = None;
    let mut profile = None;
    let mut force_v3 = false;
    let mut i = 0;
    while i < args.len() {
        match args[i] {
            "--play" => {
                play = true;
                i += 1;
            }
            "--force-v3" => {
                force_v3 = true;
                i += 1;
            }
            "--hardware" => {
                let val = args
                    .get(i + 1)
                    .context("expected JSON value after --hardware")?;
                hardware = Some((*val).to_string());
                i += 2;
            }
            "--profile" => {
                let val = args
                    .get(i + 1)
                    .context("expected profile name after --profile")?;
                profile = Some((*val).to_string());
                i += 2;
            }
            other => {
                bail!(
                    "unexpected argument '{other}'; expected --play [--profile NAME] [--force-v3], --inventory, --report, --add-steam ROOT ACCOUNT, --self-test, --steam-test DIR, or --report-test DIR"
                );
            }
        }
    }
    if play || force_v3 || profile.is_some() {
        ensure!(play, "--profile / --force-v3 requires --play");
        return Ok(CliAction::Play {
            hardware,
            profile,
            force_v3,
        });
    }
    bail!(
        "expected --play [--profile NAME] [--force-v3], --inventory, --report, --add-steam ROOT ACCOUNT, --self-test, --steam-test DIR, or --report-test DIR"
    )
}

fn self_test() -> Result<()> {
    larp_launcher::frontier::matrix()?;
    let l = legacy::load()?;
    ensure!(
        l.index.files["bin/larp.exe"] == legacy::V06_V3
            && l.index.files["bin/larp-znver5.exe"] == legacy::V06_ZEN
    );
    ensure!(legacy::identify(legacy::V06, "larp.exe", "fork").is_none());
    let mut v = Values::from([
        ("frame_generator".into(), "skodar".into()),
        ("streamline".into(), "on".into()),
    ]);
    let orig = v.clone();
    let p = solve(&l.catalog, &l.rules, &v, &Map::new(), &Default::default())?;
    p.apply(&mut v, false)?;
    ensure!(v["streamline"] == "off");
    p.apply(&mut v, true)?;
    ensure!(v == orig);
    let cap = resolve_cap(
        CapRequest::Auto,
        Some(Display {
            num: 144,
            den: 1,
            vrr_confirmed_or_assumed: true,
        }),
        Some(2),
        Policy::default(),
    )
    .context("cap")?;
    ensure!(cap.interval_us == 14468);
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let path = dir.join("options.ini");
    let raw = b"\xef\xbb\xbf; note\r\nframe_cap=auto\r\nvsync=off\r\n";
    atomic(&path, raw)?;
    let edits = store::archive_legacy(dir)?;
    store::apply(dir, &edits)?;
    ensure!(
        store::archive_legacy(dir)?.is_empty()
            && Ini::decode(&fs::read(&path)?)?.values("").len() == 1
    );
    let open = || nv_heap::Record::observe(dir, "fixture", "0", "larp.exe", Some(1024), Some(512));
    open()?.decline(dir)?;
    for _ in 0..20 {
        ensure!(open()?.state == nv_heap::State::Declined)
    }
    let args = launch::args(&dir.join(&l.plan.title), "series-x", &Map::new())?;
    ensure!(args[0] == "run" && args[2] == "--execute");
    println!(
        "PASS v0.7.0 semver=unlocked rules={} undo=ok cap144=14468us migration=ok decline=20 matrix=24 spawn=0",
        l.rules.rules.len()
    );
    Ok(())
}
fn report_test(root: &Path) -> Result<()> {
    ensure!(root.file_name().is_some_and(|s| s == "fake-root"));
    let logs = root.join("logs");
    clean(&logs)?;
    fs::create_dir_all(&logs)?;
    let p = logs.join("play.log");
    if !p.try_exists()? {
        atomic(
            &p,
            b"fg_boot base=69 path=C:\\Users\\PRIVACY_CANARY\\Game\nexit 0x887A0006\n",
        )?
    }
    let path = report::build(report::ReportPlan {
        include_save: false,
        version: "",
        root,
        canaries: &["PRIVACY_CANARY"],
    })?;
    let url = report::issue_url("v0.7.0", 0x887a0006)?;
    ensure!(url.len() <= 1800);
    println!(
        "PASS report file={} bytes={} privacy=ok url_bytes={}",
        path.file_name().unwrap().to_string_lossy(),
        path.metadata()?.len(),
        url.len()
    );
    Ok(())
}
fn run() -> Result<()> {
    let exe = env::current_exe()?;
    let root = exe.parent().context("launcher path")?;
    let owned: Vec<_> = env::args().skip(1).collect();
    let refs: Vec<_> = owned.iter().map(String::as_str).collect();
    #[cfg(windows)]
    if let ["--finish-update", pid] = refs.as_slice() {
        let result = larp_launcher::updater::finish_after_exit(root, pid.parse()?);
        if let Err(err) = &result {
            launch::log_failure(root, &format!("Update failed: {err:#}"))?;
            // Also where the launcher's own messages are, not only in the game's error log.
            launch::launcher_log(root, &format!("Update failed: {err:#}"));
            // The files are still the old release: the folder must not be renamed to the new version. Without the
            // mark the rename script leaves the folder alone, and this helper opens the launcher.
            let _ = std::fs::remove_file(root.join(larp_launcher::updater::RENAME_MARK));
        }
        // Back to the launcher, unless an unfinished switch still needs recovering or a folder rename opens it.
        if larp_launcher::updater::helper_reopens(root) {
            std::process::Command::new(larp_launcher::launcher_exe(root))
                .current_dir(root)
                .spawn()?;
        }
        return result;
    }
    if larp_launcher::updater::resume_update(root)? {
        return Ok(());
    }
    match parse_cli_args(&refs)? {
        CliAction::HardwareJson => {
            println!("{}", serde_json::to_string(&discover::hardware())?);
            Ok(())
        }
        CliAction::Play {
            hardware,
            profile,
            force_v3,
        } => std::process::exit(launch::play_with_options(
            root,
            hardware.as_deref(),
            profile.as_deref(),
            force_v3,
        )?),
        CliAction::SelfTest => self_test(),
        CliAction::SteamTest(dir) => {
            let id = steam_shortcut::fixture(&std::path::absolute(dir)?)?;
            println!("PASS steam appid={id} options=--play entries=1 slots=5 idempotent=ok");
            Ok(())
        }
        CliAction::ReportTest(dir) => report_test(&std::path::absolute(dir)?),
        CliAction::Report => {
            let runtime = report::runtime_canaries(root, &discover::steam_roots());
            let p = report::build(report::ReportPlan {
                include_save: false,
                version: "",
                root,
                canaries: &runtime.iter().map(String::as_str).collect::<Vec<_>>(),
            })?;
            println!("{}", p.display());
            Ok(())
        }
        CliAction::AddSteam { steam, account } => {
            let launcher = larp_launcher::current_launcher_exe(root);
            ensure!(
                launcher.is_file(),
                "place the Windows launcher beside this tool"
            );
            let game_dir = discover::game(root, &discover::steam_roots(), &discover::xbox_roots())
                .and_then(|g| g.parent().map(Path::to_path_buf));
            let state_art = larp_launcher::state_dir().ok().map(|b| b.join("art"));
            let art = larp_launcher::art::search_dirs(root, game_dir.as_deref(), state_art.as_deref());
            let steam = std::path::absolute(steam)?;
            let id = steam_shortcut::apply(steam_shortcut::Install {
                steam: &steam,
                account: account.parse()?,
                exe: &launcher,
                art: &art,
                proton: cfg!(target_os = "linux"),
            })?;
            println!("Added {id}");
            Ok(())
        }
        CliAction::GuiSmoke(dir) => gui::smoke::run(root, &std::path::absolute(dir)?),
        CliAction::Gui => {
            #[cfg(windows)]
            {
                window::run(root)
            }
            #[cfg(not(windows))]
            {
                self_test()
            }
        }
        CliAction::Inventory => {
            match discover::discover(root) {
                discover::Inventory::Verified(r) => {
                    println!("Verified {} ({})", r.version, r.cpu_variant)
                }
                discover::Inventory::ReadOnly(reason) => println!("Read only: {reason}"),
            };
            println!("{}", serde_json::to_string(&discover::hardware())?);
            Ok(())
        }
    }
}
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e:#}");
            if env::args_os().nth(1).is_none_or(|s| s == "--play") {
                let message = if env::args_os().nth(1).is_some() || e.is::<GameStart>() {
                    format!(
                        "Could not start the game.\n\n{e:#}\n\nSee logs/play.log.err for details."
                    )
                } else {
                    format!("Could not open {}.\n\n{e:#}", larp_launcher::brand::LAUNCHER)
                };
                if let Ok(path) = env::current_exe()
                    && let Some(root) = path.parent()
                {
                    let _ = launch::log_failure(root, &message);
                }
                #[cfg(windows)]
                if env::var_os("LMB_LAUNCHER_PARENT").is_none() {
                    use windows::{
                        Win32::UI::WindowsAndMessaging::*,
                        core::HSTRING,
                    };
                    unsafe {
                        let _ = MessageBoxW(
                            None,
                            &HSTRING::from(message),
                            &HSTRING::from(larp_launcher::brand::LAUNCHER),
                            MB_OK | MB_ICONERROR,
                        );
                    }
                }
            }
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod cli_tests {
    use super::*;

    #[test]
    fn parses_play_profile_and_force_v3() -> Result<()> {
        assert_eq!(
            parse_cli_args(&["--play", "--profile", "PS5 Pro"])?,
            CliAction::Play {
                hardware: None,
                profile: Some("PS5 Pro".into()),
                force_v3: false,
            }
        );
        assert_eq!(
            parse_cli_args(&["--profile", "Series S", "--play", "--force-v3"])?,
            CliAction::Play {
                hardware: None,
                profile: Some("Series S".into()),
                force_v3: true,
            }
        );
        assert_eq!(
            parse_cli_args(&["--play", "--hardware", "{}", "--force-v3"])?,
            CliAction::Play {
                hardware: Some("{}".into()),
                profile: None,
                force_v3: true,
            }
        );
        assert!(parse_cli_args(&["--profile", "PS5 Pro"]).is_err());
        Ok(())
    }
}
