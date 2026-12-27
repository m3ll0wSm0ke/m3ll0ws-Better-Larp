//! m3ll0w's Better Larp 2.0: the Settings pages (the list on the left, one page on the right), the launcher's own
//! look, the last session, and what the new buttons do.
use super::chrome::*;
use super::paint::*;
use super::*;

/// The pages of Settings, as the list on their left shows them.
const PAGES_LEFT: [(&str, u32, Page, Icon); 8] = [
    ("Graphics", NAV + 1, Page::Graphics, Icon::Spark),
    ("Display & HDR", NAV + 2, Page::Display, Icon::Screen),
    ("Controls", NAV + 3, Page::Controls, Icon::Pad),
    ("Overlay & HUD", NAV + 4, Page::Overlay, Icon::Gauge),
    ("Before launch", NAV + 6, Page::PreLaunch, Icon::Arrow),
    ("Experimental", NAV + 5, Page::Experimental, Icon::Flask),
    ("This launcher", LOOK_PAGE, Page::Look, Icon::Box),
    ("Raw tweaks", RAW_PAGE, Page::Experimental, Icon::Code),
];
/// The right panel, its rows, and the part that scrolls.
const PANEL_X: f32 = 302.;
const PANEL_W: f32 = 930.;
pub(super) const ROWS_X: f32 = PANEL_X + 24.;
pub(super) const ROWS_W: f32 = PANEL_W - 48.;
const ROWS_TOP: f32 = 152.;
const ROWS_BOTTOM: f32 = 704.;
const ROW_H: f32 = 53.;
const GROUP_H: f32 = 40.;
const CHOICE_H: f32 = 38.;
const GUARD_H: f32 = 56.;
const MFG_H: f32 = 58.;
/// The glass slider: its length, and half its grip.
const TINT_W: f32 = 300.;
const GRIP: f32 = 9.;
/// A setting's slider: its length.
const TRACK_W: f32 = 210.;

/// A slider in hand: where it can be caught (pixels), its value before and now.
#[derive(Clone, Copy, Debug)]
pub(super) struct Drag {
    node: u32,
    rect: Rect,
    before: i64,
    now: i64,
}
/// The value at `f` of a slider's length, on its steps.
pub(super) fn on_step(min: i64, max: i64, step: i64, f: f32) -> i64 {
    (min + ((max - min) as f64 * f64::from(f) / step as f64).round() as i64 * step).clamp(min, max)
}
/// A slider's value as its setting holds it: the first person view's lowest place is the game's own.
pub(super) fn slider_text(key: &str, value: i64, min: i64) -> String {
    if key == "first_person_fov" && value == min { "0".into() } else { value.to_string() }
}
/// The note of a saved glass change: no message is shown for it.
pub(super) const GLASS_NOTE: &str = "Launcher look";

/// When the game was last played and for how long, from the start script's own record.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct LastSession(Option<(i64, i64)>);

impl LastSession {
    pub fn read(root: &Path) -> Self {
        let path = root.join("logs/session.json");
        let read = || {
            let session: serde_json::Value = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
            let start = session["start"].as_i64()?;
            // Written again when the game has closed; still pending means it never said so.
            session["exit_code"].as_i64()?;
            let end = fs::metadata(&path).ok()?.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs() as i64;
            (end >= start).then_some((start, end - start))
        };
        Self(read())
    }
    /// The two lines of its tile.
    pub fn words(self, now: i64) -> (String, String) {
        let Some((start, seconds)) = self.0 else { return ("Not played yet".into(), String::new()) };
        let (h, m) = (seconds / 3600, seconds % 3600 / 60);
        let long = match (h, m) {
            (0, 0) => "Under a minute".into(),
            (0, m) => format!("{m} min"),
            (h, m) => format!("{h} h {m} min"),
        };
        let ago = (now - start - seconds).max(0);
        let when = match ago {
            0..3600 => "Just now".into(),
            3600..86400 => format!("{} hours ago", (ago / 3600).max(1)).replace("1 hours", "1 hour").replace("11 hour ago", "11 hours ago").replace("21 hour ago", "21 hours ago"),
            86400..172800 => "Yesterday".into(),
            _ => format!("{} days ago", ago / 86400),
        };
        (long, when)
    }
}

impl AppState {
    /// Few and short enough to stand side by side.
    pub(super) fn side_by_side(&self, i: usize) -> bool {
        if !matches!(ROWS[i].kind, Kind::Choice) {
            return false;
        }
        let choices = self.choices(i);
        (2..=4).contains(&choices.len()) && choices.iter().map(|(_, l)| l.chars().count()).sum::<usize>() <= 34
    }
    /// The value in force, as its choices spell it.
    fn token(&self, i: usize) -> String {
        let v = ROWS[i].value(&self.settings);
        let known = self.choices(i).iter().any(|(c, _)| c.eq_ignore_ascii_case(&v));
        match v.as_str() {
            "true" if !known => "on".into(),
            "false" if !known => "off".into(),
            _ => v,
        }
    }
    /// The value a setting goes back to: the preset's in use, else its default.
    fn usual(&self, i: usize) -> String {
        let row = ROWS[i];
        let (section, key) = row.location();
        let preset = self.selected().map(|i| &self.presets[i]);
        match preset.filter(|p| p.settings.get(section, key).is_some()) {
            Some(p) => row.value(&p.settings),
            None => row.default().into(),
        }
    }
    /// Which settings are not at that value. Worked out once for each change of the settings.
    fn note_changed(&mut self) {
        if self.changed.0 == self.settings_fingerprint && self.changed.1.len() == ROWS.len() {
            return;
        }
        let all = (0..ROWS.len())
            .map(|i| {
                let quiet = matches!(ROWS[i].kind, Kind::Preset | Kind::Monitor | Kind::Text) || ROWS[i].key == "console";
                !quiet && self.visible(i) && !ROWS[i].value(&self.settings).eq_ignore_ascii_case(&self.usual(i))
            })
            .collect();
        self.changed = (self.settings_fingerprint.clone(), all);
    }
    fn is_changed(&self, i: usize) -> bool {
        self.changed.1.get(i).copied().unwrap_or(false)
    }
    fn changed_on(&self, page: Page, raw: bool) -> usize {
        let Some(section) = page.section() else { return 0 };
        let want = if raw { Section::Raw } else { section };
        ROWS.iter().enumerate().filter(|(i, row)| row.section == want && self.is_changed(*i)).count()
    }
    fn on_raw(&self) -> bool {
        self.page == Page::Experimental && self.raw_tweaks
    }

    /// The list of pages on the left of Settings, with the search above it.
    fn settings_list(&mut self, p: &mut Painter, x: f32, y: f32) {
        let r = Rect::new(x + 48., y + 88., 238., 624.);
        self.pane(p, 0, r, 26., 0.5, None);
        let bar = Rect::new(r.x + 14., r.y + 14., r.w - 28., 42.);
        let asked = !self.settings_search.is_empty();
        p.rect(bar, BASE.alpha(0.5), 21.);
        self.light(p, SETTINGS_SEARCH, bar, 21.);
        let edge = if self.search_focused { CYAN } else { veil(0.18) };
        p.border(bar, edge, if self.search_focused { 1.8 } else { 1. }, 21., None);
        icon(p, Icon::Search, bar.x + 21., bar.y + 21., WHITE.alpha(0.85));
        let (text, c) = if self.search_focused {
            (format!("{}|", self.settings_search), WHITE)
        } else if asked {
            (self.settings_search.clone(), WHITE)
        } else {
            ("Search settings".into(), SUB)
        };
        // The end of a long search stays in view.
        let mut text = text;
        while p.measure(&text, tx(15., false), false) > bar.w - 80. && !text.is_empty() {
            text.remove(0);
        }
        say(p, &text, bar.x + 40., bar.y + 26., 15., c);
        p.hit(SETTINGS_SEARCH, Part::Value, bar);
        self.ring(p, SETTINGS_SEARCH, bar, 21.);
        if asked {
            let clear = Rect::new(bar.right() - 37., bar.y + 5., 32., 32.);
            self.light(p, SETTINGS_SEARCH_CLEAR, clear, 16.);
            p.text_center("×", clear.x + 16., clear.y + 22., tx(18., true), WHITE);
            p.hit(SETTINGS_SEARCH_CLEAR, Part::Button, clear);
            self.ring(p, SETTINGS_SEARCH_CLEAR, clear, 16.);
        } else if !self.search_focused {
            let key = Rect::new(bar.right() - 32., bar.y + 11., 20., 20.);
            p.rect(key, veil(0.12), 5.);
            p.text_center("/", key.x + 10., key.y + 15., tx(14., true), SUB);
        }
        for (n, (name, id, page, sign)) in PAGES_LEFT.into_iter().enumerate() {
            let b = Rect::new(r.x + 12., r.y + 70. + n as f32 * 49., r.w - 24., 45.);
            let raw = id == RAW_PAGE;
            let on = self.page == page && raw == self.on_raw() && !asked;
            if on {
                p.rect(b, veil(0.22), 14.);
            }
            self.light(p, id, b, 14.);
            icon(p, sign, b.x + 25., b.y + 22.5, WHITE);
            p.text(name, b.x + 47., b.y + 28., tx(16., on), WHITE, false);
            if self.changed_on(page, raw) > 0 {
                p.rect(Rect::new(b.right() - 21., b.y + 18.5, 8., 8.), CYAN, 4.);
            }
            p.hit(id, Part::Button, b);
            self.ring(p, id, b, 14.);
        }
        if let Some(have) = self.hw.dedicated_mib.filter(|m| *m > 0) {
            let foot = r.bottom() - 74.;
            say(p, "Video memory", r.x + 18., foot + 6., 15., SUB);
            let have = have as f32 / 1024.;
            let budget = ROWS[rows::index("card_budget")].value(&self.settings).parse::<f32>().unwrap_or(0.) / 1024.;
            let percent = ROWS[rows::index("vram_limit")].value(&self.settings).parse::<f32>().unwrap_or(100.);
            // What the game may use: the player's own limits, else all but what Windows keeps.
            let may = if budget > 0. { budget.min(have) } else { have * percent / 100. };
            p.rect(Rect::new(r.x + 18., foot + 18., r.w - 36., 7.), veil(0.18), 3.5);
            p.rect(Rect::new(r.x + 18., foot + 18., (r.w - 36.) * (may / have).clamp(0.05, 1.), 7.), CYAN, 3.5);
            let words = if may + 0.05 < have { format!("Up to {may:.1} of {have:.0} GB") } else { format!("All {have:.0} GB, as needed") };
            say(p, &words, r.x + 18., foot + 48., 15., WHITE);
        }
    }

    fn item_height(item: Item) -> f32 {
        match item {
            Item::Head(_) => 46.,
            Item::Group(_) => GROUP_H,
            Item::Row(_) => ROW_H,
            Item::MfgUnlocker => MFG_H,
            Item::Guard(_) => GUARD_H,
            Item::Preset(_) | Item::Choice(..) => CHOICE_H,
        }
    }
    fn item_id(&self, item: Item) -> u32 {
        match item {
            Item::Row(i) => ROW + i as u32,
            Item::Head(Section::Raw) => RAW_TOGGLE,
            Item::Preset(i) => TEMPLATE + i as u32,
            Item::Choice(_, j) => CHOICE + j as u32,
            Item::Guard(i) => GUARD + i as u32 * 4,
            Item::MfgUnlocker if matches!(self.focus, MFG_REMOVE | MFG_DOWNLOAD) => self.focus,
            Item::MfgUnlocker => MFG_INSTALL,
            Item::Head(_) | Item::Group(_) => 0,
        }
    }

    /// One page of settings.
    pub(super) fn list(&mut self, p: &mut Painter, x: f32, y: f32) {
        self.note_changed();
        self.settings_list(p, x, y);
        let r = Rect::new(x + PANEL_X, y + 88., PANEL_W, 624.);
        self.pane(p, 0, r, 26., 0.5, None);
        let asked = !self.settings_search.trim().is_empty();
        let title = if asked { "Search" } else if self.on_raw() { "Raw tweaks" } else { self.page.section().unwrap().title() };
        strong(p, title, x + ROWS_X, r.y + 45., 28., WHITE);
        self.page_buttons(p, r, asked);
        let items = self.items();
        let extra = self.extra_height(p);
        let total: f32 = items.iter().map(|i| Self::item_height(*i)).sum::<f32>() + extra;
        let view = ROWS_BOTTOM - ROWS_TOP;
        self.scroll_max = (total - view).max(0.);
        if std::mem::take(&mut self.reveal) {
            let mut top = 0.;
            for item in &items {
                let hh = Self::item_height(*item);
                let id = self.item_id(*item);
                if id != 0 && id == self.focus {
                    if top < self.scroll + GROUP_H {
                        self.scroll = (top - GROUP_H).max(0.);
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
        p.push_clip(Rect::new(x + ROWS_X - 14., y + ROWS_TOP, ROWS_W + 28., view));
        let mut top = y + ROWS_TOP - sc;
        if items.is_empty() && asked {
            let line = cut(p, &format!("Nothing is called \"{}\"", self.settings_search.trim()), ROWS_W, tx(17., true));
            strong(p, &line, x + ROWS_X, y + ROWS_TOP + 34., 17., WHITE);
            say(p, "Try one word, such as shadow or trigger. Esc clears the search.", x + ROWS_X, y + ROWS_TOP + 62., 15.5, SUB);
        }
        self.row_free = None;
        for item in items {
            let hh = Self::item_height(item);
            if top + hh >= y + ROWS_TOP && top <= y + ROWS_BOTTOM {
                match item {
                    Item::Head(section) => self.section_head(p, x, top, section),
                    Item::Group(name) => strong(p, name, x + ROWS_X, top + 27., 16., CYAN),
                    Item::Row(i) => self.row(p, x, top, i),
                    Item::Preset(i) => {
                        let name = preset_library::display_name(&self.presets[i].name).to_owned();
                        let on = self.selected() == Some(i);
                        self.list_option(p, x, top, TEMPLATE + i as u32, &name, on);
                    }
                    Item::Choice(i, j) => {
                        let (value, label) = self.choices(i)[j].clone();
                        let on = self.token(i).eq_ignore_ascii_case(&value);
                        self.list_option(p, x, top, CHOICE + j as u32, &label, on);
                    }
                    Item::Guard(i) => self.setting_guard(p, x, top, i),
                    Item::MfgUnlocker => self.mfg_controls(p, x + ROWS_X, top),
                }
            }
            top += hh;
        }
        if extra > 0. && top < y + ROWS_BOTTOM {
            self.extras(p, Rect::new(x + ROWS_X, top + 14., ROWS_W, extra - 14.));
        }
        p.pop_clip();
        if self.scroll_max > 0. {
            let bar = view * view / (view + self.scroll_max);
            let at = (view - bar) * (sc / self.scroll_max).clamp(0., 1.);
            p.rect(Rect::new(r.right() - 13., y + ROWS_TOP + at, 4., bar), veil(0.35), 2.);
        }
    }
    /// At the top right of a page: how many settings are changed, and putting them all back.
    fn page_buttons(&mut self, p: &mut Painter, r: Rect, asked: bool) {
        let mut right = r.right() - 20.;
        if asked {
            return;
        }
        let n = self.changed_on(self.page, self.on_raw());
        if n > 0 && self.writable() {
            let b = Rect::new(right - 122., r.y + 18., 122., 38.);
            self.light(p, PAGE_RESET, b, 19.);
            icon(p, Icon::Undo, b.x + 20., b.y + 19., WHITE);
            strong(p, "Reset page", b.x + 36., b.y + 24.5, 15.5, WHITE);
            p.hit(PAGE_RESET, Part::Button, b);
            self.ring(p, PAGE_RESET, b, 19.);
            right = b.x - 14.;
            p.text_right(&format!("{n} changed"), right, r.y + 42.5, tx(15.5, false), SUB, false);
            right -= 100.;
        }
        if self.page == Page::Graphics {
            for (id, text) in [(PRESET_EXPORT, "Export preset"), (PRESET_IMPORT, "Import preset")] {
                if id == PRESET_IMPORT && !self.writable() {
                    continue;
                }
                let w = p.measure(text, tx(15.5, true), false) + 30.;
                self.soft_button(p, id, Rect::new(right - w, r.y + 18., w, 38.), text, false);
                right -= w + 10.;
            }
        }
    }
    fn section_head(&mut self, p: &mut Painter, x: f32, top: f32, section: Section) {
        if section == Section::Raw {
            let text = if self.raw_tweaks { "Hide the game's raw settings" } else { "Show the game's raw settings" };
            self.soft_button(p, RAW_TOGGLE, Rect::new(x + ROWS_X, top + 5., 290., 36.), text, false);
        } else {
            strong(p, section.title(), x + ROWS_X, top + 31., 16., CYAN);
        }
    }
    fn list_option(&mut self, p: &mut Painter, x: f32, top: f32, id: u32, name: &str, selected: bool) {
        let r = Rect::new(x + ROWS_X + ROWS_W - 340., top + 2., 340., CHOICE_H - 4.);
        p.rect(r, if selected { CYAN.alpha(0.22) } else { veil(0.1) }, 12.);
        self.light(p, id, r, 12.);
        let name = cut(p, name, r.w - 60., tx(15.5, selected));
        p.text(&name, r.x + 18., r.y + 22.5, tx(15.5, selected), WHITE, false);
        if selected {
            icon(p, Icon::Check, r.right() - 22., r.y + 17., CYAN);
        }
        p.hit(id, Part::Button, r);
        self.ring(p, id, r, 12.);
    }
    /// A conflict in one line under its row, with its fix.
    fn setting_guard(&mut self, p: &mut Painter, x: f32, top: f32, i: usize) {
        let guard = self.guardrails[i].clone();
        let r = Rect::new(x + ROWS_X - 6., top + 3., ROWS_W + 12., GUARD_H - 8.);
        let color = if guard.severity == frontier::GuardrailSeverity::Conflict { PINK } else { AMBER };
        p.rect(r, color.alpha(0.13), 14.);
        let mut right = r.right() - 8.;
        if self.writable() {
            for (j, fix) in guard.fixes.iter().enumerate().rev() {
                let w = (p.measure(&fix.label, tx(15.5, true), false) + 34.).min(430.);
                let b = Rect::new(right - w, r.y + 8., w, 32.);
                self.soft_button(p, GUARD + i as u32 * 4 + j as u32, b, &fix.label, false);
                right -= w + 8.;
            }
        }
        let room = right - r.x - 30.;
        let title = cut(p, &guard.title, room, tx(15., true));
        strong(p, &title, r.x + 16., r.y + 20., 15., color);
        let mut detail = guard.detail.clone();
        if p.measure(&detail, tx(14., false), false) > room {
            // The first sentence; the fix says the rest.
            detail = detail.split_inclusive(". ").next().unwrap_or("").trim().to_owned();
        }
        let detail = cut(p, &detail, room, tx(14., false));
        say(p, &detail, r.x + 16., r.y + 40., 14., WHITE.alpha(0.88));
    }
    fn row(&mut self, p: &mut Painter, x: f32, top: f32, i: usize) {
        let row = ROWS[i];
        let id = ROW + i as u32;
        let r = Rect::new(x + ROWS_X - 12., top, ROWS_W + 24., ROW_H);
        let (l, right) = (x + ROWS_X, x + ROWS_X + ROWS_W);
        let enabled = self.enabled(i);
        let lit = self.highlighted(id) || (0..8).any(|j| self.highlighted(SEGMENT + i as u32 * 8 + j)) || self.highlighted(ROW_RESET + i as u32);
        self.light_if(p, id, lit, r.inset(0., 1.5), 14., false);
        p.rect(Rect::new(l, r.bottom() - 0.5, ROWS_W, 1.), veil(0.13), 0.);
        let a = if enabled { 1. } else { 0.5 };
        let mid = r.y + ROW_H * 0.5;
        let name = cut(p, row.title, 400., tx(16.5, false));
        p.text(&name, l, mid + 6., tx(16.5, false), WHITE.alpha(a), false);
        let mut end = l + p.measure(&name, tx(16.5, false), false);
        if let Some(note) = self.row_badge(i) {
            say(p, note, end + 14., mid + 5.5, 14., AMBER);
            end += 14. + p.measure(note, tx(14., false), false);
        } else if let Some(note) = self.row_note(i) {
            say(p, note, end + 14., mid + 5.5, 14., SUB);
            end += 14. + p.measure(note, tx(14., false), false);
        }
        if !enabled {
            p.hit(id, Part::Label, r);
            self.ring(p, id, r, 14.);
            let v = cut(p, &self.value_label(i), 300., tx(15.5, false));
            p.text_right(&v, right, mid + 5.5, tx(15.5, false), SUB, false);
            return;
        }
        // The row first: what lies on it takes the pointer.
        let part = match row.kind {
            Kind::Toggle => Part::Toggle,
            _ => Part::Row,
        };
        p.hit(id, part, r);
        if self.is_changed(i) {
            p.rect(Rect::new(end + 13., mid - 3.5, 8., 8.), CYAN, 4.);
            let b = Rect::new(end + 28., mid - 15., 30., 30.);
            self.light(p, ROW_RESET + i as u32, b, 15.);
            icon(p, Icon::Undo, b.x + 15., b.y + 15., WHITE.alpha(0.9));
            p.hit(ROW_RESET + i as u32, Part::Button, b);
            end = b.right();
        }
        if row.restarts() && self.is_changed(i) && self.game_running {
            end = badge_after(p, end + 12., mid, "Needs a restart", AMBER);
        }
        let typing = self.typing.as_ref().filter(|(t, _)| *t == i).map(|(_, s)| s.clone());
        let start = self.row_control(p, i, right, mid, typing);
        if self.highlighted(id) {
            self.row_free = Some((id, end + 10., start - 10.));
        }
        self.ring(p, id, r, 14.);
    }
    /// What sits on the right of a row, and where it begins.
    fn row_control(&mut self, p: &mut Painter, i: usize, right: f32, mid: f32, typing: Option<String>) -> f32 {
        let row = ROWS[i];
        let id = ROW + i as u32;
        let field = |w: f32| Rect::new(right - w, mid - 17., w, 34.);
        match row.kind {
            Kind::Toggle => {
                let on = row.value(&self.settings) == "on";
                self.toggle(p, id, right - 54., mid - 15., on);
                right - 54.
            }
            Kind::Slider { min, max, .. } => {
                let raw = match self.drag {
                    Some(d) if d.node == id => slider_text(row.key, d.now, min),
                    _ => row.value(&self.settings),
                };
                let v = raw.parse::<i64>().unwrap_or(min);
                let track = Rect::new(right - 330., mid - 3., TRACK_W, 6.);
                let f = ((v - min) as f32 / (max - min).max(1) as f32).clamp(0., 1.);
                p.rect(track, veil(0.22), 3.);
                p.rect(Rect::new(track.x, track.y, track.w * f, 6.), CYAN, 3.);
                p.rect(Rect::new(track.x + track.w * f - 9., mid - 9., 18., 18.), WHITE, 9.);
                p.hit(id, Part::SliderTrack, Rect::new(track.x - GRIP, mid - ROW_H * 0.5, TRACK_W + 2. * GRIP, ROW_H));
                let text = match &typing {
                    Some(s) => format!("{s}|"),
                    None => row.label(&raw),
                };
                p.text_right(&text, right, mid + 5.5, tx(15.5, true), WHITE, true);
                track.x - 12.
            }
            Kind::Text => {
                let shown = match &typing {
                    Some(s) => format!("{s}|"),
                    None => Some(row.value(&self.settings)).filter(|v| !v.is_empty()).unwrap_or("None".into()),
                };
                let r = field(320.);
                p.rect(r, BASE.alpha(0.5), 17.);
                p.border(r, if typing.is_some() { CYAN } else { veil(0.18) }, 1., 17., None);
                let v = cut(p, &shown, 290., tx(15.5, false));
                say(p, &v, r.x + 15., mid + 5.5, 15.5, WHITE);
                p.hit(id, Part::Value, r);
                r.x
            }
            _ if self.side_by_side(i) => self.segments(p, i, right, mid),
            _ => {
                let open = self.open_choice == Some(i) || (matches!(row.kind, Kind::Preset) && self.preset_open);
                let value = self.value_label(i);
                let value = cut(p, &value, 270., tx(15.5, true));
                let w = p.measure(&value, tx(15.5, true), false) + 52.;
                let r = field(w.max(96.));
                p.rect(r, BASE.alpha(0.5), 17.);
                p.border(r, if open { CYAN.alpha(0.8) } else { veil(0.18) }, 1., 17., None);
                strong(p, &value, r.x + 16., mid + 5.5, 15.5, WHITE);
                let c = r.right() - 20.;
                let up = if open { -1. } else { 1. };
                p.segment([c - 5., mid - 2.5 * up], [c, mid + 2.5 * up], 1.8, WHITE);
                p.segment([c, mid + 2.5 * up], [c + 5., mid - 2.5 * up], 1.8, WHITE);
                p.hit(id, Part::Value, r);
                r.x
            }
        }
    }
    fn segments(&mut self, p: &mut Painter, i: usize, right: f32, mid: f32) -> f32 {
        let choices = self.choices(i);
        let now = self.token(i);
        let widths: Vec<f32> = choices.iter().map(|(_, l)| p.measure(l, tx(15., true), false) + 26.).collect();
        let r = Rect::new(right - widths.iter().sum::<f32>() - 6., mid - 17., widths.iter().sum::<f32>() + 6., 34.);
        p.rect(r, BASE.alpha(0.5), 17.);
        p.border(r, veil(0.16), 1., 17., None);
        let mut left = r.x + 3.;
        for (j, ((value, label), w)) in choices.iter().zip(widths).enumerate() {
            let id = SEGMENT + i as u32 * 8 + j as u32;
            let b = Rect::new(left, r.y + 3., w, 28.);
            let on = value.eq_ignore_ascii_case(&now);
            if on {
                p.rect(b, WHITE.alpha(0.95), 14.);
            } else {
                self.light(p, id, b, 14.);
            }
            p.text_center(label, b.x + w * 0.5, mid + 5., tx(15., on), if on { DARK } else { WHITE });
            p.hit(id, Part::Button, b);
            left += w;
        }
        r.x
    }
    /// A short word after a setting's name: why it is on, when something else needs it.
    fn row_note(&self, i: usize) -> Option<&'static str> {
        let on = |key: &str| ROWS[rows::index(key)].value(&self.settings);
        match ROWS[i].key {
            "latency_mode" if on("latency_mode") != "off" && on("fg_multiplier") != "off" => Some("On for frame generation"),
            "ray_reconstruction" if on("rr_raw") == "on" && on("ray_reconstruction") == "on" => Some("On for better ray tracing"),
            _ => None,
        }
    }
    /// Cards that belong to a page but are no settings: large memory pages, updates, notices.
    fn extra_height(&mut self, p: &mut Painter) -> f32 {
        if !self.settings_search.trim().is_empty() {
            return 0.;
        }
        match self.page {
            Page::Experimental if !self.raw_tweaks => {
                let h = self.large_pages_height(p, 480.);
                if h > 0. { h + 14. } else { 0. }
            }
            Page::PreLaunch => 174. + if self.update.is_some() { 84. } else { 0. } + if self.rollback.is_some() { 44. } else { 0. },
            Page::Graphics if self.preset_notice.is_some() => 80.,
            _ => 0.,
        }
    }
    fn extras(&mut self, p: &mut Painter, r: Rect) {
        match self.page {
            Page::Experimental => self.paint_large_pages_card(p, r.x, r.y, 480.),
            Page::PreLaunch => self.paint_updates_card(p, Rect::new(r.x, r.y, 480., r.h)),
            _ => {
                if let Some(notice) = self.preset_notice.clone() {
                    p.wrap(&notice, r.x, r.y + 20., r.w, tx(15., false), AMBER);
                }
            }
        }
    }

    // ---- this launcher ----------------------------------------------------------------------------------------

    /// How the launcher itself looks: the pictures, the glass and the tooltips.
    pub(super) fn look_view(&mut self, p: &mut Painter, x: f32, y: f32) {
        self.note_changed();
        self.settings_list(p, x, y);
        let r = Rect::new(x + PANEL_X, y + 88., PANEL_W, 624.);
        self.pane(p, 0, r, 26., 0.5, None);
        strong(p, "This launcher", x + ROWS_X, r.y + 45., 28., WHITE);
        say(p, "Only how the launcher looks. The game is not affected.", x + ROWS_X, r.y + 73., 15.5, SUB);
        let (l, right) = (x + ROWS_X, x + ROWS_X + ROWS_W);
        let ui = self.cfg.ui.clone();
        let n = self.slides.count();
        let pictures = match n {
            0 => "No pictures yet. Put JPG or PNG files into the folder.".to_string(),
            1 => "1 picture in the folder".into(),
            n => format!("{n} pictures in the folder"),
        };
        let mut top = r.y + 92.;
        strong(p, "Pictures", l, top + 27., 16., CYAN);
        top += GROUP_H;
        for (id, name, note, on) in [(LOOK_SHOW, "Slideshow", pictures.as_str(), ui.slideshow), (LOOK_DRIFT, "Slow movement", "", ui.slide_drift)] {
            let row = self.look_row(p, id, l, top, name, note);
            self.toggle(p, id, right - 54., row.y + ROW_H * 0.5 - 15., on);
            p.hit(id, Part::Toggle, row);
            self.ring(p, id, row, 14.);
            top += ROW_H;
        }
        // Lit with any of its choices, as a setting's row is.
        let first = SEGMENT_LOOK + (LOOK_SECONDS - LOOK_TINT) * 8;
        let lit = (0..4).any(|j| self.highlighted(first + j));
        self.light_if(p, LOOK_SECONDS, lit, Rect::new(l - 12., top + 1.5, ROWS_W + 24., ROW_H - 3.), 14., false);
        let row = self.look_row(p, 0, l, top, "Seconds for each picture", "");
        self.look_steps(p, LOOK_SECONDS, &[("8", 8), ("12", 12), ("20", 20), ("30", 30)], ui.slide_seconds, right, row.y + ROW_H * 0.5);
        top += ROW_H;
        let row = self.look_row(p, 0, l, top, "Your own pictures", "");
        self.soft_button(p, LOOK_FOLDER, Rect::new(right - 170., row.y + 8., 170., 37.), "Open the folder", false);
        top += ROW_H;
        strong(p, "Reading", l, top + 27., 16., CYAN);
        top += GROUP_H;
        let row = self.look_row(p, LOOK_TINT, l, top, "Glass", "Clear to tinted");
        let track = Rect::new(right - TINT_W, row.y + ROW_H * 0.5 - 3., TINT_W, 6.);
        let f = ui.glass_tint.min(100) as f32 / 100.;
        p.rect(track, veil(0.22), 3.);
        p.rect(Rect::new(track.x, track.y, track.w * f, 6.), CYAN, 3.);
        p.rect(Rect::new(track.x + track.w * f - 9., track.y - 6., 18., 18.), WHITE, 9.);
        p.hit(LOOK_TINT, Part::Row, row);
        // As tall as the row, and past both ends by half the grip: easy to catch.
        p.hit(LOOK_TINT, Part::SliderTrack, Rect::new(track.x - GRIP, row.y, TINT_W + 2. * GRIP, ROW_H));
        self.ring(p, LOOK_TINT, row, 14.);
        top += ROW_H;
        let row = self.look_row(p, LOOK_TIPS, l, top, "Explain things when I rest on them", "");
        self.toggle(p, LOOK_TIPS, right - 54., row.y + ROW_H * 0.5 - 15., ui.tooltips);
        p.hit(LOOK_TIPS, Part::Toggle, row);
        self.ring(p, LOOK_TIPS, row, 14.);
    }
    fn look_row(&mut self, p: &mut Painter, id: u32, l: f32, top: f32, name: &str, note: &str) -> Rect {
        let r = Rect::new(l - 12., top, ROWS_W + 24., ROW_H);
        self.light(p, id, r.inset(0., 1.5), 14.);
        p.rect(Rect::new(l, r.bottom() - 0.5, ROWS_W, 1.), veil(0.13), 0.);
        say(p, name, l, top + ROW_H * 0.5 + 6., 16.5, WHITE);
        if !note.is_empty() {
            let after = l + p.measure(name, tx(16.5, false), false) + 14.;
            say(p, note, after, top + ROW_H * 0.5 + 5.5, 14.5, SUB);
        }
        r
    }
    fn look_steps(&mut self, p: &mut Painter, first: u32, steps: &[(&str, u32)], now: u32, right: f32, mid: f32) {
        let w = 56.;
        let r = Rect::new(right - w * steps.len() as f32 - 6., mid - 17., w * steps.len() as f32 + 6., 34.);
        p.rect(r, BASE.alpha(0.5), 17.);
        p.border(r, veil(0.16), 1., 17., None);
        for (j, (name, value)) in steps.iter().enumerate() {
            let id = SEGMENT_LOOK + (first - LOOK_TINT) * 8 + j as u32;
            let b = Rect::new(r.x + 3. + j as f32 * w, r.y + 3., w, 28.);
            let on = *value == now;
            if on {
                p.rect(b, WHITE.alpha(0.95), 14.);
            } else {
                self.light(p, id, b, 14.);
            }
            p.text_center(name, b.x + w * 0.5, mid + 5., tx(15., on), if on { DARK } else { WHITE });
            p.hit(id, Part::Button, b);
            self.ring(p, id, b, 14.);
        }
    }

    // ---- what the new buttons do ------------------------------------------------------------------------------

    pub(super) fn shell_action(&mut self, id: u32, dir: i32) -> Result<Action> {
        match id {
            TOP_PRESETS | HOME_CHANGE | HOME_PRESET => self.goto(Page::Presets),
            TOP_SETTINGS | PRESET_CUSTOM => self.goto(Page::Graphics),
            TOP_VERSIONS => self.open_versions(),
            TOP_BENCHMARK => self.goto(Page::Benchmark),
            BENCH_DRIVE..=BENCH_DONT => return self.bench_action(id),
            VERSION_LIST..TOP_PRESETS => {
                let i = (id - VERSION_LIST) as usize;
                if i < self.versions.len() {
                    (self.version_shown, self.armed_version) = (i, None);
                }
            }
            TOP_HEALTH => self.goto(Page::Health),
            TOP_SEARCH => return self.input(Input::Search),
            HOME_SESSION => {
                self.refresh_saves();
                self.goto(Page::Saves)
            }
            LOOK_PAGE => self.goto(Page::Look),
            RAW_PAGE => {
                self.goto(Page::Experimental);
                self.raw_tweaks = true;
                self.focus = RAW_TOGGLE;
            }
            PRESET_USE => {
                let (i, rays) = (self.shown_preset(), self.shown_rays());
                self.preset(i)?;
                if rays && self.beer_rr_offered() && !beer_rr::is_on(&self.settings) {
                    self.enable_beer_rr()?;
                }
                (self.preset_shown, self.preset_rays) = (Some(i), None);
                self.focus = PRESET_LIST + i as u32;
            }
            BANNER_NEXT => self.banner_at += 1,
            HOME_MUSIC => {
                self.music.toggle();
                if self.music.choice.on
                    && let Some(why) = self.music.silent()
                {
                    self.toast(format!("{why}."), None);
                }
            }
            HOME_SHUFFLE => {
                if !self.music.shuffle() {
                    let why = self.music.missing.first().map_or_else(|| "There is no other track yet".into(), |(_, w)| w.clone());
                    self.toast(format!("{why}."), None);
                }
            }
            PRESET_COMPARE => self.preset_compare = !self.preset_compare,
            RAYS_UNDO => self.toggle_beer_rr()?,
            SLIDE_PAUSE => {
                let to = !self.cfg.ui.slides_paused;
                self.look(|ui| ui.slides_paused = to)?;
            }
            SLIDE_NEXT => self.slides.skip(),
            PAGE_RESET => self.reset_page()?,
            LOOK_SHOW => self.look(|ui| ui.slideshow = !ui.slideshow)?,
            LOOK_DRIFT => self.look(|ui| ui.slide_drift = !ui.slide_drift)?,
            LOOK_TIPS => self.look(|ui| ui.tooltips = !ui.tooltips)?,
            LOOK_TINT => {
                let step = dir * 10;
                self.sync_external_if_clean();
                let to = (self.cfg.ui.glass_tint as i32 + step).clamp(0, 100) as u32;
                if to != self.cfg.ui.glass_tint {
                    self.cfg.ui.glass_tint = to;
                    self.save_tint_soon();
                }
            }
            LOOK_FOLDER => {
                let dir = core::inside(&self.root, Path::new("artwork/slides"))?;
                fs::create_dir_all(&dir)?;
                return Ok(Action::Open(dir));
            }
            PRESET_LIST..ROW_RESET => {
                let i = (id - PRESET_LIST) as usize;
                ensure!(i < self.presets.len(), "Preset unavailable");
                if self.shown_preset() != i {
                    (self.preset_shown, self.preset_rays) = (Some(i), None);
                } else if self.mode != InputMode::Pointer && self.writable() && self.selected() != Some(i) {
                    // Pressed once more with keys or a controller: on to the button that uses it.
                    self.focus = PRESET_USE;
                }
            }
            ROW_RESET..SEGMENT => {
                let i = (id - ROW_RESET) as usize;
                if ROWS.get(i).is_some() && self.is_changed(i) {
                    let to = self.usual(i);
                    self.set_row(i, &to)?;
                    self.focus = ROW + i as u32;
                }
            }
            SEGMENT_LOOK.. => {
                let step = (id - SEGMENT_LOOK) as usize % 8;
                let to = [8, 12, 20, 30][step.min(3)];
                self.look(|ui| ui.slide_seconds = to)?;
            }
            SEGMENT..SEGMENT_LOOK => {
                let (i, j) = ((id - SEGMENT) as usize / 8, (id - SEGMENT) as usize % 8);
                ensure!(i < ROWS.len(), "Setting unavailable");
                let value = self.choices(i).get(j).context("Setting unavailable")?.0.clone();
                self.set_row(i, &value)?;
                self.focus = ROW + i as u32;
            }
            _ => {}
        }
        Ok(Action::None)
    }
    pub(super) fn is_slider(&self, node: u32) -> bool {
        node == LOOK_TINT
            || node.checked_sub(ROW).and_then(|i| ROWS.get(i as usize)).is_some_and(|r| matches!(r.kind, Kind::Slider { .. }))
    }
    /// A slider is taken in hand where it was pressed. `rect` is where it can be caught, in pixels.
    pub(super) fn take_slider(&mut self, node: u32, rect: Rect, x: f32) -> Result<()> {
        // What was being typed elsewhere is finished first, as when a button is pressed.
        self.commit_edits(false)?;
        self.commit_session_field();
        self.commit_mod_link();
        self.search_focused = false;
        self.focus = node;
        self.sync_external_if_clean();
        let now = if node == LOOK_TINT {
            i64::from(self.cfg.ui.glass_tint)
        } else {
            let row = ROWS[(node - ROW) as usize];
            let Kind::Slider { min, max, .. } = row.kind else { return Ok(()) };
            row.value(&self.settings).parse::<i64>().unwrap_or(min).clamp(min, max)
        };
        self.drag = Some(Drag { node, rect, before: now, now });
        self.drag_slider(x);
        Ok(())
    }
    /// The grip follows the pointer (and the glass with it). Nothing is saved until it is let go.
    pub(super) fn drag_slider(&mut self, x: f32) {
        let Some(d) = &mut self.drag else { return };
        let (len, range) = match d.node {
            LOOK_TINT => (TINT_W, Some((0, 100, 1))),
            n => (TRACK_W, match ROWS[(n - ROW) as usize].kind {
                Kind::Slider { min, max, step, .. } => Some((min, max, step)),
                _ => None,
            }),
        };
        let Some((min, max, step)) = range else { return };
        let end = d.rect.w * GRIP / (len + 2. * GRIP);
        d.now = on_step(min, max, step, ((x - d.rect.x - end) / (d.rect.w - 2. * end)).clamp(0., 1.));
        if d.node == LOOK_TINT {
            self.cfg.ui.glass_tint = d.now as u32;
        }
    }
    pub(super) fn drop_slider(&mut self) -> Result<()> {
        let Some(d) = self.drag.take().filter(|d| d.now != d.before) else { return Ok(()) };
        if d.node == LOOK_TINT {
            self.save_tint_soon();
            return Ok(());
        }
        let i = (d.node - ROW) as usize;
        let Kind::Slider { min, .. } = ROWS[i].kind else { return Ok(()) };
        self.set_row(i, &slider_text(ROWS[i].key, d.now, min))
    }
    /// One save a moment after the last step: a save checks the game and writes a backup, too slow for every step.
    fn save_tint_soon(&mut self) {
        if self.writable() && !self.external {
            // A setting changed just before keeps its own message.
            if self.pending.is_none() {
                self.note = GLASS_NOTE.into();
            }
            self.pending = Some(Instant::now() + Duration::from_millis(500));
        }
    }
    /// A change of the launcher's own look: saved at once if it can be, and it shows either way.
    pub(super) fn look(&mut self, change: impl Fn(&mut larp_settings::lmb_config::UiConfig)) -> Result<()> {
        if self.writable() && !self.external {
            return self.save_look(change);
        }
        change(&mut self.cfg.ui);
        Ok(())
    }
    fn save_look(&mut self, change: impl Fn(&mut larp_settings::lmb_config::UiConfig)) -> Result<()> {
        let (message, until) = (self.message.clone(), self.until);
        self.save_now("Launcher look", |c| {
            change(&mut c.ui);
            Ok(())
        })?;
        // It can be seen; no message needed.
        (self.message, self.until) = (message, until);
        Ok(())
    }
    fn reset_page(&mut self) -> Result<()> {
        let raw = self.on_raw();
        let section = if raw { Some(Section::Raw) } else { self.page.section() };
        let back: Vec<(usize, String)> = (0..ROWS.len())
            .filter(|i| Some(ROWS[*i].section) == section && self.is_changed(*i) && self.enabled(*i))
            .map(|i| (i, self.usual(i)))
            .collect();
        ensure!(!back.is_empty(), "Nothing to reset");
        let n = back.len();
        self.edit("Page reset", |cfg| {
            for (i, v) in &back {
                ROWS[*i].set(cfg, v)
            }
        })?;
        self.note = if n == 1 { "1 setting put back".into() } else { format!("{n} settings put back") };
        Ok(())
    }
}

fn badge_after(p: &mut Painter, left: f32, mid: f32, s: &str, c: Rgba) -> f32 {
    let w = p.measure(s, tx(14., true), false) + 20.;
    badge(p, left + w, mid, s, c);
    left + w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_session_is_told_plainly() {
        let w = |start, long, now| LastSession(Some((start, long))).words(now);
        assert_eq!(w(0, 6120, 6200), ("1 h 42 min".into(), "Just now".into()));
        assert_eq!(w(0, 60, 4000), ("1 min".into(), "1 hour ago".into()));
        assert_eq!(w(0, 0, 11 * 3600 + 5).1, "11 hours ago");
        assert_eq!(w(0, 0, 21 * 3600 + 5).1, "21 hours ago");
        assert_eq!(w(0, 30, 100_000), ("Under a minute".into(), "Yesterday".into()));
        assert_eq!(LastSession::default().words(5).0, "Not played yet");
    }

    #[test]
    fn a_session_counts_only_once_the_game_has_closed() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("logs")).unwrap();
        let file = d.path().join("logs/session.json");
        fs::write(&file, format!(r#"{{"start":{},"pending":true}}"#, unix_now() - 600)).unwrap();
        assert_eq!(LastSession::read(d.path()), LastSession(None));
        fs::write(&file, format!(r#"{{"start":{},"exit_code":0}}"#, unix_now() - 600)).unwrap();
        assert_eq!(LastSession::read(d.path()).words(unix_now()).0, "10 min");
    }
}
