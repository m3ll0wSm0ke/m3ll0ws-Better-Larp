//! m3ll0w's Better Larp: updates for the player's own mods from GitHub, in the Mods tab (owner, 2026-12-21).
//! The selected mod's card gets its GitHub link (typed or pasted with Ctrl+V), Check, Update and Roll back; the action
//! bar's Update all mods checks every ASI and DLL and installs each newer one; a mod with no link is looked for on GitHub
//! by its name (owner, 2026-12-21: "work with any further ones added and detected"). The work is
//! `larp_launcher::mods::updates`.

use super::{
    paint::{BASE, CYAN, LINE, LIST_X, SIDE_W, SUB, WHITE, fit, label},
    *,
};
use larp_launcher::{mods::updates::{self, Book, Latest}, updater::UpdateStage};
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

impl ModUpdates {
    /// How many mods have a newer version, as far as was checked.
    pub fn ready(&self) -> usize {
        self.latest.iter().filter(|(name, l)| l.as_ref().is_ok_and(|l| updates::is_newer(self.book.version(Path::new(name)), &l.version))).count()
    }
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
        if book.not_found(file) {
            return "Not found on GitHub: paste its link if it has one".into();
        }
        if let (true, Some(repo)) = (book.is_guess(file), book.repo(file)) {
            return format!("Found {repo} on GitHub: is it this mod?");
        }
        match (book.repo(file), self.mod_upd.latest.get(&key(file))) {
            (None, _) => "Check looks for it on GitHub, or paste its link".into(),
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
        self.light(p, LINK, field, 8.);
        p.border(field, if typing.is_some() { CYAN } else { LINE }, 1., 8., None);
        let (shown, color) = match (&typing, self.mod_upd.book.repo(&file)) {
            (Some(t), _) => (format!("{t}|"), WHITE),
            (None, Some(repo)) => (format!("GitHub: {repo}"), WHITE),
            (None, None) => ("Click, paste its GitHub link (Ctrl+V)".into(), SUB.alpha(0.7)),
        };
        let shown = fit(p, &shown, w - 20., 15.);
        label(p, &shown, field.x + 10., field.y + 22., 15., color);
        p.hit(LINK, Part::Button, field);
        self.ring(p, LINK, field, 14.);
        let status = self.update_status(&file);
        let status = fit(p, &status, w, 15.);
        label(p, &status, x, top + 56., 15., SUB);
        let newer = matches!(self.mod_upd.latest.get(&key(&file)), Some(Ok(l)) if updates::is_newer(self.mod_upd.book.version(&file), &l.version));
        let guess = self.mod_upd.book.is_guess(&file);
        let row = top + 68.;
        self.button(p, CHECK, Rect::new(x, row, 104., 32.), "Check", false);
        let word = if guess { "Use & update" } else { "Update" };
        self.button(p, UPDATE, Rect::new(x + 112., row, 120., 32.), word, newer || guess);
        if updates::can_roll_back(&self.root, &file) {
            self.button(p, BACK, Rect::new(x + 240., row, w - 240., 32.), "Roll back", false);
        }
    }

    /// The action bar's button for every mod.
    pub(super) fn paint_check_all(&mut self, p: &mut Painter, x: f32, top: f32) {
        self.button(p, CHECK_ALL, Rect::new(x + LIST_X + 370., top, 176., 38.), "Update all mods", false);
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
            CHECK => {
                self.commit_mod_link();
                let file = self.update_target().context("Select an ASI or DLL mod first")?;
                let (http, mut book) = (self.http.clone(), self.mod_upd.book.clone());
                self.start("Checking for an update", move |_| {
                    let r = updates::check_one(&*http, &file, &mut book, true).map_err(|e| format!("{e:#}"));
                    Ok(Job::ModUpdatesChecked(book, vec![(key(&file), r)]))
                })?;
            }
            CHECK_ALL => {
                ensure!(self.writable(), "Read only");
                self.commit_mod_link();
                let files: Vec<PathBuf> =
                    self.mod_inv.mods.iter().filter(|m| !m.is_dir && is_program(&m.path)).map(|m| m.path.clone()).collect();
                ensure!(!files.is_empty(), "No ASI or DLL mods to update");
                launch::ensure_idle(&root)?;
                let (http, mut book) = (self.http.clone(), self.mod_upd.book.clone());
                self.start_watched("Updating all mods", http, move |net| {
                    let all = files.len();
                    let say = |stage, n, name: &str| net.part(stage, name, Some((n, all)));
                    let done = updates::update_all(net, &root, &files, &mut book, &|| launch::ensure_idle(&root), &say);
                    updates::save(&root, &book)?;
                    Ok(Job::ModsAllUpdated(book, done))
                })?;
            }
            UPDATE => {
                ensure!(self.writable(), "Read only");
                let file = self.update_target().context("Select an ASI or DLL mod first")?;
                if self.mod_upd.book.is_guess(&file) {
                    // The player says the repository found by name is this mod.
                    self.mod_upd.book.confirm(&file);
                    updates::save(&root, &self.mod_upd.book)?;
                    if !matches!(self.mod_upd.latest.get(&key(&file)), Some(Ok(_))) {
                        return self.mod_update_action(CHECK);
                    }
                }
                let latest = match self.mod_upd.latest.get(&key(&file)) {
                    Some(Ok(l)) if updates::is_newer(self.mod_upd.book.version(&file), &l.version) => l.clone(),
                    Some(Ok(_)) => bail!("Already up to date"),
                    _ => bail!("Check for updates first"),
                };
                launch::ensure_idle(&root)?;
                let (http, mut book) = (self.http.clone(), self.mod_upd.book.clone());
                self.start_watched("Updating mod", http, move |net| {
                    launch::ensure_idle(&root)?;
                    let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    net.stage(UpdateStage::Downloading, &name);
                    let bytes = updates::download(net, &latest)?;
                    net.stage(UpdateStage::Applying, &name);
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

    pub(super) fn mod_updates_checked(&mut self, book: Book, results: Vec<(String, Result<Latest, String>)>) {
        self.mod_upd.book = book;
        let _ = updates::save(&self.root, &self.mod_upd.book);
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

    pub(super) fn mods_all_updated(&mut self, book: Book, done: updates::AllDone) {
        self.mod_upd.book = book;
        for (k, _) in &done.updated {
            self.mod_upd.latest.remove(&k.to_lowercase());
        }
        self.mod_upd.latest.extend(done.latest.into_iter().filter(|(k, _)| !done.updated.iter().any(|(n, _)| n.to_lowercase() == *k)));
        self.refresh_mods();
        self.recheck();
        let names = |v: Vec<String>| v.join(", ");
        let mut parts = Vec::new();
        if !done.updated.is_empty() {
            parts.push(format!("Updated {}", names(done.updated.iter().map(|(n, v)| format!("{n} to v{v}")).collect())));
        }
        if !done.current.is_empty() {
            parts.push(format!("{} up to date", done.current.len()));
        }
        if !done.to_confirm.is_empty() {
            parts.push(format!("check {}: select it, then Use & update", names(done.to_confirm.iter().map(|(n, _)| n.clone()).collect())));
        }
        if !done.not_found.is_empty() {
            parts.push(format!("not on GitHub: {}", names(done.not_found.clone())));
        }
        if !done.failed.is_empty() {
            parts.push(format!("failed: {}", names(done.failed.iter().map(|(n, e)| format!("{n} ({e})")).collect())));
        }
        self.toast(if parts.is_empty() { "No mods to update".into() } else { parts.join(" · ") }, None);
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
