//! Multiplayer sessions. The session program (`multiplayer\vimp.exe`, UNBOUND MULTIPLAYER) prepares a session: the client
//! in `mods`, a data folder of its own, the server's files. The launcher then starts the game as it always does, with the
//! player's `lmb.toml`. When the game closes the session program puts the mods back.

use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::BTreeMap as Map,
    fs,
    path::{Path, PathBuf},
};

/// How the window tells `--play` about a session. The environment, not the command line: other programs can read that.
pub const SERVER: &str = "LMB_MP_SERVER";
pub const NAME: &str = "LMB_MP_NAME";
pub const PASSWORD: &str = "LMB_MP_PASSWORD";
pub const PREFIX: &str = "LMB_MP_";

const HANDOFF: &str = "logs/multiplayer-session.json";
const LOG: &str = "logs/multiplayer.log";
const DATA: &str = "LARP_DATA_DIR";

/// The session program of this installation.
pub fn program(root: &Path) -> PathBuf {
    root.join("multiplayer").join("vimp.exe")
}

pub fn installed(root: &Path) -> bool {
    program(root).is_file()
}

#[derive(Clone, PartialEq, Eq)]
pub struct Request {
    pub server: String,
    pub name: String,
    pub password: String,
}

impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Request({} as {})", self.server, self.name)
    }
}

impl Request {
    pub fn new(server: &str, name: &str, password: &str) -> Result<Self> {
        let (server, name) = (server.trim(), name.trim());
        ensure!(valid_server(server), "Enter the host's address, such as 192.168.1.20 or 100.64.0.5:7788");
        let count = name.chars().count();
        ensure!(
            (1..=24).contains(&count)
                && !name.starts_with('-')
                && name.chars().all(|c| c.is_alphanumeric() || " -_.".contains(c)),
            "Pick a player name of 1 to 24 letters, digits, spaces, dots, dashes or underscores"
        );
        ensure!(!password.contains(char::is_control), "The password has a character that cannot be used");
        Ok(Self { server: server.into(), name: name.into(), password: password.into() })
    }

    /// The session `--play` was asked for, if any.
    pub fn from_env() -> Result<Option<Self>> {
        let get = |k| std::env::var(k).unwrap_or_default();
        let server = get(SERVER);
        if server.is_empty() {
            return Ok(None);
        }
        Self::new(&server, &get(NAME), &get(PASSWORD)).map(Some)
    }

    pub fn env(&self) -> [(&'static str, &str); 3] {
        [(SERVER, &self.server), (NAME, &self.name), (PASSWORD, &self.password)]
    }
}

fn valid_server(s: &str) -> bool {
    let (host, port) = s.rsplit_once(':').map_or((s, None), |(h, p)| (h, Some(p)));
    let label = |l: &str| {
        (1..=63).contains(&l.len())
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    host.len() <= 253
        && host.split('.').all(label)
        && port.is_none_or(|p| p.bytes().all(|b| b.is_ascii_digit()) && p.parse::<u16>().is_ok_and(|n| n > 0))
}

#[derive(Debug, PartialEq)]
pub struct Session {
    pub vars: Map<String, String>,
    pub title_args: Vec<String>,
}

#[derive(serde::Deserialize)]
struct Handoff {
    version: u32,
    env: Map<String, String>,
    title_args: Vec<String>,
}

/// Takes only what a session may set: its own variables and the data folder, which must be inside this installation's
/// `vimp` folder (or the `ViMP` one in `local`, used for an installation inside a source tree, where the engine takes no
/// data), so a session can never run on the campaign's saves.
fn read_handoff(root: &Path, local: Option<&Path>, raw: &[u8]) -> Result<Session> {
    let h: Handoff = serde_json::from_slice(raw).context("Unreadable multiplayer session")?;
    ensure!(h.version == 1, "The multiplayer mod is newer than this launcher. Update the launcher.");
    for k in h.env.keys() {
        ensure!(k == DATA || k.starts_with("VIMP_"), "Unexpected multiplayer setting {k}");
    }
    let data = h.env.get(DATA).filter(|d| !d.is_empty()).context("The session has no data folder of its own")?;
    let data = Path::new(data).canonicalize().context("The session's data folder is missing")?;
    let own = [Some(root.join("vimp")), local.map(|l| l.join("ViMP"))];
    let safe = own.into_iter().flatten().filter_map(|d| d.canonicalize().ok()).any(|d| data.starts_with(&d) && data != d);
    ensure!(safe, "The session would use the campaign's saves. Not started.");
    for a in &h.title_args {
        ensure!(a.starts_with('-') && !a.contains(['"', '\0']), "Unexpected game argument {a}");
    }
    Ok(Session { vars: h.env, title_args: h.title_args })
}

/// The session program without this process's own variables, with its settings and its list of mods set aside kept in
/// this installation, and its output in `out`.
fn own_process<'a>(
    root: &Path,
    cmd: &'a mut std::process::Command,
    out: fs::File,
) -> Result<&'a mut std::process::Command> {
    for (k, _) in std::env::vars_os() {
        let name = k.to_string_lossy().to_ascii_uppercase();
        if name.starts_with(PREFIX) || name.starts_with("VIMP_") || name.starts_with("LARP_") {
            cmd.env_remove(k);
        }
    }
    cmd.env("VIMP_CONFIG", root.join("multiplayer").join("config.ini"))
        .current_dir(root)
        .stdin(std::process::Stdio::null())
        .stdout(out.try_clone()?)
        .stderr(out);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    Ok(cmd)
}

/// Before a game without multiplayer: puts the player's mods back if a session was cut off (a crash, a power cut) or is
/// only just closing. Says so when that did not work; the game can still start.
pub fn recover(root: &Path) -> Option<String> {
    let list = root.join("multiplayer").join("mods-installed.txt");
    if !list.is_file() {
        return None;
    }
    let done = || -> Result<bool> {
        for _ in 0..20 {
            let out = fs::File::create(root.join(LOG))?;
            let mut cmd = std::process::Command::new(program(root));
            own_process(root, cmd.arg("mods-cleanup"), out)?.status()?;
            if !list.is_file() {
                return Ok(true);
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        Ok(false)
    };
    match done() {
        Ok(true) => None,
        Ok(false) => Some("Mods set aside for multiplayer are not back yet. See logs/multiplayer.log.".into()),
        Err(e) => Some(format!("Mods set aside for multiplayer could not be put back: {e:#}")),
    }
}

/// Has the session program prepare `req`. `vars` are the variables the game would get without a session.
pub fn prepare(root: &Path, title: &Path, vars: &Map<String, String>, req: &Request) -> Result<Session> {
    let exe = program(root);
    ensure!(exe.is_file(), "Multiplayer is not installed (multiplayer\\vimp.exe is missing)");
    let (file, log) = (root.join(HANDOFF), root.join(LOG));
    fs::create_dir_all(root.join("logs"))?;
    if file.try_exists()? {
        fs::remove_file(&file)?;
    }
    let out = fs::File::create(&log)?;
    let mut cmd = std::process::Command::new(&exe);
    cmd.args(["play", &req.server, "--name", &req.name, "--clean-mods", "--larp"])
        .arg(root)
        .arg("--game")
        .arg(title)
        .arg("--handoff")
        .arg(&file)
        .args(["--owner-pid", &std::process::id().to_string()]);
    for (flag, key) in [("--data", DATA), ("--cache", "LARP_CACHE_DIR")] {
        if let Some(v) = vars.get(key).filter(|v| !v.is_empty()) {
            cmd.arg(flag).arg(v);
        }
    }
    let status = own_process(root, &mut cmd, out)?
        .env("VIMP_PASSWORD", &req.password)
        .status().context("Cannot start the multiplayer session program")?;
    if !status.success() {
        let said = fs::read(&log).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let last = said.lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or("no reason given");
        bail!("Multiplayer could not prepare the session: {last}");
    }
    let raw = fs::read(&file).context("The multiplayer mod is too old for this launcher")?;
    let _ = fs::remove_file(&file);
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let mut session = read_handoff(root, local.as_deref(), &raw)?;
    if !req.password.is_empty() {
        session.vars.insert("VIMP_PASSWORD".into(), req.password.clone());
    }
    Ok(session)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests() {
        for s in ["192.168.1.20", "100.64.0.5:7788", "my-pc.tail1.ts.net:7788", "localhost"] {
            assert!(Request::new(s, "Jay 1", "").is_ok(), "{s}");
        }
        for s in ["", "--larp", "a b", "host:", "host:0", "host:99999", "-x:1", "a..b", "host:1:2", "h\"x"] {
            assert!(Request::new(s, "Jay", "").is_err(), "{s}");
        }
        for n in ["", "--name", "a\"b", "a\nb", "abcdefghijklmnopqrstuvwxyz"] {
            assert!(Request::new("host", n, "").is_err(), "{n}");
        }
        let r = Request::new(" host ", " Jay ", "secret").unwrap();
        assert_eq!((r.server.as_str(), r.name.as_str()), ("host", "Jay"));
        assert!(!format!("{r:?}").contains("secret"));
    }

    #[test]
    fn a_session_never_runs_on_the_campaign() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let own = root.join("vimp/Jay/data");
        fs::create_dir_all(&own)?;
        fs::create_dir_all(root.join("data"))?;
        let json = |env: serde_json::Value, args: serde_json::Value, v: u32| {
            serde_json::json!({"version": v, "env": env, "title_args": args}).to_string()
        };
        let skip = serde_json::json!(["-skipToIIS"]);
        let good = json(serde_json::json!({DATA: own, "VIMP_SERVER": "h:1"}), skip.clone(), 1);
        let s = read_handoff(root, None, good.as_bytes())?;
        let local = root.join("local");
        let there = local.join("ViMP/larp/Jay/data");
        fs::create_dir_all(&there)?;
        let moved = json(serde_json::json!({DATA: there}), skip.clone(), 1);
        assert!(read_handoff(root, Some(&local), moved.as_bytes()).is_ok());
        assert!(read_handoff(root, None, moved.as_bytes()).is_err());
        assert_eq!(s.title_args, ["-skipToIIS"]);
        assert_eq!(s.vars["VIMP_SERVER"], "h:1");
        for (env, args, v) in [
            (serde_json::json!({DATA: root.join("data")}), skip.clone(), 1),
            (serde_json::json!({DATA: root.join("vimp/../data")}), skip.clone(), 1),
            (serde_json::json!({DATA: root.join("vimp")}), skip.clone(), 1),
            (serde_json::json!({"VIMP_SERVER": "h:1"}), skip.clone(), 1),
            (serde_json::json!({DATA: own, "PATH": "x"}), skip.clone(), 1),
            (serde_json::json!({DATA: own}), serde_json::json!(["run"]), 1),
            (serde_json::json!({DATA: own}), skip.clone(), 2),
        ] {
            let raw = json(env, args, v);
            assert!(read_handoff(root, Some(&local), raw.as_bytes()).is_err(), "{raw}");
        }
        Ok(())
    }

    /// The real session program and a stand-in engine, started the way the window does it. Needs `LMB_TEST_VIMP`
    /// (a folder with the mod's files), `LMB_TEST_ROOT` (an empty folder) and a `LOCALAPPDATA`
    /// inside that folder, so this PC's own mods are never touched. Run by tools/m1_session_test.sh.
    #[cfg(windows)]
    #[test]
    #[ignore = "needs the built multiplayer mod"]
    fn a_session_starts_the_engine_with_the_players_settings() -> Result<()> {
        let root = PathBuf::from(std::env::var("LMB_TEST_ROOT")?);
        let local = PathBuf::from(std::env::var("LOCALAPPDATA")?);
        ensure!(local.starts_with(&root), "LOCALAPPDATA must be inside the test folder");
        let w = |p: &str, t: &str| -> Result<()> {
            let p = root.join(p);
            fs::create_dir_all(p.parent().unwrap())?;
            Ok(fs::write(p, t)?)
        };
        w("bin/version.json", r#"{"version":"v0.7.0"}"#)?;
        w("stub.rs", r##"
            // LARP_NO_MODS LARP_CONFIG: what the session program looks for in an engine.
            fn main() {
                println!("{}", std::hint::black_box("LARP_NO_MODS LARP_CONFIG"));
                let mut t = String::new();
                for a in std::env::args().skip(1) { t += &format!("arg {a}\n"); }
                for (k, v) in std::env::vars() { if k.starts_with("VIMP_") || k.starts_with("LARP_") || k.starts_with("LMB_MP_") { t += &format!("env {k}={v}\n"); } }
                let root = std::env::current_dir().unwrap();
                for d in ["mods", "bin/mods"] { for e in std::fs::read_dir(root.join(d)).into_iter().flatten().flatten() { t += &format!("mod {d}/{}\n", e.file_name().to_string_lossy()); } }
                std::fs::write(root.join("engine-saw.txt"), t).unwrap();
            }"##)?;
        let built = std::process::Command::new("rustc")
            .args(["-O", "-o"]).arg(root.join("bin/larp.exe")).arg(root.join("stub.rs")).status()?;
        ensure!(built.success(), "stub engine");
        w("title.exe", "title")?;
        w("data/1234ABCD/settings.ini", "a = b")?;
        w("bin/mods/UNBOUND.asi", "their mod")?;
        let vimp = PathBuf::from(std::env::var("LMB_TEST_VIMP")?);
        fs::create_dir_all(root.join("multiplayer"))?;
        for f in ["vimp.exe", "vimp.asi", "ViceHook.dll", "client.sha256"] {
            fs::copy(vimp.join(f), root.join("multiplayer").join(f))?;
        }
        let hw = serde_json::to_string(&crate::discover::Hardware { vendor: Some(0x1002), ..Default::default() })?;
        let saw = || fs::read_to_string(root.join("engine-saw.txt")).unwrap_or_default();

        assert_eq!(crate::launch::play_session(&root, Some(&hw), None, true, None)?, 0);
        let alone = saw();
        assert!(alone.contains("mod bin/mods/UNBOUND.asi") && !alone.contains("VIMP_"), "{alone}");
        assert!(alone.trim_end().lines().rfind(|l| l.starts_with("arg ")) == Some("arg --"), "{alone}");

        let req = Request::new("127.0.0.1:9", "Jay 1", "hunter2")?;
        assert_eq!(crate::launch::play_session(&root, Some(&hw), None, true, Some(&req))?, 0);
        let mp = saw();
        for want in ["arg --config", "arg -skipToIIS", "env VIMP_SERVER=127.0.0.1:9", "env VIMP_PASSWORD=hunter2", "mod mods/vimp.asi", "mod mods/ViceHook.dll"] {
            assert!(mp.contains(want), "{want} is missing:\n{mp}");
        }
        assert!(mp.lines().any(|l| l.starts_with("env LARP_DATA_DIR=") && l.to_lowercase().contains("\\vimp\\") && l.ends_with("data")), "{mp}");
        assert!(!mp.contains("UNBOUND.asi\n") && !mp.contains("LMB_MP_"), "{mp}");
        // The same settings as without a session: only the data folder differs.
        let larp = |t: &str| t.lines().filter(|l| l.starts_with("env LARP_") && !l.contains("LARP_DATA_DIR")).map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(larp(&alone), larp(&mp));
        for log in fs::read_dir(root.join("logs"))?.flatten().filter(|e| e.path().is_file()) {
            assert!(!String::from_utf8_lossy(&fs::read(log.path())?).contains("hunter2"), "password in {:?}", log.path());
        }
        Ok(())
    }
}
