//! New Year in the launcher: "Happy New Year 2027!!!" on the Home page from December 26 through January 7, and
//! fireworks when the clock strikes twelve on New Year's night if the launcher is open, else the first time it is
//! opened after. No switch: the PC's own date turns it on, every year, with that year's number. Drawn over the page,
//! never hit-tested, so nothing under it changes. It moves at 30 fps and only while the launcher is on screen; with
//! reduced motion the words stand still and nothing bursts.
use super::*;

/// The PC's local date and time (what the clock in the taskbar shows).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Local {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl Local {
    pub fn now() -> Local {
        #[cfg(windows)]
        {
            // SAFETY: fills a SYSTEMTIME on the stack.
            let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
            Local {
                year: t.wYear,
                month: t.wMonth as u8,
                day: t.wDay as u8,
                hour: t.wHour as u8,
                minute: t.wMinute as u8,
                second: t.wSecond as u8,
            }
        }
        #[cfg(not(windows))]
        Local { year: 2000, month: 6, day: 1, hour: 12, minute: 0, second: 0 }
    }
    /// The new year the Home page wishes a happy one: from December 26 through January 7.
    fn greets(self) -> Option<u16> {
        match (self.month, self.day) {
            (12, 26..) => Some(self.year + 1),
            (1, ..=7) => Some(self.year),
            _ => None,
        }
    }
    /// New Year's show time: from twelve on New Year's night through January (owner, 2026-12-23: at twelve if the
    /// launcher is open, else the first time it is opened after; once a year).
    fn new_year(self) -> bool {
        self.month == 1
    }
}

/// How long the fireworks go on, in seconds.
pub const SHOW: f64 = 31.;

pub struct Holiday {
    /// Where the launcher keeps the last New Year whose show was seen, so it plays once a year; and that year.
    pub seen_file: Option<std::path::PathBuf>,
    seen: Option<u16>,
    /// When (on the launcher's clock) the fireworks began, and for which new year.
    show: Option<(f64, u16)>,
    /// The animation's time, kept while the launcher is not in front so nothing jumps.
    t: f64,
    last: Option<f64>,
    /// The greeting is on this frame's page.
    greeted: bool,
    /// Tests: the date to use instead of the PC's.
    pub clock: Option<Local>,
}

impl Default for Holiday {
    fn default() -> Self {
        // Tests draw a June day unless they set one, so their pictures stay the same all year.
        let clock = cfg!(test).then_some(Local { year: 2027, month: 6, day: 1, hour: 12, minute: 0, second: 0 });
        Holiday { seen_file: None, seen: None, show: None, t: 0., last: None, greeted: false, clock }
    }
}

impl Holiday {
    /// When the fireworks began (the launcher's clock), while they go on.
    pub fn show_from(&self, now: f64) -> Option<f64> {
        self.show.filter(|(from, _)| now - from < SHOW).map(|(from, _)| from)
    }
    /// Tests: the fireworks as if they began at `from` on the launcher's clock.
    #[cfg(test)]
    pub fn begin_show(&mut self, from: f64, year: u16) {
        self.show = Some((from, year));
    }
    /// "Happy New Year 2027!!!" in the empty sky of the Home page. Not during the show, which has the words itself.
    pub fn greeting(&mut self, p: &mut Painter, cx: f32, y: f32, now: f64) {
        let year = self.clock.unwrap_or_else(Local::now).greets();
        if let Some(year) = year.filter(|_| self.show_from(now).is_none()) {
            festive(p, "\u{E000}", false, cx, y, 74., self.t as f32, 1., 30);
            if let Some(year) = year_word(year) {
                festive(p, &format!("{year}\u{E001}"), true, cx, y + 98., 90., self.t as f32 + 0.5, 1., 30);
            }
            self.greeted = true;
        }
    }
    /// Fireworks over the page, and the greeting's time; whether it is moving (the caller asks for the next frame in 33 ms).
    pub fn paint(&mut self, p: &mut Painter, w: f32, h: f32, now: f64, moving: bool) -> bool {
        let local = self.clock.unwrap_or_else(Local::now);
        // Once a year: at twelve if the launcher is open, else the first time it is on screen after.
        if local.new_year() && moving && self.show.is_none() {
            let file = self.seen_file.clone();
            let seen = *self.seen.get_or_insert_with(|| {
                file.and_then(|f| std::fs::read_to_string(f).ok()).and_then(|s| s.trim().parse().ok()).unwrap_or(0)
            });
            if seen < local.year {
                self.show = Some((now, local.year));
                self.seen = Some(local.year);
                if let Some(f) = &self.seen_file {
                    if let Some(dir) = f.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    let _ = std::fs::write(f, local.year.to_string());
                }
            }
        }
        let show = self.show.filter(|(from, _)| now - from < SHOW);
        let greeted = std::mem::take(&mut self.greeted);
        if !greeted && show.is_none() {
            self.last = None;
            return false;
        }
        // The animation's own clock stands still while the launcher is minimized (or with reduced motion).
        if moving && let Some(last) = self.last {
            self.t += (now - last).clamp(0., 0.1);
        }
        self.last = Some(now);
        if let Some((from, year)) = show {
            fireworks(p, w, h, now - from, year, moving);
            return true;
        }
        moving
    }
}

const WHITE_HEX: u32 = 0xffffff;
use std::f32::consts::{PI, TAU};

/// A fixed number in 0..1 for each (i, salt): the same flake looks the same every frame.
fn rand(i: u32, salt: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0., 1.);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Rgba { r: m(a.r, b.r), g: m(a.g, b.g), b: m(a.b, b.b), a: m(a.a, b.a) }
}

fn dot(p: &mut Painter, x: f32, y: f32, r: f32, color: Rgba) {
    p.rect(Rect::new(x - r, y - r, 2. * r, 2. * r), color, r);
}

/// Soft light round a point: five faint discs, each smaller, so it fades out instead of ending in an edge.
fn glow(p: &mut Painter, x: f32, y: f32, r: f32, color: Rgba, a: f32) {
    for k in 0..5 {
        dot(p, x, y, r * (1. - k as f32 * 0.19), color.alpha(a * 0.2));
    }
}

/// Words for New Year in the title's lettering and style (`lettering.rs`): a thick black edge, its shadow to the
/// lower right, white or filled from gold to coral to pink with a gloss from above; then a shine sweeping across and
/// sparkles twinkling round them. `size` is the em; a letter is 0.72 of it high.
/// The year as one fixed word of the title's font, which has 2026 through 2050.
fn year_word(year: u16) -> Option<char> {
    year.checked_sub(2026).filter(|n| *n < 25).and_then(|n| char::from_u32(0xE100 + n as u32))
}

fn festive(p: &mut Painter, s: &str, colored: bool, cx: f32, base: f32, size: f32, t: f32, a: f32, spare: usize) {
    let black = Rgba::hex(0);
    let white = Rgba::hex(WHITE_HEX);
    // Its width, drawn nowhere first.
    let width = p.lettering(s, -100_000., -100_000., size, black.alpha(0.));
    let x = cx - width / 2.;
    // In the artwork a letter is 164 high, the edge 14 wide, and the shadow 6 further right and 8 further down.
    let unit = size * 0.72 / 164.;
    let edge = (14. * unit).max(1.3);
    for (dx, dy) in [(6. * unit, 8. * unit), (0., 0.)] {
        for k in 0..20 {
            let r = TAU * k as f32 / 20.;
            p.lettering(s, x + dx + r.cos() * edge, base + dy + r.sin() * edge, size, black.alpha(a));
        }
    }
    let grad = super::paint::GRAD;
    let tone = |u: f32| if u < 0.5 { mix(grad[0], grad[1], u * 2.) } else { mix(grad[1], grad[2], u * 2. - 1.) };
    if colored {
        // Up to 20 bands, from the clips the page left (64 in all), keeping 6 for the gloss, the shine and the page's own.
        let bands = 20.min(p.clips_left().saturating_sub(spare));
        if bands < 4 {
            p.lettering(s, x, base, size, tone(0.5).alpha(a));
            return;
        }
        let step = width / bands as f32;
        for i in 0..bands {
            p.push_clip(Rect::new(x + i as f32 * step, base - size, step + 0.5, size * 1.4));
            p.lettering(s, x, base, size, tone((i as f32 + 0.5) / bands as f32).alpha(a));
            p.pop_clip();
        }
    } else {
        p.lettering(s, x, base, size, white.alpha(a));
    }
    // Lit from above: a gloss over the upper part.
    if colored {
        for i in 0..2 {
            let band = size * 0.15;
            p.push_clip(Rect::new(x, base - size * 0.72 + i as f32 * band, width, band));
            p.lettering(s, x, base, size, white.alpha((0.28 - 0.12 * i as f32) * a));
            p.pop_clip();
        }
    }
    // A shine sweeping across now and then.
    let sweep = (t * 0.42).rem_euclid(2.2) - 0.3;
    if (-0.1..1.1).contains(&sweep) {
        p.push_clip(Rect::new(x + width * (sweep - 0.05), base - size, width * 0.1, size * 1.4));
        p.lettering(s, x, base, size, Rgba::hex(0xfff6e0).alpha(0.6 * a));
        p.pop_clip();
    }
    for k in 0..8 {
        let sx = x - size * 0.2 + rand(k, 70) * (width + size * 0.4);
        let sy = base - size * (0.78 + rand(k, 71) * 0.2) + if k % 2 == 0 { size * 0.85 } else { 0. };
        let tw = (0.5 + 0.5 * (t * (1.6 + rand(k, 72) * 1.8) + rand(k, 73) * TAU).sin()).powi(3);
        sparkle(p, sx, sy, (3. + rand(k, 74) * 5.) * (0.4 + 0.6 * tw), a * tw);
    }
}

/// A four-pointed sparkle.
fn sparkle(p: &mut Painter, x: f32, y: f32, r: f32, a: f32) {
    if a <= 0.02 {
        return;
    }
    let white = Rgba::hex(0xfff8e8);
    glow(p, x, y, r * 1.4, white, 0.35 * a);
    p.segment([x - r * 1.6, y], [x + r * 1.6, y], 1.1, white.alpha(0.9 * a));
    p.segment([x, y - r * 1.6], [x, y + r * 1.6], 1.1, white.alpha(0.9 * a));
    p.segment([x - r * 0.6, y - r * 0.6], [x + r * 0.6, y + r * 0.6], 0.8, white.alpha(0.5 * a));
    p.segment([x - r * 0.6, y + r * 0.6], [x + r * 0.6, y - r * 0.6], 0.8, white.alpha(0.5 * a));
    dot(p, x, y, 1.2, white.alpha(a));
}

/// The kinds of shell, as display fireworks are made.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// A ball of coloured stars, with a heart of another colour.
    Peony,
    /// Like the peony but every star leaves a long trail of sparks.
    Chrysanthemum,
    /// Gold stars that droop and hang like a willow's branches, glittering.
    Willow,
    /// A flat ring, seen a little from the side, with a small ball inside.
    Ring,
    /// Stars that each split in four halfway out.
    Crossette,
    /// A few thick comets, like a palm tree's fronds.
    Palm,
    /// Gold stars that end in a crackling cloud of white flashes.
    Crackle,
}

/// One shell of the show; places are fractions of the window, so the sounds can be worked out without it.
#[derive(Clone, Copy, Debug)]
pub struct Shell {
    /// Seconds after twelve it goes up, and how long it climbs.
    pub at: f32,
    pub rise: f32,
    pub kind: Kind,
    /// Where it bursts (fractions of the window's width and height) and where it left the ground.
    pub x: f32,
    pub y: f32,
    pub from: f32,
    /// Far shells are small and dim, behind the others.
    pub far: bool,
    /// Its size: the stars' speed in px/s at full size.
    pub speed: f32,
    color: u32,
    heart: u32,
}

const MAIN: u32 = 46;
const FINALE: u32 = 26;
const FAR: u32 = 40;
const SHELL_COLORS: [u32; 8] = [0xff3047, 0x39e07a, 0xffc23d, 0x4fa8ff, 0xd56bff, 0x4fe8f0, 0xff6fb5, 0xf4f4ff];

/// Every shell of the show, the same each year: a burst behind the words to open, shells all round "Happy New Year"
/// (on an oval about the words, never on them), small far ones in the background all along, and a finale that
/// fills the sky in the last seconds.
pub fn shells() -> impl Iterator<Item = Shell> {
    (0..MAIN + FINALE + FAR).map(|k| {
        let r = |salt| rand(k, salt);
        let kinds = [Kind::Peony, Kind::Chrysanthemum, Kind::Willow, Kind::Ring, Kind::Crossette, Kind::Palm, Kind::Crackle];
        let mut kind = kinds[(r(1) * kinds.len() as f32) as usize % kinds.len()];
        let color = SHELL_COLORS[(r(2) * 8.) as usize % 8];
        let heart = if r(3) < 0.5 { 0xfff3d6 } else { SHELL_COLORS[(r(4) * 8.) as usize % 8] };
        let (at, far, x, y, speed);
        if k < MAIN + FINALE {
            let finale = k >= MAIN;
            at = if finale { 24. + (k - MAIN) as f32 * 0.17 + r(5) * 0.12 } else { 0.25 + k as f32 * 0.5 + r(5) * 0.35 };
            far = false;
            // Round the words: an oval about them, on any side but most often above, where the sky is.
            let a = if k == 0 { -PI / 2. } else { -PI / 2. + (r(6) - 0.5) * PI * if r(7) < 0.7 { 1.3 } else { 2. } };
            let (rx, ry) = if k == 0 { (0., 0.26) } else { (0.27 + r(8) * 0.16, 0.24 + r(9) * 0.14) };
            x = (0.5 + a.cos() * rx).clamp(0.08, 0.92);
            y = (0.53 + a.sin() * ry).clamp(0.1, 0.8);
            speed = if k == 0 { 190. } else { 120. + r(10) * 70. } * if finale { 0.9 } else { 1. };
            if k == 0 {
                kind = Kind::Willow;
            }
        } else {
            let i = k - MAIN - FINALE;
            at = 0.5 + i as f32 * 0.66 + r(5) * 0.5;
            far = true;
            x = 0.05 + r(6) * 0.9;
            y = 0.12 + r(7) * 0.38;
            speed = 55. + r(10) * 30.;
            if kind == Kind::Palm || kind == Kind::Crossette {
                kind = Kind::Peony;
            }
        }
        let rise = if far { 1.3 + r(11) * 0.4 } else { 0.85 + (1. - y) * 0.5 + r(11) * 0.2 };
        Shell { at, rise, kind, x, y, from: (x + (r(12) - 0.5) * 0.06).clamp(0.02, 0.98), far, speed, color, heart }
    })
}

/// The show's sounds, from the same shells as the pictures: each rocket's whoosh (a third of them whistling), its
/// boom (far ones softer and a moment late, as sound is), the crackle of glitter and the sizzle of willows.
pub fn cues() -> Vec<larp_launcher::sound::Cue> {
    use larp_launcher::sound::{Bang, Cue};
    let mut v = Vec::new();
    for (k, sh) in shells().enumerate() {
        let pan = (sh.x - 0.5) * 1.6;
        let near = if sh.far { 0.33 } else { 0.75 + 0.25 * rand(k as u32, 90) };
        let burst = sh.at + sh.rise;
        v.push(Cue { at: sh.at, what: Bang::Launch { rise: sh.rise, whistle: !sh.far && rand(k as u32, 91) < 0.35 }, pan: (sh.from - 0.5) * 1.6, near: near * 0.8 });
        v.push(Cue { at: burst + if sh.far { 0.45 } else { 0.05 }, what: Bang::Boom, pan, near });
        match sh.kind {
            Kind::Crackle => v.push(Cue { at: burst + sh.life() * 0.55, what: Bang::Crackle, pan, near }),
            Kind::Willow => v.push(Cue { at: burst + 0.3, what: Bang::Sizzle, pan, near }),
            _ => {}
        }
    }
    v
}

impl Shell {
    /// How long its stars live once it has burst.
    pub fn life(&self) -> f32 {
        match self.kind {
            Kind::Willow => 3.4,
            Kind::Chrysanthemum => 2.4,
            Kind::Crackle => 2.6,
            Kind::Palm => 2.2,
            _ => 1.9,
        }
    }
}

/// Fireworks for `SHOW` seconds after twelve over a dimmed page. Rockets climb on a wavering trail of sparks and
/// burst into one of seven kinds of shell; each burst lights the sky and leaves smoke drifting where it was. Stars
/// are pulled by gravity and slowed by the air, leave streaks or long spark trails, and glitter as they die. Far
/// shells keep going off in the background the whole time; the words sit in front of it all.
fn fireworks(p: &mut Painter, w: f32, h: f32, s: f64, year: u16, moving: bool) {
    let s = s as f32;
    let fade = (s / 0.8).min(1.) * ((SHOW as f32 - s) / 2.).clamp(0., 1.);
    p.rect(Rect::new(0., 0., w, h), Rgba::hex(0x05030c).alpha(0.55 * fade), 0.);
    if moving {
        // The sky lit by the bursts of the moment.
        let mut light = 0.;
        let mut tint = Rgba::hex(0xfff0d8);
        for sh in shells() {
            let b = s - sh.at - sh.rise;
            if (0. ..0.6).contains(&b) {
                let f = (1. - b / 0.6).powi(2) * if sh.far { 0.25 } else { 1. };
                if f > light {
                    tint = Rgba::hex(sh.color);
                }
                light += f;
            }
        }
        if light > 0. {
            p.rect(Rect::new(0., 0., w, h), mix(Rgba::hex(0xfff0d8), tint, 0.5).alpha((0.025 * light).min(0.05) * fade), 0.);
        }
        // Far ones first, then the near ones in front. Each shell takes at most ~1000 quads; with less room left it
        // draws fewer trails, and past the budget (room kept for the words) a shell is left out rather than the page.
        for far in [true, false] {
            for (k, sh) in shells().enumerate() {
                let left = p.quads_left();
                if sh.far == far && left > 3000 {
                    shell(p, w, h, s - sh.at, &sh, k as u32, left > 7000);
                }
            }
        }
    }
    let text_in = ((s - 0.8) / 1.2).clamp(0., 1.) * fade;
    if text_in > 0. {
        // In the title's own lettering and style, as the logo has it: the first line white, the second from gold to
        // pink (BetterLarpTitle.ttf holds both as fixed words: tools/make-title-font.py --words).
        let base = h * 0.5;
        festive(p, "\u{E000}", false, w / 2., base, 62., s, text_in, 6);
        if let Some(year) = year_word(year) {
            festive(p, &year.to_string(), true, w / 2., base + 92., 96., s + 0.7, text_in, 6);
        }
    }
}

/// One shell `u` seconds after it went up.
fn shell(p: &mut Painter, w: f32, h: f32, u: f32, sh: &Shell, k: u32, fine: bool) {
    if u < 0. || u > sh.rise + sh.life() + 4. {
        return;
    }
    let scale = (w / 1280.).clamp(0.7, 1.6);
    let (tx, ty, x0) = (sh.x * w, sh.y * h, sh.from * w);
    let dim = if sh.far { 0.55 } else { 1. };
    let color = Rgba::hex(sh.color);
    let spark = Rgba::hex(0xffd59a);
    // Climbing: eases off as it nears the top, wavering a little.
    let path = |v: f32| {
        let v = v.clamp(0., 1.);
        let e = 1. - (1. - v).powi(2);
        let wave = (v * 9. + k as f32).sin() * 3. * v;
        [x0 + (tx - x0) * e + wave, h + 10. + (ty - h - 10.) * e]
    };
    if u < sh.rise {
        let v = u / sh.rise;
        let head = path(v);
        p.segment(path(v - 0.07), head, if sh.far { 1. } else { 1.6 }, spark.alpha(0.5 * dim));
        dot(p, head[0], head[1], if sh.far { 1.3 } else { 2.2 }, Rgba::hex(0xfff2d6).alpha(dim));
        if !sh.far {
            dot(p, head[0], head[1], 5., spark.alpha(0.12));
            for j in 0..7u32 {
                let q = path(v - 0.03 - j as f32 * 0.035);
                let fall = j as f32 * 2.5;
                let jit = (rand(k * 31 + j, (u * 30.) as u32) - 0.5) * (2. + j as f32 * 1.5);
                dot(p, q[0] + jit, q[1] + fall, 1.1 - j as f32 * 0.1, spark.alpha((0.75 - j as f32 * 0.1) * rand(k + j, (u * 25.) as u32).max(0.3)));
            }
        }
        return;
    }
    let b = u - sh.rise;
    let life = sh.life();
    // Smoke where it burst, drifting with the wind and fading over four seconds.
    if !sh.far && b < life + 4. {
        let a = (b / 0.5).min(1.) * (1. - b / (life + 4.)).max(0.);
        for j in 0..3u32 {
            let dx = (rand(k, 40 + j) - 0.5) * 60. * scale + b * 6.;
            let dy = (rand(k, 43 + j) - 0.5) * 40. * scale + b * 3.;
            glow(p, tx + dx, ty + dy, (40. + 15. * b) * scale, Rgba::hex(0x8a8496), 0.09 * a);
        }
    }
    if b > life {
        return;
    }
    let left = 1. - b / life;
    // The flash.
    if b < 0.25 {
        let f = 1. - b / 0.25;
        glow(p, tx, ty, (if sh.far { 30. } else { 70. }) * scale * (0.6 + 0.4 * f), color, 0.18 * f * dim);
        glow(p, tx, ty, (if sh.far { 7. } else { 14. }) * scale * f.max(0.3), Rgba::hex(0xfff8ec), 0.9 * f * dim);
    }
    let (gravity, drag) = match sh.kind {
        Kind::Willow => (34., 1.5),
        Kind::Palm => (40., 1.2),
        _ => (44., 1.9),
    };
    let gravity = gravity * if sh.far { 0.5 } else { 1. } * scale;
    let speed = sh.speed * scale;
    let place = |dir: [f32; 2], sp: f32, t: f32| {
        let t = t.max(0.);
        let d = sp * (1. - (-drag * t).exp()) / drag;
        [tx + dir[0] * d, ty + dir[1] * d + 0.5 * gravity * t * t]
    };
    let hot = (1. - b / 0.4).clamp(0., 1.);
    let gold = Rgba::hex(0xffb43a);
    let tint = if matches!(sh.kind, Kind::Willow | Kind::Crackle) { gold } else { color };
    let fade = left.powf(if sh.kind == Kind::Willow { 0.8 } else { 1.25 }) * dim;
    let stars = match (sh.kind, sh.far) {
        (Kind::Palm, _) => 9,
        (_, true) => 34,
        (Kind::Ring, _) => 44,
        (Kind::Crossette, _) => 16,
        _ => if fine { 64 } else { 40 },
    };
    // A ring seen a little from the side.
    let tilt = rand(k, 50) * PI;
    let flat = 0.25 + rand(k, 51) * 0.45;
    for i in 0..stars {
        let n = k * 211 + i;
        // A point on a ball, seen from in front: stars nearer the middle are ones flying towards the eye.
        let (dir, sp) = if sh.kind == Kind::Ring {
            let a = i as f32 / stars as f32 * TAU;
            let (x, y) = (a.cos(), a.sin() * flat);
            ([x * tilt.cos() - y * tilt.sin(), x * tilt.sin() + y * tilt.cos()], speed)
        } else {
            let a = i as f32 / stars as f32 * TAU + (rand(n, 52) - 0.5) * 0.3;
            let c = rand(n, 53) * 2. - 1.;
            let along = if sh.kind == Kind::Palm { 0.85 + 0.15 * rand(n, 54) } else { (1. - c * c).sqrt() };
            ([a.cos(), a.sin()], speed * along * (0.92 + 0.08 * rand(n, 55)))
        };
        let head = place(dir, sp, b);
        let star = mix(tint, Rgba::hex(0xfff6e6), hot);
        let flick = if left < 0.4 { 0.3 + 0.7 * rand(n, (b * 26.) as u32) } else { 1. };
        match sh.kind {
            Kind::Chrysanthemum | Kind::Willow | Kind::Palm if !sh.far => {
                // A trail of sparks behind each star, its newest part brightest.
                let (steps, gap) = match sh.kind {
                    Kind::Willow => (if fine { 5 } else { 3 }, 0.14),
                    Kind::Palm => (6, 0.07),
                    _ => (if fine { 4 } else { 3 }, 0.07),
                };
                let mut at = head;
                for j in 1..=steps {
                    let back = place(dir, sp, b - j as f32 * gap);
                    let a = fade * (1. - j as f32 / (steps + 1) as f32) * 0.55;
                    let width = if sh.kind == Kind::Palm { 2.6 } else { 1.2 } * (1. - j as f32 * 0.1);
                    p.segment(back, at, width.max(0.5), tint.alpha(a));
                    at = back;
                }
                if fine && i % 2 == 0 {
                    // Loose sparks falling off the trail.
                    let q = place(dir, sp, b - 0.2 - rand(n, (b * 12.) as u32) * 0.2);
                    dot(p, q[0], q[1] + 3., 0.8, spark.alpha(0.6 * fade * flick));
                }
            }
            _ => {
                let back = place(dir, sp, b - 0.1);
                p.segment(back, head, 1.1 * (0.6 + 0.4 * left), tint.alpha(0.42 * fade));
            }
        }
        if sh.kind == Kind::Crossette && b > 0.55 {
            // Each star splits in four, each part flying off at a right angle to the next.
            let at = place(dir, sp, 0.55);
            let c = b - 0.55;
            let base = dir[1].atan2(dir[0]) + PI / 4.;
            for q in 0..4 {
                let a = base + q as f32 * PI / 2.;
                let d = 70. * scale * (1. - (-2.2 * c).exp()) / 2.2;
                let e = 70. * scale * (1. - (-2.2 * (c - 0.08).max(0.)).exp()) / 2.2;
                let to = [at[0] + a.cos() * d, at[1] + a.sin() * d + 0.5 * gravity * c * c];
                let fr = [at[0] + a.cos() * e, at[1] + a.sin() * e + 0.5 * gravity * c * c];
                p.segment(fr, to, 1., tint.alpha(0.5 * fade));
                dot(p, to[0], to[1], 1.5, star.alpha(fade * flick));
            }
            continue;
        }
        if sh.kind == Kind::Crackle && left < 0.45 {
            // The crackle: white flashes popping round where each star went out.
            for q in 0..2u32 {
                let tick = (b * 18.) as u32 + q * 7;
                if rand(n + q, tick) < 0.45 {
                    let ox = (rand(n + q, tick + 1) - 0.5) * 16.;
                    let oy = (rand(n + q, tick + 2) - 0.5) * 16.;
                    sparkle(p, head[0] + ox, head[1] + oy, 2.5 + rand(n, tick) * 2., left * 2.2);
                }
            }
            continue;
        }
        dot(p, head[0], head[1], 3.2 * (0.5 + 0.5 * left), tint.alpha(0.08 * fade));
        dot(p, head[0], head[1], (1.5 + 0.7 * left) * if sh.far { 0.7 } else { 1. }, star.alpha(fade * flick));
    }
    // A heart of another colour in the middle of peonies and rings.
    if matches!(sh.kind, Kind::Peony | Kind::Ring) && !sh.far {
        let heart = Rgba::hex(sh.heart);
        for i in 0..20u32 {
            let n = k * 97 + i;
            let a = i as f32 / 20. * TAU + rand(n, 60);
            let c = rand(n, 61) * 2. - 1.;
            let head = place([a.cos(), a.sin()], speed * 0.42 * (1. - c * c).sqrt(), b);
            dot(p, head[0], head[1], 1.4 + 0.5 * left, heart.alpha(fade * if left < 0.4 { rand(n, (b * 26.) as u32) } else { 1. }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(month: u8, day: u8, hour: u8, minute: u8) -> Local {
        Local { year: 2027, month, day, hour, minute, second: 0 }
    }
    #[test]
    fn the_greeting_is_for_the_year_that_comes_then_the_year_that_came() {
        assert_eq!(at(12, 25, 23, 59).greets(), None);
        assert_eq!(at(12, 26, 0, 0).greets(), Some(2028));
        assert_eq!(at(12, 31, 23, 59).greets(), Some(2028));
        assert_eq!(at(1, 1, 0, 0).greets(), Some(2027));
        assert_eq!(at(1, 7, 23, 59).greets(), Some(2027));
        assert_eq!(at(1, 8, 0, 0).greets(), None);
        assert_eq!(at(11, 30, 12, 0).greets(), None);
    }
    #[test]
    fn the_new_years_show_is_due_in_january() {
        assert!(at(1, 1, 0, 0).new_year());
        assert!(at(1, 20, 9, 0).new_year());
        assert!(!at(12, 31, 23, 59).new_year());
        assert!(!at(2, 1, 0, 0).new_year());
    }
    /// Listening copies of the sounds, written when LMB_SHOT names a folder.
    #[test]
    fn the_sounds_can_be_heard() {
        use larp_launcher::sound::*;
        let cues = cues();
        assert!(cues.len() > 200);
        let Some(dir) = std::env::var_os("LMB_SHOT") else { return };
        let dir = std::path::PathBuf::from(dir);
        write_wav(&dir.join("fireworks.wav"), &mut ShowTrack(Show::new(cues, 0.)), SHOW as f32).unwrap();
    }
    #[test]
    fn sparks_look_the_same_each_frame() {
        assert_eq!(rand(7, 3), rand(7, 3));
        assert!((0..1000).all(|i| (0. ..1.).contains(&rand(i, 5))));
    }
}
