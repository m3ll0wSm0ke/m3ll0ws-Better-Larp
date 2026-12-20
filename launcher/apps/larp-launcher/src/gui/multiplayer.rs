//! The Multiplayer page: join a friend, host a game.
use super::*;
use larp_launcher::multiplayer::{self as session, Code, Host, Prefs, Request};

pub(super) const FIELD: u32 = 88; // name, address, password: 88 to 90
pub(super) const JOIN: u32 = 91;
pub(super) const HOST: u32 = 92;
pub(super) const OWN: u32 = 93;
pub(super) const INVITE: u32 = 94;
pub(super) const INVITE_LAST: u32 = 95;
pub(super) const CODE: u32 = 96;

const NAME: usize = 0;
const ADDRESS: usize = 1;
const PASSWORD: usize = 2;

#[derive(Default)]
pub(super) struct Multi {
    loaded: bool,
    fields: [String; 3],
    pub typing: Option<usize>,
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
    pub fn push(&mut self, c: char) {
        let Some(i) = self.typing else { return };
        let room = [24, 600, 64][i];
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
            self.multi.fields = [p.name, p.address, String::new()];
            self.multi.loaded = true;
        }
    }
    /// Ends typing. An invite (a join code, or "address password") fills both fields; name and address are remembered.
    pub(super) fn commit_session_field(&mut self) {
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
        let p = Prefs {
            name: f[NAME].clone(),
            address: f[ADDRESS].clone(),
        };
        if session::installed(&self.root)
            && let Err(e) = p.save(&self.root)
        {
            self.log(&format!("Multiplayer name and address not saved: {e:#}"));
        }
    }
    /// Whether the key was for the open field.
    pub(super) fn session_key(&mut self, key: u32) -> bool {
        let Some(i) = self.multi.typing else {
            return false;
        };
        match key {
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
            JOIN => self.join(Request::new(&address, &name, &password)?),
            OWN => {
                let h = self.multi.host.as_ref().context("The server is not running")?;
                ensure!(h.status().online, "The server is still starting");
                let r = Request::new(&format!("127.0.0.1:{}", h.port), &name, &h.password)?;
                self.join(r)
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
                let mut host = Host::start(&self.root, on, session::PORT, &session::new_password()?)?;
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
    fn join(&mut self, request: Request) -> Result<Action> {
        ensure!(!self.busy(), "Wait for the current operation");
        ensure!(self.game.is_some(), "Choose your game folder first");
        if let Some(reason) = &self.banner {
            bail!("{reason}");
        }
        self.commit_edits(false)?;
        self.flush()?;
        self.multi.request = Some(request);
        Ok(Action::Play)
    }
}
