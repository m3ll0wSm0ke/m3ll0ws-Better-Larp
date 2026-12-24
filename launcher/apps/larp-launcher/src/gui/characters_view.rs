//! `Page::Characters`: the player's own characters, uploaded from a Blender file (`larp_launcher::characters`).
use super::chrome::{cut, page_title, say, strong, tx, veil};
use super::paint::*;
use super::*;
use larp_launcher::{characters, charfile::{self, Model}};
use std::sync::mpsc;

pub(crate) const UPLOADING: &str = "Making your character";
const ROW_H: f32 = 72.;
/// The spring a shown character comes in with.
const FIGURE_IN: u32 = 906;
/// How fast a shown character turns: once around in about eleven seconds.
const TURNS: f64 = std::f64::consts::TAU / 11.;
/// A little from the side, where it starts (and stays, when nothing is to move).
const STARTS: f64 = -0.45;

/// The character that is looked at. Its file is read on a thread of its own.
pub(crate) struct Figure {
    id: String,
    name: String,
    state: Look,
    turn: f64,
    last: f64,
}
enum Look {
    Reading(mpsc::Receiver<Result<Model>>),
    Ready(Arc<Model>),
    Failed(String),
}
/// What the window draws of it in this frame.
pub(crate) struct Shown {
    pub model: Arc<Model>,
    /// px: left, top, right, bottom.
    pub rect: [f32; 4],
    pub turn: f32,
    /// 0 to 1, as it comes in.
    pub shown: f32,
    /// Its panel is painted with the words (no glass on this card), so it is drawn after them.
    pub over: bool,
}

impl AppState {
    pub(crate) fn refresh_characters(&mut self) {
        self.characters = characters::list(&self.root);
        self.blender = characters::find_blender();
        self.character_delete_arm = None;
        if self.figure.as_ref().is_some_and(|f| !self.characters.iter().any(|c| c.id == f.id)) {
            self.figure = None;
        }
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
        (self.character_report, self.figure) = (None, None);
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
        (self.character_report, self.figure) = (Some(r), None);
    }
    /// Shows a character from all sides in place of "What works"; its name pressed again: back to the words.
    pub(crate) fn show_character(&mut self, at: usize) {
        let Some(c) = self.characters.get(at).cloned() else { return };
        self.springs.remove(&FIGURE_IN);
        if self.figure.take().is_some_and(|f| f.id == c.id) {
            return;
        }
        let file = characters::travel_file(&self.root, &c.id);
        let game = PathBuf::from(self.cfg.meta.game_dir.trim());
        let state = if !file.is_file() {
            Look::Failed("There is no preview of this one: it was made by an older version. Upload its Blender file again to see it here.".into())
        } else if !self.on_card && !cfg!(test) {
            Look::Failed("The preview needs a graphics card, and the launcher runs without one right now.".into())
        } else {
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let read = || -> Result<Model> { charfile::parse(&fs::read(&file)?)?.model(&game) };
                let _ = tx.send(read());
            });
            Look::Reading(rx)
        };
        self.figure = Some(Figure { id: c.id, name: c.name, state, turn: STARTS, last: self.now() });
    }
    #[cfg(test)]
    pub(crate) fn test_game(&mut self, game: &Path) {
        self.cfg.meta.game_dir = game.to_string_lossy().into_owned();
    }
    #[cfg(test)]
    pub(crate) fn test_characters(&mut self) {
        self.goto(Page::Characters);
    }
    #[cfg(test)]
    pub(crate) fn test_plain(&mut self, plain: bool) {
        self.plain_windows = plain;
    }
    fn figure_turns(&self) -> bool {
        self.in_front && !self.reduced()
    }
    /// How long the window may wait for its next frame because of the character, in ms (none: nothing moves). It turns
    /// about 60 times a second, also on a faster screen: more is not seen and only keeps the card busy.
    pub(crate) fn figure_wait(&self) -> Option<u32> {
        let f = self.figure.as_ref()?;
        match f.state {
            Look::Reading(_) => Some(50),
            Look::Ready(_) if self.figure_turns() => Some((16. - (self.now() - f.last) * 1000.).clamp(0., 16.) as u32),
            _ => None,
        }
    }
    /// The right pane while a character is looked at.
    fn figure_view(&mut self, p: &mut Painter, right: Rect) {
        let Some(mut f) = self.figure.take() else { return };
        if let Look::Reading(rx) = &f.state {
            match rx.try_recv() {
                Ok(Ok(model)) => (f.state, f.last) = (Look::Ready(Arc::new(model)), self.now()),
                Ok(Err(e)) => {
                    self.log(&format!("Character preview: {e:#}"));
                    f.state = Look::Failed(format!("The preview could not be made: {e}. Check the game folder in Settings."));
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(_) => f.state = Look::Failed("The preview could not be made.".into()),
            }
        }
        let (l, w) = (right.x + 28., right.w - 56.);
        let title = cut(p, &f.name, w, tx(22., true));
        strong(p, &title, l, right.y + 44., 22., WHITE);
        match &f.state {
            Look::Reading(_) => {
                say(p, "Loading…", l, right.y + 74., 15.5, SUB);
            }
            Look::Ready(model) => {
                let now = self.now();
                if self.figure_turns() {
                    // (After a pause it goes on from where it was.)
                    f.turn = (f.turn + (now - f.last).clamp(0., 0.1) * TURNS) % std::f64::consts::TAU;
                }
                f.last = now;
                let shown = self.spring(FIGURE_IN, 0., 1., SPRING_GENTLE).clamp(0., 1.);
                let r = p.px(Rect::new(right.x + 16., right.y + 62., right.w - 32., right.h - 110.));
                let over = self.level() == super::scenery::Level::Solid;
                self.figure_shown = Some(Shown { model: model.clone(), rect: [r.x, r.y, r.right(), r.bottom()], turn: f.turn as f32, shown, over });
                p.text_center("Press the name again to go back", right.x + right.w * 0.5, right.bottom() - 20., tx(15., false), SUB);
            }
            Look::Failed(why) => {
                for (i, line) in wrapped(p, why, w).iter().enumerate() {
                    say(p, line, l, right.y + 76. + 21. * i as f32, 15.5, AMBER);
                }
            }
        }
        self.figure = Some(f);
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
        let row = [CHAR_SHOW, CHAR_BRING, CHAR_DELETE].into_iter().find_map(|b| self.focus.checked_sub(b).filter(|i| *i < characters::MOST as u32));
        if std::mem::take(&mut self.reveal) && let Some(row) = row {
            let top = row as f32 * ROW_H;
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
            let looked_at = self.figure.as_ref().is_some_and(|f| f.id == c.id);
            p.rect(r, veil(if looked_at { 0.2 } else { 0.08 }), 17.);
            // The whole row up to its buttons is the name's.
            let id = CHAR_SHOW + i as u32;
            self.light(p, id, r, 17.);
            p.hit(id, Part::Button, Rect::new(r.x, r.y, r.w - 300., r.h));
            self.ring(p, id, r, 17.);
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
        if self.figure.is_some() {
            return self.figure_view(p, right);
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::smoke::{click, fixture, frame};

    fn page(root: &Path) -> Result<AppState> {
        let mut a = fixture(root, None, root.join("art"))?;
        let list = root.join("bin/mods/MangoMenu/uploaded");
        fs::create_dir_all(&list)?;
        fs::create_dir_all(root.join("characters"))?;
        for (i, name) in ["Ann", "Ben", "Old one"].iter().enumerate() {
            fs::write(list.join(format!("0a0b0c0{i}.ini")), format!("name={name}\npieces=1\n"))?;
            if i < 2 {
                fs::write(root.join("characters").join(format!("0a0b0c0{i}.vchar")), b"not one")?;
            }
        }
        a.goto(Page::Characters);
        frame(&mut a)?;
        Ok(a)
    }
    fn looked_at(a: &AppState) -> Option<&str> {
        a.figure.as_ref().map(|f| f.name.as_str())
    }

    #[test]
    fn a_name_shows_its_character_and_pressed_again_what_works() -> Result<()> {
        let d = tempfile::tempdir()?;
        let mut a = page(d.path())?;
        assert!(looked_at(&a).is_none() && a.figure_shown.is_none());
        click(&mut a, CHAR_SHOW)?;
        assert_eq!(looked_at(&a), Some("Ann"));
        frame(&mut a)?;
        // Another name: that one instead. Its own again: the words.
        click(&mut a, CHAR_SHOW + 1)?;
        assert_eq!(looked_at(&a), Some("Ben"));
        frame(&mut a)?;
        click(&mut a, CHAR_SHOW + 1)?;
        assert!(looked_at(&a).is_none());
        frame(&mut a)?;
        assert!(a.figure_shown.is_none());

        // The model, once read: in its panel, still when nothing is to move, and gone with the page.
        click(&mut a, CHAR_SHOW)?;
        let model = Arc::new(Model { points: vec![], tris: vec![], foot: -1., top: 1., around: 0.6 });
        a.figure.as_mut().unwrap().state = Look::Ready(model.clone());
        for _ in 0..2 {
            frame(&mut a)?;
            let s = a.figure_shown.as_ref().context("shown")?;
            assert!(s.turn == STARTS as f32 && s.rect[0] >= 768. && s.rect[2] <= 1232. && s.rect[1] >= 180. && s.rect[3] <= 712., "{:?}", s.rect);
            assert!(!a.animate && a.figure_wait().is_none());
        }
        // It turns only while the launcher is in front.
        (a.smoke, a.os_reduce) = (false, false);
        a.figure.as_mut().unwrap().last -= 0.05;
        frame(&mut a)?;
        let turned = a.figure_shown.as_ref().unwrap().turn;
        assert!(turned > STARTS as f32 && a.figure_wait().is_some_and(|ms| ms <= 16) && a.tick());
        a.in_front = false;
        a.figure.as_mut().unwrap().last -= 9.;
        frame(&mut a)?;
        assert_eq!(a.figure_shown.as_ref().unwrap().turn, turned);
        assert!(a.figure_wait().is_none());
        a.goto(Page::Home);
        frame(&mut a)?;
        assert!(a.figure.is_none() && a.figure_shown.is_none());
        assert_eq!(Arc::strong_count(&model), 1, "nothing keeps the model");
        Ok(())
    }
    #[test]
    fn what_cannot_be_shown_says_why() -> Result<()> {
        let d = tempfile::tempdir()?;
        let mut a = page(d.path())?;
        let why = |a: &AppState| match &a.figure.as_ref().unwrap().state {
            Look::Failed(why) => Some(why.clone()),
            _ => None,
        };
        a.show_character(2);
        assert!(why(&a).context("no file")?.contains("Upload its Blender file again"));
        frame(&mut a)?;
        a.show_character(0);
        let until = Instant::now() + Duration::from_secs(10);
        while why(&a).is_none() && Instant::now() < until {
            frame(&mut a)?;
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(why(&a).context("a broken file")?.contains("could not be made"));
        // Deleted while it is looked at: back to the words.
        a.show_character(1);
        a.characters.clear();
        fs::remove_file(d.path().join("bin/mods/MangoMenu/uploaded/0a0b0c01.ini"))?;
        a.refresh_characters();
        assert!(a.figure.is_none());
        Ok(())
    }
}
