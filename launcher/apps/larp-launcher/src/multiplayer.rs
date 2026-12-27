//! Multiplayer sessions. The session program (`multiplayer\vimp.exe`, UNBOUND MULTIPLAYER) prepares a session: the client
//! in `mods`, a data folder of its own, the server's files. The launcher then starts the game as it always does, with the
//! player's `lmb.toml`. When the game closes the session program puts the mods back.
//!
//! Story play loads the client too, offline, for the one menu (M3LL0W'S BETTER LARP MENU): `vimp solo` puts it in for that
//! game only, and its handoff may only say `VIMP_SOLO=1` ([`prepare_solo`]): never a server or another data folder.

use crate::shared_characters::{self, Theirs};
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::BTreeMap as Map,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// How the window tells `--play` about a session. The environment, not the command line: other programs can read that.
pub const SERVER: &str = "LMB_MP_SERVER";
pub const NAME: &str = "LMB_MP_NAME";
pub const PASSWORD: &str = "LMB_MP_PASSWORD";
pub const MODS: &str = "LMB_MP_MODS";
pub const PREFIX: &str = "LMB_MP_";

const HANDOFF: &str = "logs/multiplayer-session.json";
const SOLO_HANDOFF: &str = "logs/multiplayer-solo.json";
const LOG: &str = "logs/multiplayer.log";
const DATA: &str = "LARP_DATA_DIR";

/// The session program of this installation.
pub fn program(root: &Path) -> PathBuf {
    root.join("multiplayer").join("vimp.exe")
}

pub fn installed(root: &Path) -> bool {
    program(root).is_file()
}

/// Which mods run in a session, besides the multiplayer client. Everybody plays with the host's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Mods {
    #[default]
    None,
    /// On the own server: the player's own, where they are, but not these.
    Own(Vec<String>),
    /// The host's, if its programs are still the ones the player said yes to.
    Host(String),
}

impl Mods {
    // `|` is in no file name.
    fn text(&self) -> String {
        match self {
            Self::None => String::new(),
            Self::Own(off) => format!("own|{}", off.join("|")),
            Self::Host(set) => format!("host|{set}"),
        }
    }
    fn read(s: &str) -> Result<Self> {
        Ok(match s.split_once('|') {
            None if s.is_empty() => Self::None,
            Some(("own", off)) => Self::Own(off.split('|').filter(|o| !o.is_empty()).map(Into::into).collect()),
            Some(("host", set)) if valid_set(set) => Self::Host(set.into()),
            _ => bail!("Unknown choice of mods"),
        })
    }
}

fn valid_set(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Clone, PartialEq, Eq)]
pub struct Request {
    pub server: String,
    pub name: String,
    pub password: String,
    pub mods: Mods,
}

impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Request({} as {})", self.server, self.name)
    }
}

impl Request {
    pub fn new(server: &str, name: &str, password: &str) -> Result<Self> {
        let (server, name) = (server.trim(), name.trim());
        ensure!(
            !is_code(server) || invite(server).is_some_and(|(code, _)| code == server),
            "The join code is not complete. Ask your friend to copy it again."
        );
        ensure!(valid_server(server), "Enter the host's address, such as 192.168.1.20 or 100.64.0.5:7788");
        let count = name.chars().count();
        ensure!(
            (1..=24).contains(&count)
                && !name.starts_with('-')
                && name.chars().all(|c| c.is_alphanumeric() || " -_.".contains(c)),
            "Pick a player name of 1 to 24 letters, digits, spaces, dots, dashes or underscores"
        );
        ensure!(!password.contains(char::is_control), "The password has a character that cannot be used");
        Ok(Self { server: server.into(), name: name.into(), password: password.into(), mods: Mods::None })
    }

    /// The session `--play` was asked for, if any.
    pub fn from_env() -> Result<Option<Self>> {
        let get = |k| std::env::var(k).unwrap_or_default();
        let server = get(SERVER);
        if server.is_empty() {
            return Ok(None);
        }
        let r = Self::new(&server, &get(NAME), &get(PASSWORD))?;
        Ok(Some(Self { mods: Mods::read(&get(MODS))?, ..r }))
    }

    pub fn env(&self) -> [(&'static str, String); 4] {
        [(SERVER, self.server.clone()), (NAME, self.name.clone()), (PASSWORD, self.password.clone()), (MODS, self.mods.text())]
    }
}

/// Join codes start with this; then 52 letters and digits naming the host, a dash and the password.
const CODE: &str = "MP-";
const CODE_LEN: usize = 55;

/// Short join codes (vimp-tunnel 0.9.x): 16 of these 32 letters and digits, shown as `K7QX-M2PA-9TRF-W4HN`. The
/// tunnel turns the code into the host's key; [`code_password`] turns it into the game server's password, so the code
/// is all a friend needs.
const SHORT_LETTERS: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const SHORT_LEN: usize = 16;

/// A short code as typed or pasted, as it is shown (upper case, four groups of four).
fn short_code(s: &str) -> Option<String> {
    let s = s.trim();
    let groups: Vec<&str> = s.split('-').collect();
    let dashed = groups.len() == SHORT_LEN / 4 && groups.iter().all(|g| g.len() == 4);
    let plain = s.len() == SHORT_LEN && !s.contains('-');
    let letters = s.replace('-', "").to_ascii_uppercase();
    ((dashed || plain) && letters.bytes().all(|b| SHORT_LETTERS.contains(&b))).then(|| {
        letters.as_bytes().chunks(4).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join("-")
    })
}

/// The game server's password that goes with a short code: the host's server asks for it, a friend's launcher makes the
/// same one from the code.
pub fn code_password(code: &str) -> String {
    use sha2::{Digest, Sha256};
    let letters = code.replace('-', "").to_ascii_uppercase();
    let h = Sha256::new().chain_update(b"better-larp join password v1\0").chain_update(letters).finalize();
    h.iter().take(10).map(|b| SHORT_LETTERS[usize::from(b % 32)] as char).collect()
}

/// This PC's join code as a host, kept so friends can use the same one next time. Whoever has the file can pose as this
/// host. (`join.key` beside it is the key of the long codes before 0.9.x; it is left alone.)
pub fn own_code(root: &Path) -> Result<String> {
    let file = root.join("multiplayer").join("server").join("join.code");
    if let Some(code) = fs::read_to_string(&file).ok().and_then(|t| short_code(&t)) {
        return Ok(code);
    }
    let mut b = [0u8; SHORT_LEN];
    getrandom::fill(&mut b).map_err(|e| anyhow::anyhow!("No random numbers: {e}"))?;
    let letters: String = b.iter().map(|b| SHORT_LETTERS[usize::from(b % 32)] as char).collect();
    fs::create_dir_all(file.parent().context("no folder")?)?;
    crate::atomic(&file, letters.as_bytes())?;
    short_code(&letters).context("a new code")
}

fn is_code(s: &str) -> bool {
    s.get(..CODE.len()).is_some_and(|p| p.eq_ignore_ascii_case(CODE)) || short_code(s).is_some()
}

/// The join code in what a friend sent, also with words around it: the host's part and the password.
pub fn invite(text: &str) -> Option<(String, String)> {
    let words = || text.split(|c: char| !c.is_ascii_alphanumeric() && c != '-');
    if let Some(code) = words().find_map(short_code) {
        let password = code_password(&code);
        return Some((code, password));
    }
    let word = words().find(|w| is_code(w) && w.len() >= CODE_LEN)?;
    let (host, rest) = word.split_at(CODE_LEN);
    let password = match rest.strip_prefix('-') {
        Some(p) => p,
        None if rest.is_empty() => "",
        None => return None,
    };
    let host = host[CODE.len()..].to_ascii_lowercase();
    host.bytes().all(|b| b.is_ascii_alphanumeric()).then(|| (format!("{CODE}{host}"), password.into()))
}

/// Invite links: `better-larp://join/K7QX-M2PA-9TRF-W4HN`. One opens the launcher with the code filled in; nobody joins
/// before pressing Join game. Windows knows them only on PCs where the player turned [`links_on`] on.
pub const LINK: &str = "better-larp://";

pub fn link(code: &str) -> String {
    format!("{LINK}join/{code}")
}

/// What goes on the clipboard: the link, and the code for a friend whose PC does not open links. Pasted whole into the
/// join code field it works too.
pub fn link_text(code: &str) -> String {
    format!("Join my game in Better Larp: {} (or paste the code {code} on the Multiplayer page)", link(code))
}

/// The short code of a clicked link; anything else in it is dropped.
fn link_code(link: &str) -> Option<String> {
    let rest = link.get(..LINK.len()).filter(|p| p.eq_ignore_ascii_case(LINK)).map(|_| &link[LINK.len()..])?;
    let code = rest.get(..5).filter(|p| p.eq_ignore_ascii_case("join/")).map(|_| &rest[5..])?;
    short_code(code.trim_end_matches('/'))
}

fn link_file(root: &Path) -> std::path::PathBuf {
    root.join("multiplayer").join("open.link")
}

/// Keeps a clicked link's code for the launcher's window. False: it is no invite.
pub fn keep_link(root: &Path, link: &str) -> Result<bool> {
    let Some(code) = link_code(link).filter(|_| installed(root)) else { return Ok(false) };
    crate::atomic(&link_file(root), code.as_bytes())?;
    Ok(true)
}

pub fn link_waits(root: &Path) -> bool {
    link_file(root).exists()
}

/// The code of a link clicked in the last ten minutes, once.
pub fn take_link(root: &Path) -> Option<String> {
    let file = link_file(root);
    let fresh = fs::metadata(&file).ok()?.modified().ok()?.elapsed().is_ok_and(|d| d.as_secs() < 600);
    let code = fs::read_to_string(&file).ok();
    fs::remove_file(&file).ok()?;
    code.filter(|_| fresh).and_then(|c| short_code(&c))
}

#[cfg(windows)]
const LINK_KEY: &str = "Software\\Classes\\better-larp";

#[cfg(windows)]
fn link_command(root: &Path) -> String {
    format!("\"{}\" \"%1\"", crate::current_launcher_exe(root).display())
}

/// Whether Windows opens invite links with this launcher (the player's own switch; only their Windows account).
#[cfg(windows)]
pub fn links_on(root: &Path) -> bool {
    use windows::{Win32::System::Registry::*, core::HSTRING};
    let mut buf = [0u16; 1024];
    let mut size = std::mem::size_of_val(&buf) as u32;
    let key = HSTRING::from(format!("{LINK_KEY}\\shell\\open\\command"));
    // SAFETY: the buffer and its size in bytes; Windows ends the text inside it.
    let got = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, &key, None, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut size))
    };
    got.is_ok() && String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]) == link_command(root)
}

#[cfg(windows)]
pub fn set_links(root: &Path, on: bool) -> Result<()> {
    use windows::{Win32::Foundation::ERROR_FILE_NOT_FOUND, Win32::System::Registry::*, core::HSTRING};
    if !on {
        // SAFETY: a key of ours alone, under the player's own classes.
        let done = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(LINK_KEY)) };
        return if done == ERROR_FILE_NOT_FOUND { Ok(()) } else { Ok(done.ok()?) };
    }
    let command = format!("{LINK_KEY}\\shell\\open\\command");
    for (key, name, value) in [
        (LINK_KEY, "", "URL:Better Larp invite".to_string()),
        (LINK_KEY, "URL Protocol", String::new()),
        (command.as_str(), "", link_command(root)),
    ] {
        let wide: Vec<u16> = value.encode_utf16().chain([0]).collect();
        // SAFETY: the text with its end, and its size in bytes.
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(key),
                &HSTRING::from(name),
                REG_SZ.0,
                Some(wide.as_ptr().cast()),
                (wide.len() * 2) as u32,
            )
        }
        .ok()?;
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn links_on(_: &Path) -> bool {
    false
}

#[cfg(not(windows))]
pub fn set_links(_: &Path, _: bool) -> Result<()> {
    anyhow::bail!("Invite links need Windows")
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
/// this installation, and no window.
fn own_process<'a>(
    root: &Path,
    cmd: &'a mut std::process::Command,
) -> &'a mut std::process::Command {
    for (k, _) in std::env::vars_os() {
        let name = k.to_string_lossy().to_ascii_uppercase();
        if name.starts_with(PREFIX) || name.starts_with("VIMP_") || name.starts_with("LARP_") {
            cmd.env_remove(k);
        }
    }
    cmd.env("VIMP_CONFIG", root.join("multiplayer").join("config.ini"))
        .current_dir(root)
        .stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// The server program of this installation.
pub fn server_program(root: &Path) -> PathBuf {
    root.join("multiplayer").join("vimp-server.exe")
}

/// What the Multiplayer page remembers. Never a password.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub name: String,
    pub address: String,
    /// The player's own mods that stay out of multiplayer.
    pub mods_off: Vec<String>,
    /// Friends' mods the player said yes to ([`Shared::set`]).
    pub trusted: Vec<String>,
    /// The player's own character for multiplayer (characters.rs); empty: none is sent.
    pub character: String,
    /// Other players' characters stay out of the game.
    pub others_off: bool,
    /// Hosting: players may bring their own characters.
    pub allow_characters: bool,
    /// Hosting: the host turned the new multiplayer off (the parts made after 2.0; on as shipped since 2.0.8). 2.0.7 had
    /// it off and wrote `new_parts: false` for everybody, asked or not: that name is not read any more.
    pub new_off: bool,
}

/// Mods a host gives to friends, as the session program tells it.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
pub struct Shared {
    /// Names their programs; empty when there are no mods.
    pub set: String,
    pub mods: Vec<String>,
    pub files: u32,
    pub size: u64,
    /// Bytes this PC does not have yet.
    pub missing: u64,
    /// Programs of the set the player never said yes to and has not among their own mods. None: a session program too old
    /// to say.
    pub new_programs: Option<u32>,
}

/// Asks the session program something about mods or characters (`owner`: shared_characters.rs). Its answer, or why not.
pub(crate) fn ask(root: &Path, args: &[&std::ffi::OsStr], password: &str, owner: Option<&str>) -> Result<Vec<u8>> {
    let mut cmd = std::process::Command::new(program(root));
    let cmd = own_process(root, cmd.args(args)).env("VIMP_PASSWORD", password);
    cmd.env("VIMP_LARP", root); // where the player's own mods are
    if let Some(o) = owner {
        cmd.env("VIMP_OWNER", o);
    }
    let out = cmd
        .output()
        .context("Cannot start the multiplayer session program")?;
    ensure!(out.status.success(), "{}", reason(&[out.stdout, out.stderr].concat()));
    Ok(out.stdout)
}

fn reason(said: &[u8]) -> String {
    let said = String::from_utf8_lossy(said);
    let last = said.lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or("no reason given");
    last.strip_prefix("error: ").unwrap_or(last).into()
}

fn shared(raw: &[u8]) -> Result<Shared> {
    let s: Shared = serde_json::from_slice(raw).context("The list of mods is not readable")?;
    ensure!(s.set.is_empty() || valid_set(&s.set), "The list of mods is not readable");
    Ok(s)
}

/// The player's own mods, as the game would load them.
pub fn own_mods(root: &Path) -> Result<Vec<String>> {
    #[derive(serde::Deserialize)]
    struct List {
        mods: Vec<String>,
    }
    let raw = ask(root, &["mods-list".as_ref(), "--larp".as_ref(), root.as_os_str()], "", None)?;
    Ok(serde_json::from_slice::<List>(&raw)?.mods)
}

/// Copies the player's mods, but not `off`, for the server to give to friends.
fn share_mods(root: &Path, off: &[String]) -> Result<(PathBuf, Shared)> {
    let to = root.join("multiplayer").join("server").join("shared-mods");
    let off = off.join("|");
    let args = ["mods-share", "--larp"].map(std::ffi::OsStr::new);
    let more = [root.as_os_str(), "--to".as_ref(), to.as_os_str(), "--off".as_ref(), off.as_ref()];
    let raw = ask(root, &[&args[..], &more[..]].concat(), "", None)?;
    Ok((to, shared(&raw)?))
}

/// A look at a friend's game before joining: it is there, the password is right, and these are its mods.
pub struct Visit {
    server: String,
    password: String,
    pub shared: Shared,
    /// The players' own characters; None: the host does not allow them.
    pub characters: Option<Vec<Theirs>>,
    _tunnel: Option<Tunnel>,
}

impl Visit {
    /// For tests of the page: as if a look had brought `shared`.
    #[doc(hidden)]
    pub fn pretend(shared: Shared) -> Self {
        Self { server: String::new(), password: String::new(), shared, characters: None, _tunnel: None }
    }

    pub fn start(root: &Path, req: &Request) -> Result<Self> {
        let (at, _tunnel) = reach(root, req)?;
        let raw = ask(root, &["mods-look".as_ref(), at.server.as_ref()], &req.password, None)
            .context("Cannot look at your friend's game. Is it still running?")?;
        let characters = shared_characters::look(root, &at.server, &at.password);
        Ok(Self { shared: shared(&raw)?, characters, server: at.server, password: at.password, _tunnel })
    }

    /// This session's characters, for the player `req` is about.
    pub fn at<'a>(&'a self, root: &'a Path, req: &'a Request) -> shared_characters::At<'a> {
        shared_characters::At { root, server: &self.server, password: &self.password, host: &req.server, player: &req.name }
    }

    /// Downloads the mods. `progress` gets the bytes done and the bytes to fetch.
    pub fn fetch(&self, root: &Path, progress: impl Fn(u64, u64)) -> Result<()> {
        use std::io::{BufRead, Read};
        let mut cmd = std::process::Command::new(program(root));
        let mut child = own_process(root, cmd.args(["mods-get", &self.server, &self.shared.set]))
            .env("VIMP_PASSWORD", &self.password)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .context("Cannot start the multiplayer session program")?;
        let mut said = Vec::new();
        for line in std::io::BufReader::new(child.stdout.take().context("no output")?).lines().map_while(Result::ok) {
            let mut words = line.split(' ');
            let mut next = || words.next().unwrap_or_default();
            match (next(), next().parse(), next().parse()) {
                ("progress", Ok(done), Ok(all)) => progress(done, all),
                _ => said.extend(format!("{line}\n").bytes()),
            }
        }
        child.stderr.take().context("no output")?.read_to_end(&mut said)?;
        ensure!(child.wait()?.success(), "{}", reason(&said));
        Ok(())
    }
}

impl Prefs {
    fn path(root: &Path) -> PathBuf {
        root.join("multiplayer").join("launcher.json")
    }
    pub fn load(root: &Path) -> Self {
        fs::read(Self::path(root))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, root: &Path) -> Result<()> {
        crate::atomic(&Self::path(root), &serde_json::to_vec_pretty(self)?)
    }
}

/// This PC's addresses a friend may use: over Tailscale, and in the same network. Asks Windows which of its own
/// addresses it would use; nothing is sent.
pub fn addresses() -> Vec<(&'static str, std::net::Ipv4Addr)> {
    let own = |to: &str| {
        let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
        s.connect(to).ok()?;
        match s.local_addr().ok()?.ip() {
            std::net::IpAddr::V4(ip) => Some(ip),
            _ => None,
        }
    };
    let tailscale = |ip: &std::net::Ipv4Addr| ip.octets()[0] == 100 && ip.octets()[1] & 0xc0 == 64;
    let mut v = Vec::new();
    v.extend(own("100.100.100.100:9").filter(tailscale).map(|ip| ("Over Tailscale", ip)));
    v.extend(
        own("192.0.2.1:9")
            .filter(std::net::Ipv4Addr::is_private)
            .map(|ip| ("Same network", ip)),
    );
    v
}

pub const PORT: u16 = 7788;
const SERVER_LOG: &str = "logs/multiplayer-server.log";
const SERVER_CFG: &str = "# Games you host from the launcher. Yours to edit; updates leave it alone.
# The password is set by the launcher each time, so it is not here.
set sv_hostname \"Private session\"
set sv_maxclients 8
# Never on a public server list.
set sv_master 0
# Who may hurt whom: on (anyone may step out with /passive), opt-in (each player turns it on with /pvp), teams or off.
set vimp_pvp \"on\"
# The players' multiplayer logs come here, to client-logs beside this file: after a freeze or a crash its end too.
set vimp_client_logs \"on\"
set vimp_client_logs_total_mb 200
# Where players start (x,y,z,heading): a beach.
set vimp_spawn \"-2283.9,-5936.5,2.9,0\"
# From multiplayer\\resources. Put a # before a line to leave that part out.
ensure sessionmanager
ensure spawnmanager
ensure basic-gamemode
ensure hardcap
ensure chat
ensure playerlist
ensure playernames
ensure playerblips
ensure voice
ensure pvp
";

/// Before 0.9.4 the file said opt-in, and nobody's hits counted until both had typed /pvp. Files still holding those two
/// lines as they were written get the new ones; a rule the host chose stays.
fn newer_cfg(text: &str) -> Option<String> {
    const OLD: &str = "# Who may hurt whom: on, opt-in (each player decides: /pvp, /passive), teams or off.\nset vimp_pvp \"opt-in\"\n";
    let from = SERVER_CFG.find("# Who may hurt whom")?;
    let to = SERVER_CFG.find("# Where players start")?;
    let plain = text.replace("\r\n", "\n");
    plain.contains(OLD).then(|| plain.replacen(OLD, &SERVER_CFG[from..to], 1))
}

/// The program that carries a session between two PCs, for join codes.
pub fn tunnel_program(root: &Path) -> PathBuf {
    root.join("multiplayer").join("vimp-tunnel.exe")
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Code {
    /// Connecting to the internet.
    #[default]
    Waiting,
    Ready(String),
    Offline,
    Failed(String),
}

/// The join code the game shows at the top of its F10 menu (larp-hle `settings::overlay` reads it): written while
/// this PC hosts with a code or plays through one, removed when that ends.
pub const SHOWN_CODE: &str = "multiplayer/join-code.txt";

/// What a friend pastes, as [`invite`] reads it: a short code alone (it holds the password); a long code, a dash and
/// the password (the code alone without one).
fn invite_text(code: &str, password: &str) -> String {
    if password.is_empty() || short_code(code).is_some() { code.into() } else { format!("{code}-{password}") }
}

fn show_code(path: &Path, invite: Option<&str>) {
    match invite {
        Some(text) => {
            let _ = fs::write(path, text);
        }
        None => {
            let _ = fs::remove_file(path);
        }
    }
}

/// Ends with this process, also when it crashes.
pub struct Tunnel {
    child: std::process::Child,
    /// The join code file this tunnel's code is shown in ([`SHOWN_CODE`]), removed with it.
    shown: Option<PathBuf>,
    #[cfg(windows)]
    _job: std::os::windows::io::OwnedHandle,
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        if let Some(path) = &self.shown {
            show_code(path, None);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Tunnel {
    fn start(root: &Path, log: &str, args: &[&std::ffi::OsStr]) -> Result<(Self, std::process::ChildStdout)> {
        let exe = tunnel_program(root);
        ensure!(exe.is_file(), "Join codes are not installed (multiplayer\\vimp-tunnel.exe is missing)");
        fs::create_dir_all(root.join("logs"))?;
        let mut cmd = std::process::Command::new(exe);
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut child = own_process(root, cmd.args(args))
            .stdout(std::process::Stdio::piped())
            .stderr(fs::File::create(root.join(log))?)
            .spawn()
            .context("Cannot start the join code program")?;
        let out = child.stdout.take().context("no output")?;
        #[cfg(windows)]
        let _job = match end_with_us(&child) {
            Ok(job) => job,
            Err(e) => {
                let _ = child.kill();
                return Err(e);
            }
        };
        let tunnel = Self {
            child,
            shown: None,
            #[cfg(windows)]
            _job,
        };
        Ok((tunnel, out))
    }

    fn host(root: &Path, port: u16, password: &str) -> Result<(Self, Arc<Mutex<Code>>)> {
        // The tunnel reads the short code from the file [`own_code`] keeps.
        let key = root.join("multiplayer").join("server").join("join.code");
        own_code(root)?;
        let port = port.to_string();
        let args = ["host".as_ref(), "--port".as_ref(), port.as_ref(), "--key".as_ref(), key.as_os_str()];
        let (mut tunnel, out) = Self::start(root, "logs/multiplayer-join.log", &args)?;
        let shown = root.join(SHOWN_CODE);
        tunnel.shown = Some(shown.clone());
        let password = password.to_owned();
        let code = Arc::new(Mutex::new(Code::Waiting));
        let shared = code.clone();
        std::thread::spawn(move || {
            use std::io::BufRead;
            let mut mine = String::new();
            let mut now = Code::Waiting;
            for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                match line.trim().split_once(' ').unwrap_or((line.trim(), "")) {
                    ("code", c) => mine = c.into(),
                    ("online", _) => now = Code::Ready(mine.clone()),
                    ("offline", _) => now = Code::Offline,
                    ("error", why) => now = Code::Failed(why.into()),
                    _ => {}
                }
                let ready = match &now {
                    Code::Ready(code) => Some(invite_text(code, &password)),
                    _ => None,
                };
                show_code(&shown, ready.as_deref());
                *shared.lock().unwrap_or_else(|e| e.into_inner()) = now.clone();
            }
            show_code(&shown, None);
            if !matches!(now, Code::Failed(_)) {
                *shared.lock().unwrap_or_else(|e| e.into_inner()) = Code::Failed("it stopped".into());
            }
        });
        Ok((tunnel, code))
    }

    /// Finds the host of a join code. The address the game can use, for as long as the returned tunnel lives.
    fn join(root: &Path, code: &str, password: &str) -> Result<(Self, String)> {
        use std::io::BufRead;
        let (mut tunnel, out) = Self::start(root, "logs/multiplayer-join.log", &["join".as_ref(), code.as_ref()])?;
        // It answers within a minute, or ends; either way there is a line or the end of the output.
        let mut lines = std::io::BufReader::new(out);
        let mut line = String::new();
        lines.read_line(&mut line)?;
        match line.trim().split_once(' ') {
            Some(("ready", address)) if valid_server(address) => {
                // It says little more, but must never wait for a reader.
                std::thread::spawn(move || std::io::copy(&mut lines, &mut std::io::sink()));
                let shown = root.join(SHOWN_CODE);
                show_code(&shown, Some(&invite_text(code, password)));
                tunnel.shown = Some(shown);
                Ok((tunnel, address.into()))
            }
            Some(("error", why)) if why.contains("no game found") => {
                bail!("No game found with this join code. Is your friend still hosting, and is this the newest code?")
            }
            Some(("error", why)) => bail!("The join code did not work: {why}"),
            _ => bail!("The join code program stopped. See logs/multiplayer-join.log."),
        }
    }
}

/// `req` as the game can use it. For a join code that takes a tunnel, which must live as long as the game.
pub fn reach(root: &Path, req: &Request) -> Result<(Request, Option<Tunnel>)> {
    if !is_code(&req.server) {
        return Ok((req.clone(), None));
    }
    let (tunnel, server) = Tunnel::join(root, &req.server, &req.password)?;
    Ok((Request { server, ..req.clone() }, Some(tunnel)))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HostStatus {
    pub online: bool,
    pub players: u32,
    pub max: u32,
    /// It answers but asks for no password: something is wrong, and [`Host::ended`] stops it.
    pub open: bool,
}

/// A server this launcher runs. It ends with it, also when the launcher crashes.
pub struct Host {
    child: std::process::Child,
    #[cfg(windows)]
    _job: std::os::windows::io::OwnedHandle,
    root: PathBuf,
    pub port: u16,
    pub password: String,
    status: Arc<Mutex<HostStatus>>,
    stop: Arc<AtomicBool>,
    tunnel: Option<Tunnel>,
    code: Arc<Mutex<Code>>,
    /// The mods friends get, or why they get none.
    pub mods: Result<Shared, String>,
    /// Players may bring characters of their own.
    pub characters: bool,
    /// The multiplayer parts made after 2.0 are on.
    pub fresh: bool,
}

impl Host {
    /// `on`: which of this PC's addresses it listens on (all of them for friends; only itself in tests, where Windows
    /// would ask about the firewall for each test folder).
    /// Friends get this player's mods, but not `off`. `characters`: players may bring characters of their own.
    /// `fresh`: with the multiplayer parts made after 2.0.
    pub fn start(root: &Path, on: std::net::Ipv4Addr, port: u16, password: &str, off: &[String], characters: bool, fresh: bool) -> Result<Self> {
        // A code a launcher that crashed left behind is no one's now.
        show_code(&root.join(SHOWN_CODE), None);
        let exe = server_program(root);
        ensure!(
            exe.is_file(),
            "Hosting is not installed (multiplayer\\vimp-server.exe is missing)"
        );
        ensure!(!password.is_empty(), "A hosted game needs a password");
        match share_mods(root, off) {
            Ok((dir, mods)) => Self::launch(root, on, port, password, Some(&dir), Ok(mods), characters, fresh),
            Err(e) => Self::launch(root, on, port, password, None, Err(format!("{e:#}")), characters, fresh),
        }
    }

    fn launch(
        root: &Path,
        on: std::net::Ipv4Addr,
        port: u16,
        password: &str,
        shared_mods: Option<&Path>,
        mods: Result<Shared, String>,
        characters: bool,
        fresh: bool,
    ) -> Result<Self> {
        let exe = server_program(root);
        let cfg = root.join("multiplayer").join("server").join("server.cfg");
        if !cfg.is_file() {
            fs::create_dir_all(cfg.parent().unwrap())?;
            fs::write(&cfg, SERVER_CFG)?;
        } else if let Some(newer) = fs::read_to_string(&cfg).ok().and_then(|t| newer_cfg(&t)) {
            crate::atomic(&cfg, newer.as_bytes())?;
        }
        fs::create_dir_all(root.join("logs"))?;
        let out = fs::File::create(root.join(SERVER_LOG))?;
        let mut cmd = std::process::Command::new(exe);
        cmd.arg("--cfg")
            .arg(&cfg)
            .args(["--bind", &format!("{on}:{port}")]);
        let resources = root.join("multiplayer").join("resources");
        if resources.is_dir() {
            cmd.arg("--resources").arg(&resources);
        }
        if let Some(d) = shared_mods {
            cmd.arg("--shared-mods").arg(d);
        }
        if characters {
            cmd.arg("--characters");
        }
        if fresh {
            cmd.arg("--new-multiplayer");
        }
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut child = own_process(root, &mut cmd)
            .env("VIMP_SERVER_PASSWORD", password)
            .stdout(out.try_clone()?)
            .stderr(out)
            .spawn()
            .context("Cannot start the server")?;
        #[cfg(windows)]
        let _job = match end_with_us(&child) {
            Ok(job) => job,
            Err(e) => {
                let _ = child.kill();
                return Err(e);
            }
        };
        let status = Arc::new(Mutex::new(HostStatus::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (shared, ended, home) = (status.clone(), stop.clone(), root.to_path_buf());
        std::thread::spawn(move || {
            let address = format!("127.0.0.1:{port}");
            while !ended.load(Ordering::Relaxed) {
                let mut cmd = std::process::Command::new(program(&home));
                let said = own_process(&home, cmd.args(["info", &address, "--json"])).output();
                let v: serde_json::Value = said
                    .ok()
                    .and_then(|o| serde_json::from_slice(&o.stdout).ok())
                    .unwrap_or_default();
                let n = |k: &str| v[k].as_u64().unwrap_or(0) as u32;
                let now = HostStatus {
                    online: v["online"] == true,
                    players: n("players"),
                    max: n("max"),
                    open: v["online"] == true && v["locked"] != true,
                };
                *shared.lock().unwrap_or_else(|e| e.into_inner()) = now;
                let next = Instant::now() + Duration::from_secs(if now.online { 3 } else { 1 });
                while Instant::now() < next && !ended.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        });
        Ok(Self {
            child,
            #[cfg(windows)]
            _job,
            root: root.into(),
            port,
            password: password.into(),
            status,
            stop,
            tunnel: None,
            code: Arc::default(),
            mods,
            characters,
            fresh,
        })
    }

    /// Gets a join code for this server. Without one, friends in the same network can still join.
    pub fn share(&mut self) {
        match Tunnel::host(&self.root, self.port, &self.password) {
            Ok((tunnel, code)) => (self.tunnel, self.code) = (Some(tunnel), code),
            Err(e) => self.set_code(Code::Failed(format!("{e:#}"))),
        }
    }

    pub fn code(&self) -> Code {
        self.code.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_code(&self, code: Code) {
        *self.code.lock().unwrap_or_else(|e| e.into_inner()) = code;
    }

    /// What to send to friends.
    pub fn invite(&self) -> Option<String> {
        match self.code() {
            Code::Ready(code) => Some(invite_text(&code, &self.password)),
            _ => None,
        }
    }

    pub fn status(&self) -> HostStatus {
        *self.status.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Why the server is gone, once it is. One that lets in anybody is stopped here.
    pub fn ended(&mut self) -> Option<String> {
        if self.status().open {
            let _ = self.child.kill();
            return Some("The server was stopped: it did not ask for the password".into());
        }
        let code = self.child.try_wait().ok()??;
        let log = fs::read(self.root.join(SERVER_LOG)).unwrap_or_default();
        let log = String::from_utf8_lossy(&log);
        let last = log.lines().rev().map(str::trim).find(|l| !l.is_empty());
        Some(match last {
            Some(l) => format!("The server stopped: {l}"),
            None => format!("The server stopped ({code})"),
        })
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Windows ends `child` when the returned handle closes, however this process ends.
#[cfg(windows)]
pub(crate) fn end_with_us(child: &std::process::Child) -> Result<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::Win32::{Foundation::HANDLE, System::JobObjects::*};
    unsafe {
        let job = OwnedHandle::from_raw_handle(CreateJobObjectW(None, None)?.0);
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            HANDLE(job.as_raw_handle()),
            JobObjectExtendedLimitInformation,
            (&raw const info).cast(),
            size_of_val(&info) as u32,
        )?;
        AssignProcessToJobObject(HANDLE(job.as_raw_handle()), HANDLE(child.as_raw_handle()))?;
        Ok(job)
    }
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
            own_process(root, cmd.arg("mods-cleanup"))
                .stdout(out.try_clone()?)
                .stderr(out)
                .status()?;
            if !list.is_file() {
                return Ok(true);
            }
            std::thread::sleep(Duration::from_millis(250));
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
    cmd.args(["play", &req.server, "--name", &req.name]);
    match &req.mods {
        Mods::None => cmd.arg("--clean-mods"),
        Mods::Own(off) => cmd.args(["--own-mods", &off.join("|")]),
        Mods::Host(set) => cmd.args(["--shared-mods", set]),
    };
    cmd.arg("--larp")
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
    let status = own_process(root, &mut cmd)
        .env("VIMP_PASSWORD", &req.password)
        .stdout(out.try_clone()?)
        .stderr(out)
        .status().context("Cannot start the multiplayer session program")?;
    if !status.success() {
        bail!("Multiplayer could not prepare the session: {}", reason(&fs::read(&log).unwrap_or_default()));
    }
    let raw = fs::read(&file).context("The multiplayer mod is too old for this launcher")?;
    let _ = fs::remove_file(&file);
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let mut session = read_handoff(root, local.as_deref(), &raw)?;
    if !req.password.is_empty() {
        session.vars.insert("VIMP_PASSWORD".into(), req.password.clone());
    }
    // The players' characters are this launcher's own business, never from the handoff.
    session.vars.retain(|k, _| !k.starts_with("VIMP_CHARACTERS_"));
    session.vars.extend(crate::characters::session_env(root, !Prefs::load(root).others_off)?);
    Ok(session)
}

/// Story play with the one menu (the multiplayer client offline, `VIMP_SOLO`): the session program puts the client in
/// for this game only (`vimp solo`) and its guard takes it out when the game closes. Its handoff may hold `VIMP_SOLO=1`
/// and nothing else: no data folder (the story's own, which the client in offline mode never touches), no arguments.
pub fn prepare_solo(root: &Path, title: &Path) -> Result<Map<String, String>> {
    let exe = program(root);
    ensure!(exe.is_file(), "Multiplayer is not installed (multiplayer\\vimp.exe is missing)");
    let (file, log) = (root.join(SOLO_HANDOFF), root.join(LOG));
    fs::create_dir_all(root.join("logs"))?;
    if file.try_exists()? {
        fs::remove_file(&file)?;
    }
    let out = fs::File::create(&log)?;
    let mut cmd = std::process::Command::new(&exe);
    cmd.arg("solo")
        .arg("--larp")
        .arg(root)
        .arg("--game")
        .arg(title)
        .arg("--handoff")
        .arg(&file)
        .args(["--owner-pid", &std::process::id().to_string()]);
    let status = own_process(root, &mut cmd)
        .stdout(out.try_clone()?)
        .stderr(out)
        .status()
        .context("Cannot start the multiplayer session program")?;
    if !status.success() {
        bail!("{}", reason(&fs::read(&log).unwrap_or_default()));
    }
    let raw = fs::read(&file).context("The multiplayer mod is too old for the menu in story play")?;
    let _ = fs::remove_file(&file);
    let mut env = read_solo(&raw)?;
    // The player's own characters (story play only, from this PC's own list, never from the handoff).
    env.extend(crate::characters::play_env(root).into_iter().map(|(k, v)| (k.to_owned(), v)));
    Ok(env)
}

fn read_solo(raw: &[u8]) -> Result<Map<String, String>> {
    let h: Handoff = serde_json::from_slice(raw).context("Unreadable story play handoff")?;
    ensure!(h.version == 1, "The multiplayer mod is newer than this launcher. Update the launcher.");
    ensure!(h.title_args.is_empty(), "Unexpected game arguments for story play");
    let only = Map::from([("VIMP_SOLO".to_owned(), "1".to_owned())]);
    ensure!(h.env == only, "Unexpected settings for story play: never on another data folder or a server");
    Ok(h.env)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shown_code_is_what_a_friend_pastes_and_goes_with_its_tunnel() {
        let host = format!("MP-{}", "a".repeat(52));
        for password in ["SECRETWORD", ""] {
            let text = invite_text(&host, password);
            assert_eq!(invite(&text), Some((host.clone(), password.to_owned())), "{text}");
        }
        let dir = std::env::temp_dir().join(format!("lmb-shown-code-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("join-code.txt");
        show_code(&path, Some("MP-x-y"));
        assert_eq!(fs::read_to_string(&path).unwrap(), "MP-x-y");
        show_code(&path, None);
        assert!(!path.exists());
        show_code(&path, None);
        let _ = fs::remove_dir_all(&dir);
    }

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
    fn choices_of_mods_survive_the_way_to_the_game() {
        for m in [Mods::None, Mods::Own(vec![]), Mods::Own(vec!["A b.asi".into(), "c.dll".into()]), Mods::Host("ab".repeat(32))] {
            assert_eq!(Mods::read(&m.text()).unwrap(), m);
        }
        for bad in ["x", "host|", "host|--clean-mods", "all|x"] {
            assert!(Mods::read(bad).is_err(), "{bad}");
        }
        let old: Prefs = serde_json::from_str(r#"{"name":"Jay","address":"x"}"#).unwrap();
        assert!(old.trusted.is_empty() && old.mods_off.is_empty());
    }

    #[test]
    fn invite_links() -> Result<()> {
        let code = "K7QX-M2PA-9TRF-W4HN";
        assert_eq!(link_code(&link(code)).as_deref(), Some(code));
        assert_eq!(link_code("BETTER-LARP://join/k7qxm2pa9trfw4hn/").as_deref(), Some(code));
        let bad = ["better-larp://join/", "better-larp://join/K7QX", "better-larp://run/K7QX-M2PA-9TRF-W4HN", "http://join/x", "é", ""];
        for bad in bad.into_iter().chain(["better-larp://join/K7QX-M2PA-9TRF-W4HN --play", "better-larp://join/../x"]) {
            assert_eq!(link_code(bad), None, "{bad}");
        }
        // The whole text pasted fills the code in, as a bare code does.
        assert_eq!(invite(&link_text(code)), invite(code));
        let d = tempfile::tempdir()?;
        assert!(!keep_link(d.path(), &link(code))?, "no multiplayer in this copy");
        fs::create_dir_all(d.path().join("multiplayer"))?;
        fs::write(d.path().join("multiplayer").join("vimp.exe"), b"")?;
        assert!(installed(d.path()) && keep_link(d.path(), &link(code))? && link_waits(d.path()));
        assert_eq!(take_link(d.path()).as_deref(), Some(code));
        assert_eq!((take_link(d.path()), link_waits(d.path())), (None, false), "once");
        Ok(())
    }

    #[test]
    fn join_codes() {
        let host = format!("MP-{}", "abcdefghjkmnpqrstuwxyz1345".repeat(2));
        let whole = format!("{host}-HUNTER2222");
        let both = Some((host.clone(), "HUNTER2222".to_string()));
        for text in [whole.clone(), format!(" {whole}\r\n"), format!("join me: {whole}."), format!("\"{whole}\" quick!")] {
            assert_eq!(invite(&text), both, "{text}");
        }
        assert_eq!(invite(&host), Some((host.clone(), String::new())));
        assert_eq!(invite(&host.to_uppercase()), Some((host.clone(), String::new())));
        for bad in ["", "MP-", "MP-abc-PASS", &host[..54], &format!("{host}x"), "100.64.0.5:7788 HUNTER2222", "é"] {
            assert_eq!(invite(bad), None, "{bad}");
        }
        assert!(Request::new(&host, "Jay", "x").is_ok());
        for bad in ["MP-abc", &host[..54], &whole] {
            let why = format!("{:#}", Request::new(bad, "Jay", "x").unwrap_err());
            assert!(why.contains("not complete"), "{why}");
        }
    }

    /// Over the real internet, both ends on this PC. Needs `LMB_TEST_VIMP` and `LMB_TEST_ROOT`, as the hosting test.
    #[cfg(windows)]
    #[test]
    #[ignore = "needs the built multiplayer mod and the internet"]
    fn friends_join_with_a_code() -> Result<()> {
        let vimp = PathBuf::from(std::env::var("LMB_TEST_VIMP")?);
        let root = PathBuf::from(std::env::var("LMB_TEST_ROOT")?).join("code");
        let _ = fs::remove_dir_all(&root);
        copy_kit(&vimp, &root.join("multiplayer"))?;
        let port = std::net::UdpSocket::bind("127.0.0.1:0")?.local_addr()?.port();
        let mut host = Host::start(&root, std::net::Ipv4Addr::LOCALHOST, port, "SECRETWORD", &[], false, false)?;
        host.share();
        let start = Instant::now();
        while host.invite().is_none() || !host.status().online {
            ensure!(!matches!(host.code(), Code::Failed(_)), "{:?}", host.code());
            ensure!(host.ended().is_none() && start.elapsed() < Duration::from_secs(60), "{:?}", host.code());
            std::thread::sleep(Duration::from_millis(50));
        }
        let (code, password) = invite(&host.invite().unwrap()).context("the host's own invite")?;
        let (req, tunnel) = reach(&root, &Request::new(&code, "Friend", &password)?)?;
        ensure!(tunnel.is_some() && req.server.starts_with("127.0.0.1:") && req.server != format!("127.0.0.1:{port}"));
        let bot = |password: &str| {
            let mut cmd = std::process::Command::new(root.join("multiplayer").join("vimp-bot.exe"));
            cmd.args(["--server", &req.server, "--count", "1", "--seconds", "4", "--password", password]).output()
        };
        let said = bot("SECRETWORD")?;
        let said = String::from_utf8_lossy(&said.stdout).into_owned() + &String::from_utf8_lossy(&said.stderr);
        assert!(said.contains("welcome"), "{said}");
        let said = bot("WRONG")?;
        let said = String::from_utf8_lossy(&said.stdout).into_owned() + &String::from_utf8_lossy(&said.stderr);
        assert!(!said.contains("welcome"), "{said}");
        drop(tunnel);
        drop(host);
        let log = fs::read_to_string(root.join("logs/multiplayer-join.log"))?;
        assert!(!log.contains("SECRETWORD") && !log.contains("MP-"), "{log}");
        Ok(())
    }

    #[cfg(windows)]
    fn copy_kit(from: &Path, to: &Path) -> Result<()> {
        fs::create_dir_all(to)?;
        for e in fs::read_dir(from)? {
            let (e, name) = e.map(|e| (e.path(), e.file_name()))?;
            if e.is_dir() {
                copy_kit(&e, &to.join(name))?;
            } else {
                fs::copy(&e, to.join(name))?;
            }
        }
        Ok(())
    }

    #[test]
    fn a_short_code_is_all_a_friend_needs() -> Result<()> {
        let root = std::env::temp_dir().join(format!("lmb-own-code-{}", std::process::id()));
        let code = own_code(&root)?;
        assert!(code.len() == 19 && code.matches('-').count() == 3 && !code.starts_with("MP"), "{code}");
        assert_eq!(own_code(&root)?, code, "a host keeps its code");
        let password = code_password(&code);
        assert!(password.len() == 10 && password.bytes().all(|b| SHORT_LETTERS.contains(&b)), "{password}");
        assert_ne!(password, code_password("K7QX-M2PA-9TRF-W4HN"));
        // The host shows the code alone; a friend's launcher gets the same password from it, however it is pasted.
        assert_eq!(invite_text(&code, &password), code);
        for pasted in [code.clone(), code.to_lowercase(), format!("join me: {code} !"), code.replace('-', "")] {
            assert_eq!(invite(&pasted), Some((code.clone(), password.clone())), "{pasted}");
        }
        assert!(is_code(&code) && Request::new(&code, "Friend", &password).is_ok());
        for bad in ["K7QX-M2PA-9TRF-W4H", "K7QX-M2PA-9TRF-W4H0", "K7QX-M2PA-9TRF-W4HN-X", "192.168.1.20:7788"] {
            assert!(short_code(bad).is_none(), "{bad}");
        }
        // A damaged file gets a new code.
        fs::write(root.join("multiplayer").join("server").join("join.code"), "nonsense")?;
        assert_ne!(own_code(&root)?, code);
        let _ = fs::remove_dir_all(&root);
        Ok(())
    }

    /// The real server: it takes players only with the password, is on no public list, and is gone with its `Host`.
    /// Needs `LMB_TEST_VIMP` (a folder with vimp.exe, vimp-server.exe and vimp-bot.exe) and `LMB_TEST_ROOT`.
    #[cfg(windows)]
    #[test]
    #[ignore = "needs the built multiplayer mod"]
    fn hosting_needs_the_password_and_ends_with_the_launcher() -> Result<()> {
        let root = PathBuf::from(std::env::var("LMB_TEST_ROOT")?).join("host");
        let vimp = PathBuf::from(std::env::var("LMB_TEST_VIMP")?);
        let _ = fs::remove_dir_all(&root);
        copy_kit(&vimp, &root.join("multiplayer"))?;
        let here = std::net::Ipv4Addr::LOCALHOST;
        let port = std::net::UdpSocket::bind("127.0.0.1:0")?.local_addr()?.port();
        let mut host = Host::start(&root, here, port, "SECRETWORD", &[], false, false)?;
        let until = |what: &str, f: &mut dyn FnMut() -> bool| -> Result<()> {
            let t = Instant::now();
            while !f() {
                ensure!(t.elapsed() < Duration::from_secs(20), "waited too long: {what}");
                std::thread::sleep(Duration::from_millis(100));
            }
            Ok(())
        };
        until("the server", &mut || host.status().online || host.ended().is_some())?;
        ensure!(host.ended().is_none(), "{:?}", host.ended());
        assert_eq!(host.status(), HostStatus { online: true, players: 0, max: 8, open: false });
        // The new multiplayer is off as shipped, and on when the host turned the switch on.
        assert!(!fs::read_to_string(root.join(SERVER_LOG))?.contains("new multiplayer: on"));
        drop(host);
        host = Host::start(&root, here, port, "SECRETWORD", &[], false, true)?;
        until("the server with the new parts", &mut || host.status().online || host.ended().is_some())?;
        ensure!(host.ended().is_none(), "{:?}", host.ended());
        assert!(fs::read_to_string(root.join(SERVER_LOG))?.contains("new multiplayer: on"));
        let log = || fs::read_to_string(root.join(SERVER_LOG)).unwrap_or_default();
        let bot = |password: &str| {
            std::process::Command::new(vimp.join("vimp-bot.exe"))
                .args(["--server", &format!("127.0.0.1:{port}"), "--count", "1", "--seconds", "8"])
                .args(["--password", password])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
        };
        let mut wrong = bot("WRONG")?;
        let refused = until("the refusal", &mut || log().contains("wrong password"));
        let _ = wrong.kill();
        wrong.wait()?;
        refused.with_context(log)?;
        assert_eq!(host.status().players, 0, "{}", log());
        let mut right = bot("SECRETWORD")?;
        let joined = until("the player with the password", &mut || host.status().players == 1);
        let _ = right.kill();
        right.wait()?;
        joined.with_context(log)?;
        if vimp.join("resources").is_dir() {
            // The list in brackets after "features:" names them all anyway: only what comes before it counts.
            let all = log();
            let on = all.lines().filter_map(|l| l.split_once("features:")).next_back();
            let on = on.and_then(|(_, l)| l.split('(').next()).unwrap_or_default();
            for part in ["chat", "playerlist", "playernames", "playerblips"] {
                assert!(on.contains(part), "{part} is off: {all}");
            }
            assert!(all.contains("10 resource(s)"), "{all}");
        }
        assert!(log().contains("masterlist: off") && !log().contains("SECRETWORD"), "{}", log());
        // A server that asks for no password (here: an empty one) is stopped, not left open.
        let free = std::net::UdpSocket::bind("127.0.0.1:0")?.local_addr()?.port();
        let mut unlocked = Host::launch(&root, here, free, "", None, Ok(Shared::default()), false, false)?;
        until("the open server to be stopped", &mut || unlocked.ended().is_some_and(|w| w.contains("did not ask")))?;
        drop(unlocked);
        // A second one on the same port says why it cannot run.
        let mut second = Host::start(&root, here, port, "OTHER", &[], false, false)?;
        until("the second server to give up", &mut || second.ended().is_some())?;
        drop(second);
        drop(host);
        until("the port to be free", &mut || std::net::UdpSocket::bind((here, port)).is_ok())
    }

    #[test]
    fn story_play_takes_only_vimp_solo() {
        let raw = |env: serde_json::Value, args: serde_json::Value, v: u32| {
            serde_json::json!({"version": v, "env": env, "title_args": args}).to_string()
        };
        let none = serde_json::json!([]);
        let good = raw(serde_json::json!({"VIMP_SOLO": "1"}), none.clone(), 1);
        assert_eq!(read_solo(good.as_bytes()).unwrap(), Map::from([("VIMP_SOLO".to_owned(), "1".to_owned())]));
        for (env, args, v) in [
            (serde_json::json!({"VIMP_SOLO": "1", DATA: "C:/vimp/Jay/data"}), none.clone(), 1),
            (serde_json::json!({"VIMP_SOLO": "1", "VIMP_SERVER": "h:1"}), none.clone(), 1),
            (serde_json::json!({"VIMP_SOLO": "0"}), none.clone(), 1),
            (serde_json::json!({}), none.clone(), 1),
            (serde_json::json!({"VIMP_SOLO": "1"}), serde_json::json!(["-skipToIIS"]), 1),
            (serde_json::json!({"VIMP_SOLO": "1"}), none.clone(), 2),
        ] {
            let r = raw(env, args, v);
            assert!(read_solo(r.as_bytes()).is_err(), "{r}");
        }
        assert!(read_solo(b"not json").is_err());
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

    /// One start in a process of its own, as the window makes it: the mods come back when that process ends.
    #[cfg(windows)]
    fn session(root: &Path, req: Option<&Request>) -> Result<String> {
        let mut cmd = std::process::Command::new(std::env::current_exe()?);
        cmd.args(["--ignored", "--exact", "--nocapture", "multiplayer::tests::one_session"]);
        cmd.env("LMB_TEST_ONE", root);
        if let Some(req) = req {
            cmd.envs(req.env());
        }
        let said = cmd.output()?;
        let said = String::from_utf8_lossy(&said.stdout).into_owned() + &String::from_utf8_lossy(&said.stderr);
        let t = Instant::now();
        while root.join("multiplayer/mods-installed.txt").is_file() {
            ensure!(t.elapsed() < Duration::from_secs(20), "the mods are not back: {said}");
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(said)
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "started by the session test"]
    fn one_session() -> Result<()> {
        let Some(root) = std::env::var_os("LMB_TEST_ONE") else { return Ok(()) };
        let req = Request::from_env()?; // none: story play
        let hw = serde_json::to_string(&crate::discover::Hardware { vendor: Some(0x1002), ..Default::default() })?;
        println!("ended with {}", crate::launch::play_session(Path::new(&root), Some(&hw), None, true, req.as_ref())?);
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
        copy_kit(&vimp, &root.join("multiplayer"))?;
        let hw = serde_json::to_string(&crate::discover::Hardware { vendor: Some(0x1002), ..Default::default() })?;
        let saw = || fs::read_to_string(root.join("engine-saw.txt")).unwrap_or_default();

        // In a process of its own, as the window starts it: the guard takes the client out when that process ends.
        let said = session(&root, None)?;
        ensure!(said.contains("ended with 0"), "{said}");
        let alone = saw();
        // Story play: the player's own mods, and the client offline for the one menu (VIMP_SOLO) and nothing else of
        // a session's: no server, no data folder of its own.
        assert!(alone.contains("mod bin/mods/UNBOUND.asi") && alone.contains("env VIMP_SOLO=1\n"), "{alone}");
        assert!(alone.contains("mod mods/vimp.asi") && !alone.contains("VIMP_SERVER") && !alone.to_lowercase().contains("\\vimp\\"), "{alone}");
        // The multiplayer folder's mods are the same in story play as in a session (owner, 2026-12-21).
        let stream = vimp.join("vimp_stream.dll").is_file();
        for want in ["mod mods/ViceHook.dll\n", "mod mods/vimp_stream.dll\n"].into_iter().filter(|w| stream || !w.contains("stream")) {
            assert!(alone.contains(want), "story play lacks {want}: {alone}");
        }
        let t = Instant::now();
        while root.join("multiplayer/mods-installed.txt").is_file() {
            ensure!(t.elapsed() < Duration::from_secs(20), "the client is not out after story play");
            std::thread::sleep(Duration::from_millis(50));
        }
        ensure!(!root.join("mods/vimp.asi").exists(), "the client stays in mods after story play");
        assert!(alone.trim_end().lines().rfind(|l| l.starts_with("arg ")) == Some("arg --"), "{alone}");

        let req = Request::new("127.0.0.1:9", "Jay 1", "hunter2")?;
        let play = |req: &Request| -> Result<()> {
            let said = session(&root, Some(req))?;
            ensure!(said.contains("ended with 0"), "{said}");
            Ok(())
        };
        play(&req)?;
        let mp = saw();
        for want in ["arg --config", "arg -skipToIIS", "env VIMP_SERVER=127.0.0.1:9", "env VIMP_PASSWORD=hunter2", "mod mods/vimp.asi", "mod mods/ViceHook.dll"] {
            assert!(mp.contains(want), "{want} is missing:\n{mp}");
        }
        assert!(mp.lines().any(|l| l.starts_with("env LARP_DATA_DIR=") && l.to_lowercase().contains("\\vimp\\") && l.ends_with("data")), "{mp}");
        assert!(!mp.contains("UNBOUND.asi\n") && !mp.contains("LMB_MP_"), "{mp}");
        // The same settings as without a session: only the data folder differs.
        let larp = |t: &str| t.lines().filter(|l| l.starts_with("env LARP_") && !l.contains("LARP_DATA_DIR")).map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(larp(&alone), larp(&mp));
        // Hosting: their own mods stay where they are, but not the one they turned off.
        w("bin/mods/Menu.asi", "another mod")?;
        w("bin/mods/Menu/settings.ini", "a=1")?;
        assert_eq!(own_mods(&root)?, ["Menu.asi", "UNBOUND.asi"]);
        let off = vec!["UNBOUND.asi".to_string()];
        let mine = Request { mods: Mods::Own(off.clone()), ..req.clone() };
        play(&mine)?;
        let own = saw();
        assert!(own.contains("mod bin/mods/Menu.asi\n") && own.contains("mod mods/vimp.asi"), "{own}");
        assert!(!own.contains("UNBOUND.asi\n"), "{own}");
        assert!(root.join("bin/mods/UNBOUND.asi").is_file());

        // A friend on another installation gets them, plays with them alone, and has their own back after.
        let port = std::net::UdpSocket::bind("127.0.0.1:0")?.local_addr()?.port();
        let host = Host::start(&root, std::net::Ipv4Addr::LOCALHOST, port, "hunter2", &off, false, false)?;
        let offered = host.mods.clone().map_err(anyhow::Error::msg)?;
        assert_eq!(offered.mods, ["Menu.asi"]);
        let t = Instant::now();
        while !host.status().online {
            ensure!(t.elapsed() < Duration::from_secs(20), "the server never answered");
            std::thread::sleep(Duration::from_millis(50));
        }
        let friend = Request::new(&format!("127.0.0.1:{port}"), "Friend", "hunter2")?;
        assert!(Visit::start(&root, &Request { password: "wrong".into(), ..friend.clone() }).is_err());
        // The friend is on the same installation here, so the mod goes from it first: what they have is not downloaded.
        fs::remove_file(root.join("bin/mods/Menu.asi"))?;
        fs::remove_dir_all(root.join("bin/mods/Menu"))?;
        let visit = Visit::start(&root, &friend)?;
        assert_eq!((&visit.shared.set, &visit.shared.mods), (&offered.set, &offered.mods));
        assert!(visit.shared.missing > 0);
        assert_eq!(visit.shared.new_programs, Some(1));
        let last = std::cell::Cell::new((0, 0));
        visit.fetch(&root, |done, all| last.set((done, all)))?;
        assert_eq!(last.get(), (visit.shared.missing, visit.shared.missing));
        let again = Visit::start(&root, &friend)?.shared;
        assert_eq!((again.missing, again.new_programs), (0, Some(0)));
        let other = Request { mods: Mods::Host("ab".repeat(32)), ..friend.clone() };
        let why = session(&root, Some(&other))?;
        assert!(why.contains("have changed"), "{why}");
        assert!(root.join("bin/mods/UNBOUND.asi").is_file() && !root.join("mods/Menu.asi").exists());
        let theirs = Request { mods: Mods::Host(offered.set), ..friend };
        play(&theirs)?;
        let got = saw();
        for want in ["mod mods/Menu.asi\n", "mod mods/Menu\n", "mod mods/vimp.asi", "mod mods/ViceHook.dll"] {
            assert!(got.contains(want), "{want:?} is missing:\n{got}");
        }
        assert!(!got.contains("UNBOUND.asi\n"), "{got}");
        drop(host);
        assert!(!root.join("mods/Menu.asi").exists() && !root.join("mods/Menu").exists());
        assert!(root.join("bin/mods/UNBOUND.asi").is_file());

        for log in fs::read_dir(root.join("logs"))?.flatten().filter(|e| e.path().is_file()) {
            assert!(!String::from_utf8_lossy(&fs::read(log.path())?).contains("hunter2"), "password in {:?}", log.path());
        }
        Ok(())
    }
}

#[cfg(test)]
mod cfg_tests {
    use super::*;

    #[test]
    fn old_hosting_files_get_player_damage_on_and_chosen_rules_stay() {
        let old = "set sv_maxclients 4\r\n# Who may hurt whom: on, opt-in (each player decides: /pvp, /passive), teams or off.\r\nset vimp_pvp \"opt-in\"\r\nensure chat\r\n";
        let new = newer_cfg(old).unwrap();
        assert!(new.contains("set vimp_pvp \"on\"\n") && !new.contains("set vimp_pvp \"opt-in\""));
        assert!(new.contains("set vimp_client_logs \"on\"\n"));
        assert!(new.starts_with("set sv_maxclients 4\n") && new.ends_with("ensure chat\n"));
        assert_eq!(newer_cfg(&new), None);
        assert_eq!(newer_cfg(&new.replace("set vimp_pvp \"on\"", "set vimp_pvp \"opt-in\"")), None);
        assert_eq!(newer_cfg(&old.replace("\"opt-in\"", "\"off\"")), None);
        assert_eq!(newer_cfg(SERVER_CFG), None);
    }
}
