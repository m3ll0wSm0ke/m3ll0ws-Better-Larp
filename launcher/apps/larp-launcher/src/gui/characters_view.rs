//! `Page::Characters`: the player's own characters, uploaded from a Blender file (`larp_launcher::characters`).
use super::chrome::{cut, page_title, say, strong, tx, veil};
use super::paint::*;
use super::*;
use larp_launcher::characters;

pub(crate) const UPLOADING: &str = "Making your character";
const ROW_H: f32 = 72.;

impl AppState {
    pub(crate) fn refresh_characters(&mut self) {
        self.characters = characters::list(&self.root);
        self.blender = characters::find_blender();
        self.character_delete_arm = None;
    }
    fn delete_armed(&self, id: &str) -> bool {
        self.character_delete_arm.as_ref().is_some_and(|(armed, until)| armed == id && Instant::now() < *until)
    }
    pub(crate) fn upload_character(&mut self, file: PathBuf) -> Result<()> {
        ensure!(self.writable(), "Close the game first");
        // Looked for again: it may have been installed while the launcher was open.
        self.blender = characters::find_blender();
        ensure!(self.blender.is_some(), "Blender 4.2 or newer was not found on this PC. Install it from blender.org, then try again");
        launch::ensure_idle(&self.root)?;
        let (root, game) = (self.root.clone(), PathBuf::from(self.cfg.meta.game_dir.trim()));
        ensure!(game.is_absolute(), "Choose your game folder first");
        self.character_report = None;
        self.start(UPLOADING, move |progress| {
            let step = |n| progress.store(n, Ordering::Relaxed);
            Ok(Job::CharacterMade(characters::upload(&root, &game, &file, &step)?))
        })
    }
    pub(crate) fn character_made(&mut self, r: characters::Report) {
        self.refresh_characters();
        self.toast(
            match &r.made {
                Some(name) => format!("{name} is ready: F2, Player, Character creator, My characters"),
                None => "This model can't be used yet. The page says what to change".into(),
            },
            None,
        );
        self.character_report = Some(r);
    }
    /// The one character friends see in multiplayer; pressed again: none.
    pub(crate) fn bring_character(&mut self, at: usize) -> Result<()> {
        let Some(c) = self.characters.get(at).cloned() else { return Ok(()) };
        ensure!(c.can_travel(&self.root), "Friends can't get this one: upload its Blender file again");
        self.load_session_fields();
        let p = &mut self.multi.prefs;
        p.character = if p.character == c.id { String::new() } else { c.id };
        self.save_session_prefs();
        Ok(())
    }
    pub(crate) fn delete_character(&mut self, at: usize) -> Result<()> {
        ensure!(self.writable(), "Close the game first");
        launch::ensure_idle(&self.root)?;
        let Some(c) = self.characters.get(at).cloned() else { return Ok(()) };
        if !self.delete_armed(&c.id) {
            self.character_delete_arm = Some((c.id, Instant::now() + Duration::from_secs(4)));
            return Ok(());
        }
        let done = characters::delete(&self.root, &c.id);
        self.refresh_characters();
        self.focus = CHAR_UPLOAD;
        self.load_session_fields();
        if self.multi.prefs.character == c.id {
            self.multi.prefs.character.clear();
            self.save_session_prefs();
        }
        done?;
        self.toast(format!("{} deleted", c.name), None);
        Ok(())
    }

    pub(super) fn characters_view(&mut self, p: &mut Painter, x: f32, y: f32) {
        page_title(p, x, y, "Characters", "Bring in a model you made in Blender and play as it, alone or with friends.");
        // The launcher's two glass panes (as Benchmark and Mods): the list on the left, what works on the right.
        let left = Rect::new(x + 48., y + 180., 700., 532.);
        self.pane(p, 0, left, 26., 0.55, None);
        let step = self.task.as_ref().filter(|t| t.label == UPLOADING).map(|t| t.progress.load(Ordering::Relaxed));
        let can = step.is_none();
        let count = if self.characters.is_empty() { String::new() } else { format!("  {} of {}", self.characters.len(), characters::MOST) };
        strong(p, "Your characters", left.x + 24., left.y + 40., 21., WHITE);
        if !count.is_empty() {
            let w = p.measure("Your characters", tx(21., true), false);
            say(p, &count, left.x + 24. + w, left.y + 40., 15.5, SUB);
        }
        self.button(p, CHAR_UPLOAD, Rect::new(left.right() - 264., left.y + 16., 240., 44.), if step.is_some() { "Working…" } else { "+ Upload a Blender file" }, can);
        let hint = match step {
            Some(0 | 1) => "Reading the model, up to two minutes",
            Some(2) => "Making the game's files",
            Some(_) => "Saving",
            None if self.blender.is_none() => "Needs Blender 4.2 or newer, free from blender.org",
            None => "Or drop a .blend file here. Always a new character",
        };
        let hint = cut(p, hint, left.w - 48., tx(15.5, false));
        say(p, &hint, left.x + 24., left.y + 84., 15.5, if self.blender.is_none() { AMBER } else { SUB });

        let list = Rect::new(left.x + 12., left.y + 104., left.w - 34., left.h - 116.);
        if self.characters.is_empty() {
            strong(p, "No characters yet", list.x + 12., list.y + 34., 19., WHITE);
            say(p, "The Blender file stays on this PC. Friends get the model only if you choose it.", list.x + 12., list.y + 62., 15.5, SUB);
        }
        self.scroll_max = (self.characters.len() as f32 * ROW_H - list.h).max(0.);
        if std::mem::take(&mut self.reveal) && (CHAR_DELETE..CHAR_DELETE + characters::MOST as u32).contains(&self.focus) {
            let top = (self.focus - CHAR_DELETE) as f32 * ROW_H;
            self.scroll = self.scroll.clamp((top + ROW_H - list.h).max(0.), top);
        }
        self.scroll = self.scroll.clamp(0., self.scroll_max);
        self.load_session_fields();
        p.push_clip(list);
        for (i, c) in self.characters.clone().iter().enumerate() {
            let r = Rect::new(list.x, list.y + i as f32 * ROW_H - self.scroll, list.w, ROW_H - 8.);
            if r.bottom() < list.y || r.y > list.bottom() {
                continue;
            }
            p.rect(r, veil(0.08), 17.);
            let name = cut(p, &c.name, r.w - 330., tx(19., true));
            strong(p, &name, r.x + 20., r.y + 28., 19., WHITE);
            let about = if c.whole { {
                let what = if c.from.is_empty() { "Ready to play".into() } else { format!("From {}", c.from) };
                format!("{what}, {:.0} MB", c.bytes as f64 / 1048576.)
            } } else { "Files are missing: delete it and upload it again".into() };
            say(p, &about, r.x + 20., r.y + 51., 15., if c.whole { SUB } else { AMBER });
            if c.can_travel(&self.root) {
                let on = self.multi.prefs.character == c.id;
                self.button(p, CHAR_BRING + i as u32, Rect::new(r.right() - 288., r.y + 14., 148., 36.), if on { "Friends see it" } else { "Show friends" }, on);
            }
            let armed = self.delete_armed(&c.id);
            self.button(p, CHAR_DELETE + i as u32, Rect::new(r.right() - 132., r.y + 14., 116., 36.), if armed { "Press again" } else { "Delete" }, armed);
        }
        p.pop_clip();
        if self.scroll_max > 0. {
            // There is more below (or above): the same thin bar as the Mods list.
            let bar = (list.h * list.h / (list.h + self.scroll_max)).max(24.);
            let at = (list.h - bar) * (self.scroll / self.scroll_max).clamp(0., 1.);
            p.rect(Rect::new(list.right() + 8., list.y + at, 4., bar), LINE, 2.);
        }

        let right = Rect::new(x + 768., y + 180., 464., 532.);
        self.pane(p, 0, right, 26., 0.55, None);
        let (l, w) = (right.x + 28., right.w - 56.);
        let mut at = right.y + 44.;
        let mut para = |p: &mut Painter, s: &str, c: Rgba| {
            let lines = wrapped(p, s, w);
            for line in lines {
                if at < right.bottom() - 16. {
                    say(p, &line, l, at, 15.5, c);
                }
                at += 21.;
            }
            at += 9.;
        };
        match self.character_report.clone() {
            Some(r) => {
                let title = if r.made.is_some() { "Your character is ready" } else { "This model needs a change" };
                strong(p, title, l, right.y + 44., 22., WHITE);
                para(p, "", SUB);
                para(p, &r.file, SUB);
                if r.made.is_some() {
                    para(p, "Start the game, press F2, open Player, Character creator, My characters, and switch it on.", WHITE);
                }
                for s in &r.problems {
                    para(p, s, AMBER);
                }
                for s in &r.notes {
                    para(p, s, SUB);
                }
            }
            None => {
                strong(p, "What works", l, right.y + 44., 22., WHITE);
                para(p, "", SUB);
                for s in [
                    "A person with a skeleton: Mixamo, Rigify, Unreal or the game's own bone names.",
                    "Standing upright, facing you in front view, 1.5 to 2.2 m tall.",
                    "Up to 65,535 triangles in each object, 200,000 in all, and a file of up to 200 MB.",
                    "Up to 21 colours, chosen for your model: one plain colour per triangle. Pack the pictures: File, External Data, Pack Resources.",
                ] {
                    para(p, s, WHITE);
                }
                para(p, "Scripts in the file are never run, and only the shape, bones and colours are taken out of it.", SUB);
            }
        }
    }
}
fn wrapped(p: &mut Painter, s: &str, w: f32) -> Vec<String> {
    let mut out = vec![String::new()];
    for word in s.split_whitespace() {
        let last = out.last_mut().expect("one line");
        let next = if last.is_empty() { word.to_owned() } else { format!("{last} {word}") };
        if !last.is_empty() && p.measure(&next, tx(15.5, false), false) > w {
            out.push(word.to_owned());
        } else {
            *last = next;
        }
    }
    let last = out.len() - 1;
    out[last] = cut(p, &out[last].clone(), w, tx(15.5, false));
    out
}
