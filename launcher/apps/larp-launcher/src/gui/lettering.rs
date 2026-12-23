//! The build's title as the launcher's artwork has it (owner, 2026-12-23: exactly 1.4.5's letters, colours and
//! outlines): "m3ll0w's" in white, "Better LARP" from orange to pink, on a thick black edge with its shadow to the
//! lower right. The letters come out of that artwork (`tools/make-title-font.py`), so they are sharp at every size.
//! On the card the coloured ones are glass (`hlsl/scene.hlsl` `name`); without it they are drawn flat, shaded.
use super::paint::GRAD;
use super::*;

const BLACK: Rgba = Rgba::hex(0x000000);
const WHITE: Rgba = Rgba::hex(0xffffff);

/// The artwork's colours, from the left (0) to the right (1).
fn at(t: f32) -> Rgba {
    let t = t.clamp(0., 0.9999) * (GRAD.len() - 1) as f32;
    let (i, f) = (t as usize, t.fract());
    let [a, b] = [GRAD[i].pack(), GRAD[i + 1].pack()];
    let mix = |shift: u32| {
        let (x, y) = ((a >> shift & 255) as f32, (b >> shift & 255) as f32);
        ((x + (y - x) * f) as u32) << shift
    };
    Rgba::unpack(mix(0) | mix(8) | mix(16) | 0xff00_0000)
}

/// The distance picture's own measures (`tools/make-title-sdf.py` says them): its size, the border, where the letters
/// stand, how far the white part and the whole reach, all in texels, with 133 texels to the em.
const PICTURE: [f32; 2] = [1498., 176.];
const PAD: f32 = 20.;
const FOOT: f32 = 126.;
const WHITE_PART: f32 = 661.;
const WHOLE: f32 = 1458.5;
const EM: f32 = 133.;

/// Which words of the title.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Words {
    Name,
    Build,
    Both,
}

impl AppState {
    /// The build's name, or one of its two halves, with `x` at its first letter.
    pub(super) fn title(&mut self, p: &mut Painter, words: Words, x: f32, baseline: f32, size: f32) {
        if self.level() == scenery::Level::Solid {
            let (white, colored) = match words {
                Words::Name => ("m3ll0w's", ""),
                Words::Build => ("", "Better LARP"),
                Words::Both => ("m3ll0w's ", "Better LARP"),
            };
            return title(p, white, colored, x, baseline, size);
        }
        let at = p.px(Rect::new(x, baseline, 1., 1.));
        let k = size * p.s / EM;
        // The part of the distance picture with these words, cut in the gap between them, and its first letter's place.
        let gap = PAD + WHITE_PART - 14.;
        let (from, to, first) = match words {
            Words::Name => (0., gap, PAD),
            Words::Build => (gap, PICTURE[0], PAD + WHITE_PART),
            Words::Both => (0., PICTURE[0], PAD),
        };
        let (left, top) = (at.x - (first - from) * k, at.y - FOOT * k);
        let unit = 0.72 * EM * k / 164.;
        let color = at.x + (PAD + WHITE_PART - first) * k;
        self.scene.titles.push(scenery::Title {
            rect: [left, top, left + (to - from) * k, top + PICTURE[1] * k],
            part: [from / PICTURE[0], 0., to / PICTURE[0], 1.],
            more: [k, (14. * unit).max(1.4), 6. * unit, 8. * unit],
            color: [color - 2. * k, color + (WHOLE - WHITE_PART) * k, at.y - 0.72 * EM * k, at.y],
        });
    }
}

/// `white`, then `colored`, on one line; `size` units to the em, of which a letter is 0.72 high.
fn title(p: &mut Painter, white: &str, colored: &str, x: f32, baseline: f32, size: f32) {
    // In the artwork a letter is 164 high, the edge 14 wide, and the shadow 6 further right and 8 further down.
    let unit = size * 0.72 / 164.;
    let edge = (14. * unit).max(1.3);
    let ring = if size > 30. { 20 } else { 12 };
    let all = format!("{white}{colored}");
    for (dx, dy) in [(6. * unit, 8. * unit), (0., 0.)] {
        for k in 0..ring {
            let a = std::f32::consts::TAU * k as f32 / ring as f32;
            p.lettering(&all, x + dx + a.cos() * edge, baseline + dy + a.sin() * edge, size, BLACK);
        }
    }
    let from = if white.is_empty() { x } else { x + p.lettering(white, x, baseline, size, WHITE) };
    if colored.is_empty() {
        return;
    }
    let bands = if size > 30. { 24 } else { 10 };
    let width = p.lettering(colored, from, baseline, size, GRAD[1]);
    let step = width / bands as f32;
    for i in 0..bands {
        p.push_clip(Rect::new(from + i as f32 * step, baseline - size, step, size * 1.4));
        p.lettering(colored, from, baseline, size, at((i as f32 + 0.5) / bands as f32));
        p.pop_clip();
    }
    // Lit from above: a gloss over the upper part of the coloured letters.
    for i in 0..4 {
        let band = size * 0.09;
        p.push_clip(Rect::new(from, baseline - size * 0.72 + i as f32 * band, width, band));
        p.lettering(colored, from, baseline, size, WHITE.alpha(0.30 - 0.07 * i as f32));
        p.pop_clip();
    }
}
