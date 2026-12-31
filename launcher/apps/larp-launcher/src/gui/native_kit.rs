//! The Native Setup page's own kit (Larp More Better 0.9's design tokens and text helpers), so the page from
//! upstream draws with our palette and our frame around it.

use larp_ui::theme::{Rgba, vd};

pub(super) const WHITE: Rgba = Rgba::hex(0xfffaff);
pub(super) const SUB: Rgba = Rgba::hex(0xc9c6dc);
pub(super) const MUTED: Rgba = Rgba::hex(0x9892b2);
pub(super) const SLIDER_TRACK: Rgba = Rgba::hex(0x574e70);
pub(super) const MOD_ON: Rgba = Rgba::hex(0x2eb8b3);
pub(super) const MOD_TAG: Rgba = Rgba::hex(0x9ccacc);
pub(super) const CYAN: Rgba = Rgba::hex(0x67f4ed);
pub(super) const GREEN: Rgba = Rgba::hex(0x6ee7b7);
pub(super) const PINK: Rgba = Rgba::hex(0xff94b8);
pub(super) const AMBER: Rgba = Rgba::hex(0xffc573);
pub(super) const DARK: Rgba = Rgba::hex(0x14090c);

pub(super) const BASE: Rgba = Rgba::hex(0x100e20);
pub(super) const PANEL: Rgba = Rgba::hex(0x201c33);
pub(super) const RAISED: Rgba = Rgba::hex(0x2a2542);
pub(super) const HOVER: Rgba = Rgba::hex(0x36314c);
pub(super) const LINE: Rgba = Rgba::hex(0x4a415f);
pub(super) const SELECTED: Rgba = Rgba::hex(0x14353e);
pub(super) const INFO: Rgba = Rgba::hex(0x173040);
pub(super) const CAUTION: Rgba = Rgba::hex(0x362238);
pub(super) const ALERT: Rgba = Rgba::hex(0x482239);

pub(super) const DISABLED_FILL: Rgba = Rgba::hex(0x17142a);
pub(super) const DISABLED_LINE: Rgba = Rgba::hex(0x2b263d);
pub(super) const DISABLED_TEXT: Rgba = Rgba::hex(0x837c96);

pub(super) const BRONZE: Rgba = Rgba::hex(0xd99b66);
pub(super) const SILVER: Rgba = Rgba::hex(0xd4dce8);
pub(super) const GOLD: Rgba = Rgba::hex(0xffcf5c);

pub(super) const GRAD: [Rgba; 3] = [AMBER, Rgba::hex(0xff9184), Rgba::hex(0xff75b6)];

pub(super) const RADIUS_SM: f32 = 8.;
pub(super) const RADIUS_MD: f32 = 12.;
pub(super) const RADIUS_LG: f32 = 16.;
pub(super) const ROUND: f32 = vd::RADIUS_PILL;

pub(super) const BTN_SM: f32 = 30.;
pub(super) const BTN_MD: f32 = 40.;
pub(super) const BTN_LG: f32 = 56.;

pub(super) const MODS_ROW_H: f32 = 60.;
pub(super) const MODS_ROW_STRIDE: f32 = MODS_ROW_H + 5.;
pub(super) const TOOL_TILE_H: f32 = 68.;
pub(super) const TOOL_ROW_H: f32 = 44.;
pub(super) const SETUP_DETAIL_H: f32 = 104.;
pub(super) const SETUP_CHECK_H: f32 = 70.;
pub(super) const SCROLL_FADE_H: f32 = 20.;
pub(super) const SCROLL_THUMB_MIN: f32 = 24.;
pub(super) const SLIDER_RING: f32 = 26.;
pub(super) const SCROLL_WIDTH: f32 = 5.;
pub(super) const TOAST_GAP: f32 = 20.;
pub(super) const HEADER_H: f32 = 80.;

pub(super) fn button_radius(height: f32) -> f32 {
    if height <= 34. { RADIUS_SM } else { RADIUS_MD }
}

pub(super) mod font {
    use larp_ui::theme::TypeToken;

    const fn token(size: f32, line: f32) -> TypeToken {
        TypeToken {
            size,
            line,
            semibold: true,
        }
    }

    pub(crate) const DISPLAY: TypeToken = token(44., 56.);
    pub(crate) const TITLE: TypeToken = token(28., 36.);
    pub(crate) const HEADING: TypeToken = token(20., 28.);
    pub(crate) const BODY: TypeToken = token(17.5, 24.);
    pub(crate) const LABEL: TypeToken = token(16., 22.);
    pub(crate) const CAPTION: TypeToken = token(14.5, 20.);

    pub(crate) const BODY_REG: TypeToken = TypeToken {
        size: 16.5,
        semibold: false,
        ..BODY
    };
    pub(crate) const LABEL_REG: TypeToken = TypeToken {
        size: 15.,
        semibold: false,
        ..LABEL
    };
    pub(crate) const CAPTION_REG: TypeToken = TypeToken {
        semibold: false,
        ..CAPTION
    };
}

use larp_ui::theme::TypeToken;
use larp_ui::{primitives::Rect, views::Painter};

pub(super) fn label(p: &mut Painter, s: &str, x: f32, y: f32, token: TypeToken, c: Rgba) {
    p.text(s, x, y, token, c, false);
}
fn fitting_prefix(p: &mut Painter, s: &str, w: f32, token: TypeToken) -> usize {
    let boundaries: Vec<usize> = s.char_indices().map(|(i, _)| i).chain(std::iter::once(s.len())).collect();
    let (mut lo, mut hi) = (0usize, boundaries.len() - 1);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if p.measure(&s[..boundaries[mid]], token, false) <= w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    boundaries[lo]
}
fn ellipsize(p: &mut Painter, s: &str, w: f32, token: TypeToken) -> String {
    let budget = (w - p.measure("…", token, false)).max(0.);
    let end = fitting_prefix(p, s, budget, token);
    format!("{}…", &s[..end])
}
pub(super) fn fit(p: &mut Painter, s: &str, w: f32, token: TypeToken) -> String {
    if p.measure(s, token, false) <= w {
        return s.to_owned();
    }
    ellipsize(p, s, w, token)
}

pub(super) fn wrap_clamped(
    p: &mut Painter,
    s: &str,
    max_w: f32,
    token: TypeToken,
    max_lines: usize,
) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in s.split_whitespace() {
        let candidate = if cur.is_empty() {
            word.to_owned()
        } else {
            format!("{cur} {word}")
        };
        if p.measure(&candidate, token, false) <= max_w {
            cur = candidate;
            continue;
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
        cur = word.to_owned();
        while lines.len() <= max_lines && p.measure(&cur, token, false) > max_w {
            let first = cur.chars().next().map_or(0, char::len_utf8);
            let rest = cur.split_off(fitting_prefix(p, &cur, max_w, token).max(first));
            lines.push(std::mem::replace(&mut cur, rest));
        }
        if lines.len() > max_lines {
            break;
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    if lines.len() > max_lines {
        lines.truncate(max_lines);
        if let Some(last) = lines.last_mut() {
            *last = ellipsize(p, last, max_w, token);
        }
    }
    lines
}
pub(super) fn boxy(p: &mut Painter, r: Rect, c: Rgba) {
    p.rect(r, c, RADIUS_LG);
    p.border(r, LINE, 1., RADIUS_LG, None);
}

pub(super) fn progress_fraction(done: u32, total: u32) -> Option<f32> {
    (total > 0).then(|| (done as f32 / total as f32).clamp(0., 1.))
}

pub(super) fn format_elapsed(secs: u64) -> String {
    let mins = secs / 60;
    let rem = secs % 60;
    format!("{mins:02}:{rem:02}")
}

pub(super) fn format_gib(bytes: u64) -> String {
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let gib = bytes as f64 / GIB;
    if (gib - gib.round()).abs() < 0.05 {
        format!("{gib:.0} GB")
    } else {
        format!("{gib:.1} GB")
    }
}
