//! Characters of the player's own (offline test): a Blender file becomes a new character in the game.
//!
//! The file is only opened by a Blender of its own, with its scripts off, no network and limits on time and memory
//! (`character-import/check_character.py`); only points, triangles, weights and colours are taken out of it. An
//! uploaded character is always new: it never replaces one that is there. The files made for the game hold pieces of
//! the player's own game files, so they stay on this PC.
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};
use wait_timeout::ChildExt;

const SCRIPTS: [(&str, &str); 5] = [
    ("check_character.py", include_str!("../character-import/check_character.py")),
    ("read_character.py", include_str!("../character-import/read_character.py")),
    ("convert_character.py", include_str!("../character-import/convert_character.py")),
    ("part_format.py", include_str!("../character-import/part_format.py")),
    ("game_joints.json", include_str!("../character-import/game_joints.json")),
];
/// How many the menu lists.
pub const MOST: usize = 32;
/// The revision from which on the menu gives characters pieces of their own.
const REVISION: &str = "42";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Character {
    pub id: String,
    pub name: String,
    pub pieces: usize,
    pub bytes: u64,
    /// The player who sent it; empty for this player's own.
    pub from: String,
    /// All of its files are there.
    pub whole: bool,
}
/// What came of an upload: a new character, or what is wrong with the model.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub file: String,
    pub made: Option<String>,
    pub problems: Vec<String>,
    pub notes: Vec<String>,
}
#[derive(Clone, Debug)]
pub struct Blender {
    pub exe: PathBuf,
    pub python: PathBuf,
    pub version: (u32, u32),
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Said {
    ok: bool,
    problems: Vec<String>,
    notes: Vec<String>,
    id: String,
    name: String,
    pieces: Vec<String>,
    dyes: Vec<String>,
}

/// What other players may get of a character (charfile.rs). Not beside the menu's list: a host's mod folders go to friends.
pub fn travel_file(root: &Path, id: &str) -> PathBuf {
    root.join("characters").join(format!("{id}.vchar"))
}
/// A character's name on every PC, from what its file holds.
pub fn id_of(file: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(file))[..8].to_owned()
}
/// One line file for each character. Not directly in `characters`: what is there may go to friends.
fn list_dir(root: &Path) -> PathBuf {
    root.join("characters/mine")
}
/// Up to 2.0.7 the older menu kept the list in its own folder: moved here once, a character already here stays.
fn bring_over(root: &Path) {
    let to = list_dir(root);
    for e in fs::read_dir(root.join("bin/mods/MangoMenu/uploaded")).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.strip_suffix(".ini").is_some_and(is_id) && !to.join(&name).exists() && fs::create_dir_all(&to).is_ok() {
            let _ = fs::rename(e.path(), to.join(&name));
        }
    }
}
/// Where the game's files of the characters are: the folder the loader is given, or our own.
pub fn stream_dir(root: &Path) -> PathBuf {
    std::env::var_os("VIMP_STREAM_DIR")
        .map(PathBuf::from)
        .filter(|d| d.is_absolute())
        .unwrap_or_else(|| root.join("cache/stream/characters"))
}
/// What story play needs to load them: nothing when the loader already has a folder, or there is no character.
pub fn play_env(root: &Path) -> Vec<(&'static str, String)> {
    if std::env::var_os("VIMP_STREAM_DIR").is_some() || list(root).iter().all(|c| !c.whole) {
        return vec![];
    }
    let text = |p: PathBuf| p.to_string_lossy().into_owned();
    vec![
        ("VIMP_STREAM_DIR", text(stream_dir(root))),
        ("VIMP_STREAM_REV", REVISION.into()),
        ("VIMP_CHARACTERS_DIR", text(stream_dir(root))),
        ("VIMP_CHARACTERS_LIST", text(list_dir(root))),
    ]
}
impl Character {
    /// Whether it may go to friends: this player's own, whole, and made since characters can travel.
    pub fn can_travel(&self, root: &Path) -> bool {
        self.from.is_empty() && self.whole && travel_file(root, &self.id).is_file()
    }
}
/// The settings of a session (menu and client read them): where the characters' files are, and a list made for this game
/// with this player's own and, when `others`, those taken in from other players. Nothing to say when there are none.
pub fn session_env(root: &Path, others: bool) -> Result<Vec<(String, String)>> {
    let playing = root.join("characters").join("playing");
    if playing.exists() {
        for e in fs::read_dir(&playing)?.flatten() {
            fs::remove_file(e.path())?;
        }
    }
    let now: Vec<_> = list(root).into_iter().filter(|c| c.whole && (others || c.from.is_empty())).collect();
    if now.is_empty() {
        return Ok(vec![]);
    }
    fs::create_dir_all(&playing)?;
    for c in now {
        let file = format!("{}.ini", c.id);
        fs::copy(list_dir(root).join(&file), playing.join(&file))?;
    }
    let text = |p: PathBuf| p.to_string_lossy().into_owned();
    Ok(vec![("VIMP_CHARACTERS_DIR".into(), text(stream_dir(root))), ("VIMP_CHARACTERS_LIST".into(), text(playing))])
}
fn is_id(s: &str) -> bool {
    s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
/// A piece's colours: the colour table and three rows of it, as the menu reads them.
fn is_dye(s: &str) -> bool {
    s.len() == 17 && s.bytes().enumerate().all(|(i, b)| if i == 8 { b == b' ' } else { b.is_ascii_hexdigit() })
}
fn files(root: &Path, id: &str, pieces: usize) -> Vec<PathBuf> {
    let dir = stream_dir(root);
    (0..pieces).flat_map(|i| ["", "+hi", "+lo"].map(|l| dir.join(format!("up_{id}_{i}{l}.zdd")))).collect()
}
pub fn list(root: &Path) -> Vec<Character> {
    bring_over(root);
    let mut all: Vec<_> = fs::read_dir(list_dir(root))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().into_string().ok()?;
            let id = file.strip_suffix(".ini").filter(|id| is_id(id))?.to_owned();
            let text = fs::read_to_string(e.path()).ok()?;
            let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).map(|v| v.trim().to_owned());
            let pieces = get("pieces")?.parse().ok().filter(|n| (1..=7).contains(n))?;
            let sizes: Vec<_> = files(root, &id, pieces).iter().map(|f| fs::metadata(f).ok().map(|m| m.len())).collect();
            Some(Character {
                name: get("name").filter(|n| !n.is_empty()).unwrap_or_else(|| "My character".into()),
                from: get("from").unwrap_or_default(),
                pieces,
                bytes: sizes.iter().flatten().sum(),
                whole: sizes.iter().all(Option::is_some),
                id,
            })
        })
        .collect();
    all.sort_by(|a, b| (a.name.to_lowercase(), &a.id).cmp(&(b.name.to_lowercase(), &b.id)));
    all
}
/// Takes one away: its line first, so the menu never lists half a character.
pub fn delete(root: &Path, id: &str) -> Result<()> {
    ensure!(is_id(id), "No such character");
    let c = list(root).into_iter().find(|c| c.id == id).context("No such character")?;
    fs::remove_file(list_dir(root).join(format!("{id}.ini"))).context("The character could not be deleted")?;
    for f in files(root, id, c.pieces).into_iter().chain([travel_file(root, id)]) {
        if let Err(e) = fs::remove_file(&f)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            return Err(e).context("The character is gone from the list, but some of its files are still in use");
        }
    }
    Ok(())
}

/// The newest Blender on this PC that can do it (4.2 or newer), wherever it was installed.
pub fn find_blender() -> Option<Blender> {
    let mut folders: Vec<PathBuf> = vec![];
    for base in ["ProgramFiles", "ProgramW6432"].iter().filter_map(std::env::var_os) {
        if let Ok(all) = fs::read_dir(PathBuf::from(base).join("Blender Foundation")) {
            folders.extend(all.flatten().map(|e| e.path()));
        }
    }
    #[cfg(windows)]
    folders.extend(windows_knows());
    folders.extend(std::env::var_os("PATH").iter().flat_map(std::env::split_paths).filter(|p| p.is_absolute()));
    folders.iter().filter_map(|f| blender_in(f)).max_by_key(|b| b.version)
}
/// The Blender in `folder`: its version is the name of the folder that holds its own Python.
fn blender_in(folder: &Path) -> Option<Blender> {
    let exe = folder.join("blender.exe");
    if !exe.is_file() {
        return None;
    }
    fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let (a, b) = name.split_once('.')?;
            let version = (a.parse().ok()?, b.parse().ok()?);
            let python = e.path().join("python/bin/python.exe");
            (version >= (4, 2) && python.is_file()).then(|| Blender { exe: exe.clone(), python, version })
        })
        .max_by_key(|b| b.version)
}
/// The program's folder in an "open with" command: `"E:\Blender\blender-launcher.exe" "%1"`.
fn folder_of(command: &str) -> Option<PathBuf> {
    let c = command.trim();
    let exe = match c.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => &c[..c.to_ascii_lowercase().find(".exe")? + 4],
    };
    Path::new(exe).parent().filter(|p| p.is_absolute()).map(Path::to_path_buf)
}
/// Where Windows says Blender is: its list of installed programs (Steam's too), and what opens a .blend file.
#[cfg(windows)]
fn windows_knows() -> Vec<PathBuf> {
    use windows::{
        Win32::System::Registry::*,
        core::{HSTRING, PWSTR},
    };
    let text = |root: HKEY, key: &str, name: &str| -> Option<String> {
        let mut buf = [0u16; 1024];
        let mut size = std::mem::size_of_val(&buf) as u32;
        // SAFETY: the buffer and its size in bytes; Windows ends the text inside it.
        let got = unsafe {
            RegGetValueW(root, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut size))
        };
        got.is_ok().then(|| String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)])).filter(|s| !s.trim().is_empty())
    };
    let mut out = vec![];
    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        for list in ["SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall", "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall"] {
            let mut key = HKEY::default();
            // SAFETY: a key opened for reading, listed by number until the end, and closed.
            unsafe {
                if RegOpenKeyExW(root, &HSTRING::from(list), None, KEY_READ, &mut key).is_err() {
                    continue;
                }
                for i in 0.. {
                    let mut name = [0u16; 256];
                    let mut len = name.len() as u32;
                    if RegEnumKeyExW(key, i, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None).is_err() {
                        break;
                    }
                    let at = format!("{list}\\{}", String::from_utf16_lossy(&name[..len as usize]));
                    if text(root, &at, "DisplayName").is_some_and(|n| n.to_ascii_lowercase().starts_with("blender")) {
                        out.extend(text(root, &at, "InstallLocation").map(|p| PathBuf::from(p.trim().trim_matches('"'))));
                    }
                }
                let _ = RegCloseKey(key);
            }
        }
    }
    if let Some(kind) = text(HKEY_CLASSES_ROOT, ".blend", "") {
        out.extend(text(HKEY_CLASSES_ROOT, &format!("{kind}\\shell\\open\\command"), "").and_then(|c| folder_of(&c)));
    }
    out.retain(|p| p.is_absolute());
    out
}

fn run(python: &Path, dir: &Path, script: &str, args: &[&std::ffi::OsStr], seconds: u64) -> Result<Said> {
    let out = dir.join("said.json");
    let mut cmd = Command::new(python);
    cmd.args(["-E", "-s", "-B"]).arg(dir.join(script)).args(args).current_dir(dir);
    cmd.stdin(Stdio::null()).stdout(fs::File::create(&out)?).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // no console window
    }
    let mut child = cmd.spawn().context("Blender's Python did not start")?;
    if child.wait_timeout(Duration::from_secs(seconds))?.is_none() {
        let _ = child.kill();
        let _ = child.wait();
        bail!("The model took too long. Use a lighter version of it");
    }
    let text = fs::read_to_string(&out)?;
    let line = text.lines().rev().find(|l| l.starts_with('{')).context("The model could not be converted")?;
    serde_json::from_str(line).context("The model could not be converted")
}

/// Checks a Blender file, converts it and adds it as a new character. A model that will not do is a report, not an error.
pub fn upload(root: &Path, game_dir: &Path, file: &Path, step: &dyn Fn(usize)) -> Result<Report> {
    let mut report = Report { file: file.file_name().unwrap_or_default().to_string_lossy().into_owned(), ..Default::default() };
    ensure!(list(root).len() < MOST, "There is room for {MOST} characters. Delete one first");
    let blender = find_blender().context("Blender 4.2 or newer was not found on this PC")?;
    let work = tempfile::Builder::new().prefix("character-upload-").tempdir()?;
    for (name, text) in SCRIPTS {
        fs::write(work.path().join(name), text)?;
    }
    let plain = work.path().join("plain");
    step(1);
    let said = run(&blender.python, work.path(), "check_character.py", &[file.as_os_str(), plain.as_os_str(), "--blender".as_ref(), blender.exe.as_os_str()], 130)?;
    report.notes = said.notes;
    if !said.ok {
        report.problems = said.problems;
        return Ok(report);
    }
    step(2);
    let made = work.path().join("made");
    let stem = file.file_stem().unwrap_or_default();
    let said = run(&blender.python, work.path(), "convert_character.py", &[plain.as_os_str(), made.as_os_str(), "--game".as_ref(), game_dir.as_os_str(), "--name".as_ref(), stem], 180)?;
    if !said.ok {
        report.problems = said.problems;
        return Ok(report);
    }
    ensure!(is_id(&said.id) && (1..=7).contains(&said.pieces.len()), "The model could not be converted");
    step(3);
    ensure!(said.dyes.len() == said.pieces.len() && said.dyes.iter().all(|d| is_dye(d)), "The model could not be converted");
    let travels = fs::read(made.join(format!("up_{}.vchar", said.id)))?;
    ensure!(id_of(&travels) == said.id, "The model could not be converted");
    if let Some(c) = list(root).into_iter().find(|c| c.id == said.id) {
        report.problems.push(format!("This model is on this PC already, as {}", c.name));
        return Ok(report);
    }
    add(root, &made, &said.id, &said.name, &said.dyes, "", &travels)?;
    report.made = Some(said.name);
    Ok(report)
}
/// Another player's character: checked whole, built from this PC's own game and put into the menu's list. Nothing of it
/// is kept when any of that fails. The player was asked before it was downloaded.
pub fn receive(root: &Path, game_dir: &Path, file: &[u8], player: &str) -> Result<String> {
    let c = crate::charfile::parse(file)?;
    let id = id_of(file);
    if list(root).iter().any(|c| c.id == id && c.whole) {
        return Ok(id);
    }
    ensure!(list(root).len() < MOST, "There is room for {MOST} characters. Delete one first");
    let work = tempfile::Builder::new().prefix("character-receive-").tempdir()?;
    for (name, bytes) in c.build(game_dir, &id)? {
        fs::write(work.path().join(name), bytes)?;
    }
    let player: String = player.chars().filter(|c| c.is_alphanumeric() || " _-.'".contains(*c)).take(32).collect();
    let player = if player.trim().is_empty() { "A player" } else { player.trim() };
    add(root, work.path(), &id, &c.name, &c.dyes(), player, file)?;
    Ok(id)
}

/// Moves the finished files in. The line in the list comes last: without it there is no character.
fn add(root: &Path, made: &Path, id: &str, name: &str, dyes: &[String], from: &str, travels: &[u8]) -> Result<()> {
    let pieces = dyes.len();
    let (to, line) = (stream_dir(root), list_dir(root).join(format!("{id}.ini")));
    fs::create_dir_all(&to)?;
    fs::create_dir_all(list_dir(root))?;
    let targets = files(root, id, pieces);
    let travel = travel_file(root, id);
    fs::create_dir_all(travel.parent().unwrap())?;
    ensure!(!line.exists() && !travel.exists() && targets.iter().all(|t| !t.exists()), "Some files of this character are there already. Delete it first");
    let copy = || -> Result<()> {
        for t in &targets {
            fs::copy(made.join(t.file_name().unwrap_or_default()), t)?;
        }
        let name: String = name.chars().filter(|c| !c.is_control()).collect();
        let dyes: String = dyes.iter().enumerate().map(|(i, d)| format!("dye{i}={d}\n")).collect();
        let from = if from.is_empty() { String::new() } else { format!("from={from}\n") };
        fs::write(&travel, travels)?;
        fs::write(&line, format!("name={name}\npieces={pieces}\n{from}{dyes}"))?;
        Ok(())
    };
    copy().inspect_err(|_| {
        for t in targets.iter().chain([&travel, &line]) {
            let _ = fs::remove_file(t);
        }
    })
    .context("The character could not be saved")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(dir: &Path, id: &str, pieces: usize) -> PathBuf {
        let d = dir.join("made");
        fs::create_dir_all(&d).unwrap();
        for i in 0..pieces {
            for l in ["", "+hi", "+lo"] {
                fs::write(d.join(format!("up_{id}_{i}{l}.zdd")), b"x").unwrap();
            }
        }
        d
    }
    fn dyes(n: usize) -> Vec<String> {
        vec!["385E3F0D 03574218".into(); n]
    }
    #[test]
    fn colours_reach_the_menus_list() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("root");
        add(&root, &made(t.path(), "0a0b0c0d", 2), "0a0b0c0d", "Two", &dyes(2), "", b"v").unwrap();
        let text = fs::read_to_string(list_dir(&root).join("0a0b0c0d.ini")).unwrap();
        assert_eq!(text, "name=Two\npieces=2\ndye0=385E3F0D 03574218\ndye1=385E3F0D 03574218\n");
        assert!(is_dye("385E3F0D 03574218"));
        for bad in ["", "385E3F0D", "385E3F0D  3574218", "385E3F0D 0357421G", "385E3F0D 03574218\n"] {
            assert!(!is_dye(bad), "{bad}");
        }
    }
    #[test]
    fn an_upload_is_always_new_and_delete_takes_only_its_own() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("root");
        add(&root, &made(t.path(), "0a0b0c0d", 2), "0a0b0c0d", "Same", &dyes(2), "", b"v").unwrap();
        add(&root, &made(t.path(), "11112222", 1), "11112222", "Same", &dyes(1), "", b"v").unwrap();
        assert_eq!(list(&root).iter().map(|c| (c.name.as_str(), c.pieces, c.whole)).collect::<Vec<_>>(), [("Same", 2, true), ("Same", 1, true)]);
        // the same id again: refused, and the one that is there stays whole
        assert!(add(&root, &t.path().join("made"), "0a0b0c0d", "Other", &dyes(2), "", b"v").is_err());
        assert!(list(&root).iter().any(|c| c.id == "0a0b0c0d" && c.name == "Same" && c.whole));
        fs::write(stream_dir(&root).join("clouded_body.zdd"), b"y").unwrap();
        delete(&root, "0a0b0c0d").unwrap();
        assert_eq!(list(&root).len(), 1);
        let left = fs::read_dir(stream_dir(&root)).unwrap().count();
        assert_eq!(left, 3 + 1);
        for bad in ["", "..", "0a0b0c0d", "../../x", "ABCDEF01"] {
            assert!(delete(&root, bad).is_err(), "{bad}");
        }
    }
    #[test]
    fn the_older_menus_list_is_brought_over_once() {
        let t = tempfile::tempdir().unwrap();
        let (old, new) = (t.path().join("bin/mods/MangoMenu/uploaded"), t.path().join("characters/mine"));
        fs::create_dir_all(&old).unwrap();
        fs::create_dir_all(&new).unwrap();
        for (d, f, text) in [(&old, "0a0b0c0d.ini", "name=Old\npieces=1\n"), (&old, "11112222.ini", "name=Two\npieces=1\n"), (&new, "0a0b0c0d.ini", "name=New\npieces=1\n"), (&old, "note.txt", "x")] {
            fs::write(d.join(f), text).unwrap();
        }
        assert_eq!(list(t.path()).iter().map(|c| c.name.clone()).collect::<Vec<_>>(), ["New", "Two"]);
        assert!(old.join("note.txt").is_file() && !old.join("11112222.ini").exists());
        delete(t.path(), "11112222").unwrap();
        assert_eq!(list(t.path()).len(), 1);
    }
    #[test]
    fn a_session_gets_others_characters_only_when_they_are_wanted() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("root");
        assert!(session_env(&root, true).unwrap().is_empty());
        add(&root, &made(t.path(), "0a0b0c0d", 1), "0a0b0c0d", "Mine", &dyes(1), "", b"v").unwrap();
        add(&root, &made(t.path(), "11112222", 1), "11112222", "Theirs", &dyes(1), "Ann", b"v").unwrap();
        let names = |others: bool| {
            let env = session_env(&root, others).unwrap();
            assert_eq!(env[1].0, "VIMP_CHARACTERS_LIST");
            let mut n: Vec<_> = fs::read_dir(&env[1].1).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
            n.sort();
            n
        };
        assert_eq!(names(true), ["0a0b0c0d.ini", "11112222.ini"]);
        assert_eq!(names(false), ["0a0b0c0d.ini"]);
        delete(&root, "0a0b0c0d").unwrap();
        assert!(session_env(&root, false).unwrap().is_empty());
    }
    #[test]
    fn blender_is_found_in_any_folder() {
        let t = tempfile::tempdir().unwrap();
        let at = t.path().join("My Programs");
        let put = |v: &str| {
            fs::create_dir_all(at.join(v).join("python/bin")).unwrap();
            fs::write(at.join(v).join("python/bin/python.exe"), b"").unwrap();
        };
        put("4.1");
        assert!(blender_in(&at).is_none(), "no program");
        fs::write(at.join("blender.exe"), b"").unwrap();
        assert!(blender_in(&at).is_none(), "4.1 is too old");
        put("5.2");
        let b = blender_in(&at).unwrap();
        assert!(b.version == (5, 2) && b.exe == at.join("blender.exe") && b.python.is_file());
        assert_eq!(folder_of(r#""E:\Blender\blender-launcher.exe" "%1""#), Some(PathBuf::from(r"E:\Blender")));
        assert_eq!(folder_of(r"D:\Old Tools\blender.exe %1"), Some(PathBuf::from(r"D:\Old Tools")));
        assert_eq!(folder_of("blender.exe %1"), None);
    }

    #[test]
    fn half_an_upload_leaves_nothing() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("root");
        let dir = made(t.path(), "0a0b0c0d", 2);
        fs::remove_file(dir.join("up_0a0b0c0d_1+lo.zdd")).unwrap();
        assert!(add(&root, &dir, "0a0b0c0d", "Half", &dyes(2), "", b"v").is_err());
        assert!(list(&root).is_empty());
        assert_eq!(fs::read_dir(stream_dir(&root)).unwrap().count(), 0);
        assert!(play_env(&root).is_empty());
    }
}

/// With a real Blender and a real game folder, so only when asked for:
/// `LARP_TEST_GAME=<game folder> LARP_TEST_BLENDS=<folder of make_test_files.py>`, `--ignored`.
#[cfg(test)]
#[test]
#[ignore]
fn real_files_become_characters_or_are_refused() {
    println!("{:?}", find_blender().expect("Blender"));
    let env = |k: &str| PathBuf::from(std::env::var_os(k).expect("both folders"));
    let (game, blends) = (env("LARP_TEST_GAME"), env("LARP_TEST_BLENDS"));
    let t = tempfile::tempdir().unwrap();
    let up = |f: &str| upload(t.path(), &game, &blends.join(f), &|_| {}).unwrap();
    for f in ["bad_bones.blend", "bad_fake.blend", "bad_norig.blend"] {
        let r = up(f);
        assert!(r.made.is_none() && !r.problems.is_empty(), "{f}: {r:?}");
    }
    assert!(list(t.path()).is_empty());
    let (one, two) = (up("good_mixamo.blend"), up("good_mixamo.blend"));
    assert!(one.made.as_deref() == Some("good_mixamo") && two.made.is_none() && !two.problems.is_empty(), "{one:?} {two:?}");
    let all = list(t.path());
    assert!(all.len() == 1 && all[0].whole && all[0].from.is_empty(), "{all:?}");
    // the same character on another player's PC, from what travels only: the same files there
    let there = tempfile::tempdir().unwrap();
    let sent = fs::read(travel_file(t.path(), &all[0].id)).unwrap();
    assert_eq!(receive(there.path(), &game, &sent, "Ann=<x>\n").unwrap(), all[0].id);
    let got = list(there.path());
    assert!(got.len() == 1 && got[0].whole && got[0].from == "Annx" && got[0].bytes == all[0].bytes, "{got:?}");
    for (a, b) in files(t.path(), &all[0].id, all[0].pieces).iter().zip(files(there.path(), &all[0].id, all[0].pieces)) {
        assert!(fs::read(a).unwrap() == fs::read(b).unwrap());
    }
    assert_eq!(receive(there.path(), &game, &sent, "Bo").unwrap(), all[0].id, "once is enough");
    assert_eq!(list(there.path()).len(), 1);
    let mut wrong = sent.clone();
    *wrong.last_mut().unwrap() = 255;
    assert!(receive(there.path(), &game, &wrong, "Bo").is_err() && list(there.path()).len() == 1);
    delete(there.path(), &got[0].id).unwrap();
    assert!(!travel_file(there.path(), &got[0].id).exists() && list(there.path()).is_empty());
    assert_eq!(play_env(t.path()).len(), 4);
    let wrong = upload(t.path(), t.path(), &blends.join("good_mixamo.blend"), &|_| {});
    assert!(wrong.is_err() || wrong.unwrap().made.is_none());
    assert_eq!(list(t.path()).len(), 1);
}
