//! The launcher's picture behind everything: which one, how far the change to the next is, and what of it the glass
//! needs. Pictures are read and blurred on a thread of their own (`Loader`); the window only copies them to the
//! card (`crate::scene`). Without a slides folder there is one picture, the artwork or the drawn dusk, as before.
use super::*;
use image::{DynamicImage, RgbaImage, imageops::FilterType};
use std::sync::mpsc;

/// How long one picture turns into the next.
pub(crate) const FADE: f64 = 1.6;
/// How long the first picture takes to come in over the plain colour before it (owner, 2026-12-23: no picture
/// shows before the slides, so what is there before is only the window's own colour, and briefly).
pub(crate) const FIRST_IN: f64 = 0.35;

/// What is there before the first real picture: only the launcher's own dark colour, no picture of its own.
pub(crate) fn before_first() -> DynamicImage {
    DynamicImage::ImageRgba8(RgbaImage::from_pixel(8, 5, image::Rgba([0x17, 0x13, 0x2b, 0xff])))
}
/// A picture is kept at most this wide: more is not seen in a window.
const WIDEST: u32 = 2560;
/// How far a picture drifts while it is shown, of its size.
const DRIFT: f32 = 0.025;
/// The layout's width, the unit the blurs are given in.
const LAYOUT: f32 = 1280.;
const LARGEST_FILE: u64 = 48 << 20;
const MOST: usize = 64;
/// The picture the last start began with, so that the next one begins with another.
pub(crate) const LAST: &str = "logs/last-slide.txt";

/// One picture and its two blurred copies.
pub(crate) struct Pixels {
    pub sharp: Image,
    pub near: Image,
    pub soft: Image,
}
pub(crate) struct Picture {
    pub id: u64,
    pub size: (u32, u32),
    /// Taken by the window once it is on the card.
    pub pixels: std::sync::Mutex<Option<Pixels>>,
    /// Mean brightness (0..1) of a coarse grid over the picture, for the darkening behind text.
    pub light: [[f32; 8]; 5],
    path: Option<PathBuf>,
    /// On the card, so it can be shown (`Slides::on_card`).
    pub ready: std::sync::atomic::AtomicBool,
}

fn plain(img: RgbaImage) -> Image {
    Image { width: img.width(), height: img.height(), rgba: img.into_raw() }
}

impl Picture {
    fn make(id: u64, path: Option<PathBuf>, img: DynamicImage) -> Self {
        let (w, h) = (img.width().max(1), img.height().max(1));
        let img = if w > WIDEST {
            img.resize_exact(WIDEST, (h as u64 * WIDEST as u64 / w as u64).max(1) as u32, FilterType::CatmullRom)
        } else {
            img
        };
        let sharp = img.to_rgba8();
        let (w, h) = sharp.dimensions();
        // Blur widths are in layout units, so the glass looks the same whatever the picture's size.
        let copy = |part: u32, units: f32| {
            let (cw, ch) = ((w / part).max(1), (h / part).max(1));
            let small = image::imageops::resize(&sharp, cw, ch, FilterType::Triangle);
            image::imageops::fast_blur(&small, (units * cw as f32 / LAYOUT).max(0.3))
        };
        let (near, soft) = (copy(2, 1.6), copy(4, 22.));
        let tiny = image::imageops::resize(&soft, 8, 5, FilterType::Triangle);
        let light = std::array::from_fn(|y| {
            std::array::from_fn(|x| {
                let p = tiny.get_pixel(x as u32, y as u32).0;
                (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.
            })
        });
        Self {
            id,
            size: (w, h),
            pixels: std::sync::Mutex::new(Some(Pixels { sharp: plain(sharp), near: plain(near), soft: plain(soft) })),
            light,
            path,
            ready: Default::default(),
        }
    }

    /// Mean brightness of a part of the picture, given in parts of it.
    pub fn brightness(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> f32 {
        let (mut sum, mut n) = (0., 0.);
        for (y, row) in self.light.iter().enumerate() {
            for (x, v) in row.iter().enumerate() {
                let (u, w) = ((x as f32 + 0.5) / 8., (y as f32 + 0.5) / 5.);
                if (x0..x1).contains(&u) && (y0..y1).contains(&w) {
                    (sum, n) = (sum + v, n + 1.)
                }
            }
        }
        if n > 0. { sum / n } else { 0.4 }
    }
}

/// What the loader is asked for: a file, or the picture there always is.
enum Source {
    File(PathBuf),
    Standing,
}
type Loaded = Result<Picture, (Option<PathBuf>, String)>;

fn read_picture(path: &Path) -> Result<DynamicImage> {
    let size = fs::metadata(path)?.len();
    ensure!(size <= LARGEST_FILE, "larger than {} MB", LARGEST_FILE >> 20);
    let data = fs::read(path)?;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(300 << 20);
    reader.limits(limits);
    Ok(reader.decode()?)
}

/// The pictures of `artwork/slides`, by name.
pub(crate) fn slide_files(root: &Path) -> Vec<PathBuf> {
    let Ok(dir) = fs::read_dir(root.join("artwork").join("slides")) else { return vec![] };
    let mut files: Vec<PathBuf> = dir
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png"))
                && p.is_file()
        })
        .collect();
    files.sort();
    files.truncate(MOST);
    files
}

/// What holds the show still for now.
#[derive(Clone, Copy, Default)]
pub(crate) struct Quiet {
    pub away: bool,
    pub busy: bool,
    pub reduced: bool,
}

pub(crate) struct Slides {
    files: Vec<PathBuf>,
    /// The files still to be shown this round, the next one last.
    round: Vec<usize>,
    /// The picture in front. The first is small and drawn at once; the real one fades in over it.
    pub now: Option<std::sync::Arc<Picture>>,
    first: fn() -> DynamicImage,
    /// The window draws on the card: a picture waits until it is there.
    pub on_card: bool,
    pub next: Option<std::sync::Arc<Picture>>,
    asked: bool,
    ids: u64,
    /// Seconds the picture has been shown, and since when the next one fades in (its own clock).
    shown: f64,
    fading: Option<f64>,
    at: Option<f64>,
    want_next: bool,
    done: Option<mpsc::Receiver<Loaded>>,
    seed: u64,
    /// The game runs: nothing is kept.
    pub stopped: bool,
    pub refused: Vec<String>,
}

impl Slides {
    pub fn new(files: Vec<PathBuf>, last: Option<&str>, seed: u64, first: fn() -> DynamicImage) -> Self {
        let mut s = Self {
            files,
            round: vec![],
            now: Some(Picture::make(0, None, first()).into()),
            first,
            on_card: false,
            next: None,
            asked: false,
            ids: 0,
            shown: 0.,
            fading: None,
            at: None,
            want_next: false,
            done: None,
            seed: seed | 1,
            stopped: false,
            refused: vec![],
        };
        // Not the picture the last start began with.
        s.deal(last.and_then(|l| s.files.iter().position(|f| f.file_name().is_some_and(|n| n == l))));
        // Read at once, while the window and the card are still being made, so that it is there for the first frames.
        if let Some(i) = s.round.pop() {
            s.asked = true;
            s.load(Source::File(s.files[i].clone()), before_first);
        }
        s
    }

    pub fn count(&self) -> usize {
        self.files.len()
    }
    /// Which of the files is in front, for the dots.
    pub fn index(&self) -> usize {
        let front = if self.mix() >= 0.5 { &self.next } else { &self.now };
        front.as_ref().and_then(|p| p.path.as_ref()).and_then(|p| self.files.iter().position(|f| f == p)).unwrap_or(0)
    }
    pub fn front_name(&self) -> Option<String> {
        self.now.as_ref()?.path.as_ref()?.file_name()?.to_str().map(str::to_owned)
    }

    fn random(&mut self, below: usize) -> usize {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed % below.max(1) as u64) as usize
    }
    /// A new round in a new order, that does not begin with `not_first`.
    fn deal(&mut self, not_first: Option<usize>) {
        self.round = (0..self.files.len()).collect();
        for i in (1..self.round.len()).rev() {
            let j = self.random(i + 1);
            self.round.swap(i, j);
        }
        if self.round.len() > 1 && self.round.last().copied() == not_first {
            let end = self.round.len() - 1;
            self.round.swap(0, end);
        }
    }

    fn load(&mut self, source: Source, standing: impl FnOnce() -> DynamicImage + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.ids += 1;
        let id = self.ids;
        self.done = Some(rx);
        std::thread::spawn(move || {
            let made = match source {
                Source::File(path) => match read_picture(&path) {
                    Ok(img) => Ok(Picture::make(id, Some(path), img)),
                    Err(e) => Err((Some(path), format!("{e:#}"))),
                },
                Source::Standing => Ok(Picture::make(id, None, standing())),
            };
            let _ = tx.send(made);
        });
    }

    /// Takes a finished picture. True if something new is to be drawn.
    fn collect(&mut self) -> bool {
        let Some(result) = self.done.as_ref().and_then(|d| match d.try_recv() {
            Ok(r) => Some(Some(r)),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(_) => Some(None),
        }) else {
            return false;
        };
        (self.done, self.asked) = (None, false);
        match result {
            Some(Ok(p)) => {
                self.next = Some(p.into());
                true
            }
            Some(Err((path, why))) => {
                if let Some(path) = path {
                    self.refused.push(format!("{}: {why}", path.display()));
                    if let Some(i) = self.files.iter().position(|f| *f == path) {
                        self.files.remove(i);
                        self.round.retain(|r| *r != i);
                        self.round.iter_mut().for_each(|r| *r -= usize::from(*r > i));
                    }
                }
                false
            }
            None => false,
        }
    }

    /// Moves the show to `now` (seconds). True if there is something to draw.
    pub fn step(&mut self, now: f64, hold: f64, playing: bool, quiet: Quiet, standing: impl FnOnce() -> DynamicImage + Send + 'static) -> bool {
        if self.stopped {
            return false;
        }
        let passed = (now - self.at.replace(now).unwrap_or(now)).clamp(0., 0.1);
        let new = self.collect();
        let opening = self.opening();
        if opening && self.next.is_none() && !self.asked {
            self.asked = true;
            let source = match self.round.pop() {
                Some(i) => Source::File(self.files[i].clone()),
                None => Source::Standing,
            };
            self.load(source, standing);
            return new;
        }
        let first_in = self.now.as_ref().is_some_and(|p| p.id == 0);
        if let Some(f) = &mut self.fading {
            *f += passed / if first_in { FIRST_IN } else if quiet.reduced { 0.5 } else { FADE };
            if *f >= 1. {
                self.fading = None;
                self.now = self.next.take();
                self.shown = 0.;
            }
            return true;
        }
        let ready = self.next.as_ref().is_some_and(|p| !self.on_card || p.ready.load(Ordering::Acquire));
        if opening {
            if ready {
                self.fading = Some(if quiet.reduced { 1. } else { 0. })
            }
            return new || ready;
        }
        if self.files.len() < 2 {
            return new;
        }
        let still = !playing || quiet.away || quiet.busy;
        if !still {
            self.shown += passed
        }
        // The next one is read early, so that it is there when its time comes.
        if self.next.is_none() && !self.asked && (self.want_next || (!still && self.shown > 1.)) {
            if self.round.is_empty() {
                let i = self.index();
                self.deal(Some(i))
            }
            if let Some(i) = self.round.pop() {
                self.asked = true;
                self.load(Source::File(self.files[i].clone()), standing)
            }
        }
        if ready && (self.want_next || (!still && self.shown >= hold)) {
            (self.want_next, self.fading) = (false, Some(0.));
            return true;
        }
        new
    }

    /// Only the small first picture is there.
    pub fn opening(&self) -> bool {
        self.now.as_ref().is_some_and(|p| p.id == 0) && self.fading.is_none()
    }
    pub fn skip(&mut self) {
        self.want_next = self.files.len() > 1 && self.fading.is_none()
    }
    /// 0..1, soft at both ends.
    pub fn mix(&self) -> f32 {
        self.fading.map_or(0., |f| {
            let f = f.clamp(0., 1.) as f32;
            f * f * (3. - 2. * f)
        })
    }
    pub fn changing(&self) -> bool {
        self.fading.is_some()
    }
    /// A picture is read but not on the card yet.
    pub fn arriving(&self) -> bool {
        self.on_card && self.next.as_ref().is_some_and(|p| !p.ready.load(Ordering::Acquire))
    }
    /// Waits until the real picture is in front (the smoke run and its pictures).
    pub fn settle(&mut self) {
        while let Some(d) = self.done.take() {
            let Ok(result) = d.recv() else { break };
            let (tx, rx) = mpsc::channel();
            let _ = tx.send(result);
            self.done = Some(rx);
            self.collect();
        }
        if self.now.as_ref().is_some_and(|p| p.id == 0)
            && let Some(next) = self.next.take()
        {
            (self.now, self.fading, self.shown) = (Some(next), None, 0.);
        }
    }
    pub fn waiting(&self) -> bool {
        self.asked
    }
    /// How much of its time the picture has had.
    pub fn progress(&self, hold: f64) -> f32 {
        (self.shown / hold.max(1.)).clamp(0., 1.) as f32
    }
    /// The game takes over: every picture goes, and nothing is drawn or read until `resume`.
    pub fn stop(&mut self) {
        if !self.stopped {
            (self.stopped, self.asked, self.want_next) = (true, false, false);
            (self.now, self.next, self.done, self.fading) = (None, None, None, None);
        }
    }
    pub fn resume(&mut self) {
        if self.stopped {
            (self.stopped, self.at, self.shown) = (false, None, 0.);
            self.now = Some(Picture::make(0, None, (self.first)()).into());
        }
    }
    /// The card lost its copies: read the picture again.
    pub fn lost(&mut self) {
        let back = self.now.as_ref().and_then(|p| p.path.as_ref()).and_then(|p| self.files.iter().position(|f| f == p));
        self.round.extend(back);
        (self.next, self.done, self.asked, self.fading) = (None, None, false, None);
        self.now = Some(Picture::make(0, None, (self.first)()).into());
    }

    /// uv = p * scale + offset for a picture that fills the window, drifting while it is shown.
    pub fn place(&self, second: bool, w: f32, h: f32, drift: bool, hold: f64) -> [f32; 4] {
        let Some(p) = (if second { &self.next } else { &self.now }) else { return [1. / w, 1. / h, 0., 0.] };
        let (pw, ph) = (p.size.0 as f32, p.size.1 as f32);
        let fill = (w / pw).max(h / ph);
        let (mut su, mut sv) = (1. / (pw * fill), 1. / (ph * fill));
        let (mut cu, mut cv) = (0.5, 0.5);
        if drift {
            // The picture keeps moving while it fades out, and starts moving as it fades in.
            let extra = self.fading.unwrap_or(0.) * FADE;
            let time = if second { extra } else { self.shown + extra };
            let t = (time / (hold + FADE)).clamp(0., 1.) as f32;
            let (grow, side) = (1. + DRIFT, if p.id.is_multiple_of(2) { 1. } else { -1. });
            let g = 1. + (grow - 1.) * if p.id % 3 == 0 { 1. - t } else { t } + DRIFT * 0.5;
            (su, sv) = (su / g, sv / g);
            cu += side * DRIFT * 0.4 * (t - 0.5);
            cv += side * DRIFT * 0.12 * (t - 0.5);
        }
        // Never past the edge.
        let (hu, hv) = (su * w * 0.5, sv * h * 0.5);
        (cu, cv) = (cu.clamp(hu.min(0.5), (1. - hu).max(0.5)), cv.clamp(hv.min(0.5), (1. - hv).max(0.5)));
        [su, sv, cu - hu, cv - hv]
    }
}

/// One piece of glass, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Piece {
    pub rect: [f32; 4],
    pub radius: f32,
    pub tint: f32,
    pub shown: f32,
    pub glow: f32,
    pub glow_at: [f32; 3],
    pub rim: f32,
    pub fill: Option<([[f32; 3]; 3], f32)>,
}
/// The build's name in glass letters, in pixels (`hlsl/scene.hlsl` `Title`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Title {
    pub rect: [f32; 4],
    pub part: [f32; 4],
    pub more: [f32; 4],
    pub color: [f32; 4],
}
/// The darkening behind this screen's text, in pixels: start, width, and how bright it stays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Dark {
    pub left: [f32; 3],
    pub low: [f32; 3],
    pub all: f32,
}
impl Default for Dark {
    fn default() -> Self {
        Self { left: [0., 1., 1.], low: [0., 1., 1.], all: 1. }
    }
}
pub(crate) const MAX_PIECES: usize = 16;

/// How much the glass does (`Full` bends the picture at its edge; `Solid` is plain panels, drawn by the interface).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Level {
    #[default]
    Solid,
    Light,
    Full,
}

/// Everything the window needs to draw the picture and the glass of one frame.
#[derive(Default)]
pub(crate) struct Scene {
    pub unit: f32,
    pub dark: Dark,
    pub pieces: Vec<Piece>,
    pub titles: Vec<Title>,
    pub level: Level,
}

#[cfg(test)]
mod tests {
    use super::*;
    fn grey(v: u8) -> DynamicImage {
        DynamicImage::ImageRgba8(RgbaImage::from_pixel(64, 40, image::Rgba([v, v, v, 255])))
    }
    fn first() -> DynamicImage {
        grey(1)
    }
    fn folder(n: usize) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("artwork/slides")).unwrap();
        for i in 0..n {
            grey(40 * i as u8 + 20).save(d.path().join(format!("artwork/slides/{i}.png"))).unwrap();
        }
        d
    }
    fn run(s: &mut Slides, from: f64, to: f64, quiet: Quiet) -> Vec<usize> {
        let mut seen = vec![];
        let mut t = from;
        while t < to {
            s.step(t, 2., true, quiet, first);
            while s.waiting() && s.done.is_some() {
                std::thread::sleep(std::time::Duration::from_millis(1));
                if s.collect() || s.done.is_none() {
                    break;
                }
            }
            if s.now.as_ref().is_some_and(|p| p.id != 0) && seen.last() != Some(&s.index()) {
                seen.push(s.index())
            }
            t += 0.05;
        }
        seen
    }

    #[test]
    fn every_picture_comes_once_before_any_comes_again() {
        let d = folder(4);
        let mut s = Slides::new(slide_files(d.path()), None, 7, first);
        let seen = run(&mut s, 0., 30., Quiet::default());
        assert!(seen.len() >= 8, "{seen:?}");
        let mut first: Vec<usize> = seen[..4].to_vec();
        first.sort();
        assert_eq!(first, [0, 1, 2, 3], "{seen:?}");
        assert!(seen.windows(2).all(|w| w[0] != w[1]));
    }

    #[test]
    fn no_picture_of_its_own_comes_before_the_slides() {
        // Owner, 2026-12-23: the first thing seen is one of the slides; before it only the plain colour, briefly.
        let d = folder(3);
        let mut s = Slides::new(slide_files(d.path()), None, 11, before_first);
        assert!(s.waiting(), "the first slide is read from the start, before any frame");
        let plain = s.now.clone().unwrap();
        assert_eq!(plain.id, 0);
        assert!((0..8).all(|x| (0..5).all(|y| (plain.light[y][x] - plain.light[0][0]).abs() < 1e-6)), "one plain colour");
        // Once it is there, it is in front within FIRST_IN.
        while s.done.is_some() && !s.collect() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let mut t = 0.;
        while t <= FIRST_IN + 0.1 {
            s.step(t, 8., true, Quiet::default(), before_first);
            t += 0.016;
        }
        assert!(s.now.as_ref().is_some_and(|p| p.id != 0 && p.path.is_some()), "a slide in front");
        // Back from the game: the plain colour again, never a drawn picture.
        s.stop();
        s.resume();
        assert!(s.now.as_ref().is_some_and(|p| p.id == 0 && p.light == plain.light));
    }

    #[test]
    fn the_first_picture_is_not_the_one_of_the_last_start() {
        let d = folder(3);
        for seed in 1..40 {
            let mut s = Slides::new(slide_files(d.path()), Some("1.png"), seed * 7919, first);
            while s.done.is_some() && !s.collect() {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            let started = s.next.as_ref().and_then(|p| p.path.as_ref()).and_then(|p| p.file_name()).unwrap().to_owned();
            assert_ne!(started, "1.png");
        }
    }

    #[test]
    fn it_holds_still_in_the_background_and_skips_on_request() {
        let d = folder(3);
        let mut s = Slides::new(slide_files(d.path()), None, 3, first);
        let away = Quiet { away: true, ..Quiet::default() };
        assert_eq!(run(&mut s, 0., 20., away).len(), 1);
        s.skip();
        assert_eq!(run(&mut s, 20., 24., away).len(), 2);
    }

    #[test]
    fn broken_or_missing_pictures_never_stop_the_show() {
        let d = folder(2);
        fs::write(d.path().join("artwork/slides/broken.jpg"), b"not a picture").unwrap();
        let mut s = Slides::new(slide_files(d.path()), None, 5, first);
        run(&mut s, 0., 20., Quiet::default());
        assert_eq!((s.count(), s.refused.len()), (2, 1));
        let empty = tempfile::tempdir().unwrap();
        let mut s = Slides::new(slide_files(empty.path()), None, 5, first);
        run(&mut s, 0., 3., Quiet::default());
        assert!(s.now.as_ref().is_some_and(|p| p.id != 0), "the standing picture");
    }

    #[test]
    fn a_running_game_leaves_nothing_in_memory() {
        let d = folder(2);
        let mut s = Slides::new(slide_files(d.path()), None, 5, first);
        run(&mut s, 0., 3., Quiet::default());
        s.stop();
        assert!(s.now.is_none() && s.next.is_none() && !s.step(9., 2., true, Quiet::default(), first));
        s.resume();
        run(&mut s, 10., 13., Quiet::default());
        assert!(s.now.as_ref().is_some_and(|p| p.id != 0));
    }

    #[test]
    fn the_picture_always_covers_the_window() {
        let d = folder(2);
        let mut s = Slides::new(slide_files(d.path()), None, 5, first);
        run(&mut s, 0., 3., Quiet::default());
        for shown in [0., 1., 2., 5.] {
            s.shown = shown;
            for (w, h) in [(1280., 800.), (3440., 1440.), (600., 1200.)] {
                let [su, sv, u, v] = s.place(false, w, h, true, 2.);
                assert!(u >= -1e-4 && v >= -1e-4 && u + su * w <= 1.0001 && v + sv * h <= 1.0001, "{w}x{h} at {shown}: {u} {v}");
            }
        }
    }
}
