//! The Multiplayer page: join a friend, host a game.
use super::*;
use larp_launcher::shared_characters;
use larp_launcher::multiplayer::{self as session, Code, Host, Mods, Prefs, Request, Visit};
use std::{
    sync::{Arc, Mutex},
    thread::JoinHandle,
};

pub(super) const FIELD: u32 = 940; // name, address, password: 940 to 942 (84 to 99 are the Mods tab's since 0.8)
pub(super) const JOIN: u32 = 943;
pub(super) const HOST: u32 = 944;
pub(super) const OWN: u32 = 945;
pub(super) const INVITE: u32 = 946;
pub(super) const INVITE_LAST: u32 = 947;
pub(super) const CODE: u32 = 948;
pub(super) const ACCEPT: u32 = 949;
pub(super) const DECLINE: u32 = 950;
pub(super) const SEE: u32 = 951; // other players' characters, on or off
pub(super) const ALLOW: u32 = 952; // hosting: players may bring theirs, on or off
pub(super) const TAKE: u32 = 953;
pub(super) const SKIP: u32 = 954;
pub(super) const LINK: u32 = 955; // the join code as a link
pub(super) const OPENS: u32 = 956; // links open this launcher, on or off
pub(super) const FRESH: u32 = 957; // hosting: the multiplayer parts made after 2.0, on or off
pub(super) const MOD: u32 = 960; // the player's mods, on or off
pub(super) const MOD_LAST: u32 = MOD + 5;

const NAME: usize = 0;
const ADDRESS: usize = 1;
const PASSWORD: usize = 2;

/// A friend's game that was found, with everything needed to go on.
pub(super) struct Found {
    pub request: Request,
    pub visit: Visit,
    /// Nothing is left to do for the players' characters.
    pub ready: bool,
    /// What went wrong without being a reason not to play.
    pub notes: Vec<String>,
}
impl Found {
    pub fn new(request: Request, visit: Visit) -> Self {
        Self { request, visit, ready: false, notes: vec![] }
    }
}

/// Looking for a friend's game, or downloading its mods, in the background.
struct Job {
    /// What it is getting.
    what: &'static str,
    worker: JoinHandle<Result<Found>>,
    /// Bytes done and to fetch, once a download runs.
    progress: Arc<Mutex<Option<(u64, u64)>>>,
}

#[derive(Default)]
pub(super) struct Multi {
    job: Option<Job>,
    /// The friend's game has mods this player has not said yes to.
    pub offer: Option<Found>,
    /// Players in the friend's game have characters this PC does not have.
    pub people: Option<Found>,
    list: Option<JoinHandle<Vec<String>>>,
    pub mods: Vec<String>,
    pub prefs: Prefs,
    /// Windows opens invite links with this launcher.
    pub links: bool,
    loaded: bool,
    fields: [String; 3],
    pub typing: Option<usize>,
    /// Ctrl+A chose the open field's whole text: a key typed replaces it, Backspace or Delete clears it.
    pub all: bool,
    pub host: Option<Host>,
    pub addresses: Vec<(&'static str, std::net::Ipv4Addr)>,
    request: Option<Request>,
    /// The running game is a session: back to this page after it.
    pub playing: bool,
}

impl Multi {
    pub fn hosting(&self) -> bool {
        self.host.is_some()
    }
    /// A background job to look after.
    pub fn working(&self) -> bool {
        self.job.is_some() || self.list.is_some()
    }
    #[cfg(test)]
    pub fn asked(&self) -> Result<Request> {
        Request::new(&self.fields[ADDRESS], &self.fields[NAME], &self.fields[PASSWORD])
    }
    /// What the join button says.
    pub fn joining(&self) -> Option<String> {
        let job = self.job.as_ref()?;
        let mb = |b: u64| b as f64 / 1048576.;
        Some(match *job.progress.lock().unwrap_or_else(|e| e.into_inner()) {
            None => "Looking for the game…  (press to cancel)".into(),
            Some((done, all)) => format!("Getting the {}… {:.1} of {:.1} MB", job.what, mb(done), mb(all)),
        })
    }
    /// How much of the join's download is here; `Some(None)` while that is not known.
    pub fn join_share(&self) -> Option<Option<f32>> {
        let job = self.job.as_ref()?;
        let at = *job.progress.lock().unwrap_or_else(|e| e.into_inner());
        Some(at.filter(|(_, all)| *all > 0).map(|(done, all)| (done as f32 / all as f32).clamp(0., 1.)))
    }
    pub fn mod_on(&self, name: &str) -> bool {
        !self.prefs.mods_off.iter().any(|m| m.eq_ignore_ascii_case(name))
    }
    pub fn push(&mut self, c: char) {
        let Some(i) = self.typing else { return };
        let room = [24, 600, 64][i];
        if !c.is_control() && std::mem::take(&mut self.all) {
            self.fields[i].clear();
        }
        if !c.is_control() && self.fields[i].chars().count() < room {
            self.fields[i].push(c);
        }
    }
    pub fn shown(&self, i: usize) -> String {
        if i == PASSWORD {
            "•".repeat(self.fields[i].chars().count())
        } else {
            self.fields[i].clone()
        }
    }
}

impl AppState {
    /// The session the next start is for; asked once, so a later plain PLAY is never one.
    pub fn take_session(&mut self) -> Option<Request> {
        let r = self.multi.request.take();
        self.multi.playing = r.is_some();
        r
    }
    pub(super) fn load_session_fields(&mut self) {
        if !self.multi.loaded {
            let p = Prefs::load(&self.root);
            self.multi.fields = [p.name.clone(), p.address.clone(), String::new()];
            self.multi.prefs = p;
            self.multi.links = session::links_on(&self.root);
            if session::installed(&self.root) {
                let root = self.root.clone();
                self.multi.list = Some(std::thread::spawn(move || session::own_mods(&root).unwrap_or_default()));
            }
            self.multi.loaded = true;
        }
    }
    /// A clicked invite link: its code goes in the field, and joining is the player's own press.
    pub fn take_invite(&mut self) {
        let Some(code) = session::take_link(&self.root) else { return };
        self.goto(Page::Multiplayer);
        self.multi.fields[PASSWORD] = session::code_password(&code);
        self.multi.fields[ADDRESS] = code.clone();
        self.multi.prefs.address = code;
        self.save_session_prefs();
        self.toast("Invite taken: press Join game".into(), None);
    }
    /// Ends typing. An invite (a join code, or "address password") fills both fields; name and address are remembered.
    pub(super) fn commit_session_field(&mut self) {
        self.multi.all = false;
        let Some(i) = self.multi.typing.take() else {
            return;
        };
        let f = &mut self.multi.fields;
        if i != PASSWORD {
            f[i] = f[i].trim().to_string();
        }
        if i == ADDRESS {
            if let Some((code, password)) = session::invite(&f[i]) {
                f[ADDRESS] = code;
                if !password.is_empty() {
                    f[PASSWORD] = password;
                }
            } else if let Some((address, password)) = f[i].clone().split_once(char::is_whitespace) {
                f[ADDRESS] = address.into();
                f[PASSWORD] = password.trim().into();
            }
        }
        self.multi.prefs.name = f[NAME].clone();
        self.multi.prefs.address = f[ADDRESS].clone();
        self.save_session_prefs();
    }
    pub(super) fn save_session_prefs(&mut self) {
        if session::installed(&self.root)
            && let Err(e) = self.multi.prefs.save(&self.root)
        {
            self.log(&format!("Multiplayer settings not saved: {e:#}"));
        }
    }
    /// What the background jobs brought. Play, once a friend's game is found and nothing is left to ask or download.
    pub(super) fn poll_join(&mut self) -> Result<Action> {
        if self.multi.list.as_ref().is_some_and(JoinHandle::is_finished) {
            self.multi.mods = self.multi.list.take().unwrap().join().unwrap_or_default();
        }
        if self.multi.job.as_ref().is_none_or(|j| !j.worker.is_finished()) {
            return Ok(Action::None);
        }
        let found = self.multi.job.take().unwrap().worker.join();
        let found = found.map_err(|_| anyhow::anyhow!("Looking for the game stopped")).and_then(|r| r);
        if self.page != Page::Multiplayer {
            return Ok(Action::None); // The player went on to something else.
        }
        self.found(found?)
    }
    pub(super) fn found(&mut self, found: Found) -> Result<Action> {
        if found.ready {
            for n in &found.notes {
                self.log(n);
            }
            if let Some(n) = found.notes.first() {
                self.toast(n.clone(), None);
            }
            let request = found.request;
            drop(found.visit); // its connection goes before the game makes its own
            return self.start_session(request);
        }
        let shared = &found.visit.shared;
        // On the player's own server the mods are this PC's.
        if shared.set.is_empty() || matches!(found.request.mods, Mods::Own(_)) {
            return self.meet(found);
        }
        // Mods the player has already are no question; only programs that are new to them are.
        if shared.new_programs != Some(0) && !self.multi.prefs.trusted.contains(&shared.set) {
            self.multi.offer = Some(found);
            return Ok(Action::None);
        }
        if shared.missing > 0 {
            let root = self.root.clone();
            self.work("mods", move |progress| {
                let say = |done, all| *progress.lock().unwrap_or_else(|e| e.into_inner()) = Some((done, all));
                say(0, found.visit.shared.missing);
                found.visit.fetch(&root, say)?;
                let mut found = found;
                found.visit.shared.missing = 0;
                Ok(found)
            });
            return Ok(Action::None);
        }
        let request = Request { mods: Mods::Host(shared.set.clone()), ..found.request };
        self.meet(Found { request, ..found })
    }
    /// The other players' characters this PC does not have, unless the player wants none.
    pub(super) fn strangers(&self, found: &Found) -> Vec<shared_characters::Theirs> {
        match &found.visit.characters {
            Some(all) if !self.multi.prefs.others_off => shared_characters::missing(&self.root, all),
            _ => vec![],
        }
    }
    /// The mods are settled: now the players' own characters. Asked before any comes here; a no still plays.
    fn meet(&mut self, found: Found) -> Result<Action> {
        if self.strangers(&found).is_empty() {
            return self.exchange(found, vec![]);
        }
        self.multi.people = Some(found);
        Ok(Action::None)
    }
    /// Sends this player's character and takes in `want`. No failure of either keeps the player out.
    fn exchange(&mut self, mut found: Found, want: Vec<shared_characters::Theirs>) -> Result<Action> {
        found.ready = true;
        if found.visit.characters.is_none() {
            return self.found(found);
        }
        let (root, mine) = (self.root.clone(), self.multi.prefs.character.clone());
        let game = PathBuf::from(self.cfg.meta.game_dir.trim());
        self.work("characters", move |progress| {
            let say = |done, all| *progress.lock().unwrap_or_else(|e| e.into_inner()) = Some((done, all));
            let at = found.visit.at(&root, &found.request);
            let mut notes = vec![];
            if let Err(e) = at.send(&mine) {
                notes.push(match mine.as_str() {
                    "" => format!("Could not take your old character off this host, so friends may still see it: {e:#}"),
                    _ => format!("Friends will not see your character: {e:#}"),
                });
            }
            notes.extend(at.take(&game, &want, say));
            found.notes = notes;
            Ok(found)
        });
        Ok(Action::None)
    }
    fn work(&mut self, what: &'static str, f: impl FnOnce(&Mutex<Option<(u64, u64)>>) -> Result<Found> + Send + 'static) {
        let progress = Arc::new(Mutex::new(None));
        let shared = progress.clone();
        self.multi.job = Some(Job { what, worker: std::thread::spawn(move || f(&shared)), progress });
    }
    /// Whether the key was for the open field.
    pub(super) fn session_key(&mut self, key: u32) -> bool {
        let Some(i) = self.multi.typing else {
            return false;
        };
        let all = std::mem::take(&mut self.multi.all);
        match key {
            8 | 46 if all => self.multi.fields[i].clear(),
            8 => {
                self.multi.fields[i].pop();
            }
            9 | 38 | 40 => {
                self.commit_session_field();
                return false;
            }
            13 | 27 => self.commit_session_field(),
            _ => {}
        }
        true
    }
    pub(super) fn poll_host(&mut self) {
        if let Some(why) = self.multi.host.as_mut().and_then(Host::ended) {
            self.multi.host = None;
            self.log(&why);
            self.toast(why, None);
        }
    }
    pub(super) fn session_action(&mut self, id: u32) -> Result<Action> {
        ensure!(
            session::installed(&self.root),
            "Multiplayer is not part of this copy"
        );
        if id < JOIN {
            let i = (id - FIELD) as usize;
            if self.multi.typing != Some(i) {
                self.commit_session_field();
                self.multi.typing = Some(i);
            }
            return Ok(Action::None);
        }
        self.commit_session_field();
        let [name, address, password] = self.multi.fields.clone();
        match id {
            // Again while it looks: cancel.
            JOIN if self.multi.job.take().is_some() => Ok(Action::None),
            JOIN => {
                let request = Request::new(&address, &name, &password)?;
                self.can_join()?;
                let root = self.root.clone();
                self.work("mods", move |_| {
                    let visit = Visit::start(&root, &request)?;
                    Ok(Found::new(request, visit))
                });
                Ok(Action::None)
            }
            TAKE | SKIP => {
                let found = self.multi.people.take().context("Nothing to accept")?;
                let want = if id == TAKE { self.strangers(&found) } else { vec![] };
                self.exchange(found, want)
            }
            SEE | ALLOW | FRESH => {
                let p = &mut self.multi.prefs;
                if id == SEE {
                    p.others_off = !p.others_off;
                } else if id == FRESH {
                    p.new_off = !p.new_off;
                } else {
                    p.allow_characters = !p.allow_characters;
                }
                self.save_session_prefs();
                Ok(Action::None)
            }
            OPENS => {
                let on = !self.multi.links;
                if !cfg!(test) {
                    session::set_links(&self.root, on)?;
                }
                self.multi.links = on;
                self.toast(if on { "Invite links open Better Larp now" } else { "Invite links are off" }.into(), None);
                Ok(Action::None)
            }
            LINK => {
                let h = self.multi.host.as_ref().context("The server is not running")?;
                let Code::Ready(code) = h.code() else { anyhow::bail!("The join code is not ready yet") };
                Ok(Action::Copy(session::link_text(&code)))
            }
            ACCEPT => {
                let found = self.multi.offer.take().context("Nothing to accept")?;
                self.multi.prefs.trusted.push(found.visit.shared.set.clone());
                let old = self.multi.prefs.trusted.len().saturating_sub(50);
                self.multi.prefs.trusted.drain(..old);
                self.save_session_prefs();
                self.found(found)
            }
            DECLINE => {
                self.multi.offer = None;
                Ok(Action::None)
            }
            MOD..=MOD_LAST => {
                let name = self.multi.mods.get((id - MOD) as usize).context("No such mod")?.clone();
                let off = &mut self.multi.prefs.mods_off;
                match off.iter().position(|m| m.eq_ignore_ascii_case(&name)) {
                    Some(i) => drop(off.remove(i)),
                    None => off.push(name),
                }
                self.save_session_prefs();
                Ok(Action::None)
            }
            OWN => {
                let h = self.multi.host.as_ref().context("The server is not running")?;
                ensure!(h.status().online, "The server is still starting");
                let r = Request::new(&format!("127.0.0.1:{}", h.port), &name, &h.password)?;
                let mods = Mods::Own(self.multi.prefs.mods_off.clone());
                let (request, meets) = (Request { mods, ..r }, h.characters);
                if !meets {
                    return self.start_session(request);
                }
                if self.multi.job.take().is_some() {
                    return Ok(Action::None); // Again while it looks: cancel.
                }
                self.can_join()?;
                let root = self.root.clone();
                self.work("characters", move |_| {
                    let visit = Visit::start(&root, &request)?;
                    Ok(Found::new(request, visit))
                });
                Ok(Action::None)
            }
            HOST if self.multi.hosting() => {
                self.multi.host = None;
                self.toast("The server is stopped".into(), None);
                Ok(Action::None)
            }
            HOST => {
                let on = if cfg!(test) {
                    std::net::Ipv4Addr::LOCALHOST
                } else {
                    std::net::Ipv4Addr::UNSPECIFIED
                };
                let off = self.multi.prefs.mods_off.clone();
                // The server's password comes from this PC's join code, so the code is all a friend needs.
                let password = session::code_password(&session::own_code(&self.root)?);
                let mut host = Host::start(&self.root, on, session::PORT, &password, &off, self.multi.prefs.allow_characters, !self.multi.prefs.new_off)?;
                if let Err(why) = &host.mods {
                    self.log(&format!("Friends will not get this PC's mods: {why}"));
                }
                if !cfg!(test) {
                    host.share();
                }
                self.multi.addresses = session::addresses();
                self.multi.host = Some(host);
                Ok(Action::None)
            }
            CODE => {
                let h = self.multi.host.as_ref().context("The server is not running")?;
                let invite = h.invite().with_context(|| match h.code() {
                    Code::Offline => "No internet connection, so there is no join code".into(),
                    Code::Failed(why) => format!("No join code: {why}"),
                    _ => "The join code is not ready yet".into(),
                })?;
                Ok(Action::Copy(invite))
            }
            _ => {
                let h = self.multi.host.as_ref().context("The server is not running")?;
                let (_, ip) = self
                    .multi
                    .addresses
                    .get((id - INVITE) as usize)
                    .context("No such address")?;
                Ok(Action::Copy(format!("{ip}:{} {}", h.port, h.password)))
            }
        }
    }
    fn can_join(&self) -> Result<()> {
        ensure!(!self.busy(), "Wait for the current operation");
        ensure!(self.game.is_some(), "Choose your game folder first");
        if let Some(reason) = &self.banner {
            bail!("{reason}");
        }
        Ok(())
    }
    fn start_session(&mut self, request: Request) -> Result<Action> {
        self.can_join()?;
        self.commit_edits(false)?;
        self.flush()?;
        self.multi.request = Some(request);
        Ok(Action::Play)
    }
}
