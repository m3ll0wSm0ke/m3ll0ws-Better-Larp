use super::*;
use image::{
    DynamicImage,
    imageops::{self, FilterType},
};
use super::chrome::{cut, icon, page_title, say, strong, tx, veil};

pub(super) const WHITE: Rgba = Rgba::hex(0xfffaff);
pub(super) const SUB: Rgba = Rgba::hex(0xc9c6dc);
pub(super) const CYAN: Rgba = Rgba::hex(0x67f4ed);
pub(super) const GREEN: Rgba = Rgba::hex(0x6ee7b7);
pub(super) const PINK: Rgba = Rgba::hex(0xff94b8);
pub(super) const AMBER: Rgba = Rgba::hex(0xffc573);
pub(super) const BASE: Rgba = Rgba::hex(0x100e20);
pub(super) const PANEL: Rgba = Rgba::hex(0x201c33);
pub(super) const LINE: Rgba = Rgba::hex(0x4a415f);
pub(super) const DARK: Rgba = Rgba::hex(0x14090c);
pub(super) const ALERT: Rgba = Rgba::hex(0x482239);
pub(super) const GRAD: [Rgba; 3] = [
    Rgba::hex(0xffc573),
    Rgba::hex(0xff9184),
    Rgba::hex(0xff75b6),
];
/// The two columns of Mods and Achievements, inside their panels.
pub(super) const LIST_X: f32 = 62.;
pub(super) const LIST_W: f32 = 744.;
pub(super) const SIDE_X: f32 = 850.;
pub(super) const SIDE_W: f32 = 368.;

pub(super) fn ty(size: f32) -> TypeToken {
    let size = size.max(16.5);
    TypeToken {
        size,
        line: size * 1.43,
        semibold: true,
    }
}
pub(super) fn label(p: &mut Painter, s: &str, x: f32, y: f32, size: f32, c: Rgba) {
    p.text(s, x, y, ty(size), c, false);
}
pub(super) fn fit(p: &mut Painter, s: &str, w: f32, size: f32) -> String {
    if s.contains(":\\") {
        return fit_path(p, s, w, size);
    }
    let mut t = s.chars().take(150).collect::<String>();
    if p.measure(&t, ty(size), false) > w {
        while p.measure(&t, ty(size), false) > w - 22. && !t.is_empty() {
            t.pop();
        }
        t.push('…');
        CUT.with(|c| {
            let mut c = c.borrow_mut();
            if c.len() < 200 && !c.iter().any(|x| x == s) {
                c.push(s.to_owned());
            }
        });
    }
    t
}

/// A path that does not fit keeps its start and its end (the folder people recognise), cut in the middle.
fn fit_path(p: &mut Painter, s: &str, w: f32, size: f32) -> String {
    if p.measure(s, ty(size), false) <= w {
        return s.to_owned();
    }
    let chars: Vec<char> = s.chars().collect();
    let (mut head, mut tail) = (chars.len() / 3, chars.len() - chars.len() / 3);
    loop {
        let t: String = chars[..head].iter().chain(['…'].iter()).chain(chars[tail..].iter()).collect();
        if p.measure(&t, ty(size), false) <= w || head == 0 || tail >= chars.len() {
            return t;
        }
        if head * 2 > chars.len() - tail { head -= 1 } else { tail += 1 }
    }
}

thread_local! {
    /// Every text `fit` had to cut short, for the smoke run's report (owner 2026-12-20: no cut-off text).
    pub(super) static CUT: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}
/// A plain card: see-through, over the darkened picture or in a panel. Real glass is `AppState::pane`, which the
/// window draws under the interface from the picture's own blurred copies: never a blur of the window itself, which
/// once sent every frame to the CPU renderer (`NoScratch`) and made the launcher lag (owner, 2026-12-20).
pub(super) fn boxy(p: &mut Painter, r: Rect, c: Rgba) {
    let alert = c == ALERT;
    p.rect(r, if alert { ALERT.alpha(0.85) } else { veil(0.085) }, 16.);
    p.border(r, if alert { PINK.alpha(0.4) } else { veil(0.12) }, 1., 16., None);
}

pub(super) fn load_artwork(
    root: &Path,
    game: Option<&Path>,
    state_art: &Path,
    stem: &str,
) -> Option<DynamicImage> {
    let dirs = core::art::search_dirs(root, game.and_then(|g| g.parent()), Some(state_art));
    core::art::load_custom_image(&dirs, stem)
}
fn version_place(entry: &versions::Entry) -> &'static str {
    match (entry.current, entry.stored.is_some(), entry.online.is_some()) {
        (true, ..) => "Installed now",
        (_, true, _) => "Kept on this PC, works offline",
        (_, _, true) if entry.installable() => "Download to use",
        _ => "No verified package",
    }
}
/// The dusk drawn when there is no artwork, and small as the very first picture.
pub(super) fn drawn_dusk(w: u32, h: u32) -> DynamicImage {
    let dusk = larp_ui::backdrop::dusk(w, h);
    DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, h, dusk.rgba).expect("as large as asked for"))
}
/// Darkens the picture on the left, behind the title, and at the bottom, behind the presets.
/// `art` is a real picture: it stays visible down to the window's edge.
fn shade(img: &mut image::RgbaImage, s: f32, x: f32, y: f32, left: f32, floor: f32, art: bool) {
    let (from, over, rest) = if art { (430., 170., 0.3) } else { (310., 237., 0.) };
    for (u, v, p) in img.enumerate_pixels_mut() {
        let a = ((u as f32 / s - x - left) / 530.).clamp(0., 1.);
        let b = ((v as f32 / s - y - from) / over).clamp(0., 1.);
        let f = (floor + (1. - floor) * a) * (1. - (1. - rest) * b * b * (3. - 2. * b));
        for (c, k) in p.0[..3].iter_mut().zip([16., 14., 32.]) {
            *c = (k + (*c as f32 - k) * f) as u8
        }
        p.0[3] = 255;
    }
}
fn readable_mib(mib: usize) -> String {
    format!("{:.0} GB", mib as f64 / 1024.)
}
/// A mod as people know it: without its ending.
fn mod_name(file: &str) -> &str {
    file.rsplit_once('.').map_or(file, |(n, _)| n)
}

impl AppState {
    /// The ready picture for a window without a card's help (and the tests): one image, darkened for this screen.
    fn background(&mut self, w: u32, h: u32, s: f32, x: f32, y: f32) {
        let home = self.page == Page::Home;
        let cheap = self.live_resize;
        if (self.backdrop.width, self.backdrop.height) == (w, h) && self.home_bg == home && (self.resampled || cheap) {
            return;
        }
        self.resampled = !cheap;
        self.home_bg = home;
        let filter = if cheap { FilterType::Nearest } else { FilterType::Triangle };
        let (root, game, art_dir) = (self.root.clone(), self.game.clone(), self.art.clone());
        let hero = self.sources.get_or_insert_with(|| load_artwork(&root, game.as_deref(), &art_dir, "launcher_hero"));
        self.custom_art = hero.is_some();
        let mut img = if let Some(hero) = hero {
            let mut out = image::RgbaImage::from_pixel(w, h, image::Rgba([16, 14, 32, 255]));
            // Fill the window and keep the proportions; what does not fit is cut evenly at the sides.
            let fill = (w as f32 / hero.width() as f32).max(h as f32 / hero.height() as f32);
            let width = (hero.width() as f32 * fill).round().max(1.) as u32;
            let height = (hero.height() as f32 * fill).round().max(1.) as u32;
            let resized = hero.resize_exact(width, height, filter);
            imageops::overlay(&mut out, &resized, (w as i64 - width as i64) / 2, 0);
            out
        } else {
            drawn_dusk(w, h).to_rgba8()
        };
        if home {
            shade(&mut img, s, x, y, -260., 0.22, true);
        } else {
            img.pixels_mut().for_each(|p| {
                for (c, k) in p.0[..3].iter_mut().zip([16., 14., 32.]) {
                    *c = (k + (*c as f32 - k) * 0.3) as u8
                }
            });
        }
        self.backdrop = Image { width: w, height: h, rgba: img.into_raw() };
    }
    pub(super) fn reduced(&self) -> bool {
        self.cfg.ui.reduce_motion || self.os_reduce || self.smoke
    }
    pub(super) fn spring(&mut self, id: u32, start: f32, target: f32, token: SpringToken) -> f32 {
        let now = self.now();
        let reduced = self.reduced();
        let sp = self
            .springs
            .entry(id)
            .or_insert_with(|| Spring::at_rest(start as f64, token, now));
        if reduced {
            *sp = Spring::at_rest(target as f64, token, now)
        }
        if sp.target != target as f64 {
            sp.retarget(target as f64, now)
        }
        self.animate |= !sp.is_settled(now);
        sp.sample(now, None) as f32
    }
    /// The glass behind the two columns of Mods and Achievements.
    pub(super) fn two_panes(&mut self, p: &mut Painter, x: f32, y: f32) {
        self.pane(p, 0, Rect::new(x + 48., y + 82., 772., 634.), 24., 0.55, None);
        self.pane(p, 0, Rect::new(x + 836., y + 82., 396., 634.), 24., 0.55, None);
    }
    /// An ordinary button on a page or a card. `active` is the one of its kind that is on or recommended.
    pub(super) fn button(&mut self, p: &mut Painter, id: u32, r: Rect, s: &str, active: bool) {
        if matches!(id, PLAY | NEXT) {
            return self.main_button(p, id, r, s, false);
        }
        let radius = (r.h * 0.5).min(24.);
        p.rect(r, if active { CYAN.alpha(0.3) } else { veil(0.11) }, radius);
        self.light(p, id, r, radius);
        p.border(r, if active { CYAN.alpha(0.75) } else { veil(0.2) }, 1., radius, None);
        let size = if r.h >= 48. { 16.5 } else { 15.5 };
        let t = cut(p, s, r.w - 14., tx(size, true));
        let c = if id == 0 { WHITE.alpha(0.55) } else { WHITE };
        p.text_center(&t, r.x + r.w * 0.5, r.y + r.h * 0.5 + size * 0.36, tx(size, true), c);
        if id != 0 {
            p.hit(id, Part::Button, r);
            self.ring(p, id, r, radius);
        }
    }
    pub(super) fn toggle(&mut self, p: &mut Painter, id: u32, x: f32, y: f32, on: bool) {
        let t = if on { 1. } else { 0. };
        let f = self.spring(1000 + id, t, t, SPRING_TOGGLE).clamp(-0.1, 1.1);
        // The knob stretches a little on its way.
        let stretch = 8. * (1. - (2. * f - 1.).abs()).max(0.);
        p.rect(Rect::new(x, y, 54., 30.), if on { CYAN } else { veil(0.24) }, 15.);
        let left = x + 3. + f * 24. - stretch * 0.5;
        p.rect(Rect::new(left, y + 3., 24. + stretch, 24.), if on { Rgba::hex(0x17342f) } else { WHITE }, 12.);
    }
    fn multiplayer_view(&mut self, p: &mut Painter, x: f32, y: f32) {
        use super::multiplayer::*;
        page_title(p, x, y, "Multiplayer", "Play the story's world with friends. One hosts, the others join with a code.");
        if !core::multiplayer::installed(&self.root) {
            let r = Rect::new(x + 48., y + 172., 1184., 96.);
            boxy(p, r, PANEL.with_alpha(235));
            label(p, "Multiplayer is not part of this copy yet", r.x + 24., r.y + 40., 19., WHITE);
            let why = "The multiplayer folder with vimp.exe is missing next to the launcher.";
            label(p, why, r.x + 24., r.y + 70., 15., SUB);
            return;
        }
        let left = Rect::new(x + 48., y + 180., 580., 472.);
        let right = Rect::new(x + 652., y + 180., 580., 472.);
        self.pane(p, 0, left, 26., 0.55, None);
        self.pane(p, 0, right, 26., 0.55, None);
        let bottom = |r: Rect, x: f32, w: f32| Rect::new(r.x + x, r.bottom() - 76., w, 52.);
        if let Some(offer) = self.multi.offer.as_ref().map(|o| o.visit.shared.clone()) {
            label(p, "Your friend plays with mods", left.x + 24., left.y + 40., 21., WHITE);
            let mut names: Vec<&str> = offer.mods.iter().map(|m| mod_name(m)).collect();
            let more = names.len().saturating_sub(12);
            names.truncate(12);
            let mut list = names.join(", ");
            if more > 0 {
                list += &format!(" and {more} more");
            }
            p.wrap(&list, left.x + 24., left.y + 80., 532., ty(17.), WHITE);
            let size = match offer.missing {
                0 => "They are on this PC already, from an earlier game.".to_string(),
                b => {
                    let rest = if b < offer.size { " You have the rest already." } else { "" };
                    format!("{:.1} MB to download.{rest}", (b as f64 / 1048576.).max(0.1))
                }
            };
            label(p, &size, left.x + 24., left.y + 176., 16., SUB);
            let what = "They are kept on this PC: next time you join without a question or a download. Your own mods are set aside and come back when you close the game.";
            p.wrap(what, left.x + 24., left.y + 206., 532., ty(15.), SUB);
            let care = "Mods are programs that run on your PC. Go on only if you trust this friend.";
            p.wrap(care, left.x + 24., left.y + 290., 532., ty(15.), AMBER);
            self.button(p, ACCEPT, bottom(left, 24., 336.), "Get the mods and join", true);
            self.button(p, DECLINE, bottom(left, 376., 180.), "Cancel", false);
        } else if let Some(people) = self.multi.people.as_ref().map(|f| self.strangers(f)) {
            label(p, "Players here have their own characters", left.x + 24., left.y + 40., 21., WHITE);
            for (i, t) in people.iter().take(6).enumerate() {
                let line = format!("{} from {}, {:.1} MB", t.name, t.player, (t.size as f64 / 1048576.).max(0.1));
                let line = fit(p, &line, 532., 17.);
                label(p, &line, left.x + 24., left.y + 80. + i as f32 * 26., 17., WHITE);
            }
            let all = people.iter().map(|t| t.size).sum::<u64>() as f64 / 1048576.;
            let more = if people.len() > 6 { format!("And {} more. ", people.len() - 6) } else { String::new() };
            label(p, &format!("{more}{:.1} MB to download in all.", all.max(0.1)), left.x + 24., left.y + 246., 16., SUB);
            let what = "They are 3D models, not programs, and are checked before the game gets them. Models can look like anything: get them only if you trust these players. Without them you play just the same and see these players in ordinary clothes.";
            p.wrap(what, left.x + 24., left.y + 276., 532., ty(15.), SUB);
            self.button(p, SKIP, bottom(left, 24., 300.), "No, just play", true);
            self.button(p, TAKE, bottom(left, 340., 216.), "Get them and play", false);
        } else {
            self.join_fields(p, left);
        }
        label(p, "Host a game", right.x + 24., right.y + 40., 21., WHITE);
        self.host_panel(p, right);
        // Under the panes: the switch sits where a pane's own would, 122 above its bottom.
        let under = Rect::new(left.x, left.bottom() + 14. + 122. - left.h, left.w, left.h);
        let on = self.multi.links;
        self.switch_row(p, OPENS, under, "Open invite links (better-larp://) with this launcher", on);
        let under = Rect::new(right.x, under.y, right.w, under.h);
        match self.multi.host.as_ref().map(|h| h.fresh) {
            None => {
                let on = !self.multi.prefs.new_off;
                self.switch_row(p, FRESH, under, "New multiplayer for this game", on);
            }
            Some(on) => {
                let said = if on { "New multiplayer is on in this game" } else { "New multiplayer is off in this game" };
                label(p, said, right.x + 24., under.bottom() - 101., 15., SUB);
            }
        }
    }
    fn join_fields(&mut self, p: &mut Painter, left: Rect) {
        use super::multiplayer::*;
        label(p, "Join a friend", left.x + 24., left.y + 40., 21., WHITE);
        let fields = [
            ("Your player name", "The name friends see"),
            ("Join code", "Paste what your friend sent you"),
            ("Password", "Filled in by the join code"),
        ];
        for (i, (title, hint)) in fields.into_iter().enumerate() {
            let id = FIELD + i as u32;
            let top = left.y + 64. + i as f32 * 88.;
            label(p, title, left.x + 24., top + 18., 15., SUB);
            let field = Rect::new(left.x + 24., top + 28., 532., 46.);
            let typing = self.multi.typing == Some(i);
            p.rect(field, BASE, 8.);
            self.light(p, id, field, 8.);
            p.border(field, if typing { CYAN } else { LINE }, 1., 8., None);
            let value = self.multi.shown(i);
            let chosen = typing && self.multi.all && !value.is_empty();
            let (shown, color) = if typing {
                (format!("{value}|"), WHITE)
            } else if value.is_empty() {
                (hint.to_string(), SUB.alpha(0.6))
            } else {
                (value, WHITE)
            };
            let shown = fit(p, &shown, 506., 17.);
            if chosen {
                // Ctrl+A: the chosen text, in the field's own cyan.
                let w = p.measure(shown.trim_end_matches('|'), ty(17.), false);
                p.rect(Rect::new(field.x + 11., field.y + 10., w + 6., 26.), CYAN.alpha(0.32), 4.);
            }
            label(p, &shown, field.x + 14., field.y + 30., 17., color);
            p.hit(id, Part::Button, field);
            self.ring(p, id, field, 14.);
        }
        let see = !self.multi.prefs.others_off;
        self.switch_row(p, SEE, left, "See other players' own characters (you are asked first)", see);
        let join = Rect::new(left.x + 24., left.bottom() - 76., 532., 52.);
        match self.multi.joining() {
            Some(doing) => {
                self.button(p, JOIN, join, &doing, false);
                self.join_bar(p, join);
            }
            None => self.button(p, JOIN, join, "Join game", !self.multi.hosting()),
        }
    }
    /// The load bar inside the button that is getting a game ready.
    fn join_bar(&mut self, p: &mut Painter, button: Rect) {
        let Some(share) = self.multi.join_share() else { return };
        let bar = Rect::new(button.x + 26., button.bottom() - 10., button.w - 52., 4.);
        self.load_bar(p, bar, share, CYAN);
    }
    /// A load bar: filled so far, or a piece that moves when that is not known.
    pub(super) fn load_bar(&mut self, p: &mut Painter, bar: Rect, share: Option<f32>, ink: Rgba) {
        let round = bar.h * 0.5;
        p.rect(bar, WHITE.alpha(0.16), round);
        let on = match share {
            Some(f) => Rect::new(bar.x, bar.y, (bar.w * f).max(bar.h), bar.h),
            None => {
                let phase = if self.reduced() {
                    0.35
                } else {
                    self.animate = true;
                    (self.now() * 0.6).fract() as f32
                };
                let w = bar.w * 0.25;
                Rect::new(bar.x + (bar.w - w) * phase, bar.y, w, bar.h)
            }
        };
        p.rect(on, ink, round);
    }
    /// A switch with its words, above a pane's bottom buttons.
    fn switch_row(&mut self, p: &mut Painter, id: u32, pane: Rect, words: &str, on: bool) {
        let row = Rect::new(pane.x + 24., pane.bottom() - 122., 532., 32.);
        self.light(p, id, row.inset(-8., -4.), 14.);
        self.toggle(p, id, row.x, row.y, on);
        label(p, words, row.x + 66., row.y + 21., 15., if on { WHITE } else { SUB });
        p.hit(id, Part::Button, row);
        self.ring(p, id, row, 14.);
    }
    fn host_panel(&mut self, p: &mut Painter, right: Rect) {
        use super::multiplayer::*;
        let bottom = |r: Rect, x: f32, w: f32| Rect::new(r.x + x, r.bottom() - 76., w, 52.);
        let Some((status, port, password)) =
            self.multi.host.as_ref().map(|h| (h.status(), h.port, h.password.clone()))
        else {
            let about = "Press Start hosting, copy the join code and send it to your friends. They paste it here and press Join game, from any home. If Windows asks about the firewall, allow private networks only.";
            p.wrap(about, right.x + 24., right.y + 76., 532., ty(15.), SUB);
            let mods = self.multi.mods.clone();
            let room = (MOD_LAST - MOD + 1) as usize;
            let title = match mods.len() {
                0 => "You have no mods. Mods you add go to friends who join.".to_string(),
                n if n > room => format!("Your mods, for everyone who joins (and {} more, on)", n - room),
                _ => "Your mods, for everyone who joins".to_string(),
            };
            label(p, &title, right.x + 24., right.y + 186., 15., WHITE);
            for (i, name) in mods.iter().take(room).enumerate() {
                let id = MOD + i as u32;
                let (x, y) = (right.x + 24. + (i % 2) as f32 * 270., right.y + 204. + (i / 2) as f32 * 42.);
                let on = self.multi.mod_on(name);
                let row = Rect::new(x, y, 262., 32.);
                self.light(p, id, row.inset(-4., -4.), 14.);
                self.toggle(p, id, x, y, on);
                let shown = fit(p, mod_name(name), 188., 15.);
                label(p, &shown, x + 66., y + 21., 15., if on { WHITE } else { SUB });
                p.hit(id, Part::Button, row);
                self.ring(p, id, row, 14.);
            }
            let allow = self.multi.prefs.allow_characters;
            self.switch_row(p, ALLOW, right, "Let players bring their own characters (3D models)", allow);
            self.button(p, HOST, bottom(right, 24., 532.), "Start hosting", false);
            return;
        };
        let (line, color) = if status.online {
            (format!("Running · {} of {} players", status.players, status.max), CYAN)
        } else {
            ("Starting…".to_string(), AMBER)
        };
        label(p, &line, right.x + 24., right.y + 72., 16., color);
        use larp_launcher::multiplayer::Code;
        let code = self.multi.host.as_ref().map(|h| h.code()).unwrap_or_default();
        let (said, color) = match &code {
            Code::Ready(c) if c.len() <= 19 => (c.clone(), WHITE),
            Code::Ready(c) => (format!("{}…", &c[..19]), WHITE),
            Code::Waiting => ("Getting a code…".into(), AMBER),
            Code::Offline => ("No internet connection".into(), AMBER),
            Code::Failed(_) => ("Not available, see the log".into(), AMBER),
        };
        label(p, "Join code, from any home", right.x + 24., right.y + 106., 14., SUB);
        label(p, &said, right.x + 24., right.y + 130., 18., color);
        let copy = Rect::new(right.right() - 184., right.y + 92., 160., 42.);
        self.button(p, CODE, copy, "Copy join code", matches!(code, Code::Ready(_)));
        if matches!(&code, Code::Ready(c) if !c.starts_with("MP-")) {
            self.button(p, LINK, Rect::new(copy.x - 112., copy.y, 104., 42.), "Copy link", false);
        }
        let mine = self.multi.addresses.clone();
        for (i, (how, ip)) in mine.iter().take(2).enumerate() {
            let top = right.y + 144. + i as f32 * 54.;
            label(p, how, right.x + 24., top + 20., 14., SUB);
            label(p, &format!("{ip}:{port}"), right.x + 24., top + 41., 16., WHITE);
            let copy = Rect::new(right.right() - 184., top + 6., 160., 38.);
            self.button(p, INVITE + i as u32, copy, "Copy invite", false);
        }
        let keep = "Keep the launcher open: closing it ends the game for everyone.";
        let mods = match self.multi.host.as_ref().map(|h| h.mods.clone()) {
            Some(Ok(m)) if !m.mods.is_empty() => {
                let names: Vec<_> = m.mods.iter().map(|m| mod_name(m)).collect();
                format!("Friends get your mods: {}", names.join(", "))
            }
            Some(Err(_)) => "Friends do not get your mods: see the log".into(),
            _ => "No mods in this game".into(),
        };
        let mods = fit(p, &mods, 532., 15.);
        label(p, &format!("Password  {password}"), right.x + 24., right.y + 270., 15., SUB);
        label(p, &mods, right.x + 24., right.y + 294., 15., SUB);
        label(p, keep, right.x + 24., right.y + 318., 15., SUB);
        let brings = self.multi.host.as_ref().is_some_and(|h| h.characters);
        let own = if brings { "Players may bring their own characters." } else { "Players' own characters are off." };
        label(p, own, right.x + 24., right.y + 342., 15., SUB);
        let play = self.multi.joining().map_or("Play on my server", |_| "Getting ready…");
        self.button(p, OWN, bottom(right, 24., 336.), play, true);
        self.join_bar(p, bottom(right, 24., 336.));
        self.button(p, HOST, bottom(right, 376., 180.), "Stop hosting", false);
    }
    pub(super) fn back(&mut self, p: &mut Painter, x: f32, y: f32, title: &str) {
        self.button(p, BACK, Rect::new(x + 48., y + 96., 96., 40.), "‹ Back", false);
        strong(p, title, x + 164., y + 127., 30., WHITE);
    }
    /// The built-in presets side by side, for the setup.
    fn cards(&mut self, p: &mut Painter, x: f32, y: f32, enabled: bool) {
        let (selected, recommended) = (self.selected(), self.recommended());
        let n = BUILTIN_PRESETS.len() as f32;
        let gap = 12.;
        let w = (1184. - gap * (n - 1.)) / n;
        for (i, preset) in BUILTIN_PRESETS.iter().enumerate() {
            let r = Rect::new(x + i as f32 * (w + gap), y, w, 132.);
            let on = selected == Some(i);
            self.fill(p, PRESET + i as u32, r, 18.);
            p.border(r, if on { CYAN } else { veil(0.16) }, if on { 2. } else { 1. }, 18., None);
            strong(p, preset_library::display_name(&preset.name), r.x + 18., r.y + 42., 19., WHITE);
            p.wrap(front::preset_line(&preset.name), r.x + 18., r.y + 68., r.w - 36., tx(14.5, false), SUB);
            if recommended == i {
                chrome::badge(p, r.right() - 12., r.bottom() - 20., "Best fit", CYAN);
            }
            if enabled {
                p.hit(PRESET + i as u32, Part::Button, r);
                self.ring(p, PRESET + i as u32, r, 18.);
            }
        }
    }
    pub fn paint(&mut self, spec: OutputSpec) -> Result<()> {
        let (w, h) = (spec.width, spec.height);
        let s = (w as f32 / 1280.).min(h as f32 / 800.);
        let (x, y) = ((w as f32 / s - 1280.) / 2., (h as f32 / s - 800.) / 2.);
        self.animate = false;
        self.tip_due = false;
        (self.scene.pieces, self.scene.titles) = (vec![], vec![]);
        self.figure_shown = None;
        self.step_slides();
        if !self.on_card {
            self.background(w, h, s, x, y);
        }
        (self.scene.unit, self.scene.level) = (s, self.level());
        self.scene.dark = self.darkness(x, y, s, w as f32, h as f32);
        self.seq += 1;
        let mut packet = std::mem::take(&mut self.packet);
        let mut text = self.text.take().unwrap();
        text.set_scale(s);
        packet.reset(spec, self.seq);
        let mut p = Painter::new(&mut packet, &mut text);
        p.s = s;
        p.begin_slot(SLOT_MIDDLE);
        // The holiday look (owner, 2026-12-23): lights behind the page, snow and fireworks over it; they move only
        // while the launcher is in front.
        let (holiday_moving, holiday_now) = (self.shown && !self.reduced(), self.now());
        self.holiday.behind(&mut p, w as f32 / s, h as f32 / s, holiday_now, holiday_moving);
        let slide = self.spring(900, 12., 0., SPRING_PAGE);
        if let Page::Setup(n) = self.page {
            self.setup(&mut p, x + slide, y, n)
        } else if self.page == Page::NativeSetup {
            self.paint_native_setup(&mut p, x + slide, y)
        } else {
            self.header(&mut p, x, y);
            match self.page {
                Page::Home => self.home(&mut p, x + slide, y),
                Page::Graphics
                | Page::Display
                | Page::Controls
                | Page::Overlay
                | Page::Experimental
                | Page::PreLaunch => self.list(&mut p, x + slide, y),
                Page::Presets => self.presets_view(&mut p, x + slide, y),
                Page::Health => self.health_view(&mut p, x + slide, y),
                Page::Look => self.look_view(&mut p, x + slide, y),
                Page::Mods => self.paint_mods(&mut p, x + slide, y),
                Page::Characters => self.characters_view(&mut p, x + slide, y),
                Page::Tools => self.tools(&mut p, x + slide, y),
                Page::Achievements => self.paint_achievements(&mut p, x + slide, y),
                Page::Shader => self.shader(&mut p, x + slide, y),
                Page::Saves => self.saves(&mut p, x + slide, y),
                Page::Snapshots => self.history(&mut p, x + slide, y),
                Page::Versions => self.versions_view(&mut p, x + slide, y),
                Page::Multiplayer => self.multiplayer_view(&mut p, x + slide, y),
                Page::Benchmark => self.benchmark_view(&mut p, x + slide, y),
                Page::Launching => self.launching_view(&mut p, x, y),
                Page::Crash => self.crash_view(&mut p, x + slide, y),
                Page::Setup(_) | Page::NativeSetup => {}
            }
            self.footer(&mut p, x, y);
        }
        self.holiday_live = self.holiday.paint(&mut p, w as f32 / s, h as f32 / s, holiday_now, holiday_moving);
        if let Some(from) = self.holiday.show_from(holiday_now) {
            self.music.fireworks(from, holiday::cues);
        }
        self.music.step(self.game_running || self.launch.is_some() || self.bench.running(), holiday_now);
        if let Some(error) = self.save_error.clone()
            && !self.external
        {
            let top = if matches!(self.page, Page::Setup(_)) {
                24.
            } else {
                81.
            };
            let error = fit(&mut p, &error, 1186., 17.);
            p.rect(Rect::new(x + 35., y + top, 1210., 30.), ALERT, 6.);
            p.text_center(&error, x + 640., y + top + 21., ty(17.), PINK);
        }
        if self.now() >= self.until {
            self.until = 0.;
        }
        if self.until > 0. || self.task.is_some() {
            let mut bar_frac: Option<Option<f32>> = None;
            let msg = if let Some(t) = &self.task {
                if let Some(up) = &t.update_progress {
                    let snap = up.lock().map(|g| g.clone()).unwrap_or_default();
                    bar_frac = Some(snap.fraction());
                    let s = snap.summary();
                    if s.is_empty() {
                        format!("{}…", t.label)
                    } else {
                        s
                    }
                } else {
                    // How long it takes is not known: a moving bar.
                    bar_frac = Some(None);
                    match (t.label, t.progress.load(Ordering::Relaxed)) {
                        (characters_view::UPLOADING, 0 | 1) => "Reading the model, up to two minutes…".into(),
                        (characters_view::UPLOADING, 2) => "Making the game's files…".into(),
                        (characters_view::UPLOADING, _) => "Saving the character…".into(),
                        (label, _) => format!("{label}…"),
                    }
                }
            } else {
                self.message.clone()
            };
            let undo = self.undo.is_some() && self.task.is_none();
            // A long message takes a second line: the toast grows upward (a bar's progress stays one line).
            // With a load bar the text keeps a fixed share, so the bar beside it stands still while the numbers count.
            let width = if bar_frac.is_some() { 330. } else if undo { 435. } else { 540. };
            let lines = if bar_frac.is_none() && p.measure(&msg, ty(16.), false) > width {
                let mut first = String::new();
                let mut rest = msg.as_str();
                for (i, _) in msg.match_indices(' ') {
                    if p.measure(&msg[..i], ty(16.), false) > width {
                        break;
                    }
                    first = msg[..i].to_string();
                    rest = msg[i + 1..].trim_start();
                }
                if first.is_empty() { vec![fit(&mut p, &msg, width, 16.)] } else { vec![first, fit(&mut p, rest, width, 16.)] }
            } else {
                vec![fit(&mut p, &msg, width, 16.)]
            };
            let tall = 22. * (lines.len() as f32 - 1.);
            let off = self.spring(901, 45., 0., SPRING_TOAST);
            let r = Rect::new(x + 350., y + 728. + off - tall, 580., 54. + tall);
            for (grow, a) in [(6., 0.12), (2.5, 0.2)] {
                p.rect(Rect::new(r.x - grow, r.y - grow + 3., r.w + 2. * grow, r.h + 2. * grow), Rgba::hex(0x000000).alpha(a), 27. + grow);
            }
            p.rect(r, Rgba::hex(0x1d3347), 27.);
            p.border(r, CYAN.alpha(0.45), 1., 27., None);

            let text_y = r.y + 33.;
            for (i, t) in lines.iter().enumerate() {
                label(&mut p, t, r.x + 17., text_y + 22. * i as f32, 16., WHITE);
            }
            if let Some(frac) = bar_frac {
                let bar = Rect::new(r.x + 17. + width + 12., r.y + r.h * 0.5 - 5., r.w - width - 51., 10.);
                self.load_bar(&mut p, bar, frac, CYAN);
            }
            if undo {
                self.button(
                    &mut p,
                    UNDO,
                    Rect::new(r.right() - 108., r.y + 8., 98., 38.),
                    "Undo",
                    true,
                )
            }
        }
        self.tooltip(&mut p);
        let err = p.error();
        packet.finish();
        packet.require_atlas(text.atlas());
        self.packet = packet;
        self.text = Some(text);
        ensure!(err.is_none(), "Paint failed {err:?}");
        self.packet
            .validate(spec)
            .map_err(|e| anyhow::anyhow!("Packet {e:?}"))?;
        Ok(())
    }
    /// One line that must be seen, with its buttons at the end.
    pub(super) fn banner_strip(&mut self, p: &mut Painter, r: Rect, b: &Banner) {
        p.rect(r, if b.alert { Rgba::hex(0x55203f).alpha(0.94) } else { Rgba::hex(0x17313f).alpha(0.94) }, r.h * 0.5);
        p.border(r, if b.alert { PINK.alpha(0.6) } else { CYAN.alpha(0.5) }, 1., r.h * 0.5, None);
        let mut right = r.right() - 5.;
        for (id, text) in b.buttons.iter().rev() {
            let bw = (p.measure(text, tx(15., true), false) + 28.).min(330.);
            right -= bw;
            self.button(p, *id, Rect::new(right, r.y + 5., bw, r.h - 10.), text, *id == UPDATE_APPLY);
            right -= 6.;
        }
        let room = right - r.x - 32.;
        let (mid, t) = (r.y + r.h * 0.5, tx(15.5, false));
        if p.measure(&b.text, t, false) > room {
            // Too long for one line: two smaller ones.
            let small = TypeToken { size: 14., line: 16.5, semibold: false };
            let mut words = b.text.clone();
            while p.wrapped_height(&words, room, small) > 2.5 * small.line && !words.is_empty() {
                words.pop();
            }
            p.wrap(&words, r.x + 20., mid - 3.5, room, small, WHITE);
            return;
        }
        p.text(&b.text, r.x + 20., mid + 5.5, t, WHITE, false);
    }
    /// The preset in use, by name.
    pub(crate) fn subtitle(&self) -> String {
        preset_library::display_name(self.active_preset()).to_owned()
    }


    fn consent(&mut self, p: &mut Painter, r: Rect) {
        boxy(p, r, PANEL);
        self.light(p, CONSENT, r, 14.);
        label(p, "Close Steam for me", r.x + 16., r.y + 29., 17., WHITE);
        let on = self.close_steam;
        self.toggle(p, CONSENT, r.right() - 72., r.y + 8., on);
        p.hit(CONSENT, Part::Toggle, r);
        self.ring(p, CONSENT, r, 14.);
    }
    fn hardware(&self) -> [(&'static str, String); 3] {
        let hw = &self.hw;
        [
            (
                "GRAPHICS",
                hw.gpu.clone().unwrap_or("System adapter".into()),
            ),
            (
                "VIDEO MEMORY",
                hw.dedicated_mib
                    .map(|n| format!("{:.1} GB", n as f64 / 1024.))
                    .unwrap_or("Unknown".into()),
            ),
            (
                "DISPLAY",
                hw.resolution
                    .clone()
                    .zip(hw.refresh)
                    .map(|(r, h)| format!("{r}  ·  {h} Hz"))
                    .unwrap_or("No active display".into()),
            ),
        ]
    }
    fn setup(&mut self, p: &mut Painter, x: f32, y: f32, n: u8) {
        let left = x + 96.;
        self.pane(p, 0, Rect::new(x + 48., y + 40., 1184., 720.), 32., 0.55, None);
        self.title(p, lettering::Words::Both, left, y + 112., 34.);
        for i in 0..3 {
            p.rect(
                Rect::new(left + i as f32 * 83., y + 145., 73., 5.),
                if i < n { CYAN } else { LINE },
                3.,
            );
        }
        let back = if n == 1 && !self.cfg.meta.setup_done {
            "Quit"
        } else {
            "‹ Back"
        };
        self.button(p, BACK, Rect::new(left, y + 690., 150., 56.), back, false);
        match n {
            1 => {
                label(p, "Choose your game", left, y + 210., 40., WHITE);
                for (i, (k, v)) in self.hardware().iter().enumerate() {
                    let hx = left + i as f32 * 362.;
                    label(p, k, hx, y + 252., 12., SUB);
                    let t = fit(p, v, 340., 16.);
                    label(p, &t, hx, y + 276., 16., WHITE);
                }
                let current = self
                    .game
                    .as_ref()
                    .and_then(|g| g.parent())
                    .map(Path::to_path_buf);
                let titles = self.titles.clone();
                for (i, dir) in titles.iter().take(3).enumerate() {
                    let r = Rect::new(left, y + 300. + i as f32 * 78., 1088., 66.);
                    let on = current.as_deref() == Some(dir.as_path());
                    let id = TITLE + i as u32;
                    p.rect(r, if on { Rgba::hex(0x14353e) } else { PANEL }, 14.);
                    self.light(p, id, r, 14.);
                    p.border(
                        r,
                        if on { CYAN } else { LINE },
                        if on { 2. } else { 1. },
                        14.,
                        None,
                    );
                    let name = dir
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    label(p, &name, r.x + 20., r.y + 28., 19., WHITE);
                    let path = fit_path(p, &dir.display().to_string(), 1040., 13.);
                    p.text(&path, r.x + 20., r.y + 52., ty(13.), SUB, false);
                    p.hit(id, Part::Button, r);
                    self.ring(p, id, r, 14.);
                }
                let below = y + 300. + titles.len().min(3) as f32 * 78.;
                if titles.is_empty() {
                    label(
                        p,
                        "No game found automatically. Browse to the folder that holds the game.",
                        left,
                        below + 24.,
                        16.,
                        SUB,
                    );
                }
                let by = if titles.is_empty() {
                    below + 44.
                } else {
                    below
                };
                self.button(
                    p,
                    BROWSE,
                    Rect::new(left, by, 240., 50.),
                    "Browse folder…",
                    false,
                );
                if let Some(dir) = current.filter(|c| !titles.contains(c)) {
                    let t = fit_path(p, &format!("Selected · {}", dir.display()), 820., 15.);
                    label(p, &t, left + 260., by + 32., 15., CYAN);
                }
                self.button(
                    p,
                    NEXT,
                    Rect::new(left + 904., y + 690., 184., 56.),
                    "NEXT",
                    false,
                );
            }
            2 => {
                label(p, "Pick a quality preset", left, y + 210., 40., WHITE);
                let gb = self
                    .hw
                    .dedicated_mib
                    .map_or("your".to_string(), readable_mib);
                label(
                    p,
                    &format!(
                        "Best fit for your {gb} card: {}",
                        preset_library::display_name(&BUILTIN_PRESETS[self.recommended()].name)
                    ),
                    left,
                    y + 256.,
                    18.,
                    AMBER,
                );
                label(
                    p,
                    "You can change this any time under Presets.",
                    left,
                    y + 290.,
                    16.,
                    SUB,
                );
                self.cards(p, x + 48., y + 330., true);
                self.button(
                    p,
                    NEXT,
                    Rect::new(left + 904., y + 690., 184., 56.),
                    "NEXT",
                    false,
                );
            }
            _ => {
                label(p, "Ready to play", left, y + 210., 40., WHITE);
                let sub = fit(p, &self.subtitle(), 1000., 18.);
                label(p, &sub, left, y + 256., 18., SUB);
                if !self.steam.is_empty() && !self.installed {
                    let r = Rect::new(left, y + 300., 560., 46.);
                    boxy(p, r, PANEL);
                    self.light(p, STEAM, r, 14.);
                    label(p, "Add to Steam", r.x + 16., r.y + 29., 17., WHITE);
                    let on = self.first_steam;
                    self.toggle(p, STEAM, r.right() - 72., r.y + 8., on);
                    p.hit(STEAM, Part::Toggle, r);
                    self.ring(p, STEAM, r, 14.);
                    if self.first_steam {
                        self.consent(p, Rect::new(left, y + 358., 560., 46.));
                    }
                }
                self.button(
                    p,
                    DONE,
                    Rect::new(left + 628., y + 690., 252., 56.),
                    "Customize Settings",
                    true,
                );
                self.button(
                    p,
                    PLAY,
                    Rect::new(left + 896., y + 690., 192., 56.),
                    "PLAY",
                    false,
                );
            }
        }
    }
    /// How high the card about large pages is; 0 when there is nothing to say.
    pub(super) fn large_pages_height(&mut self, p: &mut Painter, w: f32) -> f32 {
        use large_pages::LargePageStatus as S;
        match (&self.large_pages, &self.large_pages_note) {
            (S::Available, _) => 62.,
            (_, Some(LargePageNotice::EnabledNeedsSignOut)) => 114.,
            (_, Some(LargePageNotice::GrantedRebootAndRunAsAdmin)) => 168.,
            (S::FilteredAdminToken | S::NeedsPrivilege, note) => {
                let said = if matches!(note, Some(LargePageNotice::Canceled | LargePageNotice::Error(_))) { 30. } else { 0. };
                p.wrapped_height("x ".repeat(150).trim(), w - 40., ty(14.)) + 190. + said
            }
            _ => 0.,
        }
    }
    pub(super) fn paint_large_pages_card(&mut self, p: &mut Painter, x: f32, y: f32, w: f32) {
        if self.large_pages == large_pages::LargePageStatus::Available {
            let r = Rect::new(x, y, w, 62.);
            boxy(p, r, PANEL.with_alpha(235));
            label(
                p,
                "2 MB Large Pages: Active",
                r.x + 20.,
                r.y + 37.,
                16.,
                GREEN,
            );
            return;
        }
        if matches!(
            self.large_pages_note,
            Some(LargePageNotice::EnabledNeedsSignOut)
        ) {
            let r = Rect::new(x, y, w, 114.);
            boxy(p, r, PANEL.with_alpha(235));
            label(p, "2 MB Large Pages", r.x + 20., r.y + 32., 18., WHITE);
            p.wrap(
                "Enabled — sign out or reboot Windows once to activate.",
                r.x + 20.,
                r.y + 56.,
                r.w - 40.,
                ty(15.),
                GREEN,
            );
            return;
        }
        if matches!(
            self.large_pages_note,
            Some(LargePageNotice::GrantedRebootAndRunAsAdmin)
        ) {
            let r = Rect::new(x, y, w, 168.);
            boxy(p, r, PANEL.with_alpha(235));
            label(p, "2 MB Large Pages", r.x + 20., r.y + 32., 18., WHITE);
            p.wrap(
                "Granted — sign out or reboot once, then launch as Administrator (or use a standard Windows user account for automatic 2 MB pages without UAC).",
                r.x + 20.,
                r.y + 56.,
                r.w - 40.,
                ty(14.),
                GREEN,
            );
            return;
        }
        let is_filtered = self.large_pages == large_pages::LargePageStatus::FilteredAdminToken;
        if !is_filtered && self.large_pages != large_pages::LargePageStatus::NeedsPrivilege {
            return;
        }
        let status_extra = match &self.large_pages_note {
            Some(LargePageNotice::Canceled) | Some(LargePageNotice::Error(_)) => 30.,
            _ => 0.,
        };
        let note = if is_filtered {
            "Optional CPU boost (~1–2% FPS, steadier 0.1% lows) from 2 MB memory pages. Windows 11 strips 'Lock pages in memory' from admin accounts unless the app runs as Administrator: grant once (one UAC prompt), reboot, then launch as Administrator — or use a standard user account."
        } else {
            "Optional CPU boost (~1–2% FPS, steadier 0.1% lows): the game keeps its memory in 2 MB pages instead of 4 KB ones. One Windows admin prompt (UAC) grants 'Lock pages in memory'; sign out or reboot once to activate."
        };
        let note_h = p.wrapped_height(note, w - 40., ty(14.));
        let r = Rect::new(x, y, w, 120. + note_h + status_extra);
        boxy(p, r, PANEL.with_alpha(235));
        label(
            p,
            if is_filtered {
                "2 MB Large Pages · Filtered Admin"
            } else {
                "2 MB Large Pages"
            },
            r.x + 20.,
            r.y + 32.,
            18.,
            if is_filtered { AMBER } else { WHITE },
        );
        self.button(
            p,
            LARGE_PAGES,
            Rect::new(r.x + 18., r.y + 46., r.w - 36., 38.),
            if is_filtered {
                "Grant 2 MB Large Pages (Admin)"
            } else {
                "Enable 2 MB Large Pages (Admin)"
            },
            false,
        );
        p.wrap(note, r.x + 20., r.y + 104., r.w - 40., ty(14.), SUB);
        match &self.large_pages_note {
            Some(LargePageNotice::Canceled) => {
                let s = fit(p, "Canceled — no system changes made.", r.w - 40., 14.);
                label(p, &s, r.x + 20., r.bottom() - 16., 14., AMBER);
            }
            Some(LargePageNotice::Error(err)) => {
                let s = fit(p, err, r.w - 40., 14.);
                label(p, &s, r.x + 20., r.bottom() - 16., 14., PINK);
            }
            _ => {}
        }
    }
    fn heap_line(&self) -> String {
        match &self.heap {
            Some(r) => match r.state {
                nv_heap::State::Offer => format!(
                    "Raise to {} MB · {}",
                    r.target,
                    r.last_read.map_or_else(
                        || "now 512 MB (default)".to_string(),
                        |v| format!("now {v} MB")
                    )
                ),
                nv_heap::State::Adequate | nv_heap::State::Verified => {
                    format!("OK · {} MB", r.last_read.unwrap_or(r.target))
                }
                nv_heap::State::Unknown => {
                    if r.target > 0 {
                        format!("Raise to {} MB", r.target)
                    } else {
                        "Click to configure".into()
                    }
                }
                nv_heap::State::Failed => format!("Failed · Click to retry ({} MB)", r.target),
                state => format!("{state:?} · Retry"),
            },
            None => self.heap_status.clone(),
        }
    }
    pub(super) fn paint_updates_card(&mut self, p: &mut Painter, r: Rect) {
        boxy(p, r, PANEL.with_alpha(235));
        label(p, "Launcher Updates", r.x + 20., r.y + 34., 19., WHITE);
        let ver_line = format!(
            "Installed {} · Channel: {}",
            updater::format_display_version(&self.version),
            updater::UpdateChannel::parse(&self.cfg.updates.channel).label()
        );
        let ver_fit = fit(p, &ver_line, r.w - 40., 15.);
        label(p, &ver_fit, r.x + 20., r.y + 62., 15., SUB);
        let status_line = self.update_status_line();
        let status_fit = fit(p, &status_line, r.w - 40., 15.);
        let status_col = if self.update.is_some() { CYAN } else { WHITE };
        label(p, &status_fit, r.x + 20., r.y + 90., 15., status_col);
        let check_label = if self.update_job.is_some() {
            "Checking…"
        } else {
            "Check for Updates"
        };
        let mut btn_y = r.y + 106.;
        self.button(
            p,
            UPDATE_CHECK,
            Rect::new(r.x + 18., btn_y, r.w - 36., 36.),
            check_label,
            false,
        );
        btn_y += 44.;
        if let Some(u) = self.update.clone() {
            let (id, txt) = if u.has_download() {
                (UPDATE_APPLY, "Update & Restart")
            } else {
                (UPDATE_OPEN, "Release Notes")
            };
            self.button(
                p,
                id,
                Rect::new(r.x + 18., btn_y, r.w - 36., 36.),
                txt,
                true,
            );
            btn_y += 44.;
            self.button(
                p,
                UPDATE_SKIP,
                Rect::new(r.x + 18., btn_y, r.w - 36., 32.),
                "Skip this version",
                false,
            );
            btn_y += 40.;
        }
        if let Some(rb) = self.rollback.clone() {
            let rb_label = if !rb.from_version.is_empty() {
                format!(
                    "Roll back to {}",
                    updater::format_display_version(&rb.from_version)
                )
            } else {
                "Roll back previous update".to_string()
            };
            self.button(
                p,
                UPDATE_ROLLBACK,
                Rect::new(r.x + 18., btn_y, r.w - 36., 34.),
                &rb_label,
                false,
            );
        }
    }
    /// The MFG Unlocker: get it, use a file of your own, or remove it.
    pub(super) fn mfg_controls(&mut self, p: &mut Painter, x: f32, y: f32) {
        let installed: Vec<_> = mfg_unlocker::installed_mfg_unlockers(&self.root).collect();
        let able = |id: u32| if self.writable() && !self.busy() { id } else { 0 };
        let (get, own, remove) = (able(MFG_DOWNLOAD), able(MFG_INSTALL), able(MFG_REMOVE));
        let mut left = x;
        if installed.is_empty() {
            self.button(p, get, Rect::new(left, y + 6., 290., 40.), mfg_unlocker::DOWNLOAD_LABEL, get != 0);
            left += 300.;
        } else {
            let status = cut(p, &format!("MFG Unlocker: {}", installed.join(", ")), 280., tx(15., false));
            say(p, &status, left, y + 31., 15., SUB);
            left += 292.;
        }
        self.button(p, own, Rect::new(left, y + 6., 120., 40.), "Own file…", false);
        if !installed.is_empty() {
            self.button(p, remove, Rect::new(left + 128., y + 6., 92., 40.), "Remove", false);
        }
    }

    /// The tiles of Tools, under four short titles, and the switches that belong to them.
    fn tools(&mut self, p: &mut Painter, x: f32, y: f32) {
        page_title(p, x, y, "Tools", "Everything around the game: its files, shortcuts and repairs.");
        let r = Rect::new(x + 48., y + 176., 1184., 536.);
        self.pane(p, 0, r, 28., 0.55, None);
        let cache = if self.cache_bytes > 0 { legacy_cache::readable(self.cache_bytes) } else { "Empty".into() };
        let steam = if self.installed {
            "Already in Steam, add again".to_string()
        } else if self.steam.is_empty() {
            "Sign in to Steam once first".into()
        } else {
            "Shortcut with artwork".into()
        };
        let report = if self.include_save { "Logs and your newest save" } else { "Logs in one file" };
        let game = self
            .game
            .as_ref()
            .and_then(|g| g.parent()?.file_name())
            .map_or("Not chosen yet".into(), |n| n.to_string_lossy().into_owned());
        let overrides = match self.cfg.overrides.len() {
            0 => "None set".to_string(),
            n => format!("{n} set in lmb.toml"),
        };
        let columns: [(&str, Vec<(u32, &str, String)>); 4] = [
            ("Game", vec![
                (GAME, if self.game.is_some() { "Change game" } else { "Choose game" }, game),
                (STEAM, "Add to Steam", steam),
                (DESKTOP, "Desktop shortcut", "Start from your desktop".into()),
            ]),
            ("Your data", vec![
                (SAVES, "Save manager", "Back up and restore".into()),
                (HISTORY, "Snapshots", "Earlier settings".into()),
                (SHADERS, "Shader cache", cache),
            ]),
            ("Repair", vec![
                (HEAP, "NVIDIA shader heap", self.heap_line()),
                (REPORT, "Bug report", report.into()),
                (LOGS, "Logs folder", "What happened last".into()),
            ]),
            ("Advanced", vec![
                (LMB_FILE, "Open lmb.toml", "All settings in one file".into()),
                (OVERRIDES, "Overrides", overrides),
                (VERSIONS, "Versions", "Update or roll back".into()),
            ]),
        ];
        let w = (r.w - 40. - 3. * 14.) / 4.;
        for (c, (title, tiles)) in columns.into_iter().enumerate() {
            let left = r.x + 20. + c as f32 * (w + 14.);
            strong(p, title, left + 4., r.y + 36., 16., CYAN);
            for (n, (id, title, sub)) in tiles.into_iter().enumerate() {
                let t = Rect::new(left, r.y + 50. + n as f32 * 82., w, 74.);
                self.fill(p, id, t, 16.);
                let title = cut(p, title, w - 32., tx(17., true));
                strong(p, &title, t.x + 16., t.y + 31., 17., WHITE);
                let sub = cut(p, &sub, w - 32., tx(14.5, false));
                say(p, &sub, t.x + 16., t.y + 55., 14.5, SUB);
                p.hit(id, Part::Button, t);
                self.ring(p, id, t, 16.);
            }
        }
        let switch = |a: &mut Self, p: &mut Painter, id: u32, col: usize, row: usize, text: &str, on: bool| {
            let t = Rect::new(r.x + 20. + col as f32 * (w + 14.), r.y + 304. + row as f32 * 54., w, 46.);
            a.fill(p, id, t, 14.);
            let text = cut(p, text, w - 92., tx(15., false));
            say(p, &text, t.x + 16., t.y + 28.5, 15., WHITE);
            a.toggle(p, id, t.right() - 66., t.y + 8., on);
            p.hit(id, Part::Toggle, t);
            a.ring(p, id, t, 14.);
        };
        switch(self, p, CONSENT, 0, 0, "Close Steam for me", self.close_steam);
        switch(self, p, INCLUDE_SAVE, 1, 0, "Include newest save", self.include_save);
        let bypass = self.cfg.launcher.allow_custom_binary;
        switch(self, p, ALLOW_CUSTOM_EXE, 2, 0, "Allow custom larp.exe", bypass);
        if self.steam.len() > 1 {
            let name = format!("Steam account {} of {}", self.account + 1, self.steam.len());
            self.button(p, ACCOUNT, Rect::new(r.x + 20., r.y + 358., w, 46.), &name, false);
        }
        let ach = &self.achievements.summary;
        let ach = format!("Achievements {} of {}", ach.base_unlocked, ach.base_total);
        self.button(p, TOOLS_ACHIEVEMENTS, Rect::new(r.x + 20. + w + 14., r.y + 358., w, 46.), &ach, false);
        let lp = Rect::new(r.x + 20. + 2. * (w + 14.), r.y + 358., w, 46.);
        self.large_pages_chip(p, lp);

        // The last rows: presets as files, updates, the frame generation unlocker, the last report, an old cache.
        let mut left = r.x + 20.;
        let row = r.y + 418.;
        for (id, text) in [(PRESET_IMPORT, "Import preset…"), (PRESET_EXPORT, "Export preset…")] {
            self.button(p, id, Rect::new(left, row, 150., 40.), text, false);
            left += 160.;
        }
        let check = if self.update_job.is_some() { "Checking…" } else { "Check for updates" };
        self.button(p, UPDATE_CHECK, Rect::new(left + 6., row, 170., 40.), check, self.update.is_some());
        let status = self.update_status_line();
        let status = cut(p, &status, 300., tx(15., false));
        say(p, &status, left + 192., row + 25.5, 15., if self.update.is_some() { CYAN } else { SUB });
        if let Some(clean) = self.cleanup.label(true) {
            let armed = self.cleanup.armed();
            self.button(p, if armed { CONFIRM_CLEAN } else { CLEAN }, Rect::new(r.right() - 330., row, 310., 40.), &clean, armed);
        }
        let row = r.y + 472.;
        let mut free = r.x + 20.;
        if self.mfg_controls_visible() {
            self.mfg_controls(p, free, row - 5.);
            free += 520.;
        }
        if let Some(path) = self.last_report.clone() {
            self.button(p, REPORT_REVEAL, Rect::new(r.right() - 150., row, 130., 40.), "Show file", false);
            let t = fit_path(p, &format!("Last report · {}", path.display()), r.right() - 170. - free, 15.);
            say(p, &t, free, row + 25.5, 15., SUB);
        }
    }
    /// Large memory pages in Tools: how they stand, or the button that asks for them.
    fn large_pages_chip(&mut self, p: &mut Painter, r: Rect) {
        use large_pages::LargePageStatus as S;
        let done = match (&self.large_pages, &self.large_pages_note) {
            (S::Available, _) => Some("2 MB pages are on"),
            (_, Some(LargePageNotice::EnabledNeedsSignOut)) => Some("2 MB pages: restart PC"),
            (_, Some(LargePageNotice::GrantedRebootAndRunAsAdmin)) => Some("2 MB pages: restart, admin"),
            _ => None,
        };
        if let Some(text) = done {
            self.fill(p, 0, r, 14.);
            let text = cut(p, text, r.w - 30., tx(15., false));
            say(p, &text, r.x + 16., r.y + 28.5, 15., GREEN);
        } else if matches!(self.large_pages, S::FilteredAdminToken | S::NeedsPrivilege) {
            self.button(p, LARGE_PAGES, r, "Use 2 MB pages", false);
        }
    }
    fn shader(&mut self, p: &mut Painter, x: f32, y: f32) {
        self.back(p, x, y, "Shader cache");
        self.pane(p, 0, Rect::new(x + 28., y + 150., 1224., 400.), 26., 0.5, None);
        let dir = self.cache_dir();
        let r = Rect::new(x + 48., y + 170., 1184., 92.);
        boxy(p, r, PANEL.with_alpha(235));
        let portable = self.is_portable_cache();
        let custom = !self.cfg.meta.cache_dir.trim().is_empty();
        let size_str = if self.cache_bytes > 0 {
            legacy_cache::readable(self.cache_bytes)
        } else {
            "Empty (0 B)".into()
        };
        let heading = format!(
            "{} · {size_str}",
            if portable {
                "Portable folder (beside launcher)"
            } else if custom {
                "Custom folder"
            } else {
                "Default folder"
            }
        );
        label(p, &heading, r.x + 20., r.y + 32., 15., SUB);
        let t = fit_path(p, &dir.display().to_string(), r.w - 40., 18.);
        label(p, &t, r.x + 20., r.y + 66., 18., WHITE);
        let row_a = [
            (CACHE_PICK, "Choose folder…", false),
            (
                CACHE_PORTABLE,
                if portable {
                    "Portable folder ✓"
                } else {
                    "Use portable folder"
                },
                portable,
            ),
            (CACHE_RESET, "Reset to default", false),
        ];
        for (i, (id, text, active)) in row_a.iter().enumerate() {
            self.button(
                p,
                *id,
                Rect::new(x + 48. + i as f32 * 284., y + 286., 270., 48.),
                text,
                *active,
            );
        }
        let row_b = [(CACHE_OPEN, "Open folder"), (CACHE_CLEAR, "Clear cache")];
        for (i, (id, text)) in row_b.iter().enumerate() {
            self.button(
                p,
                *id,
                Rect::new(x + 48. + i as f32 * 284., y + 346., 270., 46.),
                text,
                false,
            );
        }
        p.wrap(
            "Portable mode moves your shader cache beside the launcher (cache-v07) so your install stays self-contained. Clearing the cache makes the next launch compile shaders again.",
            x + 48.,
            y + 418.,
            1184.,
            ty(15.),
            SUB,
        );
        if let Some(clean) = self.cleanup.label(false) {
            let armed = self.cleanup.armed();
            self.button(
                p,
                if armed { CONFIRM_CLEAN } else { CLEAN },
                Rect::new(x + 48., y + 474., 560., 50.),
                &clean,
                armed,
            );
        } else if let Some(old) = self.old_cache() {
            let name = old
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            self.button(
                p,
                OLD_CACHE,
                Rect::new(x + 48., y + 474., 560., 50.),
                &format!("Delete old shader cache · {name}"),
                false,
            );
        }
    }
    fn saves(&mut self, p: &mut Painter, x: f32, y: f32) {
        self.back(p, x, y, "Save manager");
        self.pane(p, 0, Rect::new(x + 28., y + 150., 1224., 570.), 26., 0.5, None);
        label(p, "Found save folders", x + 48., y + 190., 17., PINK);
        let sources = self.save_sources.clone();
        if sources.is_empty() {
            label(
                p,
                "No other saves found. Use Import from folder…",
                x + 48.,
                y + 230.,
                16.,
                SUB,
            );
        }
        for (i, src) in sources.iter().take(4).enumerate() {
            let r = Rect::new(x + 48., y + 204. + i as f32 * 60., 1184., 52.);
            boxy(p, r, PANEL.with_alpha(235));
            let line = format!(
                "{} · {} saves · {}",
                src.label,
                src.slot_count,
                legacy_cache::readable(src.total_bytes)
            );
            let t = fit(p, &line, 980., 16.);
            label(p, &t, r.x + 18., r.y + 32., 16., WHITE);
            self.button(
                p,
                SAVE_SOURCE + i as u32,
                Rect::new(r.right() - 150., r.y + 7., 140., 38.),
                "Import",
                false,
            );
        }
        let mid = y + 204. + sources.len().clamp(1, 4) as f32 * 60. + 16.;
        self.button(
            p,
            SAVE_BACKUP,
            Rect::new(x + 48., mid, 236., 48.),
            "Back up now",
            false,
        );
        self.button(
            p,
            SAVE_PICK,
            Rect::new(x + 296., mid, 260., 48.),
            "Import from folder…",
            false,
        );
        label(p, "Backups", x + 48., mid + 90., 17., PINK);
        let backups = self.backups.clone();
        if backups.is_empty() {
            label(p, "No backups yet", x + 48., mid + 124., 16., SUB);
        }
        for (i, dir) in backups.iter().take(4).enumerate() {
            let r = Rect::new(x + 48., mid + 104. + i as f32 * 56., 1184., 48.);
            boxy(p, r, PANEL.with_alpha(235));
            let name = dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let t = fit(p, &name, 980., 15.);
            label(p, &t, r.x + 18., r.y + 30., 15., WHITE);
            self.button(
                p,
                BACKUP + i as u32,
                Rect::new(r.right() - 150., r.y + 6., 140., 36.),
                "Restore",
                false,
            );
        }
    }
    fn history(&mut self, p: &mut Painter, x: f32, y: f32) {
        self.back(p, x, y, "Snapshots");
        self.pane(p, 0, Rect::new(x + 28., y + 150., 1224., 572.), 26., 0.5, None);
        let rows: Vec<_> = self
            .snapshots
            .iter()
            .skip(self.offset)
            .take(PAGE_SIZE)
            .cloned()
            .collect();
        if rows.is_empty() {
            label(p, "No saved settings yet", x + 48., y + 200., 17., SUB);
        }
        for (i, snap) in rows.iter().enumerate() {
            let r = Rect::new(x + 48., y + 168. + i as f32 * 70., 1184., 60.);
            boxy(p, r, PANEL.with_alpha(235));
            let pin = if snap.pinned { "★ " } else { "" };
            label(
                p,
                &format!("{pin}{}", snap.display_time),
                r.x + 18.,
                r.y + 26.,
                15.,
                CYAN,
            );
            let summary = if snap.summary.is_empty() {
                "Settings saved"
            } else {
                snap.summary.as_str()
            };
            let t = fit(p, summary, 980., 15.);
            label(p, &t, r.x + 18., r.y + 48., 15., WHITE);
            self.button(
                p,
                RESTORE + i as u32,
                Rect::new(r.right() - 150., r.y + 10., 140., 40.),
                "Restore",
                false,
            );
        }
        if self.offset > 0 {
            self.button(
                p,
                PREV,
                Rect::new(x + 48., y + 668., 160., 44.),
                "Newer",
                false,
            );
        }
        if self.offset + PAGE_SIZE < self.snapshots.len() {
            self.button(
                p,
                MORE,
                Rect::new(x + 1072., y + 668., 160., 44.),
                "Older",
                false,
            );
        }
    }
    pub(super) fn open_versions(&mut self) {
        self.list_versions();
        self.fetch_releases();
        self.goto(Page::Versions);
        self.version_shown = self.versions.iter().position(|e| e.current).unwrap_or(0);
    }
    fn versions_view(&mut self, p: &mut Painter, x: f32, y: f32) {
        page_title(p, x, y, "Versions", "Saves, settings and mods are kept when you switch.");
        let mut right = x + 1232.;
        let pre = self.cfg.ui.prereleases;
        for (id, text, on) in [(VERSION_PAGE, "Release page", false), (VERSION_CHECK, "Check again", false), (PRERELEASES, if pre { "Test versions: on" } else { "Test versions: off" }, pre)] {
            let w = p.measure(text, tx(15.5, true), false) + 34.;
            let _ = on;
            self.soft_button(p, id, Rect::new(right - w, y + 112., w, 40.), text, true);
            right -= w + 10.;
        }
        let left = Rect::new(x + 48., y + 176., 404., 536.);
        let panel = Rect::new(x + 472., y + 176., 760., 536.);
        self.pane(p, 0, left, 28., 0.5, None);
        self.pane(p, 0, panel, 28., 0.5, None);
        if self.versions.is_empty() {
            let t = if self.releases_status.is_empty() { "No versions found yet" } else { self.releases_status };
            say(p, t, left.x + 24., left.y + 44., 16., SUB);
            return;
        }
        let shown = self.version_shown.min(self.versions.len() - 1);
        let (step, view) = (72., left.h - 24.);
        self.scroll_max = (step * self.versions.len() as f32 - view).max(0.);
        if std::mem::take(&mut self.reveal) && (VERSION_LIST..VERSION_LIST + 100).contains(&self.focus) {
            let top = (self.focus - VERSION_LIST) as f32 * step;
            self.scroll = self.scroll.clamp((top + step - view).max(0.), top);
        }
        self.scroll = self.scroll.clamp(0., self.scroll_max);
        p.push_clip(Rect::new(left.x, left.y + 8., left.w, left.h - 16.));
        let line = left.x + 33.;
        let n = self.versions.len();
        let first = left.y + 12. - self.scroll;
        p.rect(Rect::new(line - 1., first + step * 0.5, 2., step * (n - 1) as f32), veil(0.25), 1.);
        for (i, entry) in self.versions.clone().iter().enumerate().take(100) {
            let id = VERSION_LIST + i as u32;
            let r = Rect::new(left.x + 12., first + i as f32 * step + 2., left.w - 24., step - 4.);
            if r.bottom() < left.y || r.y > left.bottom() {
                continue;
            }
            if shown == i {
                p.rect(r, veil(0.2), 16.);
            }
            self.light(p, id, r, 16.);
            let mid = r.y + r.h * 0.5;
            let dot = if entry.current { CYAN } else { WHITE };
            p.rect(Rect::new(line - 7., mid - 7., 14., 14.), Rgba::hex(0x2a2347), 7.);
            p.rect(Rect::new(line - 4.5, mid - 4.5, 9., 9.), dot, 4.5);
            let name = cut(p, &core::brand::shown(&entry.version), 300., tx(18., true));
            strong(p, &name, r.x + 46., mid - 4., 18., if entry.current { CYAN } else { WHITE });
            say(p, version_place(entry), r.x + 46., mid + 19., 14.5, SUB);
            p.hit(id, Part::Button, r);
            self.ring(p, id, r, 16.);
        }
        p.pop_clip();
        self.version_panel(p, panel, shown);
    }
    fn version_panel(&mut self, p: &mut Painter, r: Rect, i: usize) {
        let entry = self.versions[i].clone();
        let (l, w) = (r.x + 28., r.w - 56.);
        let name = cut(p, &format!("Version {}", core::brand::shown(&entry.version)), w - 180., tx(27., true));
        strong(p, &name, l, r.y + 46., 27., WHITE);
        if entry.current {
            chrome::badge(p, r.right() - 24., r.y + 36., "Installed now", CYAN);
        } else if entry.online.as_ref().is_some_and(|o| o.prerelease) {
            chrome::badge(p, r.right() - 24., r.y + 36., "Test version", AMBER);
        }
        let installable = entry.installable() && !entry.current;
        let foot = if installable { r.bottom() - 92. } else { r.bottom() - 24. };
        self.version_news(p, Rect::new(l, r.y + 64., w, foot - r.y - 64.), &entry);
        if installable {
            let now = self.versions.iter().position(|e| e.current);
            let armed = self.armed_version.as_ref() == Some(&entry.version);
            let shown = core::brand::shown(&entry.version);
            let text = match (armed, now.is_some_and(|c| i < c)) {
                (true, _) => "Press again to confirm".to_string(),
                (_, true) => format!("Update to {shown}"),
                (_, false) => format!("Roll back to {shown}"),
            };
            let bw = (p.measure(&text, tx(17.5, true), false) + 60.).clamp(220., 420.);
            let text = cut(p, &text, bw - 30., tx(17.5, true));
            self.main_button(p, VERSION + i as u32, Rect::new(r.x + 20., foot + 14., bw, 56.), &text, false);
            let note = if entry.stored.is_some() { "Kept on this PC, works without internet." } else { "Is downloaded first." };
            say(p, note, r.x + 20. + bw + 18., foot + 47., 15., SUB);
        }
    }
    /// What a version brought: Added, Changed and Fixed from its own change log, or its release notes.
    fn version_news(&mut self, p: &mut Painter, r: Rect, entry: &versions::Entry) {
        let own = if entry.current { self.changes.clone() } else { None };
        let own = own.or_else(|| core::changelog::of_version(&self.root, &core::brand::shown(&entry.version)));
        let notes = entry.online.as_ref().map(|o| core::changelog::from_notes(&o.notes));
        let Some(c) = own.or(notes).filter(|c| !(c.added.is_empty() && c.changed.is_empty() && c.fixed.is_empty())) else {
            say(p, "No change log for this version.", r.x, r.y + 24., 16., SUB);
            return;
        };
        let mut y = r.y;
        let t = tx(15.5, false);
        let total: usize = c.added.len() + c.changed.len() + c.fixed.len();
        let mut said = 0;
        'all: for (title, color, list) in [("Added", CYAN, &c.added), ("Changed", AMBER, &c.changed), ("Fixed", PINK, &c.fixed)] {
            if list.is_empty() {
                continue;
            }
            if y + 34. + t.line * 2. > r.bottom() {
                break;
            }
            y += 26.;
            strong(p, title, r.x, y, 16., color);
            y += 5.;
            for item in list {
                let h = p.wrapped_height(item, r.w - 22., t);
                if y + 5. + h > r.bottom() - 22. {
                    break 'all;
                }
                y += 5.;
                p.rect(Rect::new(r.x + 3., y + 8., 6., 6.), color.alpha(0.85), 3.);
                y = p.wrap(item, r.x + 22., y + 17., r.w - 22., t, WHITE) + 5.;
                said += 1;
            }
        }
        if said < total {
            say(p, &format!("and {} more, see the release page", total - said), r.x + 22., (y + 20.).min(r.bottom() - 2.), 15., SUB);
        }
    }
    fn launching_view(&mut self, p: &mut Painter, x: f32, y: f32) {
        let r = Rect::new(x + 290., y + 210., 700., 340.);
        self.pane(p, 0, r, 30., 0.6, None);
        label(p, "Starting the game", r.x + 40., r.y + 64., 30., WHITE);
        let (phase, fraction, message) = match &self.launch {
            Some(l) => (
                self.carry_status()
                    .filter(|_| l.progress.is_none())
                    .unwrap_or_else(|| l.phase()),
                l.fraction(),
                l.progress
                    .as_ref()
                    .map(|p| p.message.clone())
                    .unwrap_or_default(),
            ),
            None => ("Finishing".into(), Some(1.), String::new()),
        };
        label(p, &phase, r.x + 40., r.y + 118., 19., CYAN);
        let bar = Rect::new(r.x + 40., r.y + 150., r.w - 80., 12.);
        p.rect(bar, LINE, 6.);
        match fraction {
            Some(f) => p.rect(Rect::new(bar.x, bar.y, (bar.w * f).max(12.), 12.), CYAN, 6.),
            None => {
                let t = if self.reduced() {
                    0.35
                } else {
                    self.animate = true;
                    (self.now() * 0.6).fract() as f32
                };
                let w = bar.w * 0.25;
                p.rect(Rect::new(bar.x + (bar.w - w) * t, bar.y, w, 12.), CYAN, 6.);
            }
        }
        if let Some(f) = fraction {
            p.text_right(
                &format!("{:.0}%", f * 100.),
                bar.right(),
                r.y + 196.,
                ty(16.),
                SUB,
                true,
            );
        }
        let m = fit(p, &message, r.w - 160., 16.);
        label(p, &m, r.x + 40., r.y + 196., 16., SUB);
        p.wrap(
            "The launcher minimizes when the game window opens and comes back when you quit.",
            r.x + 40.,
            r.y + 240.,
            r.w - 80.,
            ty(14.),
            SUB,
        );
        self.button(
            p,
            CANCEL,
            Rect::new(r.right() - 200., r.bottom() - 70., 160., 48.),
            "Cancel",
            false,
        );
    }
    fn crash_view(&mut self, p: &mut Painter, x: f32, y: f32) {
        let Some(diag) = self.crash.clone() else {
            return;
        };
        self.pane(p, 0, Rect::new(x + 24., y + 92., 1232., 560.), 28., 0.55, None);
        label(
            p,
            "The game closed unexpectedly",
            x + 48.,
            y + 134.,
            17.,
            PINK,
        );
        let t = fit(p, &diag.title, 1184., 32.);
        label(p, &t, x + 48., y + 180., 32., WHITE);
        label(
            p,
            &format!("Exit code {}", diag.code_hex),
            x + 48.,
            y + 214.,
            16.,
            SUB,
        );
        let bottom = p.wrap(&diag.summary, x + 48., y + 254., 1184., ty(16.), WHITE);
        let mut top = bottom + 30.;
        if !diag.faulting_pipelines.is_empty() {
            label(p, "Shaders in flight", x + 48., top, 15., AMBER);
            let mut shown = diag
                .faulting_pipelines
                .iter()
                .take(4)
                .cloned()
                .collect::<Vec<_>>()
                .join("  ");
            if diag.faulting_pipelines.len() > 4 {
                shown.push_str(&format!("  +{} more", diag.faulting_pipelines.len() - 4));
            }
            p.text(&shown, x + 48., top + 26., ty(15.), WHITE, true);
            top += 56.;
        }
        let fixes = self.crash_fixes();
        for (i, fix) in fixes.iter().enumerate() {
            let (col, row) = ((i % 3) as f32, (i / 3) as f32);
            let r = Rect::new(x + 48. + col * 398., top + row * 62., 382., 50.);
            self.button(p, CRASH + i as u32, r, fix.label(), fix.recommended(&diag));
        }
    }
}
