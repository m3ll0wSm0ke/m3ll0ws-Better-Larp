//! m3ll0w's Better Larp 2.0: the launcher's frame on every page: glass, signs, the top bar, the bottom row and the
//! tooltips. Positions are in the 1280 x 800 layout.
use super::paint::*;
use super::scenery::{self, Dark, Level, MAX_PIECES, Piece, Quiet};
use super::*;
use larp_launcher::preflight::HealthSeverity;
use larp_settings_core::tips;

/// The tabs of the top bar: name, id, page.
pub(super) const TOP: [(&str, u32, Page); 9] = [
    ("Home", NAV, Page::Home),
    ("Presets", TOP_PRESETS, Page::Presets),
    ("Settings", TOP_SETTINGS, Page::Graphics),
    ("Mods", NAV + 7, Page::Mods),
    ("Characters", TOP_CHARACTERS, Page::Characters),
    ("Multiplayer", NAV + 9, Page::Multiplayer),
    ("Benchmark", TOP_BENCHMARK, Page::Benchmark),
    ("Achievements", TOP_ACHIEVEMENTS, Page::Achievements),
    ("Versions", TOP_VERSIONS, Page::Versions),
];
/// A see-through light fill. `a` is how strong it should look; the card blends in linear light, where a little white
/// over dark glass goes much further.
pub(super) fn veil(a: f32) -> Rgba {
    Rgba::hex(0xe9e2ff).alpha(a.max(0.).powf(1.5))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Icon {
    Clock,
    Screen,
    Spark,
    Box,
    Check,
    Search,
    Wrench,
    Pad,
    Gauge,
    Arrow,
    Flask,
    Code,
    Undo,
}

/// Text at its own size: `strong` for names, plain for the rest.
pub(super) fn tx(size: f32, strong: bool) -> TypeToken {
    let size = size.max(14.);
    TypeToken { size, line: size * 1.4, semibold: strong }
}
pub(super) fn say(p: &mut Painter, s: &str, x: f32, y: f32, size: f32, c: Rgba) {
    p.text(s, x, y, tx(size, false), c, false);
}
pub(super) fn strong(p: &mut Painter, s: &str, x: f32, y: f32, size: f32, c: Rgba) {
    p.text(s, x, y, tx(size, true), c, false);
}
/// A page's title and the line under it.
pub(super) fn page_title(p: &mut Painter, x: f32, y: f32, title: &str, about: &str) {
    strong(p, title, x + 48., y + 124., 33., WHITE);
    say(p, about, x + 50., y + 153., 16., WHITE);
}
/// The text, shortened if it is wider than `w` (and then listed for the smoke run's report).
pub(super) fn cut(p: &mut Painter, s: &str, w: f32, t: TypeToken) -> String {
    if p.measure(s, t, false) <= w {
        return s.into();
    }
    let mut out = s.to_owned();
    while !out.is_empty() && p.measure(&format!("{out}…"), t, false) > w {
        out.pop();
    }
    CUT.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() < 200 && !c.iter().any(|x| x == s) {
            c.push(s.to_owned());
        }
    });
    format!("{}…", out.trim_end())
}

fn lines(p: &mut Painter, points: &[[f32; 2]], width: f32, c: Rgba) {
    for w in points.windows(2) {
        p.segment(w[0], w[1], width, c);
    }
}
fn arc(p: &mut Painter, at: [f32; 2], r: f32, [from, to]: [f32; 2], width: f32, c: Rgba) {
    let points: Vec<[f32; 2]> = (0..=16)
        .map(|i| {
            let a = from + (to - from) * i as f32 / 16.;
            [at[0] + r * a.cos(), at[1] + r * a.sin()]
        })
        .collect();
    lines(p, &points, width, c);
}
/// The launcher's own small signs, about 16 units, drawn around their middle.
pub(super) fn icon(p: &mut Painter, i: Icon, x: f32, y: f32, c: Rgba) {
    use std::f32::consts::{PI, TAU};
    let w = 1.7;
    match i {
        Icon::Clock => {
            arc(p, [x, y], 7., [0., TAU], w, c);
            lines(p, &[[x, y - 4.], [x, y], [x + 3., y + 1.5]], w, c);
        }
        Icon::Screen => {
            p.border(Rect::new(x - 8., y - 7., 16., 11.), c, w, 2., None);
            p.segment([x - 4., y + 7.], [x + 4., y + 7.], w, c);
        }
        Icon::Spark => {
            for k in 0..4 {
                let a = PI * k as f32 / 4.;
                let r = if k % 2 == 0 { 7.5 } else { 5. };
                p.segment([x - r * a.cos(), y - r * a.sin()], [x + r * a.cos(), y + r * a.sin()], w, c);
            }
        }
        Icon::Box => {
            let around = [[x, y - 7.5], [x + 6.5, y - 4.], [x + 6.5, y + 4.], [x, y + 7.5], [x - 6.5, y + 4.], [x - 6.5, y - 4.], [x, y - 7.5]];
            lines(p, &around, w, c);
            lines(p, &[[x - 6.5, y - 4.], [x, y], [x + 6.5, y - 4.]], w, c);
            p.segment([x, y], [x, y + 7.5], w, c);
        }
        Icon::Check => lines(p, &[[x - 6., y], [x - 2., y + 4.5], [x + 6.5, y - 5.]], 2., c),
        Icon::Search => {
            arc(p, [x - 1.5, y - 1.5], 5.5, [0., TAU], w, c);
            p.segment([x + 2.6, y + 2.6], [x + 7.5, y + 7.5], 2., c);
        }
        Icon::Wrench => {
            arc(p, [x + 3., y - 3.], 4.6, [-0.35, 5.], w, c);
            p.segment([x - 0.6, y + 0.6], [x - 7., y + 7.], 2.2, c);
        }
        Icon::Pad => {
            let around = [
                [x - 5., y - 5.],
                [x + 5., y - 5.],
                [x + 8., y + 5.],
                [x + 4.5, y + 5.],
                [x + 2.5, y + 2.],
                [x - 2.5, y + 2.],
                [x - 4.5, y + 5.],
                [x - 8., y + 5.],
                [x - 5., y - 5.],
            ];
            lines(p, &around, w, c);
        }
        Icon::Gauge => {
            arc(p, [x, y + 3.], 7.5, [PI, TAU], w, c);
            p.segment([x, y + 3.], [x + 3.5, y - 1.], w, c);
        }
        Icon::Arrow => {
            p.segment([x - 7., y], [x + 7., y], w, c);
            lines(p, &[[x + 2.5, y - 4.5], [x + 7., y], [x + 2.5, y + 4.5]], w, c);
        }
        Icon::Flask => {
            let around = [[x - 2.5, y - 7.], [x - 2.5, y - 2.], [x - 7., y + 7.], [x + 7., y + 7.], [x + 2.5, y - 2.], [x + 2.5, y - 7.]];
            lines(p, &around, w, c);
            p.segment([x - 4., y - 7.], [x + 4., y - 7.], w, c);
        }
        Icon::Code => {
            lines(p, &[[x - 3., y - 5.], [x - 8., y], [x - 3., y + 5.]], w, c);
            lines(p, &[[x + 3., y - 5.], [x + 8., y], [x + 3., y + 5.]], w, c);
        }
        Icon::Undo => {
            arc(p, [x + 0.5, y + 1.], 5.5, [-2.7, 2.2], w, c);
            lines(p, &[[x - 7., y - 5.5], [x - 5., y - 0.8], [x - 0.4, y - 2.4]], w, c);
        }
    }
}
/// A small round-ended label that ends at `right`.
pub(super) fn badge(p: &mut Painter, right: f32, cy: f32, s: &str, c: Rgba) -> f32 {
    let w = p.measure(s, tx(14., true), false) + 20.;
    let r = Rect::new(right - w, cy - 13., w, 26.);
    p.rect(r, c.alpha(0.16), 13.);
    p.border(r, c.alpha(0.6), 1., 13., None);
    p.text_center(s, r.x + w * 0.5, cy + 5., tx(14., true), c);
    r.x
}

impl AppState {
    // ---- glass ------------------------------------------------------------------------------------------------

    /// How much the glass does on this PC and card (`Level`).
    pub(super) fn level(&self) -> Level {
        if !self.on_card {
            return Level::Solid;
        }
        match std::env::var("LARP_GLASS_LEVEL").as_deref() {
            Ok("full") => Level::Full,
            Ok("light") => Level::Light,
            Ok("solid") => Level::Solid,
            _ if self.plain_windows || self.weak_card => Level::Solid,
            _ if self.saving_power || self.slow_glass => Level::Light,
            _ => Level::Full,
        }
    }
    /// The player's own strength (0 clear, 100 tinted; 50 is as designed) on a tint.
    fn tinted(&self, tint: f32) -> f32 {
        let k = self.cfg.ui.glass_tint.min(100) as f32 / 50. - 1.;
        if k < 0. { tint * (1. + k * 0.45) } else { tint + (0.94 - tint).max(0.) * k }
    }
    /// How strongly `id` is lit: softly up under the pointer, more under a press, softly out again. What was never
    /// lit, or has gone out, keeps no spring.
    fn glow(&mut self, id: u32, hot: bool) -> f32 {
        let held = id != 0 && self.down.is_some_and(|(d, _)| d == id);
        let to = if held { 0.26 } else if hot { 0.13 } else { 0. };
        let key = GLASS_GLOW + id;
        if to == 0. && !self.springs.contains_key(&key) {
            return 0.;
        }
        let moving = self.animate;
        let glow = self.spring(key, 0., to, SPRING_GENTLE).max(0.);
        if (glow - to).abs() < 0.002 {
            // Nobody sees the rest of the way: no more frames for it.
            self.animate = moving;
            if to == 0. {
                self.springs.remove(&key);
                return 0.;
            }
        }
        glow
    }
    /// Where the light on a piece (px) is, and how far it reaches: the pointer (or where it left the window); with keys
    /// or a controller the piece's own middle.
    pub(super) fn glow_at(&self, px: Rect, s: f32) -> [f32; 3] {
        match self.pointer.or(self.pointer_left) {
            Some((x, y)) if self.mode == InputMode::Pointer => [x, y, 90. * s],
            _ => [px.x + px.w * 0.5, px.y + px.h * 0.4, px.w * 0.6],
        }
    }
    /// The light that follows the pointer, on whatever can be pressed. Paint it over the piece's fill and under its words.
    pub(super) fn light(&mut self, p: &mut Painter, id: u32, r: Rect, radius: f32) {
        self.light_if(p, id, self.highlighted(id), r, radius, false);
    }
    /// The same, lit while `hot`; `bright` on a strong fill, where a faint light would not show.
    pub(super) fn light_if(&mut self, p: &mut Painter, id: u32, hot: bool, r: Rect, radius: f32, bright: bool) {
        let glow = self.glow(id, hot);
        if glow < 0.002 {
            return;
        }
        let [x, y, reach] = self.glow_at(p.px(r), p.s);
        let c = if bright { WHITE.alpha((glow * 3.).min(0.75)) } else { veil(glow * 1.35) };
        p.light(r, c, radius, [x, y], reach);
    }
    /// A piece of glass on the picture. Never one on another: what lies on it is a plain fill.
    pub(super) fn pane(&mut self, p: &mut Painter, id: u32, r: Rect, radius: f32, tint: f32, fill: Option<[Rgba; 3]>) {
        let hot = id != 0 && self.highlighted(id);
        let held = id != 0 && self.down.is_some_and(|(d, _)| d == id);
        let mut r = r;
        if id != 0 {
            // Sinks a little under a press.
            let by = self.spring(GLASS_PRESS + id, 0., if held { 0.02 } else { 0. }, SPRING_SNAP);
            r = r.inset(r.w * by * 0.5, r.h * by * 0.5);
        }
        if self.level() == Level::Solid || self.scene.pieces.len() >= MAX_PIECES {
            match fill {
                Some(stops) => p.gradient(r, stops, 90., radius),
                None => p.rect(r, PANEL.with_alpha(244), radius),
            }
            self.light_if(p, id, hot, r, radius, fill.is_some());
            p.border(r, if fill.is_some() { veil(0.35) } else { LINE }, 1., radius, None);
            return;
        }
        let px = p.px(r);
        let (glow, at) = (self.glow(id, hot), self.glow_at(px, p.s));
        let rgb = |c: Rgba| {
            let v = c.pack();
            [0, 8, 16].map(|shift| (v >> shift & 255) as f32 / 255.)
        };
        self.scene.pieces.push(Piece {
            rect: [px.x, px.y, px.right(), px.bottom()],
            radius: radius * p.s,
            tint: self.tinted(tint),
            shown: 1.,
            glow,
            glow_at: at,
            rim: if hot { 1.25 } else { 1. },
            fill: fill.map(|f| (f.map(rgb), 0.86)),
        });
    }
    /// A plain, see-through fill inside a panel.
    pub(super) fn fill(&mut self, p: &mut Painter, id: u32, r: Rect, radius: f32) {
        p.rect(r, veil(0.085), radius);
        self.light(p, id, r, radius);
    }
    /// The one strong button of a screen, on the picture or in a panel.
    pub(super) fn main_button(&mut self, p: &mut Painter, id: u32, r: Rect, s: &str, on_picture: bool) {
        let radius = r.h * 0.5;
        if on_picture {
            self.pane(p, id, r, radius, 0., Some(GRAD));
        } else {
            p.gradient(r, GRAD, 90., radius);
            let hot = self.highlighted(id);
            self.light_if(p, id, hot, r, radius, true);
            p.border(r, veil(if hot { 0.8 } else { 0.4 }), 1.2, radius, None);
        }
        let size = if r.h >= 58. { 20. } else { 17.5 };
        let sign = if id == PLAY { 22. } else { 0. };
        let w = p.measure(s, tx(size, true), false) + sign;
        let left = r.x + (r.w - w) * 0.5;
        if id == PLAY {
            p.shape(Rect::new(left, r.y + r.h * 0.5 - 7., 12., 14.), Shape::TriangleRight, DARK);
        }
        strong(p, s, left + sign, r.y + r.h * 0.5 + size * 0.36, size, DARK);
        p.hit(id, Part::Button, r);
        self.ring(p, id, r, radius);
    }
    /// A plain round-ended button; `on_picture` makes it glass.
    pub(super) fn soft_button(&mut self, p: &mut Painter, id: u32, r: Rect, s: &str, on_picture: bool) {
        let radius = r.h * 0.5;
        if on_picture {
            self.pane(p, id, r, radius, 0.28, None);
        } else {
            self.fill(p, id, r, radius);
            p.border(r, veil(0.2), 1., radius, None);
        }
        let size = if r.h >= 50. { 17. } else { 15.5 };
        let s = cut(p, s, r.w - 20., tx(size, true));
        p.text_center(&s, r.x + r.w * 0.5, r.y + r.h * 0.5 + size * 0.36, tx(size, true), WHITE);
        p.hit(id, Part::Button, r);
        self.ring(p, id, r, radius);
    }
    /// Where the keys or the controller are: a cyan ring with a dark line around it. It slides to the next one.
    pub(super) fn ring(&mut self, p: &mut Painter, id: u32, r: Rect, radius: f32) {
        if self.mode == InputMode::Pointer || !self.highlighted(id) {
            return;
        }
        let a = [r.x, r.y, r.w, r.h];
        let token = SpringToken { k: 5200., ..SPRING_FOCUS };
        let [x, y, w, h] = std::array::from_fn(|i| self.spring(920 + i as u32, a[i], a[i], token));
        let r = Rect::new(x, y, w, h);
        p.border(r.inset(-5., -5.), BASE.alpha(0.8), 1.5, radius + 5., None);
        p.border(r.inset(-3.5, -3.5), CYAN, 2.5, radius + 3.5, None);
    }

    // ---- the picture ------------------------------------------------------------------------------------------

    /// The show's next moment, before the screen is painted.
    pub(super) fn step_slides(&mut self) {
        if !self.on_card {
            return;
        }
        let (root, game, art) = (self.root.clone(), self.game.clone(), self.art.clone());
        let quiet = Quiet {
            away: !self.in_front,
            busy: self.typing.is_some() || self.search_focused || self.down.is_some() || self.multi.typing.is_some() || self.launch.is_some(),
            reduced: self.reduced(),
        };
        let playing = self.cfg.ui.slideshow && !self.cfg.ui.slides_paused;
        let standing = move || load_artwork(&root, game.as_deref(), &art, "launcher_hero").unwrap_or_else(|| drawn_dusk(1920, 1200));
        let (now, hold) = (self.now(), self.hold());
        self.slides.step(now, hold, playing, quiet, standing);
        if self.smoke {
            self.slides.settle();
        }
        for line in std::mem::take(&mut self.slides.refused) {
            self.log(&format!("Slide skipped · {line}"));
        }
    }
    pub(super) fn hold(&self) -> f64 {
        self.cfg.ui.slide_seconds.clamp(5, 120) as f64
    }
    fn drifts(&self) -> bool {
        self.cfg.ui.slide_drift && self.level() == Level::Full && !self.reduced() && self.show_runs()
    }
    fn show_runs(&self) -> bool {
        self.cfg.ui.slideshow && !self.cfg.ui.slides_paused && self.slides.count() > 1
    }
    /// How long the window may wait for its next frame because of the picture, in ms (none: nothing moves).
    pub(crate) fn picture_wait(&self) -> Option<u32> {
        if !self.on_card || self.slides.stopped || self.launch.is_some() {
            return None;
        }
        if self.slides.changing() {
            return Some(0);
        }
        if self.slides.waiting() || self.slides.arriving() || self.slides.opening() {
            return Some(16);
        }
        if !self.in_front || !self.show_runs() {
            return None;
        }
        // The slow drift, about 30 times a second; without it only the dots and the time move.
        Some(if self.drifts() { 32 } else { 250 })
    }
    /// Where the two pictures lie in the window (`Slides::place`).
    pub(crate) fn places(&self) -> [[f32; 4]; 2] {
        let (w, h) = (self.packet.width() as f32, self.packet.height() as f32);
        let drift = self.cfg.ui.slide_drift && self.level() == Level::Full && !self.reduced() && self.slides.count() > 1;
        [false, true].map(|second| self.slides.place(second, w, h, drift, self.hold()))
    }
    /// The darkening of this screen, from how bright the picture is behind its text.
    pub(super) fn darkness(&self, x: f32, y: f32, s: f32, w: f32, h: f32) -> Dark {
        let part = |[x0, y0, x1, y1]: [f32; 4]| {
            let of = |p: &scenery::Picture| p.brightness(x0, y0, x1, y1);
            let a = self.slides.now.as_deref().map_or(0.3, of);
            let b = self.slides.next.as_deref().map_or(a, of);
            a + (b - a) * self.slides.mix()
        };
        if self.page == Page::Home {
            let (title, row) = (part([0., 0.4, 0.45, 0.8]), part([0., 0.8, 1., 1.]));
            Dark {
                left: [(x - 120.) * s, 760. * s, (0.24 / title.max(0.05)).clamp(0.22, 0.92)],
                low: [(y + 330.) * s, 440. * s, (0.2 / row.max(0.05)).clamp(0.3, 0.9)],
                all: 1.,
            }
        } else {
            let all = part([0., 0., 1., 1.]);
            Dark { left: [0., w, 1.], low: [h * 0.8, h * 0.2, 0.8], all: (0.17 / all.max(0.05)).clamp(0.22, 0.8) }
        }
    }

    // ---- top bar and bottom row -------------------------------------------------------------------------------

    pub(super) fn header(&mut self, p: &mut Painter, x: f32, y: f32) {
        // Two lines, as the artwork has it.
        self.title(p, lettering::Words::Name, x + 49., y + 39., 34.);
        self.title(p, lettering::Words::Build, x + 49., y + 73., 34.);
        if matches!(self.page, Page::Launching | Page::Crash) {
            return;
        }
        // Between the title and the pill on the right; nine tabs since the Characters and Benchmark pages.
        let bar = Rect::new(x + 270., y + 20., 744., 46.);
        self.pane(p, 0, bar, 23., 0.30, None);
        let pad = self.mode == InputMode::Gamepad;
        let edge = if pad { 44. } else { 10. };
        // The names get at least a 14 px gap each: smaller letters when they would not fit (with the pad's LB / RB).
        let full = TOP.map(|(t, _, _)| p.measure(t, tx(15.5, true), false)).iter().sum::<f32>();
        let room = bar.w - 2. * edge - 14. * TOP.len() as f32;
        let size = if full > room { (15.5 * room / full).max(12.5) } else { 15.5 };
        let widths = TOP.map(|(t, _, _)| p.measure(t, tx(size, true), false));
        let gap = (bar.w - 2. * edge - widths.iter().sum::<f32>()) / TOP.len() as f32;
        let mut left = bar.x + edge;
        let mut spots = [Rect::default(); TOP.len()];
        for (spot, w) in spots.iter_mut().zip(widths) {
            *spot = Rect::new(left, bar.y + 6., w + gap, 34.);
            left += w + gap;
        }
        if pad {
            for (at, name) in [(bar.x + 12., "LB"), (bar.right() - 40., "RB")] {
                let k = Rect::new(at, bar.y + 13., 28., 20.);
                p.rect(k, veil(0.14), 6.);
                p.border(k, veil(0.35), 1., 6., None);
                p.text_center(name, k.x + 14., k.y + 15., tx(14., true), WHITE);
            }
        }
        if let Some(t) = self.page.top() {
            // The light under the current one slides over.
            let to = spots[t];
            let lx = self.spring(TAB_X, to.x, to.x, SPRING_SNAP);
            let lw = self.spring(TAB_WIDTH, to.w, to.w, SPRING_SNAP);
            let light = Rect::new(lx, to.y, lw, to.h);
            p.rect(light, veil(0.22), 17.);
            p.border(light, veil(0.24), 1., 17., None);
        }
        for (i, ((t, id, _), r)) in TOP.into_iter().zip(spots).enumerate() {
            let on = self.page.top() == Some(i);
            self.light(p, id, r, 17.);
            let c = if on { WHITE } else { WHITE.alpha(0.9) };
            p.text_center(t, r.x + r.w * 0.5, r.y + 17. + size * 0.36, tx(size, true), c);
            p.hit(id, Part::Button, r);
            self.ring(p, id, r, 17.);
        }
        let right = Rect::new(x + 1026., y + 20., 206., 46.);
        self.pane(p, 0, right, 23., 0.30, None);
        let (light, words) = self.health_words();
        let area = Rect::new(right.x + 6., right.y + 6., 102., 34.);
        if self.page == Page::Health {
            p.rect(area, veil(0.13), 17.);
        }
        self.light(p, TOP_HEALTH, area, 17.);
        p.rect(Rect::new(right.x + 15., right.y + 18.5, 9., 9.), light, 4.5);
        say(p, &words, right.x + 30., right.y + 28.5, 15., WHITE);
        p.hit(TOP_HEALTH, Part::Button, area);
        self.ring(p, TOP_HEALTH, area, 17.);
        p.rect(Rect::new(right.x + 113., right.y + 11., 1., 24.), veil(0.25), 0.);
        for (id, at, sign, on) in [(TOP_SEARCH, 119., Icon::Search, false), (NAV + 8, 161., Icon::Wrench, self.page.is_tools())] {
            let r = Rect::new(right.x + at, right.y + 5., 38., 36.);
            if on {
                p.rect(r, veil(0.2), 18.);
            }
            self.light(p, id, r, 18.);
            icon(p, sign, r.x + 19., r.y + 18., WHITE);
            p.hit(id, Part::Button, r);
            self.ring(p, id, r, 18.);
        }
    }
    /// The health light and its words: green, amber or pink.
    pub(super) fn health_words(&self) -> (Rgba, String) {
        let Some(h) = &self.health else { return (SUB, "Checking".into()) };
        let bad = h.checks.iter().any(|c| c.severity == HealthSeverity::Critical);
        match h.issue_count() {
            0 => (GREEN, "All good".into()),
            n => (if bad { PINK } else { AMBER }, format!("{n} to fix")),
        }
    }
    /// The bottom row: what must be said on every page (a changed file, a running game), or the buttons' hints.
    pub(super) fn footer(&mut self, p: &mut Painter, x: f32, y: f32) {
        if matches!(self.page, Page::Launching | Page::Crash | Page::Setup(_)) {
            return;
        }
        let must = |b: &Banner| b.buttons.iter().any(|(id, _)| *id == EXT_RELOAD) || (self.game_running && b.buttons.is_empty());
        let line = if self.page == Page::Home { None } else { self.banners().into_iter().find(must) };
        match line {
            Some(b) => self.banner_strip(p, Rect::new(x + 48., y + 730., 980., 42.), &b),
            None => self.hints(p, x + 48., y + 752.),
        }
        self.show_controls(p, x, y);
    }
    fn hints(&mut self, p: &mut Painter, x: f32, cy: f32) {
        let list: &[(&str, &str)] = match self.page {
            Page::Home => &[("A", "Play"), ("X", "What's new"), ("Y", "Change preset")],
            Page::Presets => &[("A", "Pick"), ("X", "Better ray tracing"), ("Y", "Compare"), ("B", "Back")],
            Page::Mods => &[("A", "Pick"), ("X", "Folder"), ("Y", "Add mods"), ("B", "Back")],
            Page::Characters => &[("A", "Pick"), ("X", "Show friends"), ("Y", "Upload"), ("B", "Back")],
            Page::Achievements => &[("A", "Pick"), ("Y", "Import"), ("B", "Back")],
            page if page.list() => &[("A", "Change"), ("X", "Reset"), ("B", "Back")],
            _ => &[("A", "Pick"), ("B", "Back")],
        };
        if self.mode == InputMode::Gamepad {
            let mut left = x;
            for (k, what) in list {
                let r = Rect::new(left, cy - 11., 22., 22.);
                p.rect(r, BASE.alpha(0.45), 11.);
                p.border(r, WHITE.alpha(0.85), 1.3, 11., None);
                p.text_center(k, r.x + 11., cy + 5., tx(14., true), WHITE);
                say(p, what, left + 30., cy + 5., 15., WHITE);
                left += 30. + p.measure(what, tx(15., false), false) + 24.;
            }
        } else if self.page.list() {
            say(p, "Changes save as you make them", x + 2., cy + 5., 15., WHITE.alpha(0.92));
        } else if self.page == Page::Versions {
            say(p, core::brand::CREDIT, x + 2., cy + 5., 14., WHITE.alpha(0.85));
        }
    }
    /// The slideshow's dots, pause and next.
    fn show_controls(&mut self, p: &mut Painter, x: f32, y: f32) {
        let n = self.slides.count();
        if !self.on_card || n < 2 || !self.cfg.ui.slideshow {
            return;
        }
        let dots = n.min(8);
        let w = 34. + dots as f32 * 15. + 12. + 62.;
        let r = Rect::new(x + 1232. - w, y + 732., w, 40.);
        self.pane(p, 0, r, 20., 0.34, None);
        let at = self.slides.index() * dots / n;
        let mut left = r.x + 18.;
        for i in 0..dots {
            let long = i == at;
            let d = Rect::new(left, r.y + 16.5, if long { 20. } else { 7. }, 7.);
            p.rect(d, WHITE.alpha(if long { 0.35 } else { 0.6 }), 3.5);
            if long {
                p.rect(Rect::new(d.x, d.y, (d.w * self.slides.progress(self.hold())).max(7.), d.h), WHITE, 3.5);
            }
            left += d.w + 8.;
        }
        let pause = Rect::new(r.right() - 70., r.y + 4., 32., 32.);
        let next = Rect::new(r.right() - 38., r.y + 4., 32., 32.);
        for (id, b) in [(SLIDE_PAUSE, pause), (SLIDE_NEXT, next)] {
            self.light(p, id, b, 16.);
            p.hit(id, Part::Button, b);
            self.ring(p, id, b, 16.);
        }
        if self.cfg.ui.slides_paused {
            p.shape(Rect::new(pause.x + 11., pause.y + 10., 11., 12.), Shape::TriangleRight, WHITE);
        } else {
            for dx in [11., 18.] {
                p.rect(Rect::new(pause.x + dx, pause.y + 10., 3.2, 12.), WHITE, 1.);
            }
        }
        lines(p, &[[next.x + 13., next.y + 10.], [next.x + 19., next.y + 16.], [next.x + 13., next.y + 22.]], 2., WHITE);
    }

    // ---- tooltips ---------------------------------------------------------------------------------------------

    /// What the thing under the pointer or the focus does, and its small second line.
    pub(super) fn tip_of(&self, id: u32) -> Option<(String, String)> {
        if (ROW..TITLE).contains(&id) {
            let row = ROWS.get((id - ROW) as usize)?;
            let text = tips::tip(row.key);
            if text.is_empty() {
                return Some(("A setting of the game's own engine. Default leaves it as the game has it.".into(), row.help.into()));
            }
            return Some((text.into(), format!("{} {}", row.also(), row.help).trim().to_owned()));
        }
        if id == HOME_MUSIC || id == HOME_SHUFFLE {
            let now = self.music.silent().map_or_else(|| format!("Now playing: {}.", self.music.name()), |why| format!("{why}."));
            let missing: Vec<String> = self.music.missing.iter().map(|(i, w)| format!("{}: {w}.", larp_launcher::sound::TRACKS[*i].name)).collect();
            return Some(if id == HOME_MUSIC {
                (format!("Turns the launcher's music on or off. {now}"), "It goes quiet while the game runs.".into())
            } else {
                (format!("Plays another track. {now}"), missing.join(" "))
            });
        }
        let (text, small) = match id {
            BEER_RR => ("Sends reflections through NVIDIA's ray denoiser, so they look clean instead of grainy.", "Also turns on DLSS and Ray Reconstruction. Needs a restart."),
            TOP_HEALTH => ("Checks what this PC could trip over, such as the page file or an old driver.", ""),
            TOP_SEARCH => ("Finds any setting by its name.", "Ctrl+F or / also opens it."),
            SLIDE_PAUSE => ("Holds or continues the slideshow behind the launcher.", ""),
            SLIDE_NEXT => ("Shows the next picture.", ""),
            PRESET_COMPARE => ("Lists what this preset would change in your settings.", ""),
            PRESET_CUSTOM => ("Opens all settings, so you can change single ones.", ""),
            CACHE_CLEAR => ("Deletes prepared effects. The next start takes longer while they are made again.", ""),
            PRERELEASES => ("Also lists test versions. They may have new bugs.", ""),
            INCLUDE_SAVE => ("Puts your newest save into the bug report file.", "Nothing is sent by itself."),
            ALLOW_CUSTOM_EXE => ("Starts a larp.exe this launcher does not know, without checking it.", "Leave it off unless you built one yourself."),
            HEAP => ("Gives NVIDIA's driver more room for effects. Helps against crashes in long sessions.", ""),
            LARGE_PAGES => ("Lets the game keep its memory in larger pieces, which can help the processor a little.", "Asks Windows for administrator rights once."),
            MOD_CLEAN_LAUNCH => ("Starts the game without any mods, to see if one of them causes a problem.", ""),
            LOOK_TINT => ("How strongly the glass is tinted. More is easier to read, less shows more of the picture.", ""),
            LOOK_DRIFT => ("Lets the pictures move very slowly while they are shown.", ""),
            _ => return None,
        };
        Some((text.into(), small.into()))
    }
    /// The tooltip, over everything else, once the pointer (or the focus) has rested.
    pub(super) fn tooltip(&mut self, p: &mut Painter) {
        let id = if self.mode == InputMode::Pointer { self.hover.unwrap_or(0) } else { self.focus };
        let now = self.now();
        if self.tip.0 != id {
            // On to the next one while one is open: no new wait.
            self.tip = (id, if self.tip_open { now - 10. } else { now });
            self.tip_closed = false;
        }
        self.tip_open = false;
        let shown = self.cfg.ui.tooltips && !self.tip_closed && self.launch.is_none() && (!self.smoke || self.tip_now);
        let Some((text, small)) = shown.then(|| self.tip_of(id)).flatten() else { return };
        let Some(at) = self.hits.iter().find(|h| h.node == id).map(|h| h.rect.scaled(1. / p.s)) else { return };
        let wait = if self.mode == InputMode::Pointer { 0.4 } else { 0.6 };
        if now - self.tip.1 < wait && !self.tip_now {
            self.tip_due = true;
            return;
        }
        self.tip_open = true;
        let (w, h) = (p.full_w(), p.full_h());
        let (max, tt, ts) = (356., tx(15., false), tx(14., false));
        let tw = p.measure(&text, tt, false).max(p.measure(&small, ts, false)).min(max);
        let bw = tw + 38.;
        let bh = p.wrapped_height(&text, max, tt) + if small.is_empty() { 0. } else { p.wrapped_height(&small, max, ts) + 1. } + 22.;
        let under = if at.bottom() + bh + 8. < h - 8. { at.bottom() + 6. } else { at.y - bh - 6. };
        // In a row's empty middle; else under it, or over it.
        let (bx, by) = match self.row_free.filter(|(r, _, _)| *r == id) {
            Some((_, a, b)) if b - a >= bw + 12. => (a + ((b - a - bw) * 0.5).min(60.), at.y + at.h * 0.5 - bh * 0.5),
            Some(_) => (at.x + 18., under),
            None => (at.x + at.w * 0.5 - bw * 0.5, under),
        };
        let r = Rect::new(bx.clamp(8., (w - bw - 8.).max(8.)), by.clamp(8., (h - bh - 8.).max(8.)), bw, bh);
        for (grow, a) in [(7., 0.10), (3.5, 0.16), (1.5, 0.22)] {
            let shade = Rect::new(r.x - grow, r.y - grow + 4., r.w + 2. * grow, r.h + 2. * grow);
            p.rect(shade, Rgba::hex(0x000000).alpha(a), 18. + grow);
        }
        p.rect(r, Rgba::hex(0x2d2450).with_alpha(248), 18.);
        p.gradient(r, [veil(0.09), veil(0.), veil(0.02)], 180., 18.);
        p.border(r, veil(0.4), 1., 18., None);
        let end = p.wrap(&text, r.x + 19., r.y + 27., max, tt, WHITE);
        if !small.is_empty() {
            p.wrap(&small, r.x + 19., end + 21., max, ts, SUB);
        }
    }
}
