//! m3ll0w's Better Larp 2.0: Home, Presets and System health.
use super::chrome::*;
use super::paint::*;
use super::*;
use larp_launcher::preflight::HealthSeverity;

/// The built-in presets as they are listed, lightest first.
const LISTED: [usize; 5] = [3, 2, 1, 0, 4];

/// How a preset is said in a line and in a sentence, its load of five and the word for it, and the video memory it
/// is meant for (GB; the same steps the recommendation uses).
struct Facts {
    line: &'static str,
    about: &'static str,
    load: u8,
    word: &'static str,
    needs: u32,
}
fn facts(name: &str) -> Facts {
    let (line, about, load, word, needs) = match name {
        "low_spec_8gb" => ("For cards with less video memory", "Keeps textures small, so the game fits on cards with 6 to 8 GB.", 1, "Light", 6),
        "series_s" => ("Light and steady", "The lightest console look. It leaves your graphics card the most room.", 2, "Light", 8),
        "series_x" => ("Balanced picture and speed", "The full console look, drawn sharper.", 3, "Medium", 12),
        "ps5_pro" => ("Sharper, with better ray tracing", "The best console look, with cleaner ray-traced reflections.", 4, "Heavy", 16),
        "high_end_pc" => ("Everything up, for strong cards", "Finer shadows, water and distance on top of better ray tracing.", 5, "Heavy", 20),
        _ => ("A preset you imported", "Your own preset. It sets only what is saved in its file.", 0, "Not known", 0),
    };
    Facts { line, about, load, word, needs }
}

/// All presets in the order they are listed, the player's own last.
pub(super) fn listed(count: usize) -> Vec<usize> {
    LISTED.into_iter().chain(BUILTIN_PRESETS.len()..count).collect()
}

/// The preset in a line.
pub(super) fn preset_line(name: &str) -> &'static str {
    facts(name).line
}

/// "RTX 3060 Ti" out of the card's full name.
fn card_name(gpu: &str) -> String {
    gpu.replace("NVIDIA ", "").replace("GeForce ", "").replace("AMD ", "").replace("(TM)", "").trim().to_owned()
}

impl AppState {
    pub(super) fn home(&mut self, p: &mut Painter, x: f32, y: f32) {
        let list = self.banners();
        if !list.is_empty() {
            // One line at a time, the most important first; the others one press away.
            let at = self.banner_at % list.len();
            let more = list.len() > 1;
            self.banner_strip(p, Rect::new(x + 48., y + 92., if more { 1080. } else { 1184. }, 42.), &list[at]);
            if more {
                let r = Rect::new(x + 1136., y + 92., 96., 42.);
                self.soft_button(p, BANNER_NEXT, r, &format!("{} of {}  ›", at + 1, list.len()), true);
            }
        }
        self.holiday.greeting(p, x + 640., y + 222., self.now());
        let ready = if self.game_running {
            "The game is running"
        } else if self.game.is_none() {
            "Choose your game first"
        } else {
            "Ready to play"
        };
        say(p, ready, x + 50., y + 401., 17., WHITE);
        self.title(p, lettering::Words::Build, x + 51., y + 437., 30.);
        let version = if self.version.is_empty() { String::new() } else { format!("  ·  Version {}", core::brand::shown(&self.version)) };
        let line = cut(p, &format!("{}{version}", self.subtitle()), 640., tx(17., false));
        say(p, &line, x + 50., y + 473., 17., WHITE);
        self.main_button(p, PLAY, Rect::new(x + 48., y + 496., 196., 60.), "Play", true);
        self.soft_button(p, HOME_CHANGE, Rect::new(x + 260., y + 496., 178., 60.), "Change preset", true);
        // The music: on or off, and another track once there is one.
        let on = self.music.choice.on;
        self.soft_button(p, HOME_MUSIC, Rect::new(x + 454., y + 496., 150., 60.), if on { "Music: On" } else { "Music: Off" }, true);
        if larp_launcher::sound::TRACKS.len() > 1 {
            self.soft_button(p, HOME_SHUFFLE, Rect::new(x + 620., y + 496., 120., 60.), "Shuffle", true);
        }
        self.tray(p, Rect::new(x + 48., y + 584., 1184., 132.));
    }
    /// The five tiles at the bottom of Home. Each opens its page.
    fn tray(&mut self, p: &mut Painter, tray: Rect) {
        self.pane(p, 0, tray, 28., 0.62, None);
        let mods = if self.cfg.mods.clean_launch {
            ("Off for now".to_string(), "Clean session is on".to_string())
        } else {
            let n = self.mod_inv.active_count() + usize::from(self.mod_inv.vise_active());
            let news = self.mod_upd.ready();
            let small = match news {
                0 => "Add or change mods".into(),
                1 => "1 update ready".into(),
                n => format!("{n} updates ready"),
            };
            (if n == 0 { "None active".into() } else { format!("{n} active") }, small)
        };
        let (last, when) = self.last_session.words(unix_now());
        let (_, health) = self.health_words();
        let checks = match &self.health {
            None => "Looking at your PC".to_string(),
            Some(h) if h.issue_count() == 0 => format!("{} checks passed", h.checks.len()),
            Some(_) => "Press to see what".into(),
        };
        let suits = match self.selected() {
            Some(i) if i == self.recommended() => "Best fit for this PC",
            Some(_) => "Your choice",
            None => "Your own settings",
        };
        let new = if self.update.is_some() { "Update ready" } else { "See what changed" };
        let version = self.changes.as_ref().map_or_else(|| core::brand::shown(&self.version).to_string(), |c| c.version.clone());
        let tiles: [(u32, Icon, &str, String, String); 5] = [
            (HOME_SESSION, Icon::Clock, "Last session", last, when),
            (HOME_PRESET, Icon::Screen, "Preset", self.subtitle(), suits.into()),
            (NEWS_TAB, Icon::Spark, "What's new", format!("Version {version}"), new.into()),
            (HOME_MODS_PILL, Icon::Box, "Mods", mods.0, mods.1),
            (HEALTH_TAB, Icon::Check, "System health", health, checks),
        ];
        let w = (tray.w - 24. - 4. * 10.) / 5.;
        for (i, (id, sign, name, big, small)) in tiles.into_iter().enumerate() {
            let r = Rect::new(tray.x + 12. + i as f32 * (w + 10.), tray.y + 12., w, 108.);
            self.fill(p, id, r, 16.);
            icon(p, sign, r.x + 24., r.y + 25., WHITE);
            say(p, name, r.x + 41., r.y + 30., 15., SUB);
            let big = cut(p, &big, r.w - 32., tx(21., true));
            strong(p, &big, r.x + 16., r.y + 65., 21., WHITE);
            let small = cut(p, &small, r.w - 32., tx(14.5, false));
            say(p, &small, r.x + 16., r.y + 90., 14.5, SUB);
            p.hit(id, Part::Button, r);
            self.ring(p, id, r, 16.);
        }
    }

    // ---- Presets ----------------------------------------------------------------------------------------------

    /// Which preset the right side shows: the one last pointed out, else the one in use, else the best fit.
    pub(super) fn shown_preset(&self) -> usize {
        let i = self.preset_shown.or_else(|| self.selected()).unwrap_or_else(|| self.recommended());
        i.min(self.presets.len().saturating_sub(1))
    }
    /// Better ray tracing for the preset on the right: as it is in use, as chosen for it, or as the preset has it.
    pub(super) fn shown_rays(&self) -> bool {
        let i = self.shown_preset();
        if self.selected() == Some(i) {
            return beer_rr::is_on(&self.settings);
        }
        self.preset_rays.unwrap_or_else(|| beer_rr::in_preset(&self.presets[i]))
    }
    fn this_pc(&self) -> String {
        let mut parts = vec![];
        if let Some(g) = &self.hw.gpu {
            parts.push(card_name(g))
        }
        if let Some(m) = self.hw.dedicated_mib.filter(|m| *m > 0) {
            parts.push(format!("{:.0} GB video memory", m as f64 / 1024.))
        }
        if let Some(r) = &self.hw.resolution {
            parts.push(r.replace('x', " x "))
        }
        if parts.is_empty() { "This PC could not be read".into() } else { format!("This PC: {}", parts.join(", ")) }
    }
    pub(super) fn presets_view(&mut self, p: &mut Painter, x: f32, y: f32) {
        page_title(p, x, y, "Presets", "One choice sets everything. You can still change any setting.");
        let pc = self.this_pc();
        let pc = cut(p, &pc, 640., tx(15.5, false));
        p.text_right(&pc, x + 1230., y + 153., tx(15.5, false), WHITE, false);
        let left = Rect::new(x + 48., y + 176., 404., 536.);
        self.pane(p, 0, left, 28., 0.5, None);
        let shown = self.shown_preset();
        let (used, best) = (self.selected(), self.recommended());
        let all = listed(self.presets.len());
        let view = left.h - 24.;
        let step = ((view + 8.) / all.len().max(5) as f32).max(72.);
        self.scroll_max = (step * all.len() as f32 - 8. - view).max(0.);
        if std::mem::take(&mut self.reveal)
            && let Some(at) = all.iter().position(|i| PRESET_LIST + *i as u32 == self.focus)
        {
            let top = at as f32 * step;
            self.scroll = self.scroll.clamp((top + step - 8. - view).max(0.), top);
        }
        self.scroll = self.scroll.clamp(0., self.scroll_max);
        p.push_clip(Rect::new(left.x, left.y + 6., left.w, left.h - 12.));
        for (n, &i) in all.iter().enumerate() {
            let id = PRESET_LIST + i as u32;
            let r = Rect::new(left.x + 12., left.y + 12. + n as f32 * step - self.scroll, left.w - 24., step - 8.);
            let on = shown == i;
            p.rect(r, veil(if on { 0.2 } else { 0.08 }), 17.);
            self.light(p, id, r, 17.);
            if on {
                p.border(r, CYAN.alpha(if self.mode == InputMode::Pointer { 1. } else { 0.5 }), 2., 17., None);
            }
            let name = preset_library::display_name(&self.presets[i].name).to_owned();
            let mid = r.y + r.h * 0.5;
            let name = cut(p, &name, 230., tx(19.5, true));
            strong(p, &name, r.x + 22., mid - 6., 19.5, WHITE);
            say(p, facts(&self.presets[i].name).line, r.x + 22., mid + 20., 15., SUB);
            if best == i {
                badge(p, r.right() - 14., mid - 13., "Best fit", CYAN);
            }
            if used == Some(i) {
                p.text_right("In use", r.right() - 16., mid + 20., tx(15., false), WHITE, false);
            }
            p.hit(id, Part::Button, r);
            self.ring(p, id, r, 17.);
        }
        p.pop_clip();
        self.preset_panel(p, Rect::new(x + 472., y + 176., 760., 536.), shown);
    }
    fn preset_panel(&mut self, p: &mut Painter, r: Rect, i: usize) {
        self.pane(p, 0, r, 28., 0.5, None);
        let preset = self.presets[i].clone();
        let name = preset_library::display_name(&preset.name).to_owned();
        let f = facts(&preset.name);
        let (l, w) = (r.x + 28., r.w - 56.);
        let title = cut(p, &name, w, tx(28., true));
        strong(p, &title, l, r.y + 47., 28., WHITE);
        say(p, f.about, l, r.y + 75., 16., SUB);
        let half = (w - 44.) * 0.5;
        say(p, "Graphics load", l, r.y + 115., 15.5, SUB);
        p.text_right(f.word, l + half, r.y + 115., tx(15.5, true), WHITE, false);
        let seg = (half - 4. * 5.) / 5.;
        for k in 0..5u8 {
            let c = if k < f.load { CYAN } else { veil(0.18) };
            p.rect(Rect::new(l + k as f32 * (seg + 5.), r.y + 126., seg, 7.), c, 3.5);
        }
        let l2 = l + half + 44.;
        say(p, "Made for video memory of", l2, r.y + 115., 15.5, SUB);
        let have = self.hw.dedicated_mib.filter(|m| *m > 0).map(|m| m as f32 / 1024.);
        let short = f.needs > 0 && have.is_some_and(|h| h + 0.6 < f.needs as f32);
        let words = match (f.needs, have) {
            (0, _) => "Not known".to_string(),
            (n, Some(h)) if short => format!("{n} GB, you have {h:.0}"),
            (n, _) => format!("{n} GB"),
        };
        let color = if short { AMBER } else { WHITE };
        p.text_right(&words, l2 + half, r.y + 115., tx(15.5, true), color, false);
        p.rect(Rect::new(l2, r.y + 126., half, 7.), veil(0.18), 3.5);
        let part = (f.needs as f32 / have.unwrap_or(24.).max(1.)).clamp(0., 1.);
        p.rect(Rect::new(l2, r.y + 126., (half * part).max(7.), 7.), if short { AMBER } else { CYAN }, 3.5);

        self.rays_card(p, Rect::new(r.x + 16., r.y + 156., r.w - 32., 150.), i);
        let foot = r.bottom() - 106.;
        let middle = Rect::new(r.x + 16., r.y + 318., r.w - 32., foot - r.y - 330.);
        if self.preset_compare {
            self.compare(p, middle, &preset);
        } else {
            self.preset_values(p, middle, &preset);
        }
        let used = self.selected() == Some(i);
        let mut left = r.x + 16.;
        if self.writable() {
            if used {
                let b = Rect::new(left, foot, 220., 56.);
                p.rect(b, veil(0.08), 28.);
                let tw = p.measure("In use", tx(17.5, true), false);
                icon(p, Icon::Check, b.x + (b.w - tw) * 0.5 - 10., b.y + 28., CYAN);
                strong(p, "In use", b.x + (b.w - tw) * 0.5 + 8., b.y + 34., 17.5, WHITE);
                left += b.w + 14.;
            } else {
                let text = format!("Use {name}");
                let bw = (p.measure(&text, tx(17.5, true), false) + 60.).clamp(220., 330.);
                let text = cut(p, &text, bw - 30., tx(17.5, true));
                self.main_button(p, PRESET_USE, Rect::new(left, foot, bw, 56.), &text, false);
                left += bw + 14.;
            }
        }
        let list = if self.preset_compare { "Hide the list" } else { "Compare with yours" };
        for (id, text) in [(PRESET_CUSTOM, "Customize"), (PRESET_COMPARE, list)] {
            let bw = p.measure(text, tx(17., true), false) + 44.;
            self.soft_button(p, id, Rect::new(left, foot, bw, 56.), text, false);
            left += bw + 14.;
        }
        let note = if used { "This is what the game uses now." } else { "Nothing changes until you press Use." };
        say(p, note, r.x + 18., r.bottom() - 22., 15., SUB);
    }
    /// Better ray tracing (Beer RR): the quick switch on every preset, first made for Series S.
    fn rays_card(&mut self, p: &mut Painter, r: Rect, i: usize) {
        self.fill(p, 0, r, 20.);
        let able = self.beer_rr_offered() && self.writable();
        let on = able && self.shown_rays();
        icon(p, Icon::Spark, r.x + 29., r.y + 32., if able { CYAN } else { SUB });
        strong(p, "Better ray tracing", r.x + 50., r.y + 38., 18.5, if able { WHITE } else { SUB });
        let about = if able {
            "Cleaner, sharper reflections instead of grainy ones."
        } else if self.beer_rr_offered() {
            "Settings cannot be changed right now."
        } else {
            "Needs an NVIDIA RTX card."
        };
        say(p, about, r.x + 50., r.y + 63., 15.5, SUB);
        if able {
            let hit = Rect::new(r.x + 8., r.y + 8., r.w - 16., 68.);
            self.light(p, BEER_RR, hit, 14.);
            self.toggle(p, BEER_RR, r.right() - 76., r.y + 24., on);
            p.hit(BEER_RR, Part::Toggle, hit);
            self.ring(p, BEER_RR, hit, 14.);
        }
        p.rect(Rect::new(r.x + 20., r.y + 84., r.w - 40., 1.), veil(0.22), 0.);
        let line = r.y + 121.;
        if !on {
            let t = if able { "Also turns on DLSS and Ray Reconstruction. Starts with the next launch." } else { "Everything else in this preset works." };
            say(p, t, r.x + 20., line, 15.5, SUB);
            return;
        }
        let own = beer_rr::in_preset(&self.presets[i]);
        say(p, if own { "Part of it" } else { "Also turned on" }, r.x + 20., line, 15.5, SUB);
        let mut left = r.x + 146.;
        for t in ["DLSS", "Ray Reconstruction", "Raw reflections"] {
            icon(p, Icon::Check, left, line - 5., GREEN);
            strong(p, t, left + 14., line, 15.5, WHITE);
            left += 14. + p.measure(t, tx(15.5, true), false) + 26.;
        }
        if !own {
            let u = Rect::new(r.right() - 100., line - 23., 84., 34.);
            self.light(p, RAYS_UNDO, u, 17.);
            icon(p, Icon::Undo, u.x + 18., u.y + 17., WHITE);
            strong(p, "Undo", u.x + 32., line, 15.5, WHITE);
            p.hit(RAYS_UNDO, Part::Button, u);
            self.ring(p, RAYS_UNDO, u, 17.);
        }
    }
    /// Four facts of the preset.
    fn preset_values(&mut self, p: &mut Painter, r: Rect, preset: &Preset) {
        let get = |key: &str| {
            let row = ROWS[rows::index(key)];
            let v = preset.settings.get("graphics", key).and_then(|v| v.scalar_text()).unwrap_or_else(|| row.default().into());
            (row.label(&v), v)
        };
        let upscaling = match get("upscaler") {
            (_, v) if v == "off" => "Off".to_string(),
            (name, _) => format!("{name} {}", get("upscaler_mode").0),
        };
        let cap = ROWS[rows::index("frame_rate")].value(&self.settings);
        let values = [
            ("Upscaling", upscaling),
            ("Ray tracing", if self.shown_rays() { "Better".into() } else { "On".into() }),
            ("Your frame limit", if cap == "0" { "None".into() } else { format!("{cap} fps") }),
            ("Frame generation", get("fg_multiplier").0),
        ];
        let w = (r.w - 30.) / 4.;
        for (k, (name, value)) in values.into_iter().enumerate() {
            let c = Rect::new(r.x + k as f32 * (w + 10.), r.y, w, r.h.min(88.));
            self.fill(p, 0, c, 16.);
            say(p, name, c.x + 16., c.y + 33., 15., SUB);
            let value = cut(p, &value, w - 28., tx(17.5, true));
            strong(p, &value, c.x + 16., c.y + 62., 17.5, WHITE);
        }
    }
    /// What the preset would change, from yours to its own.
    fn compare(&mut self, p: &mut Painter, r: Rect, preset: &Preset) {
        self.fill(p, 0, r, 16.);
        let mut list = vec![];
        // Better ray tracing has its own switch above.
        let rays = self.shown_rays() && !beer_rr::in_preset(preset);
        for row in ROWS.iter().filter(|row| row.listed()) {
            let (section, key) = row.location();
            if preset.settings.get(section, key).is_none() || matches!(row.kind, Kind::Preset) || (rays && beer_rr::KEYS.contains(&key)) {
                continue;
            }
            let (mine, theirs) = (row.value(&self.settings), row.value(&preset.settings));
            if mine != theirs {
                list.push(format!("{}: {} → {}", row.title, row.label(&mine), row.label(&theirs)));
            }
        }
        if list.is_empty() {
            say(p, "The same as yours.", r.x + 16., r.y + 31., 15.5, WHITE);
            return;
        }
        let lines = (((r.h - 10.) / 22.) as usize).max(1);
        let more = list.len().saturating_sub(lines * 2);
        let shown = if more > 0 { lines * 2 - 1 } else { list.len() };
        for (k, line) in list.iter().take(shown).enumerate() {
            let (col, row) = ((k / lines) as f32, (k % lines) as f32);
            let line = cut(p, line, r.w * 0.5 - 28., tx(14.5, false));
            say(p, &line, r.x + 16. + col * r.w * 0.5, r.y + 23. + row * 22., 14.5, WHITE);
        }
        if more > 0 {
            let words = format!("and {} more", list.len() - shown);
            say(p, &words, r.x + 16. + r.w * 0.5, r.y + 23. + (lines - 1) as f32 * 22., 14.5, SUB);
        }
    }

    // ---- System health ----------------------------------------------------------------------------------------

    pub(super) fn health_view(&mut self, p: &mut Painter, x: f32, y: f32) {
        page_title(p, x, y, "System health", "What this PC could trip over, and how to fix it. Nothing changes unless you press a button.");
        let r = Rect::new(x + 48., y + 176., 1184., 536.);
        self.pane(p, 0, r, 28., 0.52, None);
        let Some(report) = &self.health else {
            let t = if self.smoke { "Checks run when the launcher opens" } else { "Looking at your PC…" };
            say(p, t, r.x + 28., r.y + 48., 17., SUB);
            return;
        };
        let mut checks = report.checks.clone();
        checks.sort_by_key(|c| match c.severity {
            HealthSeverity::Critical => 0,
            HealthSeverity::Warning => 1,
            HealthSeverity::Tip => 2,
            HealthSeverity::Ok => 3,
        });
        let room = r.w - 330.;
        let heights: Vec<f32> = checks.iter().map(|c| p.wrapped_height(&c.detail, room, tx(15., false)) + 46.).collect();
        let view = r.h - 24.;
        self.scroll_max = (heights.iter().sum::<f32>() - view).max(0.);
        self.scroll = self.scroll.clamp(0., self.scroll_max);
        let mut top = r.y + 12. - self.scroll;
        p.push_clip(Rect::new(r.x, r.y + 12., r.w, view));
        for (i, (c, h)) in checks.iter().zip(heights).enumerate() {
            let dot = match c.severity {
                HealthSeverity::Critical => PINK,
                HealthSeverity::Warning => AMBER,
                HealthSeverity::Tip => CYAN,
                HealthSeverity::Ok => GREEN,
            };
            p.hit(HEALTH_ROW + i as u32, Part::Label, Rect::new(r.x + 14., top, r.w - 28., h - 2.));
            p.rect(Rect::new(r.x + 30., top + 15., 10., 10.), dot, 5.);
            strong(p, &c.title, r.x + 54., top + 26., 16.5, WHITE);
            p.wrap(&c.detail, r.x + 54., top + 48., room, tx(15., false), SUB);
            let buttons: &[(u32, &str)] = match (c.id.as_str(), c.severity) {
                (_, HealthSeverity::Ok) => &[],
                ("nvidia.shader_heap", _) => &[(HEAP, "Fix")],
                ("windows.developer_mode", _) => &[(DEVELOPER, "Open")],
                ("windows.power_plan", _) => &[(POWER_SETTINGS, "Open")],
                // Fix asks Windows for administrator rights (the player's own choice); Open is the manual way.
                ("system.pagefile", HealthSeverity::Warning) => &[(PAGEFILE, "Fix"), (PAGEFILE_SETTINGS, "Open")],
                _ => &[],
            };
            let mut right = r.right() - 26.;
            for &(id, text) in buttons.iter().rev() {
                self.soft_button(p, id, Rect::new(right - 96., top + 12., 96., 38.), text, false);
                right -= 106.;
            }
            top += h;
            p.rect(Rect::new(r.x + 28., top - 1., r.w - 56., 1.), veil(0.12), 0.);
        }
        p.pop_clip();
    }
}
