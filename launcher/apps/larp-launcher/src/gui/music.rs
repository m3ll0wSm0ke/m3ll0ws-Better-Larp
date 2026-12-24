//! The launcher's music (owner, 2026-12-23): one button on Home turns it on and off, one shuffles to another track,
//! no page of its own. The tracks are in `larp_launcher::sound::TRACKS`; add one there and it is in the shuffle.
//! The choice is kept per Windows user in the launcher's own folder (music.json), never in lmb.toml or the game's
//! settings. It goes quiet while the game runs, and dips under the New Year's fireworks, whose sounds play with
//! them whether the music is on or not.
use super::*;
use larp_launcher::sound::{self, TRACKS};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Choice {
    pub on: bool,
    /// The track's name, so a track added later never changes which one was chosen.
    pub track: String,
}

impl Default for Choice {
    fn default() -> Self {
        Choice { on: true, track: String::new() }
    }
}

#[derive(Default)]
pub struct Music {
    pub choice: Choice,
    file: Option<PathBuf>,
    /// The track playing now (an index into TRACKS).
    pub track: usize,
    #[cfg(windows)]
    player: Option<sound::Player>,
    sent: Option<(bool, usize, bool, usize)>,
    show: Option<(std::sync::Arc<Vec<sound::Cue>>, f64)>,
    /// Why tracks cannot play here.
    pub missing: Vec<(usize, String)>,
    game: Option<PathBuf>,
}

impl Music {
    /// `christmas`: today is in the Christmas holidays (December 23 through New Year's Eve).
    pub fn new(file: Option<PathBuf>, game: Option<PathBuf>, christmas: bool) -> Self {
        let choice: Choice = file
            .as_ref()
            .and_then(|f| fs::read(f).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let mut m = Music { choice, file, game, ..Default::default() };
        m.look();
        m.track = m.opening(christmas);
        m
    }
    /// Which tracks can play here now; those that cannot say why (on the Shuffle button). A track can come later:
    /// the pause menu music once the game has played it.
    fn look(&mut self) {
        self.missing.clear();
        for (i, t) in TRACKS.iter().enumerate() {
            if cfg!(test) && i == 0 {
                continue;
            }
            if let Err(why) = (t.make)(self.game.as_deref()) {
                self.missing.push((i, why));
            }
        }
    }
    /// The track the launcher opens with, whatever played last time (owner, 2026-12-23): in the Christmas holidays
    /// the Christmas music, otherwise the game's pause menu music; if that one can't play here yet, the first that can.
    fn opening(&self, christmas: bool) -> usize {
        let want = if christmas { sound::First::Christmas } else { sound::First::OtherDays };
        (0..TRACKS.len())
            .find(|i| TRACKS[*i].first == want && self.playable(*i))
            .or_else(|| (0..TRACKS.len()).find(|i| self.playable(*i)))
            .unwrap_or(0)
    }
    pub fn playable(&self, i: usize) -> bool {
        i < TRACKS.len() && !self.missing.iter().any(|(j, _)| *j == i)
    }
    fn save(&self) {
        if let Some(f) = &self.file {
            if let Some(dir) = f.parent() {
                let _ = fs::create_dir_all(dir);
            }
            if let Ok(b) = serde_json::to_vec_pretty(&self.choice) {
                let _ = larp_launcher::atomic(f, &b);
            }
        }
    }
    pub fn toggle(&mut self) {
        self.choice.on = !self.choice.on;
        self.choice.track = TRACKS[self.track].name.into();
        self.save();
    }
    /// On to another track that plays here; false when there is no other.
    pub fn shuffle(&mut self) -> bool {
        self.look();
        let n = TRACKS.len();
        let next = (1..n).map(|k| (self.track + k) % n).find(|i| self.playable(*i));
        if let Some(i) = next {
            self.track = i;
            self.choice.on = true;
            self.choice.track = TRACKS[i].name.into();
            self.save();
        }
        next.is_some()
    }
    pub fn name(&self) -> &'static str {
        TRACKS[self.track].name
    }
    /// The New Year's show began at `from` (the launcher's clock): its sounds go with it.
    pub fn fireworks(&mut self, from: f64, cues: impl FnOnce() -> Vec<sound::Cue>) {
        if self.show.as_ref().is_none_or(|(_, f)| *f != from) {
            self.show = Some((std::sync::Arc::new(cues()), from));
            self.sent = None;
        }
    }
    /// Tells the player what should sound now; cheap when nothing changed.
    pub fn step(&mut self, quiet: bool, now: f64) {
        let show_id = self.show.as_ref().map_or(0, |(c, _)| std::sync::Arc::as_ptr(c) as usize);
        let now_wish = (self.choice.on, self.track, quiet, show_id);
        if self.sent == Some(now_wish) {
            return;
        }
        self.sent = Some(now_wish);
        #[cfg(windows)]
        {
            if cfg!(test) {
                return;
            }
            let wanted = (self.choice.on && !quiet) || self.show.is_some();
            if self.player.is_none() && !wanted {
                return;
            }
            let player = self.player.get_or_insert_with(|| sound::Player::new(self.game.clone()));
            player.wish(sound::Wish {
                music: self.choice.on,
                track: self.track,
                quiet,
                show: self.show.as_ref().map(|(c, from)| (c.clone(), (now - from) as f32)),
            });
        }
        let _ = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_launcher_opens_with_christmas_in_the_holidays_and_the_pause_menu_music_otherwise() {
        let christmas = TRACKS.iter().position(|t| t.first == sound::First::Christmas).unwrap();
        let pause = TRACKS.iter().position(|t| t.first == sound::First::OtherDays).unwrap();
        // The pause menu music was playing last time: in the holidays the launcher still opens with Christmas.
        let mut m = Music { choice: Choice { on: true, track: TRACKS[pause].name.into() }, ..Default::default() };
        assert_eq!(m.opening(true), christmas);
        assert_eq!(m.opening(false), pause);
        // Before this PC's game has played the pause menu music: Christmas the rest of the year too.
        m.missing = vec![(pause, "not yet".into())];
        assert_eq!(m.opening(false), christmas);
    }
}
