//! m3ll0w's Better Larp: updates for the player's own mods from GitHub, in the Mods tab (owner, 2026-12-21).
//! The selected mod's card gets its GitHub link (typed or pasted with Ctrl+V), Check, Update and Roll back; the action
//! bar checks every mod that has a link. The work is `larp_launcher::mods::updates`.

use super::{
    paint::{BASE, CYAN, LINE, LIST_X, SIDE_W, SUB, WHITE, fit, label},
    *,
};
use larp_launcher::mods::updates::{self, Book, Latest};
use std::collections::BTreeMap;

pub(super) const LINK: u32 = 1950;
pub(super) const CHECK: u32 = 1951;
pub(super) const UPDATE: u32 = 1952;
pub(super) const BACK: u32 = 1953;
pub(super) const CHECK_ALL: u32 = 1954;

#[derive(Default)]
pub(super) struct ModUpdates {
    pub book: Book,
    pub latest: BTreeMap<String, Result<Latest, String>>,
    pub typing: Option<String>,
}

/// The name updates know a mod by: its file name in small letters.
fn key(file: &Path) -> String {
    file.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn is_program(file: &Path) -> bool {
    file.extension().is_some_and(|e| e.eq_ignore_ascii_case("asi") || e.eq_ignore_ascii_case("dll"))
}

impl AppState {
    /// The selected mod's file, when it is one updates can replace (an ASI or DLL that is on).
    fn update_target(&self) -> Option<PathBuf> {
        let m = self.mod_inv.mods.get(self.mod_selected)?;
        (!m.is_dir && is_program(&m.path)).then(|| m.path.clone())
    }

    fn update_status(&self, file: &Path) -> String {
        let book = &self.mod_upd.book;
        let have = book.version(file);
        match (book.repo(file), self.mod_upd.latest.get(&key(file))) {
            (None, _) => "Add its GitHub link to check for updates".into(),
            (Some(_), None) => have.map_or("Not checked yet".into(), |v| format!("Installed v{v} · not checked yet")),
            (Some(_), Some(Err(e))) => e.clone(),
            (Some(_), Some(Ok(l))) if updates::is_newer(have, &l.version) => match have {
                Some(v) => format!("v{} available (you have v{v})", l.version),
                None => format!("v{} is the newest (yours: not known)", l.version),
            },
            (Some(_), Some(Ok(l))) => format!("Up to date (v{})", l.version),
        }
    }

    /// The updates block at the bottom of the mod card `ir` (116 high).
    pub(super) fn paint_mod_updates(&mut self, p: &mut Painter, ir: Rect) {
        let Some(file) = self.update_target() else {
            return;
        };
        let (x, w) = (ir.x + 18., SIDE_W - 36.);
        let top = ir.bottom() - 120.;
        let field = Rect::new(x, top, w, 32.);
        let typing = self.mod_upd.typing.clone();
        p.rect(field, BASE, 8.);
        p.border(field, if typing.is_some() { CYAN } else { LINE }, 1., 8., None);
        let (shown, color) = match (&typing, self.mod_upd.book.repo(&file)) {
            (Some(t), _) => (format!("{t}|"), WHITE),
            (None, Some(repo)) => (format!("GitHub: {repo}"), WHITE),
            (None, None) => ("Click, paste its GitHub link (Ctrl+V)".into(), SUB.alpha(0.7)),
        };
        let shown = fit(p, &shown, w - 20., 15.);
        label(p, &shown, field.x + 10., field.y + 22., 15., color);
        p.hit(LINK, Part::Button, field);
        self.mark(p, LINK, field);
        let status = self.update_status(&file);
        let status = fit(p, &status, w, 15.);
        label(p, &status, x, top + 56., 15., SUB);
        let newer = matches!(self.mod_upd.latest.get(&key(&file)), Some(Ok(l)) if updates::is_newer(self.mod_upd.book.version(&file), &l.version));
        let row = top + 68.;
        self.button(p, CHECK, Rect::new(x, row, 104., 32.), "Check", false);
        self.button(p, UPDATE, Rect::new(x + 112., row, 120., 32.), "Update", newer);
        if updates::can_roll_back(&self.root, &file) {
            self.button(p, BACK, Rect::new(x + 240., row, w - 240., 32.), "Roll back", false);
        }
    }

    /// The action bar's button for every mod.
    pub(super) fn paint_check_all(&mut self, p: &mut Painter, x: f32, top: f32) {
        self.button(p, CHECK_ALL, Rect::new(x + LIST_X + 370., top, 176., 38.), "Check updates", false);
    }

    pub(super) fn mod_update_action(&mut self, id: u32) -> Result<Action> {
        let root = self.root.clone();
        match id {
            LINK => {
                let file = self.update_target().context("Select an ASI or DLL mod first")?;
                if self.mod_upd.typing.is_none() {
                    self.mod_upd.typing =
                        Some(self.mod_upd.book.repo(&file).map(|r| format!("https://github.com/{r}")).unwrap_or_default());
                }
            }
            CHECK | CHECK_ALL => {
                self.commit_mod_link();
                let files: Vec<PathBuf> = if id == CHECK {
                    vec![self.update_target().context("Select an ASI or DLL mod first")?]
                } else {
                    self.mod_inv.mods.iter().filter(|m| !m.is_dir && is_program(&m.path)).map(|m| m.path.clone()).collect()
                };
                let list: Vec<(PathBuf, String)> =
                    files.into_iter().filter_map(|f| self.mod_upd.book.repo(&f).map(|r| (f, r))).collect();
                ensure!(!list.is_empty(), "No mod has a GitHub link yet: select a mod and paste its link");
                let http = self.http.clone();
                self.start("Checking mod updates", move |_| {
                    Ok(Job::ModUpdatesChecked(
                        list.into_iter()
                            .map(|(f, r)| (key(&f), updates::check(&*http, &r, &f).map_err(|e| format!("{e:#}"))))
                            .collect(),
                    ))
                })?;
            }
            UPDATE => {
                ensure!(self.writable(), "Read only");
                let file = self.update_target().context("Select an ASI or DLL mod first")?;
                let latest = match self.mod_upd.latest.get(&key(&file)) {
                    Some(Ok(l)) if updates::is_newer(self.mod_upd.book.version(&file), &l.version) => l.clone(),
                    Some(Ok(_)) => bail!("Already up to date"),
                    _ => bail!("Check for updates first"),
                };
                launch::ensure_idle(&root)?;
                let (http, mut book) = (self.http.clone(), self.mod_upd.book.clone());
                self.start("Updating mod", move |_| {
                    launch::ensure_idle(&root)?;
                    let bytes = updates::download(&*http, &latest)?;
                    let done = updates::install(&root, &file, &latest, &bytes, &mut book)?;
                    updates::save(&root, &book)?;
                    Ok(Job::ModUpdated(book, key(&file), done))
                })?;
            }
            BACK => {
                ensure!(self.writable(), "Read only");
                let file = self.update_target().context("Select an ASI or DLL mod first")?;
                launch::ensure_idle(&root)?;
                let mut book = self.mod_upd.book.clone();
                self.start("Rolling back mod", move |_| {
                    launch::ensure_idle(&root)?;
                    let was = updates::roll_back(&root, &file, &mut book)?;
                    updates::save(&root, &book)?;
                    Ok(Job::ModRolledBack(book, key(&file), was))
                })?;
            }
            _ => {}
        }
        Ok(Action::None)
    }

    /// A typed character for the open link field.
    pub(super) fn mod_link_char(&mut self, c: char) -> bool {
        let Some(t) = &mut self.mod_upd.typing else {
            return false;
        };
        if !c.is_control() && t.chars().count() < 200 {
            t.push(c);
        }
        true
    }

    /// Whether the key was for the open link field.
    pub(super) fn mod_link_key(&mut self, key: u32) -> bool {
        let Some(t) = &mut self.mod_upd.typing else {
            return false;
        };
        match key {
            8 => {
                t.pop();
            }
            13 => self.commit_mod_link(),
            27 => self.mod_upd.typing = None,
            9 | 38 | 40 => {
                self.commit_mod_link();
                return false;
            }
            _ => {}
        }
        true
    }

    /// Saves the typed link for the selected mod; an empty one removes it.
    pub(super) fn commit_mod_link(&mut self) {
        let Some(text) = self.mod_upd.typing.take() else {
            return;
        };
        let Some(file) = self.update_target() else {
            return;
        };
        let k = key(&file);
        let said = if text.trim().is_empty() {
            self.mod_upd.book.mods.remove(&k);
            Ok("GitHub link removed".to_owned())
        } else {
            self.mod_upd.book.set_repo(&file, &text).map(|r| format!("Updates for this mod come from github.com/{r}"))
        };
        self.mod_upd.latest.remove(&k);
        match said.and_then(|s| updates::save(&self.root, &self.mod_upd.book).map(|_| s)) {
            Ok(s) => self.toast(s, None),
            Err(e) => self.toast(format!("{e:#}"), None),
        }
    }

    pub(super) fn mod_updates_checked(&mut self, results: Vec<(String, Result<Latest, String>)>) {
        let newer = results
            .iter()
            .filter(|(k, r)| matches!(r, Ok(l) if updates::is_newer(self.mod_upd.book.version(Path::new(k)), &l.version)))
            .count();
        let failed = results.iter().filter(|(_, r)| r.is_err()).count();
        let n = results.len();
        self.mod_upd.latest.extend(results);
        let mut msg = match newer {
            0 => format!("Checked {n} mod{}: no updates", if n == 1 { "" } else { "s" }),
            1 => "1 mod update available: select it, then Update".into(),
            k => format!("{k} mod updates available: select one, then Update"),
        };
        if failed > 0 {
            msg.push_str(&format!(" · {failed} could not be checked"));
        }
        self.toast(msg, None);
    }

    pub(super) fn mod_updated(&mut self, book: Book, k: String, done: updates::Done) {
        self.mod_upd.book = book;
        self.mod_upd.latest.remove(&k);
        self.refresh_mods();
        self.recheck();
        let kept = if done.kept.is_empty() { String::new() } else { format!(", your {} kept", done.kept.join(", ")) };
        self.toast(format!("Updated to v{} ({} files{kept}). Roll back undoes it.", done.version, done.written), None);
    }

    pub(super) fn mod_rolled_back(&mut self, book: Book, k: String, was: Option<String>) {
        self.mod_upd.book = book;
        self.mod_upd.latest.remove(&k);
        self.refresh_mods();
        self.recheck();
        self.toast(was.map_or("Rolled back to the version you had".into(), |v| format!("Rolled back to v{v}")), None);
    }
}
