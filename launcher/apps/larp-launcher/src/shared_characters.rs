//! The players' own characters around a session: a look at whose the host has, this player's sent, the others' taken in.
//! The session program moves the files (`vimp characters-*`); what comes is checked and built here (`characters::receive`).
//!
//! Nothing here may keep a player out of the game: what goes wrong is told in a line, and the game starts without it.
use crate::{characters, charfile, multiplayer};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{ffi::OsStr, fs, path::Path};

/// Another player's character, as the host lists it.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
pub struct Theirs {
    pub name: String,
    pub player: String,
    pub sha256: String,
    pub size: u64,
}
impl Theirs {
    fn good(&self) -> bool {
        let hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
        self.sha256.len() == 64 && self.sha256.bytes().all(hex) && (1..=charfile::MAX_BYTES as u64).contains(&self.size)
    }
    /// Its name on every PC (`characters::id_of`).
    fn id(&self) -> &str {
        &self.sha256[..8]
    }
}

fn read(raw: &[u8]) -> Result<Option<Vec<Theirs>>> {
    #[derive(serde::Deserialize)]
    struct List {
        allowed: bool,
        characters: Vec<Theirs>,
    }
    let l: List = serde_json::from_slice(raw).context("The list of characters is not readable")?;
    ensure!(l.characters.len() <= characters::MOST && l.characters.iter().all(Theirs::good), "The list of characters is not readable");
    Ok(l.allowed.then_some(l.characters))
}

/// None: the host does not allow them, or one of the two programs is too old to.
pub fn look(root: &Path, server: &str, password: &str) -> Option<Vec<Theirs>> {
    let raw = multiplayer::ask(root, &["characters-look".as_ref(), server.as_ref()], password, None).ok()?;
    read(&raw).ok().flatten()
}

/// Those this PC does not have yet.
pub fn missing(root: &Path, all: &[Theirs]) -> Vec<Theirs> {
    let here = characters::list(root);
    all.iter().filter(|t| !here.iter().any(|c| c.whole && c.id == t.id())).cloned().collect()
}

/// This player's number at `host` (as the player typed it): only its holder can replace or take back the character
/// left there. Made from a secret that stays on this PC, so one host cannot use it at another.
fn owner(root: &Path, host: &str) -> Result<String> {
    let file = root.join("multiplayer").join("character.owner");
    let secret = match fs::read(&file) {
        Ok(b) if b.len() == 32 => b,
        _ => {
            let mut b = [0u8; 32];
            getrandom::fill(&mut b).map_err(|e| anyhow::anyhow!("No random numbers: {e}"))?;
            crate::atomic(&file, &b)?;
            b.to_vec()
        }
    };
    let h = Sha256::new().chain_update(b"better-larp character owner v1\0").chain_update(secret).chain_update(host).finalize();
    Ok(h.iter().take(16).map(|b| format!("{b:02x}")).collect())
}

/// Where a session's characters are, and who asks.
pub struct At<'a> {
    pub root: &'a Path,
    pub server: &'a str,
    pub password: &'a str,
    /// The host as the player typed it.
    pub host: &'a str,
    pub player: &'a str,
}
impl At<'_> {
    /// Leaves `mine` (an id; empty: none, and one left before is taken back) with the host.
    pub fn send(&self, mine: &str) -> Result<()> {
        let owner = owner(self.root, self.host)?;
        let file = characters::travel_file(self.root, mine);
        let mut args: Vec<&OsStr> = vec!["characters-send".as_ref(), self.server.as_ref(), self.player.as_ref()];
        if !mine.is_empty() {
            let c = characters::list(self.root).into_iter().find(|c| c.id == mine);
            ensure!(c.is_some_and(|c| c.can_travel(self.root)), "Your character is not on this PC any more, or was made before it could be shown to friends. Upload it again");
            args.push(file.as_os_str());
        }
        multiplayer::ask(self.root, &args, self.password, Some(&owner)).map(|_| ())
    }
    fn get(&self, game: &Path, t: &Theirs) -> Result<()> {
        let dir = tempfile::Builder::new().prefix("character-get-").tempdir()?;
        let to = dir.path().join("a.vchar");
        let args: [&OsStr; 4] = ["characters-get".as_ref(), self.server.as_ref(), t.sha256.as_ref(), to.as_os_str()];
        multiplayer::ask(self.root, &args, self.password, None)?;
        ensure!(fs::metadata(&to)?.len() <= charfile::MAX_BYTES as u64, "The character file is too big");
        let raw = fs::read(&to)?;
        ensure!(format!("{:x}", Sha256::digest(&raw)) == t.sha256, "not the character the host listed");
        characters::receive(self.root, game, &raw, &t.player).map(|_| ())
    }
    /// Takes in those the player said yes to. What went wrong, a line for each.
    pub fn take(&self, game: &Path, want: &[Theirs], progress: impl Fn(u64, u64)) -> Vec<String> {
        let all = want.iter().map(|t| t.size).sum();
        let (mut done, mut wrong) = (0, vec![]);
        for t in want {
            progress(done, all);
            if let Err(e) = self.get(game, t) {
                wrong.push(format!("{} from {} is not here: {e:#}", t.name, t.player));
            }
            done += t.size;
        }
        wrong
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_is_taken_only_whole() {
        let one = |sha: &str, size: &str, allowed: bool| {
            format!("{{\"allowed\":{allowed},\"characters\":[{{\"name\":\"A\",\"player\":\"Ann\",\"sha256\":\"{sha}\",\"size\":{size}}}]}}")
        };
        let sha = "ab".repeat(32);
        assert_eq!(read(one(&sha, "12", true).as_bytes()).unwrap().unwrap()[0].id(), "abababab");
        assert_eq!(read(b"{\"allowed\":false,\"characters\":[]}").unwrap(), None);
        for (s, n) in [("../../x", "12"), (&sha[1..], "12"), (&sha.to_uppercase(), "12"), (&sha, "0"), (&sha, "25165825"), (&sha, "-1")] {
            assert!(read(one(s, n, true).as_bytes()).is_err(), "{s} {n}");
        }
    }
    /// Two launchers' folders and a real server: one leaves its character, the other gets the same files, and it can
    /// only be taken back by the one who left it. Needs `LMB_TEST_VIMP`, `LARP_TEST_GAME` and `LARP_TEST_VCHAR`.
    #[cfg(windows)]
    #[test]
    #[ignore = "needs the built multiplayer mod, the game and a character"]
    fn a_character_reaches_the_other_player() {
        use crate::multiplayer::{Host, Request, Visit};
        let env = |k: &str| std::path::PathBuf::from(std::env::var_os(k).expect(k));
        let (vimp, game) = (env("LMB_TEST_VIMP"), env("LARP_TEST_GAME"));
        let t = tempfile::tempdir().unwrap();
        let (ann, bo) = (t.path().join("ann"), t.path().join("bo"));
        for r in [&ann, &bo] {
            fs::create_dir_all(r.join("multiplayer")).unwrap();
            for f in ["vimp.exe", "vimp-server.exe"] {
                fs::copy(vimp.join(f), r.join("multiplayer").join(f)).unwrap();
            }
        }
        let raw = fs::read(env("LARP_TEST_VCHAR")).unwrap();
        let id = characters::receive(&ann, &game, &raw, "Ann").unwrap();
        // made Ann's own, as an upload would
        let ini = ann.join("bin/mods/MangoMenu/uploaded").join(format!("{id}.ini"));
        let own = fs::read_to_string(&ini).unwrap().replace("from=Ann\n", "");
        fs::write(&ini, own).unwrap();
        for allowed in [false, true] {
            let port = std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
            let host = Host::start(&ann, std::net::Ipv4Addr::LOCALHOST, port, "SECRETWORD", &[], allowed, false).unwrap();
            let start = std::time::Instant::now();
            while !host.status().online {
                assert!(start.elapsed().as_secs() < 20, "the server never answered");
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            let who = |name: &str| Request::new(&format!("127.0.0.1:{port}"), name, "SECRETWORD").unwrap();
            let (a, b) = (who("Ann"), who("Bo"));
            let seen = Visit::start(&ann, &a).unwrap();
            let sent = seen.at(&ann, &a).send(&id);
            assert_eq!((seen.characters.is_some(), sent.is_ok()), (allowed, allowed), "{sent:?}");
            if !allowed {
                continue;
            }
            let v = Visit::start(&bo, &b).unwrap();
            let new = missing(&bo, v.characters.as_ref().unwrap());
            assert!(new.len() == 1 && new[0].player == "Ann" && new[0].size == raw.len() as u64, "{new:?}");
            v.at(&bo, &b).send("").unwrap(); // takes back Bo's own (none), not Ann's
            assert_eq!(v.at(&bo, &b).take(&game, &new, |_, _| {}), Vec::<String>::new());
            let got = characters::list(&bo);
            assert!(got.len() == 1 && got[0].id == id && got[0].whole && got[0].from == "Ann", "{got:?}");
            assert!(v.at(&bo, &b).send(&id).is_err(), "another player's character is not passed on as one's own");
            assert!(missing(&bo, Visit::start(&bo, &b).unwrap().characters.as_ref().unwrap()).is_empty());
            seen.at(&ann, &a).send("").unwrap();
            assert_eq!(Visit::start(&bo, &b).unwrap().characters, Some(vec![]));
        }
    }
    #[test]
    fn a_player_has_another_number_at_each_host() {
        let t = tempfile::tempdir().unwrap();
        fs::create_dir_all(t.path().join("multiplayer")).unwrap();
        let a = owner(t.path(), "K7QX-M2PA-9TRF-W4HN").unwrap();
        assert!(a.len() == 32 && a.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(owner(t.path(), "K7QX-M2PA-9TRF-W4HN").unwrap(), a);
        assert_ne!(owner(t.path(), "100.64.0.5:7788").unwrap(), a);
    }
}
