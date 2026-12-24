//! The launcher's sounds (owner, 2026-12-23): music you can turn on and off on the main screen and shuffle between
//! tracks, and the New Year's firework sounds, which play with the fireworks and are no track of their own.
//!
//! Everything here is made while it plays, from code: a fire crackling in the hearth under carols that are old
//! enough to belong to everyone (Jingle Bells, Silent Night, Deck the Halls, We Wish You a Merry Christmas), played
//! on a music box, an electric piano, a soft bass, warm strings and sleigh bells; and fireworks that whoosh up, boom
//! and crackle. No recording ships with the launcher.
//!
//! **Adding a track:** write a `fn(&Path) -> Result<Box<dyn Track>, String>` that makes it (the path is the game's
//! folder, for tracks read from the player's own game), and add a line to [`TRACKS`] saying when it opens ([`First`]). That is all: the shuffle,
//! the button and the saved choice take it from there.
use std::f32::consts::TAU;
use std::path::Path;

/// Samples a second, per channel.
pub const RATE: u32 = 48_000;
const DT: f32 = 1. / RATE as f32;

/// Something that plays: fills `out` with the next stereo samples, about -1..1.
pub trait Track: Send {
    fn fill(&mut self, out: &mut [[f32; 2]]);
}

/// When a track is the one the launcher opens with (owner, 2026-12-23): the Christmas music in the holidays, the
/// game's pause menu music the rest of the year. Shuffle still goes to any track.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum First {
    /// December 23 through New Year's Eve.
    Christmas,
    /// The rest of the year.
    OtherDays,
    /// Only by Shuffle.
    Never,
}

/// A track of the music shuffle.
pub struct TrackInfo {
    pub name: &'static str,
    pub first: First,
    /// Makes it, or says why it cannot play on this PC. `game` is the game's folder, if the launcher knows it.
    pub make: fn(game: Option<&Path>) -> Result<Box<dyn Track>, String>,
}

/// The music shuffle's tracks, in order. Add a line to add a track.
pub const TRACKS: &[TrackInfo] = &[
    TrackInfo { name: "Christmas by the fire", first: First::Christmas, make: |_| Ok(Box::new(Fireside::new(0x5eed))) },
    TrackInfo { name: "The game's pause menu music", first: First::OtherDays, make: pause_menu },
];

/// Where the engine keeps the game's pause menu music once this PC's game has played it (larp-hle `music_tap.rs`).
pub fn pause_menu_file() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("LarpLauncher").join("music").join("pause-menu.wav"))
}

/// The game's own pause-menu music, as this PC's game played it (owner, 2026-12-23): when the player sits in the
/// game's pause menu, the engine keeps what it decoded for it on this PC, and the launcher plays it from there. Never
/// a copy shipped with the launcher or fetched from anywhere else, and the game's archives are never opened.
fn pause_menu(_game: Option<&Path>) -> Result<Box<dyn Track>, String> {
    let missing = || "The pause menu music comes once you've sat in the game's pause menu for a minute".to_string();
    let path = pause_menu_file().ok_or_else(missing)?;
    WavLoop::open(&path).map(|w| Box::new(w) as Box<dyn Track>).map_err(|_| missing())
}

/// A 48 kHz 16-bit stereo WAV played round and round from the disk (never all in memory), its end blended into its
/// beginning over a few seconds so the loop can't be heard.
pub struct WavLoop {
    file: std::io::BufReader<std::fs::File>,
    head: Vec<[f32; 2]>,
    frames: u64,
    at: u64,
    fade: u64,
}

impl WavLoop {
    pub fn open(path: &Path) -> std::io::Result<WavLoop> {
        use std::io::{Read, Seek};
        let bad = || std::io::Error::new(std::io::ErrorKind::InvalidData, "not 48 kHz 16-bit stereo");
        let mut file = std::io::BufReader::new(std::fs::File::open(path)?);
        let mut h = [0u8; 44];
        file.read_exact(&mut h)?;
        let u16_at = |i: usize| u16::from_le_bytes([h[i], h[i + 1]]);
        let rate = u32::from_le_bytes([h[24], h[25], h[26], h[27]]);
        if &h[..4] != b"RIFF" || u16_at(22) != 2 || u16_at(34) != 16 || rate != RATE {
            return Err(bad());
        }
        let frames = (file.get_ref().metadata()?.len().saturating_sub(44)) / 4;
        if frames < RATE as u64 * 20 {
            return Err(bad());
        }
        let fade = RATE as u64 * 3;
        let mut w = WavLoop { file, head: Vec::new(), frames, at: 0, fade };
        let mut head = vec![[0f32; 2]; fade as usize];
        w.read(&mut head);
        w.head = head;
        // Back to the start, to begin at the beginning.
        w.file.seek(std::io::SeekFrom::Start(44))?;
        w.at = 0;
        Ok(w)
    }
    fn read(&mut self, out: &mut [[f32; 2]]) {
        use std::io::Read;
        let mut raw = vec![0u8; out.len() * 4];
        let mut got = 0;
        while got < raw.len() {
            match self.file.read(&mut raw[got..]) {
                Ok(0) | Err(_) => break,
                Ok(k) => got += k,
            }
        }
        for (o, c) in out.iter_mut().zip(raw.chunks_exact(4)) {
            *o = [i16::from_le_bytes([c[0], c[1]]) as f32 / 32768., i16::from_le_bytes([c[2], c[3]]) as f32 / 32768.];
        }
        for o in out.iter_mut().skip(got / 4) {
            *o = [0.; 2];
        }
    }
}

impl Track for WavLoop {
    fn fill(&mut self, out: &mut [[f32; 2]]) {
        use std::io::Seek;
        let mut i = 0;
        while i < out.len() {
            let end = self.frames;
            let n = ((end - self.at) as usize).min(out.len() - i);
            self.read(&mut out[i..i + n]);
            // The last seconds fade into the first ones.
            let fade_from = end - self.fade;
            for k in 0..n {
                let f = self.at + k as u64;
                if f >= fade_from {
                    let x = (f - fade_from) as f32 / self.fade as f32;
                    let h = self.head[(f - fade_from) as usize];
                    let o = &mut out[i + k];
                    *o = [o[0] * (1. - x) + h[0] * x, o[1] * (1. - x) + h[1] * x];
                }
            }
            self.at += n as u64;
            i += n;
            if self.at >= end {
                // On from just after the blended beginning.
                let _ = self.file.seek(std::io::SeekFrom::Start(44 + self.fade * 4));
                self.at = self.fade;
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Small pieces

/// A fast random number generator (xorshift): the same seed, the same sound.
#[derive(Clone)]
pub struct Rng(u32);
impl Rng {
    pub fn new(seed: u32) -> Self {
        Rng(seed.max(1))
    }
    pub fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }
    /// -1..1
    pub fn noise(&mut self) -> f32 {
        self.next() * 2. - 1.
    }
}

/// A two-pole filter (RBJ's cookbook).
#[derive(Clone, Copy, Default)]
struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}
impl Biquad {
    fn band(f: f32, q: f32) -> Self {
        let w = TAU * f.min(RATE as f32 * 0.45) * DT;
        let (s, c) = w.sin_cos();
        let al = s / (2. * q);
        let n = 1. + al;
        Biquad { b: [al / n, 0., -al / n], a: [-2. * c / n, (1. - al) / n], z: [0.; 2] }
    }
    fn low(f: f32, q: f32) -> Self {
        let w = TAU * f.min(RATE as f32 * 0.45) * DT;
        let (s, c) = w.sin_cos();
        let al = s / (2. * q);
        let n = 1. + al;
        let b = (1. - c) / 2. / n;
        Biquad { b: [b, 2. * b, b], a: [-2. * c / n, (1. - al) / n], z: [0.; 2] }
    }
    fn high(f: f32, q: f32) -> Self {
        let w = TAU * f.min(RATE as f32 * 0.45) * DT;
        let (s, c) = w.sin_cos();
        let al = s / (2. * q);
        let n = 1. + al;
        let b = (1. + c) / 2. / n;
        Biquad { b: [b, -2. * b, b], a: [-2. * c / n, (1. - al) / n], z: [0.; 2] }
    }
    /// Keeps the state, changes the frequency (for sweeps).
    fn retune(&mut self, other: Biquad) {
        self.b = other.b;
        self.a = other.a;
    }
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// A one-pole low-pass.
#[derive(Clone, Copy, Default)]
struct OnePole {
    k: f32,
    y: f32,
}
impl OnePole {
    fn new(f: f32) -> Self {
        OnePole { k: 1. - (-TAU * f * DT).exp(), y: 0. }
    }
    fn set(&mut self, f: f32) {
        self.k = 1. - (-TAU * f * DT).exp();
    }
    fn run(&mut self, x: f32) -> f32 {
        self.y += self.k * (x - self.y);
        self.y
    }
}

/// A room: Freeverb (eight combs and four all-passes a side), the right side a little longer, so it is wide.
struct Reverb {
    combs: Vec<(Vec<f32>, usize, f32)>,
    passes: Vec<(Vec<f32>, usize)>,
    feedback: f32,
    damp: f32,
}
impl Reverb {
    fn new(room: f32, damp: f32) -> Self {
        let k = RATE as f32 / 44_100.;
        let combs = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
        let passes = [556, 441, 341, 225];
        let mut r = Reverb { combs: vec![], passes: vec![], feedback: 0.7 + 0.28 * room, damp };
        for side in [0, 23] {
            for c in combs {
                r.combs.push((vec![0.; ((c + side) as f32 * k) as usize], 0, 0.));
            }
            for a in passes {
                r.passes.push((vec![0.; ((a + side) as f32 * k) as usize], 0));
            }
        }
        r
    }
    fn run(&mut self, x: [f32; 2]) -> [f32; 2] {
        let input = (x[0] + x[1]) * 0.015;
        let mut out = [0.; 2];
        for side in 0..2 {
            let mut s = 0.;
            for (buf, i, store) in &mut self.combs[side * 8..side * 8 + 8] {
                let y = buf[*i];
                *store = y * (1. - self.damp) + *store * self.damp;
                buf[*i] = input + *store * self.feedback;
                *i = (*i + 1) % buf.len();
                s += y;
            }
            for (buf, i) in &mut self.passes[side * 4..side * 4 + 4] {
                let b = buf[*i];
                buf[*i] = s + b * 0.5;
                *i = (*i + 1) % buf.len();
                s = b - s;
            }
            out[side] = s;
        }
        out
    }
}

fn pan(x: f32, p: f32) -> [f32; 2] {
    // Equal power, p in -1..1.
    let a = (p.clamp(-1., 1.) + 1.) * std::f32::consts::FRAC_PI_4;
    [x * a.cos(), x * a.sin()]
}

fn hz(midi: f32) -> f32 {
    440. * 2f32.powf((midi - 69.) / 12.)
}

// ---------------------------------------------------------------------------------------------------------------
// The fire

/// One crackle: a tiny burst of noise ringing through a narrow band.
struct Crack {
    left: u32,
    decay: f32,
    env: f32,
    band: Biquad,
    pan: f32,
}

/// A log fire in the hearth: the low roar of the flames swelling and settling, crackles that come in little runs,
/// now and then a pop from a knot, and the hiss of sap.
pub struct Fire {
    rng: Rng,
    brown: [f32; 2],
    roar: [Biquad; 2],
    clean: [Biquad; 2],
    t: f32,
    cracks: Vec<Crack>,
    wait: f32,
    run: u32,
    hiss: f32,
    hiss_target: f32,
    hiss_band: [Biquad; 2],
}
impl Fire {
    pub fn new(seed: u32) -> Self {
        Fire {
            rng: Rng::new(seed),
            brown: [0.; 2],
            roar: [Biquad::low(320., 0.7); 2],
            clean: [Biquad::high(70., 0.7); 2],
            t: 0.,
            cracks: Vec::with_capacity(32),
            wait: 0.,
            run: 0,
            hiss: 0.,
            hiss_target: 0.,
            hiss_band: [Biquad::band(4200., 1.2); 2],
        }
    }
    fn crack(&mut self, big: bool) {
        let r = &mut self.rng;
        let (f, q, ms, amp) = if big {
            (350. + r.next() * 900., 1.4, 6. + r.next() * 12., 0.45 + r.next() * 0.45)
        } else {
            // Most are small, a few loud (a power law, as real crackles are).
            (1300. + r.next() * 5200., 1. + r.next() * 2.2, 0.4 + r.next() * 2.4, 0.06 + r.next().powi(3) * 0.6)
        };
        let len = (ms * 0.001 * 6. * RATE as f32) as u32;
        if self.cracks.len() < 32 {
            self.cracks.push(Crack {
                left: len,
                decay: (-1. / (ms * 0.001 * RATE as f32)).exp(),
                env: amp * if big { 1.6 } else { 2.4 },
                band: Biquad::band(f, q),
                pan: r.noise() * 0.7,
            });
        }
    }
    fn sample(&mut self) -> [f32; 2] {
        self.t += DT;
        let t = self.t;
        // The flames: brown noise, low-passed, swelling slowly.
        let swell = 0.55 + 0.25 * (t * 0.31).sin() + 0.12 * (t * 0.77 + 1.).sin() + 0.08 * (t * 1.9 + 2.).sin();
        let mut out = [0.; 2];
        for c in 0..2 {
            let w = self.rng.noise();
            self.brown[c] = (self.brown[c] + w * 0.02) * 0.998;
            // No rumble below 70 Hz: a fire's roar, not a hum.
            out[c] = self.clean[c].run(self.roar[c].run(self.brown[c])) * 0.32 * swell;
        }
        // Crackles in little runs.
        self.wait -= DT;
        if self.wait <= 0. {
            let big = self.rng.next() < 0.05;
            self.crack(big);
            if self.run > 0 {
                self.run -= 1;
                self.wait = 0.004 + self.rng.next() * 0.04;
            } else {
                // About five a second, more while the flames swell.
                let rate = 3. + 5. * swell;
                self.wait = -(1. - self.rng.next()).max(1e-4).ln() / rate;
                if self.rng.next() < 0.3 {
                    self.run = 1 + (self.rng.next() * 5.) as u32;
                }
            }
        }
        let mut i = 0;
        while i < self.cracks.len() {
            let c = &mut self.cracks[i];
            let x = c.band.run(self.rng.noise() * c.env);
            c.env *= c.decay;
            let s = pan(x, c.pan);
            out[0] += s[0];
            out[1] += s[1];
            c.left = c.left.saturating_sub(1);
            if c.left == 0 {
                self.cracks.swap_remove(i);
            } else {
                i += 1;
            }
        }
        // The sap's hiss, now and then.
        if self.rng.next() < DT * 0.06 {
            self.hiss_target = 0.012 + self.rng.next() * 0.02;
        }
        if self.hiss > self.hiss_target * 0.98 {
            self.hiss_target *= 0.99997;
        }
        self.hiss += (self.hiss_target - self.hiss) * 0.0002;
        for c in 0..2 {
            out[c] += self.hiss_band[c].run(self.rng.noise()) * self.hiss;
        }
        out
    }
}

impl Track for Fire {
    fn fill(&mut self, out: &mut [[f32; 2]]) {
        for o in out {
            *o = self.sample();
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The carols

#[derive(Clone, Copy, PartialEq)]
enum Inst {
    MusicBox,
    Piano,
    Bass,
    Strings,
    Bells,
}

struct Voice {
    inst: Inst,
    f: f32,
    t: f32,
    /// Seconds it is held; after that it fades.
    hold: f32,
    amp: f32,
    pan: f32,
    phase: [f32; 4],
    rng: Rng,
    band: Biquad,
}

impl Voice {
    fn new(inst: Inst, midi: f32, hold: f32, amp: f32, pan: f32, seed: u32) -> Self {
        let mut rng = Rng::new(seed);
        let phase = [rng.next(), rng.next(), rng.next(), rng.next()];
        Voice { inst, f: hz(midi), t: 0., hold, amp, pan, phase, rng, band: Biquad::high(5500., 0.8) }
    }
    /// The next sample, or None when it has died away.
    fn sample(&mut self) -> Option<[f32; 2]> {
        let t = self.t;
        self.t += DT;
        let f = self.f;
        let release = |tau: f32| if t > self.hold { (-(t - self.hold) / tau).exp() } else { 1. };
        let osc = |p: &mut f32, f: f32| {
            *p = (*p + f * DT).fract();
            (*p * TAU).sin()
        };
        let x = match self.inst {
            Inst::MusicBox => {
                // A tine: the note and its inharmonic partials, the high ones dying fast.
                let tau = 1.5 * (523. / f).sqrt();
                let a = (t / 0.002).min(1.) * (-t / tau).exp();
                let [p0, p1, p2, p3] = &mut self.phase;
                let s = osc(p0, f) + 0.22 * osc(p1, f * 2.) * (-t / (tau * 0.4)).exp()
                    + 0.16 * osc(p2, f * 5.4) * (-t / 0.09).exp()
                    + 0.05 * osc(p3, f * 8.9) * (-t / 0.03).exp();
                if t > self.hold + 1.5 && a < 0.001 {
                    return None;
                }
                s * a
            }
            Inst::Piano => {
                // An electric piano: frequency modulation that softens as the note rings, and a bell-like strike.
                let a = (t / 0.004).min(1.) * (-t / 2.2).exp() * release(0.35);
                let index = 1.3 * (-t / 0.35).exp() + 0.25;
                let [p0, p1, p2, _] = &mut self.phase;
                let m = osc(p1, f);
                *p0 = (*p0 + f * DT).fract();
                let s = ((*p0 * TAU) + index * m).sin() + 0.12 * osc(p2, f * 7.1) * (-t / 0.03).exp();
                if a < 0.0005 && t > self.hold {
                    return None;
                }
                // A gentle tremolo across the two sides.
                let trem = (t * 4.6 * TAU).sin() * 0.18;
                let v = s * a * self.amp;
                return Some(pan(v, self.pan + trem));
            }
            Inst::Bass => {
                let a = (t / 0.006).min(1.) * (-t / 1.1).exp() * release(0.12);
                let [p0, p1, ..] = &mut self.phase;
                let s = osc(p0, f) + 0.3 * osc(p1, f * 2.) * (-t / 0.3).exp();
                if a < 0.0005 && t > self.hold {
                    return None;
                }
                s * a
            }
            Inst::Strings => {
                // Three saws a little out of tune with each other, softened: a warm bed under it all.
                let a = (t / 0.9).min(1.) * release(1.4);
                let mut s = 0.;
                for (k, d) in [0.996, 1., 1.0045].into_iter().enumerate() {
                    let p = &mut self.phase[k];
                    *p = (*p + f * d * DT).fract();
                    s += *p * 2. - 1.;
                }
                if t > self.hold + 6. {
                    return None;
                }
                self.band.run(0.) + s * a * 0.33
            }
            Inst::Bells => {
                // Sleigh bells: a shake of noise and metal ringing high.
                let a = (-t / 0.07).exp();
                let n = self.rng.noise();
                let [p0, p1, p2, p3] = &mut self.phase;
                let ring = osc(p0, 5300.) + osc(p1, 6950.) * 0.8 + osc(p2, 8400.) * 0.6 + osc(p3, 10900.) * 0.4;
                let s = self.band.run(n) * 0.9 + ring * 0.25 * (0.6 + 0.4 * n);
                if t > 0.5 {
                    return None;
                }
                s * a
            }
        };
        Some(pan(x * self.amp, self.pan))
    }
}

/// One carol: beats a minute, beats a bar, the tune (`<note><octave>:<beats>`, `r:<beats>` for a rest) and the
/// chords, a bar each (two in a bar split it in halves), and whether it swings along with sleigh bells.
struct Carol {
    tempo: f32,
    bar: f32,
    tune: &'static str,
    chords: &'static str,
    bells: bool,
}

const CAROLS: &[Carol] = &[
    // Jingle Bells (James Lord Pierpont, 1857): the verse, then the chorus.
    Carol {
        tempo: 112.,
        bar: 4.,
        tune: "G4:1 E5:1 D5:1 C5:1 G4:3 G4:.5 G4:.5 G4:1 E5:1 D5:1 C5:1 A4:4 A4:1 F5:1 E5:1 D5:1 B4:4 \
               G5:1 G5:1 F5:1 D5:1 E5:4 G4:1 E5:1 D5:1 C5:1 G4:4 G4:1 E5:1 D5:1 C5:1 A4:3 A4:1 \
               A4:1 F5:1 E5:1 D5:1 G5:1 G5:1 G5:1 G5:1 A5:1 G5:1 F5:1 D5:1 C5:2 r:2 \
               E5:1 E5:1 E5:2 E5:1 E5:1 E5:2 E5:1 G5:1 C5:1.5 D5:.5 E5:4 F5:1 F5:1 F5:1.5 F5:.5 \
               F5:1 E5:1 E5:1 E5:.5 E5:.5 E5:1 D5:1 D5:1 E5:1 D5:2 G5:2 \
               E5:1 E5:1 E5:2 E5:1 E5:1 E5:2 E5:1 G5:1 C5:1.5 D5:.5 E5:4 F5:1 F5:1 F5:1 F5:1 \
               F5:1 E5:1 E5:1 E5:.5 E5:.5 G5:1 G5:1 F5:1 D5:1 C5:4",
        chords: "C C C F F G G7 C C C C F Dm G G7 C C C C C F C D7 G7 C C C C F C G7 C",
        bells: true,
    },
    // Silent Night (Franz Xaver Gruber, 1818).
    Carol {
        tempo: 72.,
        bar: 3.,
        tune: "G4:1.5 A4:.5 G4:1 E4:3 G4:1.5 A4:.5 G4:1 E4:3 D5:2 D5:1 B4:3 C5:2 C5:1 G4:3 \
               A4:2 A4:1 C5:1.5 B4:.5 A4:1 G4:1.5 A4:.5 G4:1 E4:3 A4:2 A4:1 C5:1.5 B4:.5 A4:1 \
               G4:1.5 A4:.5 G4:1 E4:3 D5:2 D5:1 F5:1.5 D5:.5 B4:1 C5:3 E5:3 \
               C5:1.5 G4:.5 E4:1 G4:1.5 F4:.5 D4:1 C4:3 r:3",
        chords: "C C C C G7 G7 C C F F C C F F C C G7 G7 C C C G7 C C",
        bells: false,
    },
    // Deck the Halls (a Welsh tune, 16th century).
    Carol {
        tempo: 104.,
        bar: 4.,
        tune: "G4:1.5 F4:.5 E4:1 D4:1 C4:1 D4:1 E4:1 C4:1 D4:.5 E4:.5 F4:.5 D4:.5 E4:1.5 D4:.5 C4:1 B3:1 C4:2 \
               G4:1.5 F4:.5 E4:1 D4:1 C4:1 D4:1 E4:1 C4:1 D4:.5 E4:.5 F4:.5 D4:.5 E4:1.5 D4:.5 C4:1 B3:1 C4:2 \
               D4:1.5 E4:.5 F4:1 D4:1 E4:1.5 F4:.5 G4:1 D4:1 E4:.5 F#4:.5 G4:1 A4:.5 B4:.5 C5:1 B4:1 A4:1 G4:2 \
               G4:1.5 F4:.5 E4:1 D4:1 C4:1 D4:1 E4:1 C4:1 A4:.5 A4:.5 A4:.5 A4:.5 G4:1.5 F4:.5 E4:1 D4:1 C4:2",
        chords: "C C G7|C G7|C C C G7|C G7|C G C|G G7|C D|G C C F|G G7|C",
        bells: true,
    },
    // We Wish You a Merry Christmas (an English carol of the West Country).
    Carol {
        tempo: 116.,
        bar: 3.,
        tune: "r:2 G4:1 C5:1 C5:.5 D5:.5 C5:.5 B4:.5 A4:1 A4:1 A4:1 D5:1 D5:.5 E5:.5 D5:.5 C5:.5 B4:1 G4:1 G4:1 \
               E5:1 E5:.5 F5:.5 E5:.5 D5:.5 C5:1 A4:1 G4:.5 G4:.5 A4:1 D5:1 B4:1 C5:3",
        chords: "G C F D7 G E7 Am F|G C",
        bells: true,
    },
];

fn note(name: &str) -> Option<f32> {
    let b = name.as_bytes();
    let base = match b.first()? {
        b'C' => 0,
        b'D' => 2,
        b'E' => 4,
        b'F' => 5,
        b'G' => 7,
        b'A' => 9,
        b'B' => 11,
        _ => return None,
    };
    let (shift, rest) = match b.get(1) {
        Some(b'#') => (1, &name[2..]),
        Some(b'b') => (-1, &name[2..]),
        _ => (0, &name[1..]),
    };
    let octave: i32 = rest.parse().ok()?;
    Some(((octave + 1) * 12 + base + shift) as f32)
}

/// A chord's notes as steps above its root, and its root.
fn chord(name: &str) -> (f32, &'static [f32]) {
    let (root, rest) = if name.len() > 1 && (name.as_bytes()[1] == b'#' || name.as_bytes()[1] == b'b') {
        name.split_at(2)
    } else {
        name.split_at(1)
    };
    let r = note(&format!("{root}3")).unwrap_or(48.);
    let shape: &'static [f32] = match rest {
        "m" => &[0., 3., 7.],
        "7" => &[0., 4., 7., 10.],
        "m7" => &[0., 3., 7., 10.],
        "maj7" => &[0., 4., 7., 11.],
        _ => &[0., 4., 7.],
    };
    (r, shape)
}

/// A note to play `at` seconds into the carol.
struct Event {
    at: f32,
    inst: Inst,
    midi: f32,
    hold: f32,
    amp: f32,
    pan: f32,
}

/// A carol's notes, arranged: a bar of chords to begin, the tune on the music box with the piano, bass and strings
/// under it, then once more with the piano singing the tune and the music box an octave above, sleigh bells on
/// the bright ones; and a bar to breathe after.
fn arrange(c: &Carol) -> (Vec<Event>, f32) {
    let beat = 60. / c.tempo;
    let mut ev = Vec::new();
    let bars: Vec<Vec<&str>> = c.chords.split(' ').map(|b| b.split('|').collect()).collect();
    let tune: Vec<(Option<f32>, f32)> = c
        .tune
        .split_whitespace()
        .filter_map(|t| {
            let (n, d) = t.split_once(':')?;
            Some((note(n), d.parse().ok()?))
        })
        .collect();
    let length: f32 = tune.iter().map(|(_, d)| d).sum();
    let pass_len = (bars.len() as f32 * c.bar).max(length) * beat;
    let mut at = c.bar * beat;
    for pass in 0..2 {
        let start = at;
        // The tune.
        let mut t = start;
        for &(n, d) in &tune {
            if let Some(m) = n {
                if pass == 0 {
                    ev.push(Event { at: t, inst: Inst::MusicBox, midi: m + 12., hold: d * beat, amp: 0.2, pan: 0.15 });
                } else {
                    ev.push(Event { at: t, inst: Inst::Piano, midi: m, hold: d * beat * 0.95, amp: 0.2, pan: -0.1 });
                    ev.push(Event { at: t, inst: Inst::MusicBox, midi: m + 24., hold: d * beat, amp: 0.07, pan: 0.35 });
                }
            }
            t += d * beat;
        }
        // The chords under it.
        for (i, bar) in bars.iter().enumerate() {
            let bar_at = start + i as f32 * c.bar * beat;
            let part = c.bar / bar.len() as f32;
            for (j, name) in bar.iter().enumerate() {
                let (root, shape) = chord(name);
                let ca = bar_at + j as f32 * part * beat;
                let len = part * beat;
                // Voiced round middle C.
                for (k, s) in shape.iter().enumerate() {
                    let mut m = root + s;
                    while m < 55. {
                        m += 12.;
                    }
                    while m > 67. {
                        m -= 12.;
                    }
                    let roll = k as f32 * 0.018;
                    if c.bar == 3. {
                        // A waltz: the chord on two and three.
                        for b in [1., 2.] {
                            ev.push(Event { at: ca + b * beat + roll, inst: Inst::Piano, midi: m, hold: beat * 0.8, amp: 0.045, pan: 0.2 });
                        }
                    } else {
                        ev.push(Event { at: ca + roll, inst: Inst::Piano, midi: m, hold: len * 0.9, amp: 0.05, pan: 0.2 });
                    }
                    ev.push(Event { at: ca, inst: Inst::Strings, midi: m, hold: len, amp: 0.018, pan: -0.3 + k as f32 * 0.2 });
                }
                // The bass: the root, and in four the fifth on three.
                ev.push(Event { at: ca, inst: Inst::Bass, midi: root - 12., hold: if c.bar == 3. { beat } else { len * 0.5 }, amp: 0.17, pan: 0. });
                if c.bar == 4. && part == 4. {
                    ev.push(Event { at: ca + 2. * beat, inst: Inst::Bass, midi: root - 5., hold: beat * 1.5, amp: 0.13, pan: 0. });
                }
            }
            if c.bells && pass == 1 {
                for e in 0..(c.bar * 2.) as u32 {
                    let accent = if e % 2 == 0 && (e / 2) % 2 == 1 { 1. } else { 0.5 };
                    ev.push(Event { at: bar_at + e as f32 * beat * 0.5, inst: Inst::Bells, midi: 0., hold: 0., amp: 0.05 * accent, pan: 0.45 });
                }
            }
        }
        at = start + pass_len;
    }
    // The last chord rings, then a bar of fire alone.
    ev.sort_by(|a, b| a.at.total_cmp(&b.at));
    (ev, at + c.bar * beat * 2.)
}

/// Carols by the fire, one after another, round and round.
pub struct Fireside {
    fire: Fire,
    carol: usize,
    events: Vec<Event>,
    next: usize,
    length: f32,
    t: f32,
    voices: Vec<Voice>,
    room: Reverb,
    warm: [OnePole; 2],
    seed: u32,
}

impl Fireside {
    pub fn new(seed: u32) -> Self {
        let (events, length) = arrange(&CAROLS[0]);
        Fireside {
            fire: Fire::new(seed ^ 0xf17e),
            carol: 0,
            events,
            next: 0,
            length,
            t: 0.,
            voices: Vec::with_capacity(64),
            room: Reverb::new(0.6, 0.45),
            warm: [OnePole::new(7500.); 2],
            seed,
        }
    }
}

impl Track for Fireside {
    fn fill(&mut self, out: &mut [[f32; 2]]) {
        for o in out {
            while let Some(e) = self.events.get(self.next).filter(|e| e.at <= self.t) {
                self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                if self.voices.len() < 64 {
                    self.voices.push(Voice::new(e.inst, e.midi, e.hold, e.amp, e.pan, self.seed));
                }
                self.next += 1;
            }
            self.t += DT;
            if self.t >= self.length {
                self.carol = (self.carol + 1) % CAROLS.len();
                (self.events, self.length) = arrange(&CAROLS[self.carol]);
                self.next = 0;
                self.t = 0.;
            }
            let mut music = [0.; 2];
            let mut i = 0;
            while i < self.voices.len() {
                match self.voices[i].sample() {
                    Some(s) => {
                        music[0] += s[0];
                        music[1] += s[1];
                        i += 1;
                    }
                    None => {
                        self.voices.swap_remove(i);
                    }
                }
            }
            let wet = self.room.run(music);
            let fire = self.fire.sample();
            for c in 0..2 {
                let m = self.warm[c].run(music[c] + wet[c] * 0.9);
                o[c] = m * 0.85 + fire[c] * 0.95;
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The fireworks

/// A sound of the show, `at` seconds after twelve.
#[derive(Clone, Copy, Debug)]
pub struct Cue {
    pub at: f32,
    pub what: Bang,
    /// -1 left .. 1 right.
    pub pan: f32,
    /// 1 near, less far away.
    pub near: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bang {
    /// A rocket going up for this many seconds; whistling or not.
    Launch { rise: f32, whistle: bool },
    /// The burst.
    Boom,
    /// The crackle of glitter stars.
    Crackle,
    /// The soft sizzle of a willow's hanging sparks.
    Sizzle,
}

struct Sound {
    cue: Cue,
    t: f32,
    rng: Rng,
    band: Biquad,
    low: OnePole,
    phase: f32,
    wait: f32,
    clicks: Vec<(f32, f32, f32)>,
}

impl Sound {
    fn sample(&mut self) -> Option<[f32; 2]> {
        let t = self.t;
        self.t += DT;
        let near = self.cue.near;
        let x = match self.cue.what {
            Bang::Launch { rise, whistle } => {
                if t > rise + 0.1 {
                    return None;
                }
                let v = t / rise;
                // A whoosh rising in pitch as it climbs and fades away up high.
                self.band.retune(Biquad::band(450. + 1900. * v, 3.));
                let a = (t / 0.06).min(1.) * (1. - v).max(0.).powf(0.7);
                let mut s = self.band.run(self.rng.noise()) * a * 0.22;
                if whistle {
                    let f = 1300. + 1300. * v + (t * 19. * TAU).sin() * 40.;
                    self.phase = (self.phase + f * DT).fract();
                    s += (self.phase * TAU).sin() * 0.05 * a;
                }
                s * near
            }
            Bang::Boom => {
                if t > 4. {
                    return None;
                }
                // The crack, the thump in the chest, and the rumble dying away; far ones softer and duller.
                let f = 38. + 40. * (-t / 0.08).exp();
                self.phase = (self.phase + f * DT).fract();
                let thump = (self.phase * TAU).sin() * (-t / 0.32).exp() * (t / 0.003).min(1.);
                self.low.set((300. + 4500. * (-t / 0.12).exp()) * if near < 1. { 0.25 } else { 1. });
                let rumble = self.low.run(self.rng.noise()) * (-t / 0.7).exp() * (t / 0.002).min(1.);
                let crack = if t < 0.006 { self.rng.noise() * (1. - t / 0.006) } else { 0. };
                (thump * 0.6 + rumble * 0.9 + crack * 0.45 * near) * near
            }
            Bang::Crackle => {
                if t > 1.3 {
                    return None;
                }
                self.wait -= DT;
                if self.wait <= 0. {
                    self.wait = -(1. - self.rng.next()).max(1e-4).ln() / 140.;
                    let p = self.cue.pan + self.rng.noise() * 0.4;
                    self.clicks.push((0.0015 + self.rng.next() * 0.002, 0.08 + self.rng.next() * 0.25, p));
                }
                let mut s = [0.; 2];
                self.clicks.retain_mut(|(left, amp, p)| {
                    let x = self.band.run(self.rng.noise()) * *amp;
                    let q = pan(x, *p);
                    s[0] += q[0];
                    s[1] += q[1];
                    *left -= DT;
                    *left > 0.
                });
                let fade = (1. - t / 1.3).max(0.) * near;
                return Some([s[0] * fade, s[1] * fade]);
            }
            Bang::Sizzle => {
                if t > 2.6 {
                    return None;
                }
                let a = (t / 0.3).min(1.) * (1. - t / 2.6).max(0.);
                self.band.run(self.rng.noise()) * a * 0.05 * near
            }
        };
        Some(pan(x, self.cue.pan))
    }
}

/// The firework sounds of a show, as they happen: give it the cues once, it plays each at its time.
pub struct Show {
    cues: Vec<Cue>,
    next: usize,
    t: f32,
    sounds: Vec<Sound>,
    room: Reverb,
    rng: Rng,
}

impl Show {
    pub fn new(mut cues: Vec<Cue>, from: f32) -> Self {
        cues.sort_by(|a, b| a.at.total_cmp(&b.at));
        let next = cues.iter().position(|c| c.at >= from).unwrap_or(cues.len());
        Show { cues, next, t: from, sounds: Vec::new(), room: Reverb::new(0.8, 0.62), rng: Rng::new(0xb00) }
    }
    pub fn done(&self) -> bool {
        self.next >= self.cues.len() && self.sounds.is_empty()
    }
    pub fn sample(&mut self) -> [f32; 2] {
        while let Some(c) = self.cues.get(self.next).filter(|c| c.at <= self.t) {
            let band = match c.what {
                Bang::Crackle => Biquad::high(2500., 0.7),
                Bang::Sizzle => Biquad::band(6500., 0.8),
                _ => Biquad::band(600., 1.6),
            };
            let seed = (self.rng.next() * 1e6) as u32;
            if self.sounds.len() < 48 {
                self.sounds.push(Sound { cue: *c, t: 0., rng: Rng::new(seed), band, low: OnePole::new(3000.), phase: 0., wait: 0., clicks: vec![] });
            }
            self.next += 1;
        }
        self.t += DT;
        let mut dry = [0.; 2];
        let mut i = 0;
        while i < self.sounds.len() {
            match self.sounds[i].sample() {
                Some(s) => {
                    dry[0] += s[0];
                    dry[1] += s[1];
                    i += 1;
                }
                None => {
                    self.sounds.swap_remove(i);
                }
            }
        }
        // Outdoors among houses: a long, wide echo.
        let wet = self.room.run(dry);
        [(dry[0] * 0.8 + wet[0] * 0.55) * 0.6, (dry[1] * 0.8 + wet[1] * 0.55) * 0.6]
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Playing it

/// What the launcher asks for; the player does the rest on its own thread.
#[derive(Clone, Debug, Default)]
pub struct Wish {
    /// The music is on, and which track.
    pub music: bool,
    pub track: usize,
    /// The game is running: the launcher keeps quiet.
    pub quiet: bool,
    /// The fireworks: their sounds and how far into the show it is now (seconds), set once when it begins.
    pub show: Option<(std::sync::Arc<Vec<Cue>>, f32)>,
}

/// Mixes the wished-for sounds: the track fading in and out, ducked under the fireworks.
pub struct Mixer {
    track: Option<(usize, Box<dyn Track>)>,
    gain: f32,
    show: Option<Show>,
    show_id: usize,
    game: Option<std::path::PathBuf>,
    /// Why a track cannot play (shown on the button).
    pub missing: Vec<(usize, String)>,
    buf: Vec<[f32; 2]>,
}

impl Mixer {
    pub fn new(game: Option<std::path::PathBuf>) -> Self {
        Mixer { track: None, gain: 0., show: None, show_id: 0, game, missing: vec![], buf: vec![] }
    }
    /// Whether anything is sounding or about to.
    pub fn busy(&self, w: &Wish) -> bool {
        (w.music && !w.quiet) || self.gain > 0.0001 || self.show.is_some()
    }
    pub fn fill(&mut self, w: &Wish, out: &mut [[f32; 2]]) {
        if let Some((cues, from)) = &w.show {
            let id = std::sync::Arc::as_ptr(cues) as usize;
            if id != self.show_id {
                self.show_id = id;
                self.show = Some(Show::new(cues.to_vec(), *from));
            }
        }
        let want = w.music && !w.quiet;
        if want && self.track.as_ref().is_none_or(|(i, _)| *i != w.track) && self.gain < 0.0001 {
            self.track = TRACKS.get(w.track).and_then(|t| match (t.make)(self.game.as_deref()) {
                Ok(made) => Some((w.track, made)),
                Err(why) => {
                    self.missing.retain(|(i, _)| *i != w.track);
                    self.missing.push((w.track, why));
                    None
                }
            });
        }
        let same = self.track.as_ref().is_some_and(|(i, _)| *i == w.track);
        let target = if want && same { 1. } else { 0. };
        self.buf.resize(out.len(), [0.; 2]);
        if let Some((_, track)) = &mut self.track {
            track.fill(&mut self.buf);
        } else {
            self.buf.fill([0.; 2]);
        }
        let ducked = if self.show.is_some() { 0.35 } else { 1. };
        for (o, m) in out.iter_mut().zip(&self.buf) {
            // About a second to fade in or out.
            self.gain += (target * ducked - self.gain) * 0.00008;
            let mut s = [m[0] * self.gain, m[1] * self.gain];
            if let Some(show) = &mut self.show {
                let b = show.sample();
                s[0] += b[0];
                s[1] += b[1];
            }
            // Never harsh: a soft limit.
            *o = [s[0].tanh() * 0.9, s[1].tanh() * 0.9];
        }
        if self.show.as_ref().is_some_and(Show::done) {
            self.show = None;
        }
        if target == 0. && self.gain < 0.0001 {
            self.track = None;
        }
    }
}

#[cfg(windows)]
mod out {
    use super::*;
    use std::sync::{Arc, Condvar, Mutex};
    use windows::Win32::Media::Audio::*;
    use windows::Win32::Media::MMSYSERR_NOERROR;
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

    const FRAMES: usize = 1024;
    const BUFFERS: usize = 4;

    pub struct Player {
        shared: Arc<(Mutex<(Wish, bool)>, Condvar)>,
        missing: Arc<Mutex<Vec<(usize, String)>>>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl Player {
        pub fn new(game: Option<std::path::PathBuf>) -> Self {
            let shared = Arc::new((Mutex::new((Wish::default(), false)), Condvar::new()));
            let missing = Arc::new(Mutex::new(Vec::new()));
            let (s, m) = (shared.clone(), missing.clone());
            let thread = std::thread::Builder::new()
                .name("launcher sound".into())
                .spawn(move || run(s, m, game))
                .ok();
            Player { shared, missing, thread }
        }
        pub fn wish(&self, w: Wish) {
            let (m, cv) = &*self.shared;
            if let Ok(mut g) = m.lock() {
                g.0 = w;
            }
            cv.notify_all();
        }
        /// Tracks that cannot play here, and why.
        pub fn missing(&self) -> Vec<(usize, String)> {
            self.missing.lock().map(|m| m.clone()).unwrap_or_default()
        }
    }

    impl Drop for Player {
        fn drop(&mut self) {
            let (m, cv) = &*self.shared;
            if let Ok(mut g) = m.lock() {
                g.1 = true;
            }
            cv.notify_all();
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    fn run(shared: Arc<(Mutex<(Wish, bool)>, Condvar)>, missing: Arc<Mutex<Vec<(usize, String)>>>, game: Option<std::path::PathBuf>) {
        let mut mixer = Mixer::new(game);
        let (m, cv) = &*shared;
        loop {
            // Asleep, with the sound device closed, until something should sound.
            let wish = {
                let Ok(mut g) = m.lock() else { return };
                while !g.1 && !mixer.busy(&g.0) {
                    g = match cv.wait(g) {
                        Ok(g) => g,
                        Err(_) => return,
                    };
                }
                if g.1 {
                    return;
                }
                g.0.clone()
            };
            let _ = wish;
            // SAFETY: the device and its buffers live in this block, and are closed and released before it ends.
            unsafe {
                let Ok(event) = CreateEventW(None, false, false, None) else { return };
                let format = WAVEFORMATEX {
                    wFormatTag: WAVE_FORMAT_PCM as u16,
                    nChannels: 2,
                    nSamplesPerSec: RATE,
                    nAvgBytesPerSec: RATE * 4,
                    nBlockAlign: 4,
                    wBitsPerSample: 16,
                    cbSize: 0,
                };
                let mut dev = HWAVEOUT::default();
                if waveOutOpen(Some(&mut dev), WAVE_MAPPER, &format, Some(event.0 as usize), None, CALLBACK_EVENT) != MMSYSERR_NOERROR {
                    // No sound device: wait to be asked again.
                    let _ = windows::Win32::Foundation::CloseHandle(event);
                    let Ok(g) = m.lock() else { return };
                    let _ = cv.wait_timeout(g, std::time::Duration::from_secs(5));
                    continue;
                }
                let mut data = vec![vec![0i16; FRAMES * 2]; BUFFERS];
                let mut heads: Vec<WAVEHDR> = (0..BUFFERS).map(|_| WAVEHDR::default()).collect();
                let mut floats = vec![[0f32; 2]; FRAMES];
                let size = std::mem::size_of::<WAVEHDR>() as u32;
                for (h, d) in heads.iter_mut().zip(&mut data) {
                    h.lpData = windows::core::PSTR(d.as_mut_ptr() as *mut u8);
                    h.dwBufferLength = (FRAMES * 4) as u32;
                    waveOutPrepareHeader(dev, h, size);
                    h.dwFlags |= WHDR_DONE;
                }
                loop {
                    let (w, stop) = match m.lock() {
                        Ok(g) => (g.0.clone(), g.1),
                        Err(_) => (Wish::default(), true),
                    };
                    if stop || !mixer.busy(&w) {
                        break;
                    }
                    let mut wrote = false;
                    for (h, d) in heads.iter_mut().zip(&mut data) {
                        if h.dwFlags & WHDR_DONE == 0 {
                            continue;
                        }
                        mixer.fill(&w, &mut floats);
                        for (i, f) in floats.iter().enumerate() {
                            d[2 * i] = (f[0] * 32000.) as i16;
                            d[2 * i + 1] = (f[1] * 32000.) as i16;
                        }
                        h.dwFlags &= !WHDR_DONE;
                        waveOutWrite(dev, h, size);
                        wrote = true;
                    }
                    if !mixer.missing.is_empty()
                        && let Ok(mut out) = missing.lock()
                    {
                        *out = mixer.missing.clone();
                    }
                    if !wrote {
                        WaitForSingleObject(event, 100);
                    }
                }
                waveOutReset(dev);
                for h in &mut heads {
                    waveOutUnprepareHeader(dev, h, size);
                }
                waveOutClose(dev);
                let _ = windows::Win32::Foundation::CloseHandle(event);
            }
        }
    }
}

#[cfg(windows)]
pub use out::Player;

/// Writes `seconds` of a track to a WAV file (for listening to it outside the launcher).
pub fn write_wav(path: &Path, track: &mut dyn Track, seconds: f32) -> std::io::Result<()> {
    let n = (seconds * RATE as f32) as usize;
    let mut buf = vec![[0f32; 2]; n];
    track.fill(&mut buf);
    let mut b = Vec::with_capacity(44 + n * 4);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + n as u32 * 4).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * 4).to_le_bytes());
    b.extend_from_slice(&4u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(n as u32 * 4).to_le_bytes());
    for s in buf {
        for c in s {
            b.extend_from_slice(&((c.tanh() * 0.9 * 32000.) as i16).to_le_bytes());
        }
    }
    std::fs::write(path, b)
}

/// A show's sounds as a track (for listening to it, and the tests).
pub struct ShowTrack(pub Show);
impl Track for ShowTrack {
    fn fill(&mut self, out: &mut [[f32; 2]]) {
        for o in out {
            *o = self.0.sample();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_carol_reads() {
        for c in CAROLS {
            let bars = c.chords.split(' ').count() as f32;
            let beats: f32 = c.tune.split_whitespace().map(|t| t.split_once(':').unwrap().1.parse::<f32>().unwrap()).sum();
            for t in c.tune.split_whitespace() {
                let n = t.split_once(':').unwrap().0;
                assert!(n == "r" || note(n).is_some(), "{n}");
            }
            assert_eq!(beats, bars * c.bar, "the tune fills the chords' bars");
        }
    }

    #[test]
    fn a_track_sounds_and_never_clips() {
        let mut f = Fireside::new(1);
        let mut buf = vec![[0f32; 2]; RATE as usize * 6];
        f.fill(&mut buf);
        let peak = buf.iter().flat_map(|s| s.iter()).fold(0f32, |a, b| a.max(b.abs()));
        let rms = (buf.iter().map(|s| s[0] * s[0]).sum::<f32>() / buf.len() as f32).sqrt();
        assert!(peak.is_finite() && peak < 1.5, "{peak}");
        assert!(rms > 0.01, "it sounds: {rms}");
    }

    #[test]
    fn a_kept_recording_loops_without_a_jump() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("m.wav");
        // 25 s of a slow sine, and play 70 s of it: round the loop twice.
        struct Sine(f32);
        impl Track for Sine {
            fn fill(&mut self, out: &mut [[f32; 2]]) {
                for o in out {
                    self.0 += DT;
                    let v = (self.0 * TAU * 220.).sin() * 0.5;
                    *o = [v, v];
                }
            }
        }
        write_wav(&p, &mut Sine(0.), 25.).unwrap();
        let mut w = WavLoop::open(&p).unwrap();
        let mut buf = vec![[0f32; 2]; RATE as usize * 70];
        w.fill(&mut buf);
        let jump = buf.windows(2).map(|x| (x[1][0] - x[0][0]).abs()).fold(0f32, f32::max);
        assert!(jump < 0.1, "no click at the loop: {jump}");
        assert!(buf[RATE as usize * 60][0].abs() + buf[RATE as usize * 60 + 50][0].abs() > 0.01, "still sounding after the loop");
        // Too short or not a WAV: not a track.
        write_wav(&p, &mut Sine(0.), 5.).unwrap();
        assert!(WavLoop::open(&p).is_err());
    }

    #[test]
    fn tracks_are_listed_with_names() {
        assert!(TRACKS.len() >= 2);
        assert!(TRACKS.iter().all(|t| !t.name.is_empty()));
    }
}
