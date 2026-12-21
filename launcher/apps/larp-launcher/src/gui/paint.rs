use super::*;
use image::{
    DynamicImage,
    imageops::{self, FilterType},
};
use larp_launcher::preflight::{HealthCheck, HealthSeverity};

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
pub(crate) const LIST_TOP: f32 = 176.;
pub(crate) const LIST_BOTTOM: f32 = 760.;
pub(super) const LIST_X: f32 = 48.;
pub(super) const LIST_W: f32 = 764.;
const ROW_H: f32 = 60.;
const ROW_STRIDE: f32 = 66.;
const HEAD_H: f32 = 44.;
const GUARD_H: f32 = 103.;
const OPTION_H: f32 = 38.;
pub(super) const SIDE_X: f32 = 844.;
pub(super) const SIDE_W: f32 = 388.;
// m3ll0w's Better Larp: ten tabs (Multiplayer too), each wide enough for its whole name; the row starts after the badge.
const TAB_W: [f32; TABS.len()] = [70., 96., 146., 96., 146., 130., 116., 70., 72., 112.];
const TAB_GAP: f32 = 8.;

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
/// A panel with a light glass look (owner, 2026-12-20: "liquid glass ... keep the same aesthetic ... not too heavy"):
/// a fill, a soft sheen from the top and a thin light along the top edge. No real blur: the launcher's window has no
/// scratch target for it, and a blurred panel sent every frame to the CPU renderer (`NoScratch`), which made the
/// launcher lag (owner, 2026-12-20). The smoke run fails if that comes back.
pub(super) fn boxy(p: &mut Painter, r: Rect, c: Rgba) {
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
fn health_detail(p: &mut Painter, panel: Rect, row_top: f32, check: &HealthCheck) {
    let w = panel.w - 24.;
    let h = 46. + p.wrapped_height(&check.detail, w - 32., ty(14.));
    let r = Rect::new(panel.x + 12., row_top - h - 4., w, h);
    p.rect(r, Rgba::hex(0x2a2542), 12.);
    p.border(r, CYAN.alpha(0.6), 1., 12., None);
    let title = fit(p, &check.title, w - 32., 15.);
    label(p, &title, r.x + 16., r.y + 26., 15., WHITE);
    p.wrap(&check.detail, r.x + 16., r.y + 48., w - 32., ty(14.), WHITE);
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
pub(crate) fn tab_rects(x: f32, y: f32) -> [Rect; TABS.len()] {
    let total: f32 = TAB_W.iter().sum::<f32>() + TAB_GAP * (TABS.len() - 1) as f32;
    let mut left = x + 1236. - total;
    std::array::from_fn(|i| {
        let r = Rect::new(left, y + 18., TAB_W[i], 44.);
        left += TAB_W[i] + TAB_GAP;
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
    pub(super) fn mark(&mut self, p: &mut Painter, id: u32, r: Rect) {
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
    pub(super) fn button(&mut self, p: &mut Painter, id: u32, r: Rect, s: &str, active: bool) {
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
    pub(super) fn toggle(&mut self, p: &mut Painter, id: u32, x: f32, y: f32, on: bool) {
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
        self.button(
            p,
            BACK,
            Rect::new(x + 48., y + 100., 110., 42.),
            "‹ Back",
            false,
        );
        label(p, title, x + 180., y + 131., 26., WHITE);
    }
    fn cards(&mut self, p: &mut Painter, x: f32, y: f32, enabled: bool) {
        let selected = self.selected();
        let recommended = self.recommended();
        let n = BUILTIN_PRESETS.len() as f32;
        let gap = 10.;
        let card_w = ((1186. - gap * (n - 1.)) / n).floor();
        let stride = card_w + gap;
        for (i, preset) in BUILTIN_PRESETS.iter().enumerate() {
            let name = preset_library::display_name(&preset.name);
            let subtitle = match preset.name.as_str() {
                // m3ll0w's Better Larp: presets leave frame generation off, and the cards say so.
                "ps5_pro" | "high_end_pc" if self.beer_rr_offered() => "Beer RR · FG off",
                "ps5_pro" | "high_end_pc" => "Balanced RR · FG off",
                "series_x" => "Quality · FG off",
                "series_s" => "Balanced · FG off",
                _ => "8 GB VRAM · FG off",
            };
            let r = Rect::new(x + i as f32 * stride, y, card_w, 110.);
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
            let title = fit(p, name, r.w - 30., 18.);
            label(p, &title, r.x + 15., y + 59., 18., WHITE);
            let mut token = ty(16.5);
            while token.size > 12. && p.measure(subtitle, token, false) > r.w - 26. {
                token.size -= 0.5;
            }
            p.text(subtitle, r.x + 15., y + 88., token, SUB, false);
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
                Page::Graphics
                | Page::Display
                | Page::Controls
                | Page::Overlay
                | Page::Experimental
                | Page::PreLaunch => self.list(&mut p, x + slide, y),
                Page::Mods => self.paint_mods(&mut p, x + slide, y),
                Page::Tools => self.tools(&mut p, x + slide, y),
                Page::Achievements => self.paint_achievements(&mut p, x + slide, y),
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
                    let n = t.progress.load(Ordering::Relaxed);
                    if n == 0 {
                        format!("{}…", t.label)
                    } else {
                        format!("{} · {n}", t.label)
                    }
                }
            } else {
                self.message.clone()
            };
            let undo = self.undo.is_some() && self.task.is_none();
            let text_y = if bar_frac.is_some() {
                r.y + 27.
            } else {
                r.y + 33.
            };
            let t = fit(&mut p, &msg, if undo { 435. } else { 540. }, 16.);
            label(&mut p, &t, r.x + 17., text_y, 16., WHITE);
            if let Some(frac) = bar_frac {
                let bar = Rect::new(r.x + 17., r.bottom() - 12., r.w - 34., 5.);
                p.rect(bar, LINE, 3.);
                match frac {
                    Some(f) => {
                        p.rect(
                            Rect::new(bar.x, bar.y, (bar.w * f).max(8.), bar.h),
                            CYAN,
                            3.,
                        );
                    }
                    None => {
                        let phase = if self.reduced() {
                            0.35
                        } else {
                            self.animate = true;
                            (self.now() * 0.6).fract() as f32
                        };
                        let w = bar.w * 0.25;
                        p.rect(
                            Rect::new(bar.x + (bar.w - w) * phase, bar.y, w, bar.h),
                            CYAN,
                            3.,
                        );
                    }
                }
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
        // No "LAUNCHER" word: the ten tabs need its room (Home's art carries the name).
        if (self.game_running && self.page != Page::Home) || self.launch.is_some() {
            self.banner_strip(p, Rect::new(x + 35., y + 66., 1210., 34.), &Banner {
                text: "Game is running — edit settings in F10 (changes reload automatically when you exit)".into(),
                buttons: vec![],
                alert: false,
            });
        }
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
        let is_release_update = b
            .buttons
            .iter()
            .any(|(id, _)| *id == UPDATE_APPLY || *id == UPDATE_LATER);
        if is_release_update && r.h >= 60. {
            let heading = fit(p, &b.text, r.w - 28., 15.);
            label(p, &heading, r.x + 14., r.y + 24., 15., WHITE);
            let mut left = r.x + 14.;
            for (id, text) in &b.buttons {
                let bw = (p.measure(text, ty(15.), false) + 28.).min(260.);
                let primary = *id == UPDATE_APPLY;
                self.button(p, *id, Rect::new(left, r.y + 34., bw, 30.), text, primary);
                left += bw + 8.;
            }
            return;
        }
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
        preset_library::display_name(self.active_preset()).to_owned()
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
        if self.cfg.achievements.enabled {
            self.paint_home_trophy_pill(p, Rect::new(x + 368., y + 318., 256., 72.));
        }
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
        let mods_pill_text = if self.cfg.mods.clean_launch {
            "Clean Session ON · Mods bypassed".to_string()
        } else if self.mod_inv.mods_active(false) {
            let n = self.mod_inv.active_count();
            if self.mod_inv.vise_active() {
                format!("Mods: VISE + {n} active · Clean Session OFF")
            } else {
                format!("Mods: {n} active · Clean Session OFF")
            }
        } else {
            "Mods · Open Mods tab".to_string()
        };
        let mods_pw = (p.measure(&mods_pill_text, ty(16.5), false) + 32.).clamp(230., 460.);
        self.button(
            p,
            HOME_MODS_PILL,
            Rect::new(x + 48., y + 466., mods_pw, 36.),
            &mods_pill_text,
            self.cfg.mods.clean_launch,
        );
        let mut slot = 0.;
        for b in self.banners() {
            let is_release_update = b
                .buttons
                .iter()
                .any(|(id, _)| *id == UPDATE_APPLY || *id == UPDATE_LATER);
            let rows = if b.buttons.iter().any(|(id, _)| *id == UPDATE_DISMISS) || is_release_update
            {
                2.
            } else {
                1.
            };
            if slot + rows > 3. {
                break;
            }
            let height = if is_release_update {
                70.
            } else {
                38. + (rows - 1.) * 24.
            };
            self.banner_strip(
                p,
                Rect::new(x + 640., y + 92. + slot * 44., 592., height),
                &b,
            );
            slot += rows;
        }
        // Below the banners, down to the presets: taller when there is no banner, so all of What's new fits.
        let top = (y + 92. + slot * 44. + if slot > 0. { 6. } else { 0. }).min(y + 230.);
        let health = Rect::new(x + 848., top, 384., y + 520. - top);
        let health_hover = self.info_panel(p, health);
        self.plate(p, "Quality preset", x + 50., y + 531., 17.);
        label(p, "Quality preset", x + 50., y + 531., 17., if self.custom_art { WHITE } else { SUB });
        if self.beer_rr_offered() {
            let on = beer_rr::is_on(&self.settings);
            let text = if on {
                format!("{} ✓", beer_rr::PILL)
            } else {
                beer_rr::PILL.to_string()
            };
            let w = p.measure(&text, ty(15.), false) + 32.;
            self.button(p, BEER_RR, Rect::new(x + 200., y + 509., w, 32.), &text, on);
        }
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
        let edition_on = self.home_dlc_owned(HOME_DLC_EDITION);
        let pack_on = self.home_dlc_owned(HOME_DLC_PACK);
        let mut chips = vec![
            (GAME, game.to_string(), false),
            (STEAM, steam.to_string(), false),
            (
                HOME_DLC_EDITION,
                if edition_on {
                    "DLC: Edition ✓".to_string()
                } else {
                    "DLC: Edition".to_string()
                },
                edition_on,
            ),
            (
                HOME_DLC_PACK,
                if pack_on {
                    "DLC: Extra pack ✓".to_string()
                } else {
                    "DLC: Extra pack".to_string()
                },
                pack_on,
            ),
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
        if let Some((top, check)) = health_hover {
            health_detail(p, health, top, &check);
        }
    }
    /// Home's right panel: What's new (the installed release's changes) and System health, as two tabs.
    fn info_panel(&mut self, p: &mut Painter, r: Rect) -> Option<(f32, HealthCheck)> {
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
            self.health_panel(p, body, false)
        } else {
            self.news(p, body);
            None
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

    fn health_panel(&mut self, p: &mut Painter, r: Rect, framed: bool) -> Option<(f32, HealthCheck)> {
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
            return None;
        };
        let mut checks: Vec<_> = report.checks.clone();
        checks.sort_by_key(|c| match c.severity {
            HealthSeverity::Critical => 0,
            HealthSeverity::Warning => 1,
            HealthSeverity::Tip => 2,
            HealthSeverity::Ok => 3,
        });
        let issues = report.issue_count();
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
        let mut hovered = None;
        for (i, c) in checks.iter().enumerate() {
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
                HealthSeverity::Tip | HealthSeverity::Ok => CYAN,
            };
            p.rect(Rect::new(r.x + 20., top + 12., 10., 10.), dot, 5.);
            let buttons: &[(u32, &str, f32)] = match (c.id.as_str(), c.severity) {
                (_, HealthSeverity::Ok) => &[],
                ("nvidia.shader_heap", _) => &[(HEAP, "Fix", 72.)],
                ("windows.developer_mode", _) => &[(DEVELOPER, "Open", 72.)],
                ("windows.power_plan", _) => &[(POWER_SETTINGS, "Open", 72.)],
                // Fix asks Windows for administrator rights (the player's own choice); Open is the manual way.
                ("system.pagefile", HealthSeverity::Warning) => &[(PAGEFILE, "Fix", 60.), (PAGEFILE_SETTINGS, "Open", 68.)],
                _ => &[],
            };
            let room = r.w - 58. - buttons.iter().map(|(_, _, w)| w + 8.).sum::<f32>();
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
            let row = HEALTH_ROW + i as u32;
            p.hit(row, Part::Label, Rect::new(r.x + 12., top, room + 36., height));
            if self.highlighted(row) {
                hovered = Some((top, c.clone()));
            }
            let mut right = r.right() - 18.;
            for &(id, text, w) in buttons.iter().rev() {
                self.button(p, id, Rect::new(right - w, top + 4., w, 34.), text, false);
                right -= w + 8.;
            }
        }
        hovered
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
                        preset_library::display_name(&BUILTIN_PRESETS[self.recommended()].name)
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
    fn item_height(item: Item) -> f32 {
        match item {
            Item::Head(_) => HEAD_H,
            Item::Row(_) | Item::MfgUnlocker => ROW_STRIDE,
            Item::Guard(_) => GUARD_H,
            Item::Preset(_) | Item::Choice(..) => OPTION_H,
        }
    }
    fn list(&mut self, p: &mut Painter, x: f32, y: f32) {
        let title = self.page.section().unwrap().title();
        label(p, title, x + LIST_X, y + 140., 30., WHITE);
        let bar = Rect::new(x + 420., y + 106., 382., 38.);
        let has_query = !self.settings_search.is_empty();
        p.rect(bar, BASE, 10.);
        p.border(
            bar,
            if self.search_focused {
                CYAN
            } else if has_query {
                CYAN.alpha(0.6)
            } else {
                LINE
            },
            if self.search_focused { 1.5 } else { 1. },
            10.,
            None,
        );
        let input_rect = if has_query {
            Rect::new(bar.x, bar.y, bar.w - 40., bar.h)
        } else {
            bar
        };
        let shown = if self.search_focused {
            format!("{}|", self.settings_search)
        } else if has_query {
            self.settings_search.clone()
        } else {
            "Search settings… (/)".into()
        };
        let display_q = fit(p, &shown, input_rect.w - 24., 15.);
        label(
            p,
            &display_q,
            input_rect.x + 12.,
            input_rect.y + 25.,
            15.,
            if has_query || self.search_focused {
                WHITE
            } else {
                SUB.alpha(0.75)
            },
        );
        p.hit(SETTINGS_SEARCH, Part::Value, input_rect);
        self.mark(p, SETTINGS_SEARCH, input_rect);
        if has_query {
            let clr = Rect::new(bar.right() - 36., bar.y + 3., 32., 32.);
            p.rect(
                clr,
                if self.highlighted(SETTINGS_SEARCH_CLEAR) {
                    LINE
                } else {
                    PANEL
                },
                8.,
            );
            p.text_center("×", clr.x + clr.w * 0.5, clr.y + 22., ty(16.), WHITE);
            p.hit(SETTINGS_SEARCH_CLEAR, Part::Button, clr);
            self.mark(p, SETTINGS_SEARCH_CLEAR, clr);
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
                    Item::Head(Section::Raw) => RAW_TOGGLE,
                    Item::Preset(i) => TEMPLATE + *i as u32,
                    Item::Choice(_, j) => CHOICE + *j as u32,
                    Item::Guard(i) => GUARD + *i as u32 * 4,
                    Item::MfgUnlocker if matches!(self.focus, MFG_REMOVE | MFG_DOWNLOAD) => {
                        self.focus
                    }
                    Item::MfgUnlocker => MFG_INSTALL,
                    Item::Head(_) => 0,
                };
                if id == self.focus {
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
        if items.is_empty() && has_query {
            let msg = fit(
                p,
                &format!("No settings match \"{}\"", self.settings_search.trim()),
                LIST_W - 24.,
                17.,
            );
            label(p, &msg, x + LIST_X + 12., y + LIST_TOP + 34., 17., WHITE);
            label(
                p,
                "Press Esc or click × to clear search.",
                x + LIST_X + 12.,
                y + LIST_TOP + 62.,
                15.,
                SUB,
            );
        }
        for item in items {
            let hh = Self::item_height(item);
            if top + hh >= y + LIST_TOP && top <= y + LIST_BOTTOM {
                match item {
                    Item::Head(section) => self.section_head(p, x, top, section),
                    Item::Row(i) => self.row(p, x, top, i),
                    Item::Preset(i) => {
                        let name = preset_library::display_name(&self.presets[i].name).to_owned();
                        self.list_option(
                            p,
                            x,
                            top,
                            TEMPLATE + i as u32,
                            &name,
                            self.selected() == Some(i),
                        );
                    }
                    Item::Choice(i, j) => {
                        let (value, label) = &self.choices(i)[j];
                        self.list_option(
                            p,
                            x,
                            top,
                            CHOICE + j as u32,
                            label,
                            ROWS[i].value(&self.settings) == *value,
                        );
                    }
                    Item::Guard(i) => self.setting_guard(p, x, top, i),
                    Item::MfgUnlocker => self.mfg_controls(p, x + LIST_X, top),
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
        if section == Section::Raw {
            self.button(
                p,
                RAW_TOGGLE,
                Rect::new(x + LIST_X, top + 4., LIST_W, HEAD_H - 8.),
                section.title(),
                self.raw_tweaks,
            );
        } else if !self.settings_search.trim().is_empty() {
            label(p, section.title(), x + LIST_X + 4., top + 30., 17., PINK);
        }
    }
    fn list_option(
        &mut self,
        p: &mut Painter,
        x: f32,
        top: f32,
        id: u32,
        name: &str,
        selected: bool,
    ) {
        let rect = Rect::new(x + LIST_X + 25., top + 1., LIST_W - 25., OPTION_H - 4.);
        let name = fit(p, name, rect.w - 28., 16.);
        self.button(p, id, rect, &name, selected);
    }
    fn setting_guard(&mut self, p: &mut Painter, x: f32, top: f32, i: usize) {
        let guard = self.guardrails[i].clone();
        let r = Rect::new(x + LIST_X, top, LIST_W, GUARD_H - 6.);
        let color = if guard.severity == frontier::GuardrailSeverity::Conflict {
            PINK
        } else {
            AMBER
        };
        p.rect(r, PANEL, 9.);
        p.border(r, color.alpha(0.5), 1., 9., None);
        label(p, &guard.title, r.x + 14., r.y + 22., 16., color);
        p.wrap(&guard.detail, r.x + 14., r.y + 43., r.w - 28., ty(14.), SUB);
        if self.writable() {
            for (j, fix) in guard.fixes.iter().enumerate() {
                // One fix gets the card's width, so its whole label shows.
                let w = if guard.fixes.len() == 1 { r.w - 28. } else { 300. };
                let rect = Rect::new(r.x + 14. + j as f32 * 310., r.bottom() - 30., w, 26.);
                let title = fit(p, &fix.label, rect.w - 18., 14.);
                self.button(p, GUARD + i as u32 * 4 + j as u32, rect, &title, false);
            }
        }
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
        let badge = self.row_badge(i);
        label(
            p,
            &t,
            r.x + 18.,
            r.y + if badge.is_some() { 25. } else { 37. },
            17.,
            WHITE.alpha(a),
        );
        if let Some(badge) = badge {
            label(p, badge, r.x + 18., r.y + 46., 13., AMBER);
        }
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
                let on = row.value(&self.settings) == "on";
                p.hit(id, Part::Toggle, r);
                self.toggle(p, id, r.right() - 74., r.y + 15., on);
            }
            Kind::Slider { min, max, .. } => {
                let raw = row.value(&self.settings);
                let v = raw.parse::<i64>().unwrap_or(min);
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
                        let v = row.value(&self.settings);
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
            _ if self.dropdown(i) || matches!(row.kind, Kind::Preset) => {
                let field = Rect::new(r.right() - 300., r.y + 10., 280., 40.);
                let value = self.value_label(i);
                let shown = fit(p, &value, 222., 16.);
                p.rect(field, BASE, 8.);
                label(p, &shown, field.x + 13., field.y + 26., 16., WHITE);
                p.shape(
                    Rect::new(field.right() - 26., field.y + 17., 12., 8.),
                    Shape::TriangleDown,
                    SUB,
                );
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
        let row = (ROW..TITLE)
            .contains(&focus)
            .then(|| (focus - ROW) as usize)
            .and_then(|i| ROWS.get(i));
        let about = row.map_or("", |row| row.about);
        let about_h = if about.is_empty() {
            0.
        } else {
            p.wrapped_height(about, SIDE_W - 40., ty(15.)) + 10.
        };
        let r = Rect::new(x + SIDE_X, y + LIST_TOP + 22., SIDE_W, 240. + about_h);
        boxy(p, r, PANEL.with_alpha(235));
        if let Some(row) = row {
            let t = fit(p, row.title, SIDE_W - 40., 19.);
            label(p, &t, r.x + 20., r.y + 36., 19., WHITE);
            if !about.is_empty() {
                p.wrap(about, r.x + 20., r.y + 68., SIDE_W - 40., ty(15.), WHITE);
            }
            p.wrap(
                row.help,
                r.x + 20.,
                r.y + 68. + about_h,
                SIDE_W - 40.,
                ty(15.),
                SUB,
            );
            let mut top = r.y + 113. + about_h;
            for (id, name, truth) in frontier::pipeline_features(&self.pipeline) {
                if Self::guard_for_row(row.key).contains(&id) {
                    let status = format!("{name} · {}", truth.effective);
                    let value = fit(p, &status, SIDE_W - 40., 15.);
                    label(p, &value, r.x + 20., top, 15., CYAN);
                    top += 26.;
                }
            }
        }
        if self.page == Page::Graphics {
            if self.writable() {
                self.button(
                    p,
                    PRESET_IMPORT,
                    Rect::new(r.x + 20., r.bottom() - 53., 169., 35.),
                    "Import preset",
                    false,
                );
            }
            self.button(
                p,
                PRESET_EXPORT,
                Rect::new(r.x + 199., r.bottom() - 53., 169., 35.),
                "Export preset",
                false,
            );
            if let Some(notice) = &self.preset_notice {
                p.wrap(
                    notice,
                    r.x + 20.,
                    r.bottom() + 24.,
                    SIDE_W - 40.,
                    ty(15.),
                    AMBER,
                );
            }
        }
        if self.page == Page::Experimental {
            self.paint_large_pages_card(p, x + SIDE_X, r.bottom() + 16., SIDE_W);
        }
        if self.page == Page::PreLaunch {
            let mut h = 160.;
            if self.update.is_some() {
                h += 84.;
            }
            if self.rollback.is_some() {
                h += 44.;
            }
            self.paint_updates_card(p, Rect::new(x + SIDE_X, r.bottom() + 16., SIDE_W, h));
        }
    }
    fn paint_large_pages_card(&mut self, p: &mut Painter, x: f32, y: f32, w: f32) {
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
    fn paint_updates_card(&mut self, p: &mut Painter, r: Rect) {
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
    fn mfg_controls(&mut self, p: &mut Painter, x: f32, y: f32) {
        let installed: Vec<_> = mfg_unlocker::installed_mfg_unlockers(&self.root).collect();
        let has_dll = !installed.is_empty();
        let writable = self.writable() && !self.busy();
        if has_dll {
            let paths: Vec<_> = installed
                .iter()
                .map(|name| format!("bin\\mfg\\{name}"))
                .collect();
            let status = fit(p, &format!("Installed: {}", paths.join(", ")), 405., 15.);
            label(p, &status, x + 4., y + 32., 15., SUB);
            self.button(
                p,
                if writable { MFG_REMOVE } else { 0 },
                Rect::new(x + 634., y + 5., 130., 42.),
                "Remove",
                false,
            );
        } else {
            self.button(
                p,
                if writable { MFG_DOWNLOAD } else { 0 },
                Rect::new(x, y + 5., 282., 42.),
                mfg_unlocker::DOWNLOAD_LABEL,
                writable,
            );
        }
        self.button(
            p,
            if writable { MFG_INSTALL } else { 0 },
            Rect::new(x + if has_dll { 420. } else { 294. }, y + 5., 202., 42.),
            "Locate DLL / ZIP...",
            false,
        );
    }

    fn tools(&mut self, p: &mut Painter, x: f32, y: f32) {
        label(p, "Tools", x + 48., y + 140., 30., WHITE);
        let status_line = self.update_status_line();
        let status_fit = fit(p, &status_line, 440., 15.);
        let status_col = if self.update.is_some() { CYAN } else { SUB };
        p.text_right(&status_fit, x + 744., y + 141., ty(15.), status_col, false);
        let check_label = if self.update_job.is_some() {
            "Checking…"
        } else {
            "Check for Updates"
        };
        self.button(
            p,
            UPDATE_CHECK,
            Rect::new(x + 756., y + 118., 230., 36.),
            check_label,
            self.update.is_some(),
        );
        self.button(
            p,
            VERSIONS,
            Rect::new(x + 998., y + 118., 230., 36.),
            "Versions & roll back",
            self.update.is_some(),
        );
        let cache_size = if self.cache_bytes > 0 {
            legacy_cache::readable(self.cache_bytes)
        } else {
            "Empty".into()
        };
        let cache = format!("{cache_size} · {}", self.cache_dir().display());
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
                "Overlay & HUD",
                "Performance overlay and HUD settings".into(),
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
            let r = Rect::new(x + 48. + col * 398., y + 164. + row * 102., 382., 92.);
            self.tile(p, *id, r, title, sub);
            if *id == INCLUDE_SAVE {
                let on = self.include_save;
                self.toggle(p, INCLUDE_SAVE, r.right() - 76., r.y + 16., on);
            }
        }
        let row1 = y + 164. + 4. * 102. + 6.;
        self.button(
            p,
            PRESET_IMPORT,
            Rect::new(x + 48., row1, 185., 44.),
            "Import preset…",
            false,
        );
        self.button(
            p,
            PRESET_EXPORT,
            Rect::new(x + 245., row1, 185., 44.),
            "Export preset…",
            false,
        );
        let bypass_r = Rect::new(x + 446., row1, 382., 44.);
        let bypass_on = self.cfg.launcher.allow_custom_binary;
        boxy(p, bypass_r, if bypass_on { ALERT } else { PANEL });
        label(
            p,
            if bypass_on {
                "Custom larp.exe · BYPASS ON"
            } else {
                "Allow custom larp.exe"
            },
            bypass_r.x + 14.,
            bypass_r.y + 28.,
            15.,
            if bypass_on { AMBER } else { WHITE },
        );
        self.toggle(
            p,
            ALLOW_CUSTOM_EXE,
            bypass_r.right() - 72.,
            bypass_r.y + 7.,
            bypass_on,
        );
        p.hit(ALLOW_CUSTOM_EXE, Part::Toggle, bypass_r);
        self.mark(p, ALLOW_CUSTOM_EXE, bypass_r);
        let ach_s = &self.achievements.summary;
        let ach_btn = format!(
            "Achievements · {} / {} ({} G)",
            ach_s.base_unlocked, ach_s.base_total, ach_s.gamerscore
        );
        self.button(
            p,
            TOOLS_ACHIEVEMENTS,
            Rect::new(x + 844., row1, 382., 44.),
            &ach_btn,
            false,
        );
        let row2 = row1 + 54.;
        if self.steam.len() > 1 {
            let name = format!("Steam account {} of {}", self.account + 1, self.steam.len());
            self.button(
                p,
                ACCOUNT,
                Rect::new(x + 48., row2, 300., 44.),
                &name,
                false,
            );
        }
        self.consent(p, Rect::new(x + 446., row2, 382., 46.));
        let lp_r = Rect::new(x + 844., row2, 382., 44.);
        if self.large_pages == large_pages::LargePageStatus::Available {
            boxy(p, lp_r, PANEL.with_alpha(235));
            label(
                p,
                "2 MB Large Pages: Active",
                lp_r.x + 16.,
                lp_r.y + 28.,
                15.,
                GREEN,
            );
        } else if matches!(
            self.large_pages_note,
            Some(LargePageNotice::EnabledNeedsSignOut)
        ) {
            boxy(p, lp_r, PANEL.with_alpha(235));
            label(
                p,
                "2 MB Large Pages · Reboot to activate",
                lp_r.x + 16.,
                lp_r.y + 28.,
                15.,
                GREEN,
            );
        } else if matches!(
            self.large_pages_note,
            Some(LargePageNotice::GrantedRebootAndRunAsAdmin)
        ) {
            boxy(p, lp_r, PANEL.with_alpha(235));
            label(
                p,
                "2 MB Large Pages · Reboot & run as Admin",
                lp_r.x + 16.,
                lp_r.y + 28.,
                15.,
                GREEN,
            );
        } else if self.large_pages == large_pages::LargePageStatus::FilteredAdminToken {
            self.button(
                p,
                LARGE_PAGES,
                lp_r,
                "Grant 2 MB Large Pages (Admin)",
                false,
            );
        } else if self.large_pages == large_pages::LargePageStatus::NeedsPrivilege {
            self.button(
                p,
                LARGE_PAGES,
                lp_r,
                "Enable 2 MB Large Pages (Admin)",
                false,
            );
        }
        let mut report_y = row2 + 52.;
        if self.mfg_controls_visible() {
            self.mfg_controls(p, x + 48., report_y);
            report_y += 53.;
        }
        if let Some(path) = self.last_report.clone() {
            let t = fit_path(p, &format!("Last report · {}", path.display()), 860., 15.);
            label(p, &t, x + 48., report_y + 24., 15., SUB);
            self.button(
                p,
                REPORT_REVEAL,
                Rect::new(x + 1064., report_y, 168., 38.),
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
