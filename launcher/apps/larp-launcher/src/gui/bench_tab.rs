//! The Benchmark tab (owner, 2026-12-23): Drive or Full, how long it takes on this PC, Start and Stop, what the run
//! is doing, then what held the frame rate back and every line that would be shared, asked after each run.
use super::chrome::{page_title, veil};
use super::paint::*;
use super::*;
use larp_launcher::benchmark::{self as bench, Choice, Phase, Results, Run, Times};

/// m3ll0w's own police fight results, shown under Full (owner: "then my own fight results ... use a fresh run").
/// From this launcher's Full benchmark on m3ll0w's PC.
pub(super) const OWNER_FIGHT: &str = "m3ll0w's own: 26.2 to 29.0 fps (RTX 3060 Ti 8 GB, 2026-12-24, the lighter fight before this one).";

/// Where the results may be sent once m3ll0w gives an address (owner: "It stays None, with the button hidden").
pub(super) const INBOX: Option<&str> = None;

#[derive(Default)]
pub(crate) struct Bench {
    pub choice: Choice,
    pub run: Option<Run>,
    /// The last results: from this run, or the last one saved here.
    pub results: Option<Results>,
    /// The share question of this run was answered (asked again after each run).
    pub answered: bool,
    /// The last run ended without results: why.
    pub failed: Option<String>,
    times: Option<Times>,
    loaded: bool,
}

impl Bench {
    pub fn running(&self) -> bool {
        self.run.as_ref().is_some_and(|r| !r.finished())
    }
}

impl AppState {
    /// A run that ended: its results kept, the launcher back in front on this tab.
    pub(super) fn poll_bench(&mut self) -> Option<Action> {
        let run = self.bench.run.as_ref()?;
        if !run.finished() {
            return None;
        }
        let phase = run.phase();
        self.bench.run = None;
        self.bench.times = None;
        match phase {
            Phase::Done(r) => {
                self.bench.results = Some(*r);
                self.bench.answered = false;
                self.bench.failed = None;
            }
            Phase::Failed(why, kept) => {
                if let Some(r) = kept {
                    self.bench.results = Some(*r);
                    self.bench.answered = false;
                }
                self.bench.failed = Some(why);
            }
            _ => {}
        }
        self.goto(Page::Benchmark);
        Some(Action::Restore)
    }

    pub(super) fn bench_action(&mut self, id: u32) -> Result<Action> {
        match id {
            BENCH_DRIVE if !self.bench.running() => self.bench.choice = Choice::Drive,
            BENCH_FULL if !self.bench.running() => self.bench.choice = Choice::Full,
            BENCH_START => {
                ensure!(!self.bench.running(), "A benchmark is running");
                ensure!(self.launch.is_none() && !self.game_running, "Close the game first");
                ensure!(!self.multi.hosting(), "Stop hosting first");
                ensure!(core::multiplayer::installed(&self.root), "The benchmark needs the multiplayer part of Better Larp");
                return Ok(Action::Benchmark(self.bench.choice));
            }
            BENCH_STOP => {
                if let Some(r) = &self.bench.run {
                    r.stop();
                }
            }
            BENCH_COPY => {
                self.bench.answered = true;
                if let Some(r) = &self.bench.results {
                    return Ok(Action::Copy(r.text()));
                }
            }
            BENCH_DONT => {
                self.bench.answered = true;
                self.toast("Not shared".into(), None);
            }
            BENCH_SEND => {
                self.bench.answered = true;
                if let (Some(_to), Some(_r)) = (INBOX, &self.bench.results) {
                    // No address yet (owner): this button is not shown.
                }
            }
            _ => {}
        }
        Ok(Action::None)
    }

    pub(super) fn benchmark_view(&mut self, p: &mut Painter, x: f32, y: f32) {
        page_title(p, x, y, "Benchmark", "How the game runs on this PC, the same test on every PC.");
        if !self.bench.loaded {
            self.bench.loaded = true;
            if self.bench.results.is_none() {
                self.bench.results = std::fs::read(self.root.join("benchmark").join("results.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
                // Results from an earlier session were answered then.
                self.bench.answered = true;
            }
        }
        if self.bench.times.is_none() {
            self.bench.times = Some(Times::load(&self.root));
        }
        let left = Rect::new(x + 48., y + 180., 520., 500.);
        let right = Rect::new(x + 592., y + 180., 640., 500.);
        self.pane(p, 0, left, 26., 0.55, None);
        self.pane(p, 0, right, 26., 0.55, None);
        let running = self.bench.running();

        // The two choices.
        label(p, "Choose a test", left.x + 24., left.y + 40., 21., WHITE);
        let cards = [
            (BENCH_DRIVE, Choice::Drive, "Drive", "The recorded 83 s drive through the city: one warm-up lap, three measured, and one looking around."),
            (BENCH_FULL, Choice::Full, "Full", "The drive, then the police fight: three stars until the street is clear, then 60 s at six. One short round, then three."),
        ];
        for (i, (id, choice, name, about)) in cards.into_iter().enumerate() {
            let r = Rect::new(left.x + 24., left.y + 62. + i as f32 * 104., left.w - 48., 94.);
            let on = self.bench.choice == choice;
            p.rect(r, if on { CYAN.alpha(0.16) } else { veil(0.08) }, 16.);
            self.light(p, id, r, 16.);
            p.border(r, if on { CYAN.alpha(0.75) } else { veil(0.2) }, 1., 16., None);
            label(p, name, r.x + 18., r.y + 30., 18., WHITE);
            p.wrap(about, r.x + 18., r.y + 56., r.w - 36., ty(14.), SUB);
            if !running {
                p.hit(id, Part::Button, r);
                self.ring(p, id, r, 14.);
            }
        }
        // Paragraphs one under the other, each as tall as its lines.
        let (px, pw) = (left.x + 24., left.w - 48.);
        let mut at = left.y + 286.;
        let mut para = |p: &mut Painter, text: &str, size: f32, c: Rgba, at: &mut f32| {
            p.wrap(text, px, *at, pw, ty(size), c);
            *at += p.wrapped_height(text, pw, ty(size)) + 8.;
        };
        if self.bench.choice == Choice::Full {
            para(p, "Police fights still dip below 30 fps and need more optimization.", 14.5, AMBER, &mut at);
            para(p, OWNER_FIGHT, 14., SUB, &mut at);
        }
        let list = bench::parts(self.bench.choice);
        let (secs, timed) = self.bench.times.as_ref().map(|t| t.length(&list)).unwrap_or((0., false));
        let how_long = if timed {
            format!("Takes about {} on this PC.", bench::span(secs))
        } else {
            format!("Takes about {} (a first guess).", bench::span(secs))
        };
        para(p, &how_long, 14.5, WHITE, &mut at);
        let start = Rect::new(left.x + 24., left.bottom() - 76., left.w - 48., 52.);
        if running {
            self.button(p, BENCH_STOP, start, "Stop", false);
        } else {
            let ok = self.launch.is_none() && !self.game_running;
            self.button(p, if ok { BENCH_START } else { 0 }, start, "Start", ok);
        }

        // What it is doing, or what came out.
        let (rx, rw) = (right.x + 24., right.w - 48.);
        if let Some(run) = &self.bench.run {
            let phase = run.phase();
            let elapsed = run.started.elapsed().as_secs_f64();
            label(p, "Running", rx, right.y + 40., 21., WHITE);
            let (what, more) = match &phase {
                Phase::Starting { prewarm: Some((made, of)) } => (
                    "Starting the game".to_string(),
                    format!("Building its shaders: {made} of {of}. This happens once after an update."),
                ),
                Phase::Starting { .. } => ("Starting the game".to_string(), "It opens on its own and goes to the test's street.".to_string()),
                Phase::Part { index, of, measured, left } => {
                    let scene = if list.get(*index).is_some_and(|p| p.fight()) { "Police fight" } else { "Drive" };
                    (
                        format!("Part {} of {}: {scene}{}", index + 1, of, if *measured { "" } else { " (warm-up)" }),
                        format!("About {} left.", bench::span(*left)),
                    )
                }
                Phase::Closing => ("Closing the game".to_string(), String::new()),
                Phase::Done(_) | Phase::Failed(..) => ("Finishing".to_string(), String::new()),
            };
            label(p, &what, rx, right.y + 84., 18., WHITE);
            label(p, &more, rx, right.y + 112., 15., SUB);
            label(p, &format!("Running for {}", bench::span(elapsed)), rx, right.y + 140., 15., SUB);
            let care = "The game runs the test by itself: please leave the mouse, keyboard and controller alone until it closes. Stop ends it at once; finished parts are kept.";
            p.wrap(care, rx, right.y + 190., rw, ty(15.), SUB);
            return;
        }
        if let Some(why) = self.bench.failed.clone() {
            p.wrap(&format!("The last run did not finish: {why}"), rx, right.bottom() - 120., rw, ty(14.), AMBER);
        }
        let Some(results) = self.bench.results.clone() else {
            label(p, "How it works", rx, right.y + 40., 21., WHITE);
            let about = "Start opens the game by itself on a test street of its own, runs the same drive (and fight) as on every other PC, and closes it again. \
                         It uses the Series S preset and its own settings, with none of your saves, settings or mods, which stay as they are. \
                         Then you see what held the frame rate back, and you decide whether to share the numbers.";
            p.wrap(about, rx, right.y + 76., rw, ty(15.), SUB);
            return;
        };
        label(p, "Held back by", rx, right.y + 40., 15., SUB);
        label(p, results.limit().words(), rx, right.y + 70., 22., WHITE);
        let text = results.text();
        let mut ty_ = right.y + 104.;
        for line in text.lines().skip(2) {
            let h = p.wrapped_height(line, rw, ty(13.5));
            if ty_ + h > right.bottom() - 84. {
                break;
            }
            p.wrap(line, rx, ty_ + 14., rw, ty(13.5), WHITE.alpha(0.92));
            ty_ += h + 6.;
        }
        if !self.bench.answered {
            let row = right.bottom() - 70.;
            let mut bx = rx;
            if INBOX.is_some() {
                self.button(p, BENCH_SEND, Rect::new(bx, row, 190., 48.), "Allow and send", true);
                bx += 202.;
            }
            self.button(p, BENCH_COPY, Rect::new(bx, row, 180., 48.), "Copy results", INBOX.is_none());
            self.button(p, BENCH_DONT, Rect::new(bx + 192., row, 160., 48.), "Don't share", false);
        } else {
            self.button(p, BENCH_COPY, Rect::new(rx, right.bottom() - 70., 180., 48.), "Copy results", false);
        }
    }
}
