use super::*;
use image::{
    DynamicImage,
    imageops::{self, FilterType},
};
use larp_launcher::preflight::HealthSeverity;

const WHITE: Rgba = Rgba::hex(0xfffaff);
const SUB: Rgba = Rgba::hex(0xc9c6dc);
const CYAN: Rgba = Rgba::hex(0x67f4ed);
const PINK: Rgba = Rgba::hex(0xff94b8);
const AMBER: Rgba = Rgba::hex(0xffc573);
const BASE: Rgba = Rgba::hex(0x100e20);
const PANEL: Rgba = Rgba::hex(0x201c33);
const LINE: Rgba = Rgba::hex(0x4a415f);
const DARK: Rgba = Rgba::hex(0x14090c);
const ALERT: Rgba = Rgba::hex(0x482239);
const GRAD: [Rgba; 3] = [
    Rgba::hex(0xffc573),
    Rgba::hex(0xff9184),
    Rgba::hex(0xff75b6),
];
pub(crate) const LIST_TOP: f32 = 176.;
pub(crate) const LIST_BOTTOM: f32 = 760.;
const LIST_X: f32 = 48.;
const LIST_W: f32 = 764.;
const ROW_H: f32 = 60.;
const ROW_STRIDE: f32 = 66.;
const HEAD_H: f32 = 44.;
const WARP_H: f32 = 112.;
const SIDE_X: f32 = 844.;
const SIDE_W: f32 = 388.;
const TAB_W: [f32; 6] = [104., 128., 172., 204., 104., 148.];

fn ty(size: f32) -> TypeToken {
    let size = size.max(16.5);
    TypeToken {
        size,
        line: size * 1.43,
        semibold: true,
    }
}
fn label(p: &mut Painter, s: &str, x: f32, y: f32, size: f32, c: Rgba) {
    p.text(s, x, y, ty(size), c, false);
}
fn fit(p: &mut Painter, s: &str, w: f32, size: f32) -> String {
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
/// A panel with a light glass look (owner, 2026-12-20: "liquid glass ... keep the same aesthetic ... not too heavy"):
/// a fill, a soft sheen from the top and a thin light along the top edge. No real blur: the launcher's window has no
/// scratch target for it, and a blurred panel sent every frame to the CPU renderer (`NoScratch`), which made the
/// launcher lag (owner, 2026-12-20). The smoke run fails if that comes back.
fn boxy(p: &mut Painter, r: Rect, c: Rgba) {
    p.rect(r, c, 16.);
    p.gradient(r, [WHITE.alpha(0.07), WHITE.alpha(0.0), WHITE.alpha(0.02)], 90., 16.);
    p.border(r, LINE, 1., 16., None);
    edge_light(p, r, 16.);
}

/// The light a glass edge catches: a short bright line along the top, fading to the corners.
fn edge_light(p: &mut Painter, r: Rect, radius: f32) {
    let w = (r.w - radius * 2.).max(0.);
    if w > 8. {
        p.gradient(
            Rect::new(r.x + radius, r.y + 1., w, 1.),
            [WHITE.alpha(0.0), WHITE.alpha(0.22), WHITE.alpha(0.0)],
            0.,
            0.,
        );
    }
}
fn load_artwork(
    root: &Path,
    game: Option<&Path>,
    state_art: &Path,
    stem: &str,
) -> Option<DynamicImage> {
    let dirs = core::art::search_dirs(root, game.and_then(|g| g.parent()), Some(state_art));
    core::art::load_custom_image(&dirs, stem)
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
pub(crate) fn tab_rects(x: f32, y: f32) -> [Rect; 6] {
    let total: f32 = TAB_W.iter().sum::<f32>() + 12. * 5.;
    let mut left = x + 1236. - total;
    std::array::from_fn(|i| {
        let r = Rect::new(left, y + 18., TAB_W[i], 44.);
        left += TAB_W[i] + 12.;
        r
    })
}
fn readable_mib(mib: usize) -> String {
    format!("{:.0} GB", mib as f64 / 1024.)
}
/// A mod as people know it: without its ending.
fn mod_name(file: &str) -> &str {
    file.rsplit_once('.').map_or(file, |(n, _)| n)
}

impl AppState {
    fn background(&mut self, w: u32, h: u32, s: f32, x: f32, y: f32) {
        let home = self.page == Page::Home;
        let cheap = self.live_resize;
        if (self.backdrop.width, self.backdrop.height) == (w, h) && (self.resampled || cheap) {
            if self.home_bg != home
                && let Some(other) = &mut self.alternate
            {
                std::mem::swap(&mut self.backdrop, other);
                self.home_bg = home;
            }
            return;
        }
        self.resampled = !cheap;
        let filter = if cheap {
            FilterType::Nearest
        } else {
            FilterType::Triangle
        };
        self.alternate = None;
        self.home_bg = home;
        let root = self.root.clone();
        let game = self.game.clone();
        let art_dir = self.art.clone();
        let (logo, hero) = self.sources.get_or_insert_with(|| {
            (
                load_artwork(&root, game.as_deref(), &art_dir, "logo"),
                load_artwork(&root, game.as_deref(), &art_dir, "launcher_hero"),
            )
        });
        let (logo, hero) = (logo.as_ref(), hero.as_ref());
        self.custom_art = hero.is_some();
        self.logo_art = logo.is_some();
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
            let dusk = larp_ui::backdrop::dusk(w, h);
            image::RgbaImage::from_raw(w, h, dusk.rgba).unwrap()
        };
        let mut plain = img.clone();
        let art = self.custom_art;
        shade(&mut img, s, x, y, if art { -260. } else { 70. }, 0.22, art);
        if let Some(logo) = logo {
            shade(&mut plain, s, x, y, if art { 200. } else { 440. }, 0.09, art);
            let mark = logo.resize_exact((356. * s) as u32, (200. * s) as u32, filter);
            imageops::overlay(
                &mut img,
                &mark,
                ((x + 40.) * s) as i64,
                ((y + 104.) * s) as i64,
            );
            if !home {
                std::mem::swap(&mut img, &mut plain)
            }
            self.alternate = Some(Image {
                width: w,
                height: h,
                rgba: plain.into_raw(),
            });
        }
        self.backdrop = Image {
            width: w,
            height: h,
            rgba: img.into_raw(),
        };
        self.bg_revision += 1;
    }
    fn reduced(&self) -> bool {
        self.cfg.ui.reduce_motion || self.os_reduce || self.smoke
    }
    fn spring(&mut self, id: u32, start: f32, target: f32, token: SpringToken) -> f32 {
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
    fn mark(&mut self, p: &mut Painter, id: u32, r: Rect) {
        if !self.highlighted(id) {
            return;
        }
        if self.mode == InputMode::Pointer {
            p.border(r, WHITE.alpha(0.48), 1.5, 12., None);
            return;
        }
        let a = [r.x, r.y, r.w, r.h];
        let [x, y, w, h] = std::array::from_fn(|i| {
            self.spring(
                920 + i as u32,
                a[i],
                a[i],
                SpringToken {
                    k: 5200.,
                    ..SPRING_FOCUS
                },
            )
        });
        p.border(
            Rect::new(x, y, w, h).inset(-3., -3.),
            CYAN,
            2.,
            14.,
            Some((CYAN.alpha(0.22), 6.)),
        );
    }
    fn button(&mut self, p: &mut Painter, id: u32, r: Rect, s: &str, active: bool) {
        let hot = id == PLAY || id == NEXT;
        if hot {
            p.gradient(r, GRAD, 12., 13.)
        } else {
            p.rect(
                r,
                if active {
                    CYAN
                } else if self.highlighted(id) {
                    Rgba::hex(0x36314c)
                } else {
                    PANEL
                },
                12.,
            );
            if !active {
                p.border(r, LINE, 1., 12., None)
            }
        }
        if !hot && !active {
            edge_light(p, r, 12.);
            if self.highlighted(id) {
                // Hover: a soft cyan rim, as if the glass lit up under the pointer.
                p.border(r, CYAN.alpha(0.55), 1., 12., None);
            }
        } else if hot && self.highlighted(id) {
            p.border(r, WHITE.alpha(0.6), 1.5, 12., None);
        }
        let size = if id == PLAY { 25. } else { 16. };
        let t = fit(p, s, r.w - 16., size);
        p.text_center(
            &t,
            r.x + r.w * 0.5 + if id == PLAY { 12. } else { 0. },
            r.y + r.h * 0.5 + size * 0.35,
            ty(size),
            if hot || active { DARK } else { WHITE },
        );
        if id == PLAY {
            p.shape(
                Rect::new(r.x + r.w * 0.5 - 53., r.y + r.h * 0.5 - 10., 17., 20.),
                Shape::TriangleRight,
                DARK,
            );
        }
        if id != 0 {
            p.hit(id, Part::Button, r);
            self.mark(p, id, r)
        }
    }
    fn toggle(&mut self, p: &mut Painter, id: u32, x: f32, y: f32, on: bool) {
        let t = if on { 24. } else { 0. };
        let dx = self.spring(1000 + id, t, t, SPRING_TOGGLE);
        let (track, knob) = if on { (CYAN, BASE) } else { (LINE, WHITE) };
        p.rect(Rect::new(x, y, 54., 30.), track, 15.);
        p.rect(Rect::new(x + 4. + dx, y + 4., 22., 22.), knob, 11.)
    }
    fn multiplayer_view(&mut self, p: &mut Painter, x: f32, y: f32) {
        use super::multiplayer::*;
        label(p, "Multiplayer", x + 48., y + 140., 30., WHITE);
        if !core::multiplayer::installed(&self.root) {
            let r = Rect::new(x + 48., y + 172., 1184., 96.);
            boxy(p, r, PANEL.with_alpha(235));
            label(p, "Multiplayer is not part of this copy yet", r.x + 24., r.y + 40., 19., WHITE);
            let why = "The multiplayer folder with vimp.exe is missing next to the launcher.";
            label(p, why, r.x + 24., r.y + 70., 15., SUB);
            return;
        }
        let left = Rect::new(x + 48., y + 172., 580., 420.);
        let right = Rect::new(x + 652., y + 172., 580., 420.);
        boxy(p, left, PANEL.with_alpha(235));
        boxy(p, right, PANEL.with_alpha(235));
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
                b => format!("{:.1} MB to download.", (b as f64 / 1048576.).max(0.1)),
            };
            label(p, &size, left.x + 24., left.y + 176., 16., SUB);
            let what = "They are used for this game only. Your own mods are set aside and come back when you close it. You are asked again only if your friend changes a mod.";
            p.wrap(what, left.x + 24., left.y + 206., 532., ty(15.), SUB);
            let care = "Mods are programs that run on your PC. Go on only if you trust this friend.";
            p.wrap(care, left.x + 24., left.y + 290., 532., ty(15.), AMBER);
            self.button(p, ACCEPT, bottom(left, 24., 336.), "Get the mods and join", true);
            self.button(p, DECLINE, bottom(left, 376., 180.), "Cancel", false);
        } else {
            self.join_fields(p, left);
        }
        label(p, "Host a game", right.x + 24., right.y + 40., 21., WHITE);
        self.host_panel(p, right);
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
            p.border(field, if typing { CYAN } else { LINE }, 1., 8., None);
            let value = self.multi.shown(i);
            let (shown, color) = if typing {
                (format!("{value}|"), WHITE)
            } else if value.is_empty() {
                (hint.to_string(), SUB.alpha(0.6))
            } else {
                (value, WHITE)
            };
            let shown = fit(p, &shown, 506., 17.);
            label(p, &shown, field.x + 14., field.y + 30., 17., color);
            p.hit(id, Part::Button, field);
            self.mark(p, id, field);
        }
        let join = Rect::new(left.x + 24., left.bottom() - 76., 532., 52.);
        match self.multi.joining() {
            Some(doing) => self.button(p, JOIN, join, &doing, false),
            None => self.button(p, JOIN, join, "Join game", !self.multi.hosting()),
        }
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
                self.toggle(p, id, x, y, on);
                let shown = fit(p, mod_name(name), 188., 15.);
                label(p, &shown, x + 66., y + 21., 15., if on { WHITE } else { SUB });
                let row = Rect::new(x, y, 262., 32.);
                p.hit(id, Part::Button, row);
                self.mark(p, id, row);
            }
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
            Code::Ready(c) => (format!("{}…", &c[..c.len().min(19)]), WHITE),
            Code::Waiting => ("Getting a code…".into(), AMBER),
            Code::Offline => ("No internet connection".into(), AMBER),
            Code::Failed(_) => ("Not available, see the log".into(), AMBER),
        };
        label(p, "Join code for friends anywhere", right.x + 24., right.y + 106., 14., SUB);
        label(p, &said, right.x + 24., right.y + 130., 18., color);
        let copy = Rect::new(right.right() - 184., right.y + 92., 160., 42.);
        self.button(p, CODE, copy, "Copy join code", matches!(code, Code::Ready(_)));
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
        self.button(p, OWN, bottom(right, 24., 336.), "Play on my server", true);
        self.button(p, HOST, bottom(right, 376., 180.), "Stop hosting", false);
    }
    fn back(&mut self, p: &mut Painter, x: f32, y: f32, title: &str) {
        self.button(p, BACK, Rect::new(x + 48., y + 100., 110., 42.), "‹ Back", false);
        label(p, title, x + 180., y + 131., 26., WHITE);
    }
    fn cards(&mut self, p: &mut Painter, x: f32, y: f32, enabled: bool) {
        let selected = self.selected();
        let recommended = self.recommended();
        for (i, (_, name, subtitle)) in PRESETS.iter().enumerate() {
            let r = Rect::new(x + i as f32 * 240., y, 226., 110.);
            let on = selected == Some(i);
            let rec = recommended == i;
            p.rect(r, if on { Rgba::hex(0x14353e) } else { PANEL }, 16.);
            p.border(
                r,
                if on {
                    CYAN
                } else if rec {
                    AMBER.alpha(0.7)
                } else {
                    LINE
                },
                if on || rec { 2. } else { 1. },
                16.,
                None,
            );
            if rec {
                label(p, "RECOMMENDED", r.x + 17., y + 26., 12., AMBER);
            }
            if on {
                p.rect(Rect::new(r.right() - 28., y + 15., 11., 11.), CYAN, 6.);
            }
            label(p, name, r.x + 17., y + 59., 20., WHITE);
            let mut token = ty(16.5);
            while token.size > 12. && p.measure(subtitle, token, false) > r.w - 26. {
                token.size -= 0.5;
            }
            p.text(subtitle, r.x + 17., y + 88., token, SUB, false);
            if enabled {
                p.hit(PRESET + i as u32, Part::Button, r);
                self.mark(p, PRESET + i as u32, r);
            }
        }
    }
    pub fn paint(&mut self, spec: OutputSpec) -> Result<()> {
        let (w, h) = (spec.width, spec.height);
        let s = (w as f32 / 1280.).min(h as f32 / 800.);
        let (x, y) = ((w as f32 / s - 1280.) / 2., (h as f32 / s - 800.) / 2.);
        self.background(w, h, s, x, y);
        self.seq += 1;
        self.animate = false;
        let mut packet = std::mem::take(&mut self.packet);
        let mut text = self.text.take().unwrap();
        text.set_scale(s);
        packet.reset(spec, self.seq);
        let mut p = Painter::new(&mut packet, &mut text);
        p.s = s;
        p.begin_slot(SLOT_MIDDLE);
        if self.page != Page::Home {
            p.rect(
                Rect::new(0., 0., w as f32 / s, h as f32 / s),
                BASE.with_alpha(if matches!(self.page, Page::Setup(_)) {
                    155
                } else if self.custom_art {
                    200
                } else {
                    251
                }),
                0.,
            );
        }
        let slide = self.spring(900, 19., 0., SPRING_PAGE);
        if let Page::Setup(n) = self.page {
            self.setup(&mut p, x + slide, y, n)
        } else {
            self.header(&mut p, x, y);
            match self.page {
                Page::Home => self.home(&mut p, x + slide, y),
                Page::Graphics | Page::Display | Page::Controls | Page::Overlay => {
                    self.list(&mut p, x + slide, y)
                }
                Page::Tools => self.tools(&mut p, x + slide, y),
                Page::Shader => self.shader(&mut p, x + slide, y),
                Page::Saves => self.saves(&mut p, x + slide, y),
                Page::Snapshots => self.history(&mut p, x + slide, y),
                Page::Versions => self.versions_view(&mut p, x + slide, y),
                Page::Multiplayer => self.multiplayer_view(&mut p, x + slide, y),
                Page::Launching => self.launching_view(&mut p, x, y),
                Page::Crash => self.crash_view(&mut p, x + slide, y),
                Page::Setup(_) => {}
            }
        }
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
            let off = self.spring(901, 45., 0., SPRING_TOAST);
            let r = Rect::new(x + 350., y + 732. + off, 580., 54.);
            boxy(&mut p, r, Rgba::hex(0x193846));
            let msg = if let Some(t) = &self.task {
                let n = t.progress.load(Ordering::Relaxed);
                if n == 0 {
                    format!("{}…", t.label)
                } else {
                    format!("{} · {n}", t.label)
                }
            } else {
                self.message.clone()
            };
            let undo = self.undo.is_some() && self.task.is_none();
            let t = fit(&mut p, &msg, if undo { 435. } else { 540. }, 16.);
            label(&mut p, &t, r.x + 17., r.y + 33., 16., WHITE);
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
    fn header(&mut self, p: &mut Painter, x: f32, y: f32) {
        p.rect(
            Rect::new(0., 0., x * 2. + 1280., y + 80.),
            BASE.with_alpha(249),
            0.,
        );
        let badge = Rect::new(x + 47., y + 25., 46., 30.);
        p.gradient(badge, GRAD, 45., 8.);
        p.text_center("MBL", badge.x + badge.w * 0.5, y + 47., ty(14.), DARK);
        label(p, "LAUNCHER", badge.right() + 11., y + 48., 22., WHITE);
        if matches!(self.page, Page::Launching | Page::Crash) {
            return;
        }
        let current = self.page.tab();
        for (i, (t, r)) in TABS.iter().zip(tab_rects(x, y)).enumerate() {
            self.button(p, NAV + i as u32, r, t, current == Some(i))
        }
        if self.external && self.page != Page::Home {
            let r = Rect::new(x + 35., y + 82., 1210., 36.);
            p.rect(r, ALERT, 8.);
            label(
                p,
                "lmb.toml changed outside the launcher",
                r.x + 16.,
                r.y + 25.,
                16.,
                PINK,
            );
            self.button(
                p,
                EXT_RELOAD,
                Rect::new(r.right() - 262., r.y + 3., 120., 30.),
                "Reload",
                false,
            );
            self.button(
                p,
                EXT_KEEP,
                Rect::new(r.right() - 134., r.y + 3., 130., 30.),
                "Keep mine",
                false,
            );
        }
    }
    fn banner_strip(&mut self, p: &mut Painter, r: Rect, b: &Banner) {
        p.rect(r, if b.alert { ALERT } else { Rgba::hex(0x173040) }, 10.);
        p.border(
            r,
            if b.alert {
                PINK.alpha(0.5)
            } else {
                CYAN.alpha(0.4)
            },
            1.,
            10.,
            None,
        );
        let mut right = r.right() - 4.;
        for (id, text) in b.buttons.iter().rev() {
            let bw = (p.measure(text, ty(15.), false) + 28.).min(330.);
            right -= bw;
            self.button(p, *id, Rect::new(right, r.y + 4., bw, 30.), text, false);
            right -= 6.;
        }
        let room = right - r.x - 24.;
        if r.h > 38. {
            p.wrap(&b.text, r.x + 14., r.y + 25., room, ty(14.), WHITE);
            return;
        }
        let t = fit(p, &b.text, room, 15.);
        label(
            p,
            &t,
            r.x + 14.,
            r.y + r.h * 0.5 + 6.,
            15.,
            if b.alert { PINK } else { WHITE },
        );
    }
    pub(crate) fn subtitle(&self) -> String {
        let name = match self.selected() {
            Some(i) => PRESETS[i].1.to_string(),
            None => "Custom settings".to_string(),
        };
        let custom = if self.customized() {
            " · custom changes"
        } else {
            ""
        };
        format!("{name}{custom}")
    }
    /// Dark backing for loose text on top of a real picture.
    fn plate(&self, p: &mut Painter, text: &str, x: f32, y: f32, size: f32) {
        if self.custom_art && !text.is_empty() {
            let w = p.measure(text, ty(size), false);
            p.rect(
                Rect::new(x - 8., y - size - 2., w + 16., size + 11.),
                BASE.with_alpha(205),
                8.,
            );
        }
    }
    fn home(&mut self, p: &mut Painter, x: f32, y: f32) {
        if !self.logo_art {
            label(p, core::brand::BUILD, x + 48., y + 210., 46., WHITE);
            label(p, "Launcher", x + 48., y + 274., 57., PINK);
        }
        self.button(p, PLAY, Rect::new(x + 48., y + 318., 304., 72.), "PLAY", false);
        let sub = fit(p, &self.subtitle(), 400., 17.);
        self.plate(p, &sub, x + 50., y + 420., 17.);
        label(p, &sub, x + 50., y + 420., 17., if self.custom_art { WHITE } else { SUB });
        if let Some(game) = &self.game {
            let name = game
                .parent()
                .and_then(|d| d.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let t = fit(p, &name, 400., 15.);
            self.plate(p, &t, x + 50., y + 450., 15.);
            label(p, &t, x + 50., y + 450., 15., if self.custom_art { SUB } else { SUB.alpha(0.7) });
        }
        let mut slot = 0.;
        for b in self.banners() {
            let rows = if b.buttons.iter().any(|(id, _)| *id == UPDATE_DISMISS) {
                2.
            } else {
                1.
            };
            if slot + rows > 3. {
                break;
            }
            self.banner_strip(
                p,
                Rect::new(x + 640., y + 92. + slot * 44., 592., 38. + (rows - 1.) * 24.),
                &b,
            );
            slot += rows;
        }
        // Below the banners, down to the presets: taller when there is no banner, so all of What's new fits.
        let top = (y + 92. + slot * 44. + if slot > 0. { 6. } else { 0. }).min(y + 230.);
        self.info_panel(p, Rect::new(x + 848., top, 384., y + 520. - top));
        self.plate(p, "Quality preset", x + 50., y + 531., 17.);
        label(p, "Quality preset", x + 50., y + 531., 17., if self.custom_art { WHITE } else { SUB });
        let enabled = self.writable();
        self.cards(p, x + 48., y + 551., enabled);
        let mut left = x + 48.;
        let game = if self.game.is_some() {
            "Change game"
        } else {
            "Choose game"
        };
        let steam = if self.installed {
            "In Steam · Add again"
        } else {
            "Add to Steam"
        };
        let mut chips = vec![
            (GAME, game.to_string(), false),
            (STEAM, steam.to_string(), false),
        ];
        if !self.version.is_empty() {
            chips.push((VERSIONS, format!("Version {}", core::brand::shown(&self.version)), false));
        }
        if let Some(clean) = self.cleanup.label(true) {
            let armed = self.cleanup.armed();
            chips.push((if armed { CONFIRM_CLEAN } else { CLEAN }, clean, armed));
        }
        for (id, text, active) in chips {
            let bw = (p.measure(&text, ty(16.), false) + 36.).min(520.);
            self.button(p, id, Rect::new(left, y + 682., bw, 44.), &text, active);
            left += bw + 12.;
        }
    }
    /// Home's right panel: What's new (the installed release's changes) and System health, as two tabs.
    fn info_panel(&mut self, p: &mut Painter, r: Rect) {
        if self.changes.is_none() {
            return self.health_panel(p, r, true);
        }
        boxy(p, r, PANEL.with_alpha(235));
        let issues = self.health.as_ref().map_or(0, |h| h.checks.iter().filter(|c| c.severity != HealthSeverity::Ok).count());
        let health = if issues > 0 { format!("Health · {issues}") } else { "System health".to_string() };
        let tabs = [(NEWS_TAB, "What's new".to_string()), (HEALTH_TAB, health)];
        let mut left = r.x + 14.;
        for (n, (id, text)) in tabs.iter().enumerate() {
            let w = p.measure(text, ty(15.), false) + 28.;
            let t = Rect::new(left, r.y + 12., w, 32.);
            let on = usize::from(self.home_tab) == n;
            if on {
                p.rect(t, WHITE.alpha(0.12), 16.);
                p.border(t, WHITE.alpha(0.18), 1., 16., None);
            } else if self.highlighted(*id) {
                p.rect(t, WHITE.alpha(0.06), 16.);
            }
            let color = if *id == HEALTH_TAB && issues > 0 { AMBER } else if on { WHITE } else { SUB };
            p.text_center(text, t.x + w * 0.5, t.y + 21., ty(15.), color);
            p.hit(*id, Part::Button, t);
            left += w + 6.;
        }
        let body = Rect::new(r.x, r.y + 44., r.w, r.h - 44.);
        if self.home_tab == 1 {
            self.health_panel(p, body, false);
        } else {
            self.news(p, body);
        }
    }

    /// What's new: Added, Changed and Fixed, each a small coloured heading and its lines, wrapped, never cut mid-line.
    fn news(&mut self, p: &mut Painter, r: Rect) {
        let Some(c) = self.changes.clone() else { return };
        let mut y = r.y + 24.;
        label(p, &format!("Version {}", c.version), r.x + 20., y, 13., SUB);
        y += 10.;
        let room = r.w - 52.;
        let line = ty(14.).line;
        for (title, color, list) in [("ADDED", CYAN, &c.added), ("CHANGED", AMBER, &c.changed), ("FIXED", PINK, &c.fixed)] {
            if list.is_empty() || y + 22. + line > r.bottom() - 10. {
                continue;
            }
            y += 22.;
            p.text(title, r.x + 20., y, ty(12.), color, true);
            for item in list {
                let h = p.wrapped_height(item, room, ty(14.));
                if y + 6. + h > r.bottom() - 10. {
                    break;
                }
                y += 6.;
                p.rect(Rect::new(r.x + 22., y + 6., 5., 5.), color.alpha(0.85), 2.5);
                y = p.wrap(item, r.x + 34., y + 14., room, ty(14.), WHITE) + 4.;
            }
        }
    }

    fn health_panel(&mut self, p: &mut Painter, r: Rect, framed: bool) {
        if framed {
            boxy(p, r, PANEL.with_alpha(235));
            label(p, "System health", r.x + 20., r.y + 34., 19., WHITE);
        }
        let Some(report) = &self.health else {
            let t = if self.smoke {
                "Checks run when the launcher opens"
            } else {
                "Checking your PC…"
            };
            label(p, t, r.x + 20., r.y + if framed { 74. } else { 34. }, 16., SUB);
            return;
        };
        let mut checks: Vec<_> = report.checks.clone();
        checks.sort_by_key(|c| match c.severity {
            HealthSeverity::Critical => 0,
            HealthSeverity::Warning => 1,
            HealthSeverity::Ok => 2,
        });
        let issues = checks
            .iter()
            .filter(|c| c.severity != HealthSeverity::Ok)
            .count();
        let (pill, color) = match issues {
            0 => ("All good".to_string(), CYAN),
            1 => ("1 issue".to_string(), AMBER),
            n => (format!("{n} issues"), AMBER),
        };
        if framed {
            let pw = p.measure(&pill, ty(14.), false) + 24.;
            let pr = Rect::new(r.right() - pw - 18., r.y + 14., pw, 28.);
            p.rect(pr, color.alpha(0.2), 14.);
            p.text_center(&pill, pr.x + pw * 0.5, pr.y + 20., ty(14.), color);
        }
        let mut next = r.y + if framed { 54. } else { 8. };
        for c in &checks {
            let top = next;
            let issue = c.severity != HealthSeverity::Ok;
            let height = if issue { 64. } else { 44. };
            if top + height > r.bottom() {
                break;
            }
            next += height;
            let dot = match c.severity {
                HealthSeverity::Critical => PINK,
                HealthSeverity::Warning => AMBER,
                HealthSeverity::Ok => CYAN,
            };
            p.rect(Rect::new(r.x + 20., top + 12., 10., 10.), dot, 5.);
            let fix = match (c.id.as_str(), c.severity) {
                (_, HealthSeverity::Ok) => None,
                ("nvidia.shader_heap", _) => Some((HEAP, "Fix")),
                ("windows.developer_mode", _) => Some((DEVELOPER, "Open")),
                ("windows.vbs_hvci", _) => Some((CORE_ISOLATION, "Open")),
                ("windows.power_plan", _) => Some((POWER_SETTINGS, "Open")),
                ("system.pagefile", _) => Some((PAGEFILE_SETTINGS, "Open")),
                _ => None,
            };
            let room = r.w - if fix.is_some() { 142. } else { 58. };
            let t = fit(p, &c.title, room, 15.);
            label(p, &t, r.x + 40., top + 21., 15., WHITE);
            if issue {
                // Two lines, so the narrow panel still says what is wrong.
                let d = fit(p, &c.detail, room * 1.8, 13.);
                p.wrap(&d, r.x + 40., top + 39., room, ty(13.), SUB);
            } else {
                let d = fit(p, &c.detail, room, 13.);
                p.text(&d, r.x + 40., top + 39., ty(13.), SUB, false);
            }
            if let Some((id, text)) = fix {
                self.button(
                    p,
                    id,
                    Rect::new(r.right() - 90., top + 4., 72., 34.),
                    text,
                    false,
                );
            }
        }
    }
    fn consent(&mut self, p: &mut Painter, r: Rect) {
        boxy(p, r, PANEL);
        label(p, "Close Steam for me", r.x + 16., r.y + 29., 17., WHITE);
        let on = self.close_steam;
        self.toggle(p, CONSENT, r.right() - 72., r.y + 8., on);
        p.hit(CONSENT, Part::Toggle, r);
        self.mark(p, CONSENT, r);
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
        label(p, "M3LL0W'S BETTER LARP · SETUP", left, y + 113., 17., PINK);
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
                    p.rect(r, if on { Rgba::hex(0x14353e) } else { PANEL }, 14.);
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
                    let id = TITLE + i as u32;
                    p.hit(id, Part::Button, r);
                    self.mark(p, id, r);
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
                        "Recommended for your {gb} GPU: {}",
                        PRESETS[self.recommended()].1
                    ),
                    left,
                    y + 256.,
                    18.,
                    AMBER,
                );
                label(
                    p,
                    "You can change this any time on Home.",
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
                    label(p, "Add to Steam", r.x + 16., r.y + 29., 17., WHITE);
                    let on = self.first_steam;
                    self.toggle(p, STEAM, r.right() - 72., r.y + 8., on);
                    p.hit(STEAM, Part::Toggle, r);
                    self.mark(p, STEAM, r);
                    if self.first_steam {
                        self.consent(p, Rect::new(left, y + 358., 560., 46.));
                    }
                }
                self.button(
                    p,
                    DONE,
                    Rect::new(left + 680., y + 690., 200., 56.),
                    "Finish",
                    false,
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
    fn item_height(item: Item) -> f32 {
        match item {
            Item::Head(_) => HEAD_H,
            Item::Row(_) => ROW_STRIDE,
            Item::Warp => WARP_H,
        }
    }
    fn list(&mut self, p: &mut Painter, x: f32, y: f32) {
        let title = match self.page {
            Page::Graphics => "Graphics",
            Page::Display => "Display & HDR",
            Page::Controls => "Controls & Audio",
            _ => "Overlay & UI",
        };
        if self.page == Page::Overlay {
            self.back(p, x, y, title);
        } else {
            label(p, title, x + LIST_X, y + 140., 30., WHITE);
        }
        let items = self.items();
        let total: f32 = items.iter().map(|i| Self::item_height(*i)).sum();
        let view = LIST_BOTTOM - LIST_TOP;
        self.scroll_max = (total - view).max(0.);
        if std::mem::take(&mut self.reveal) {
            let mut top = 0.;
            for item in &items {
                let hh = Self::item_height(*item);
                let id = match item {
                    Item::Row(i) => ROW + *i as u32,
                    Item::Head(Section::Advanced) => ADV_TOGGLE,
                    Item::Warp => WARP_FG_OFF,
                    Item::Head(_) => 0,
                };
                if id == self.focus || (*item == Item::Warp && self.focus == WARP_BYPASS) {
                    if top < self.scroll {
                        self.scroll = top;
                    } else if top + hh > self.scroll + view {
                        self.scroll = top + hh - view;
                    }
                    break;
                }
                top += hh;
            }
        }
        self.scroll = self.scroll.clamp(0., self.scroll_max);
        let target = self.scroll;
        let sc = self.spring(902, target, target, SPRING_GENTLE);
        let clip = Rect::new(x + LIST_X - 8., y + LIST_TOP, LIST_W + 16., view);
        p.push_clip(clip);
        let mut top = y + LIST_TOP - sc;
        for item in items {
            let hh = Self::item_height(item);
            if top + hh >= y + LIST_TOP && top <= y + LIST_BOTTOM {
                match item {
                    Item::Head(section) => self.section_head(p, x, top, section),
                    Item::Row(i) => self.row(p, x, top, i),
                    Item::Warp => self.warp(p, x, top),
                }
            }
            top += hh;
        }
        p.pop_clip();
        if self.scroll_max > 0. {
            let bar = view * view / (view + self.scroll_max);
            let at = (view - bar) * (sc / self.scroll_max).clamp(0., 1.);
            p.rect(
                Rect::new(x + LIST_X + LIST_W + 10., y + LIST_TOP + at, 4., bar),
                LINE,
                2.,
            );
        }
        self.side(p, x, y);
    }
    fn section_head(&mut self, p: &mut Painter, x: f32, top: f32, section: Section) {
        if section != Section::Advanced {
            label(p, section.title(), x + LIST_X + 4., top + 30., 17., PINK);
            return;
        }
        let r = Rect::new(x + LIST_X, top + 4., LIST_W, HEAD_H - 8.);
        p.rect(r, PANEL.with_alpha(200), 10.);
        let (w, h, shape) = if self.advanced {
            (12., 8., Shape::TriangleDown)
        } else {
            (8., 12., Shape::TriangleRight)
        };
        p.shape(
            Rect::new(r.x + 20. - w * 0.5, r.y + 18. - h * 0.5, w, h),
            shape,
            PINK,
        );
        label(
            p,
            section.title(),
            r.x + 34.,
            r.y + 25.,
            17.,
            PINK,
        );
        let n = self.advanced_changes();
        if n > 0 {
            let badge = format!("{n} changed");
            let bw = p.measure(&badge, ty(13.), false) + 20.;
            let br = Rect::new(r.right() - bw - 12., r.y + 6., bw, 24.);
            p.rect(br, AMBER.alpha(0.22), 12.);
            p.text_center(&badge, br.x + bw * 0.5, br.y + 17., ty(13.), AMBER);
        }
        p.hit(ADV_TOGGLE, Part::Button, r);
        self.mark(p, ADV_TOGGLE, r);
    }
    fn warp(&mut self, p: &mut Painter, x: f32, top: f32) {
        let r = Rect::new(x + LIST_X, top + 4., LIST_W, WARP_H - 10.);
        p.rect(r, ALERT, 12.);
        p.border(r, PINK.alpha(0.6), 1., 12., None);
        label(
            p,
            "Frame Warp conflicts with frame generation",
            r.x + 16.,
            r.y + 28.,
            17.,
            PINK,
        );
        let detail = "Turn frame generation off, or allow both with the experimental bypass.";
        let d = fit(p, detail, LIST_W - 32., 14.);
        p.text(&d, r.x + 16., r.y + 52., ty(14.), WHITE, false);
        self.button(
            p,
            WARP_FG_OFF,
            Rect::new(r.x + 16., r.y + 62., 170., 34.),
            "Disable FG",
            false,
        );
        self.button(
            p,
            WARP_BYPASS,
            Rect::new(r.x + 198., r.y + 62., 280., 34.),
            "Allow experimental bypass",
            false,
        );
    }
    fn row(&mut self, p: &mut Painter, x: f32, top: f32, i: usize) {
        let row = ROWS[i];
        let id = ROW + i as u32;
        let r = Rect::new(x + LIST_X, top, LIST_W, ROW_H);
        let enabled = self.enabled(i);
        let a = if enabled { 1. } else { 0.42 };
        p.rect(
            r,
            PANEL.with_alpha(if self.highlighted(id) { 255 } else { 220 }),
            12.,
        );
        let t = fit(p, row.title, 380., 17.);
        label(p, &t, r.x + 18., r.y + 37., 17., WHITE.alpha(a));
        if !enabled {
            p.hit(id, Part::Label, r);
            self.mark(p, id, r);
            let v = fit(p, &self.value_label(i), 300., 16.);
            p.text_right(&v, r.right() - 20., r.y + 37., ty(16.), SUB.alpha(a), false);
            return;
        }
        let typing = self
            .typing
            .as_ref()
            .filter(|(t, _)| *t == i)
            .map(|(_, s)| s.clone());
        match row.kind {
            Kind::Toggle => {
                let on = (row.get)(&self.cfg) == "on";
                p.hit(id, Part::Toggle, r);
                self.toggle(p, id, r.right() - 74., r.y + 15., on);
            }
            Kind::Slider { min, max, .. } => {
                let raw = (row.get)(&self.cfg);
                let v = raw.parse::<i32>().unwrap_or(min);
                let track = Rect::new(r.right() - 330., r.y + 27., 200., 6.);
                let f = ((v - min) as f32 / (max - min).max(1) as f32).clamp(0., 1.);
                p.hit(id, Part::Row, r);
                p.rect(track, LINE, 3.);
                p.rect(Rect::new(track.x, track.y, track.w * f, 6.), CYAN, 3.);
                p.rect(
                    Rect::new(track.x + track.w * f - 9., r.y + 21., 18., 18.),
                    WHITE,
                    9.,
                );
                p.hit(id, Part::SliderTrack, track);
                p.text_right(
                    &row.label(&raw),
                    r.right() - 20.,
                    r.y + 37.,
                    ty(16.),
                    WHITE,
                    true,
                );
            }
            Kind::Text => {
                let shown = match &typing {
                    Some(s) => format!("{s}|"),
                    None => {
                        let v = (row.get)(&self.cfg);
                        if v.is_empty() { "None".into() } else { v }
                    }
                };
                let field = Rect::new(r.right() - 340., r.y + 10., 320., 40.);
                p.rect(field, BASE, 8.);
                p.border(
                    field,
                    if typing.is_some() { CYAN } else { LINE },
                    1.,
                    8.,
                    None,
                );
                let v = fit(p, &shown, 296., 15.);
                label(p, &v, field.x + 12., field.y + 27., 15., WHITE);
                p.hit(id, Part::Row, r);
                p.hit(id, Part::Value, field);
            }
            _ => {
                let shown = match &typing {
                    Some(s) => format!("{s}| fps · Enter"),
                    None => self.value_label(i),
                };
                p.hit(id, Part::Row, r);
                let left = Rect::new(r.right() - 330., r.y + 10., 40., 40.);
                let right = Rect::new(r.right() - 56., r.y + 10., 40., 40.);
                p.shape(left.inset(13., 12.), Shape::TriangleLeft, SUB);
                p.shape(right.inset(13., 12.), Shape::TriangleRight, SUB);
                let v = fit(p, &shown, 220., 16.);
                p.text_center(
                    &v,
                    r.right() - 173.,
                    r.y + 37.,
                    ty(16.),
                    if typing.is_some() { CYAN } else { WHITE },
                );
                p.hit(id, Part::StepLeft, left);
                p.hit(id, Part::StepRight, right);
            }
        }
        self.mark(p, id, r);
    }
    fn side(&mut self, p: &mut Painter, x: f32, y: f32) {
        let focus = if self.mode == InputMode::Pointer {
            self.hover.unwrap_or(self.focus)
        } else {
            self.focus
        };
        let r = Rect::new(x + SIDE_X, y + LIST_TOP + 22., SIDE_W, 240.);
        boxy(p, r, PANEL.with_alpha(235));
        let row = (ROW..TITLE)
            .contains(&focus)
            .then(|| (focus - ROW) as usize)
            .and_then(|i| ROWS.get(i));
        if let Some(row) = row {
            let t = fit(p, row.title, SIDE_W - 40., 19.);
            label(p, &t, r.x + 20., r.y + 36., 19., WHITE);
            p.wrap(row.help, r.x + 20., r.y + 68., SIDE_W - 40., ty(15.), SUB);
            if HDR_DETAIL.contains(&row.key) && !self.cfg.display.hdr {
                label(
                    p,
                    "Turn on HDR to change this.",
                    r.x + 20.,
                    r.bottom() - 22.,
                    14.,
                    AMBER,
                );
            }
        } else {
            label(p, "Settings", r.x + 20., r.y + 36., 19., WHITE);
            p.wrap(
                "Changes save automatically. Use Undo in the message at the bottom to go back.",
                r.x + 20.,
                r.y + 68.,
                SIDE_W - 40.,
                ty(15.),
                SUB,
            );
        }
        if self.page != Page::Graphics {
            return;
        }
        let mut top = r.bottom() + 16.;
        let guards = self.guardrails.clone();
        for (g, guard) in guards.iter().enumerate() {
            let color = match guard.severity {
                frontier::GuardrailSeverity::Conflict => PINK,
                frontier::GuardrailSeverity::Warning => AMBER,
                frontier::GuardrailSeverity::Info => CYAN,
            };
            let width = SIDE_W - 32.;
            let title_type = TypeToken {
                line: 21.,
                ..ty(17.)
            };
            let detail_type = TypeToken {
                line: 20.,
                ..ty(16.)
            };
            let title_h = p.wrapped_height(&guard.title, width, title_type);
            let detail_h = p.wrapped_height(&guard.detail, width, detail_type);
            let buttons_top = title_h + detail_h + 15.;
            let height = buttons_top + guard.fixes.len() as f32 * 40. + 10.;
            if top + height > y + LIST_BOTTOM {
                break;
            }
            let gr = Rect::new(x + SIDE_X, top, SIDE_W, height);
            p.rect(gr, PANEL.with_alpha(235), 12.);
            p.border(gr, color.alpha(0.5), 1., 12., None);
            let left = gr.x + 16.;
            p.wrap(&guard.title, left, top + 25., width, title_type, color);
            p.wrap(
                &guard.detail,
                left,
                top + 28. + title_h,
                width,
                detail_type,
                SUB,
            );
            for (f, fix) in guard.fixes.iter().enumerate() {
                self.button(
                    p,
                    GUARD + g as u32 * 4 + f as u32,
                    Rect::new(left, top + buttons_top + f as f32 * 40., width, 34.),
                    &fix.label,
                    false,
                );
            }
            top += height + 10.;
        }
    }
    fn tile(&mut self, p: &mut Painter, id: u32, r: Rect, title: &str, sub: &str) {
        p.rect(
            r,
            if self.highlighted(id) {
                Rgba::hex(0x2a2542)
            } else {
                PANEL.with_alpha(235)
            },
            16.,
        );
        p.border(r, LINE, 1., 16., None);
        let t = fit(p, title, r.w - 110., 19.);
        label(p, &t, r.x + 20., r.y + 40., 19., WHITE);
        let s = fit(p, sub, r.w - 40., 14.);
        p.text(&s, r.x + 20., r.y + 70., ty(14.), SUB, false);
        p.hit(id, Part::Button, r);
        self.mark(p, id, r);
    }
    fn heap_line(&self) -> String {
        match &self.heap {
            Some(r) => match r.state {
                nv_heap::State::Offer => format!(
                    "Raise to {} MB{}",
                    r.target,
                    r.last_read
                        .map_or(String::new(), |v| format!(" · now {v} MB"))
                ),
                nv_heap::State::Adequate | nv_heap::State::Verified => {
                    format!("OK · {} MB", r.last_read.unwrap_or(r.target))
                }
                state => format!("{state:?} · Retry"),
            },
            None => self.heap_status.clone(),
        }
    }
    fn tools(&mut self, p: &mut Painter, x: f32, y: f32) {
        label(p, "Tools", x + 48., y + 140., 30., WHITE);
        self.button(
            p,
            VERSIONS,
            Rect::new(x + 932., y + 104., 300., 46.),
            "Update or roll back",
            self.update.is_some(),
        );
        if self.nvidia() && !core::extras::mfg_installed(&self.root) {
            self.button(
                p,
                MFG_GET,
                Rect::new(x + 616., y + 104., 300., 46.),
                "Download MFG unlocker",
                false,
            );
        }
        let cache = self.cache_dir().display().to_string();
        let overrides = self.cfg.overrides.len();
        let steam = if self.installed {
            "Already in Steam · Add again".to_string()
        } else if self.steam.is_empty() {
            "Sign into Steam once first".to_string()
        } else {
            "Shortcut with artwork".to_string()
        };
        let report = if self.include_save {
            "Zip of logs · includes latest save"
        } else {
            "Zip of logs for a bug report"
        };
        let tiles: [(u32, &str, String); 12] = [
            (SHADERS, "Shader cache", cache),
            (
                SAVES,
                "Save manager",
                "Import, back up and restore saves".into(),
            ),
            (HISTORY, "Snapshots", "Restore earlier settings".into()),
            (
                OVERLAY_PAGE,
                "Overlay & UI",
                "Performance overlay, HUD, updates".into(),
            ),
            (STEAM, "Add to Steam", steam),
            (
                DESKTOP,
                "Desktop shortcut",
                "Start the game from your desktop".into(),
            ),
            (HEAP, "NVIDIA shader heap", self.heap_line()),
            (REPORT, "Bug report", report.into()),
            (LOGS, "Open logs folder", "Launcher and game logs".into()),
            (
                LMB_FILE,
                "Open lmb.toml",
                "All launcher settings in one file".into(),
            ),
            (
                OVERRIDES,
                "Developer overrides",
                format!("{overrides} active · edit [overrides] in lmb.toml"),
            ),
            (
                INCLUDE_SAVE,
                "Include latest save",
                "Attach your newest save to bug reports".into(),
            ),
        ];
        for (n, (id, title, sub)) in tiles.iter().enumerate() {
            let (col, row) = ((n % 3) as f32, (n / 3) as f32);
            let r = Rect::new(x + 48. + col * 398., y + 164. + row * 118., 382., 104.);
            self.tile(p, *id, r, title, sub);
            if *id == INCLUDE_SAVE {
                let on = self.include_save;
                self.toggle(p, INCLUDE_SAVE, r.right() - 76., r.y + 18., on);
            }
        }
        let below = y + 164. + 4. * 118.;
        if self.steam.len() > 1 {
            let name = format!(
                "Steam account {} of {}",
                self.account + 1,
                self.steam.len()
            );
            self.button(p, ACCOUNT, Rect::new(x + 48., below, 300., 44.), &name, false);
        }
        self.consent(p, Rect::new(x + 446., below, 382., 46.));
        if let Some(path) = self.last_report.clone() {
            let t = fit_path(p, &format!("Last report · {}", path.display()), 860., 15.);
            label(p, &t, x + 48., below + 76., 15., SUB);
            self.button(
                p,
                REPORT_REVEAL,
                Rect::new(x + 1064., below + 50., 168., 40.),
                "Show file",
                false,
            );
        }
    }
    fn shader(&mut self, p: &mut Painter, x: f32, y: f32) {
        self.back(p, x, y, "Shader cache");
        let dir = self.cache_dir();
        let r = Rect::new(x + 48., y + 170., 1184., 92.);
        boxy(p, r, PANEL.with_alpha(235));
        let custom = !self.cfg.meta.cache_dir.trim().is_empty();
        label(
            p,
            if custom {
                "Custom folder"
            } else {
                "Default folder"
            },
            r.x + 20.,
            r.y + 32.,
            15.,
            SUB,
        );
        let t = fit_path(p, &dir.display().to_string(), r.w - 40., 18.);
        label(p, &t, r.x + 20., r.y + 66., 18., WHITE);
        let buttons = [
            (CACHE_PICK, "Choose folder…"),
            (CACHE_OPEN, "Open folder"),
            (CACHE_CLEAR, "Clear cache"),
            (CACHE_RESET, "Reset to default"),
        ];
        for (i, (id, text)) in buttons.iter().enumerate() {
            self.button(
                p,
                *id,
                Rect::new(x + 48. + i as f32 * 248., y + 286., 236., 50.),
                text,
                false,
            );
        }
        p.wrap(
            "Clearing the cache makes the next launch compile shaders again. The game must be closed.",
            x + 48.,
            y + 380.,
            1184.,
            ty(15.),
            SUB,
        );
        if let Some(clean) = self.cleanup.label(false) {
            let armed = self.cleanup.armed();
            self.button(
                p,
                if armed { CONFIRM_CLEAN } else { CLEAN },
                Rect::new(x + 48., y + 430., 560., 50.),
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
                Rect::new(x + 48., y + 430., 560., 50.),
                &format!("Delete old shader cache · {name}"),
                false,
            );
        }
    }
    fn saves(&mut self, p: &mut Painter, x: f32, y: f32) {
        self.back(p, x, y, "Save manager");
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
            self.button(p, PREV, Rect::new(x + 48., y + 668., 160., 44.), "Newer", false);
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
    fn versions_view(&mut self, p: &mut Painter, x: f32, y: f32) {
        self.back(p, x, y, "Versions");
        self.button(p, VERSION_CHECK, Rect::new(x + 858., y + 100., 170., 42.), "Check again", false);
        let pre = self.cfg.ui.prereleases;
        let text = if pre { "Pre-releases: On" } else { "Pre-releases: Off" };
        self.button(p, PRERELEASES, Rect::new(x + 656., y + 100., 190., 42.), text, pre);
        self.button(p, VERSION_PAGE, Rect::new(x + 1040., y + 100., 192., 42.), "Release page", false);
        let note = if self.releases_status.is_empty() {
            "Saves, settings and mods are kept"
        } else {
            self.releases_status
        };
        let note = fit(p, note, 310., 15.);
        label(p, &note, x + 330., y + 129., 15., SUB);
        let current = self.versions.iter().position(|e| e.current);
        let rows: Vec<_> = self
            .versions
            .iter()
            .enumerate()
            .skip(self.offset)
            .take(PAGE_SIZE)
            .map(|(i, e)| (i, e.clone()))
            .collect();
        for (n, (i, entry)) in rows.iter().enumerate() {
            let r = Rect::new(x + 48., y + 168. + n as f32 * 70., 1184., 60.);
            boxy(p, r, PANEL.with_alpha(235));
            label(p, &core::brand::shown(&entry.version), r.x + 18., r.y + 26., 17., if entry.current { CYAN } else { WHITE });
            let place = match (entry.current, entry.stored.is_some(), entry.online.is_some()) {
                (true, ..) => "Installed now",
                (_, true, _) => "Kept on this PC · works offline",
                (_, _, true) if entry.installable() => "Download",
                _ => "No verified package",
            };
            let place = match &entry.online {
                Some(r) if r.prerelease => format!("{place} · Pre-release"),
                _ => place.to_string(),
            };
            let news = entry
                .online
                .as_ref()
                .and_then(|r| r.notes.lines().map(|l| l.trim_start_matches(['#', '-', '*', ' ']).trim()).find(|l| !l.is_empty()))
                .map(|l| format!(" · {l}"))
                .unwrap_or_default();
            let t = fit(p, &format!("{place}{news}"), 940., 14.);
            label(p, &t, r.x + 18., r.y + 48., 14., SUB);
            if entry.installable() {
                let armed = self.armed_version.as_ref() == Some(&entry.version);
                let text = match (armed, current.is_some_and(|c| *i < c)) {
                    (true, _) => "Press to confirm",
                    (_, true) => "Update",
                    (_, false) => "Roll back",
                };
                self.button(
                    p,
                    VERSION + n as u32,
                    Rect::new(r.right() - 190., r.y + 10., 180., 40.),
                    text,
                    armed,
                );
            }
        }
        if self.offset > 0 {
            self.button(p, PREV, Rect::new(x + 48., y + 668., 160., 44.), "Newer", false);
        }
        if self.offset + PAGE_SIZE < self.versions.len() {
            self.button(p, MORE, Rect::new(x + 1072., y + 668., 160., 44.), "Older", false);
        }
        p.text_center(core::brand::CREDIT, x + 640., y + 695., ty(14.), SUB);
    }
    fn launching_view(&mut self, p: &mut Painter, x: f32, y: f32) {
        let r = Rect::new(x + 290., y + 210., 700., 340.);
        boxy(p, r, PANEL.with_alpha(240));
        label(p, "Starting the game", r.x + 40., r.y + 64., 30., WHITE);
        let (phase, fraction, message) = match &self.launch {
            Some(l) => (
                l.phase(),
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
            Some(f) => p.rect(
                Rect::new(bar.x, bar.y, (bar.w * f).max(12.), 12.),
                CYAN,
                6.,
            ),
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
        label(p, "The game closed unexpectedly", x + 48., y + 134., 17., PINK);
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
