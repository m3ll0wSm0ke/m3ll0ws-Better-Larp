//! Where a controller's direction goes: the nearest thing that way on the screen (`docs/CONTROLLER_NAV_RULES.md` in the
//! workspace), never the next one of a list of everything.

use super::Rect;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Left,
    Up,
    Right,
    Down,
}

impl Way {
    pub fn of(key: u32) -> Option<Way> {
        Some(match key {
            37 => Way::Left,
            38 => Way::Up,
            39 => Way::Right,
            40 => Way::Down,
            _ => return None,
        })
    }
    pub fn upright(self) -> bool {
        matches!(self, Way::Up | Way::Down)
    }
}

/// A rectangle as seen along `way`: near edge, far edge (growing that way), and its extent across.
fn seen(r: &Rect, way: Way) -> [f32; 4] {
    match way {
        Way::Right => [r.x, r.right(), r.y, r.bottom()],
        Way::Left => [-r.right(), -r.x, r.y, r.bottom()],
        Way::Down => [r.y, r.bottom(), r.x, r.right()],
        Way::Up => [-r.bottom(), -r.y, r.x, r.right()],
    }
}

/// The thing `way` of `from`. `lane`: the place across (x for up and down, y for left and right) the way started in, so
/// that a wide row between two columns does not lose the column.
pub fn next(things: &[(u32, Rect)], from: (u32, Rect), way: Way, lane: f32) -> Option<u32> {
    let [near, far, lo, hi] = seen(&from.1, way);
    let mid = (near + far) / 2.;
    things
        .iter()
        .filter(|(id, _)| *id != from.0)
        .filter_map(|(id, r)| {
            let [n, f, l, h] = seen(r, way);
            // Beyond: past the middle, and either starting after its far edge (a little overlap allowed) or lying inside it.
            let inside = n >= near && f <= far && l >= lo - 1. && h <= hi + 1.;
            // The row a button lies in, for left and right: back out of it, after anything nearer.
            let holds = !way.upright() && n <= near && f >= far && l <= lo + 1. && h >= hi - 1.;
            if (n + f) / 2. <= mid + 1. || (n < far - (far - near).min(f - n) * 0.5 && !inside && !holds) {
                return None;
            }
            let along = (n - far).max(0.);
            // Straight ahead beats everything beside the way.
            let ahead = h.min(hi) - l.max(lo) > 1.;
            let off = if lane < l { l - lane } else if lane > h { lane - h } else { 0. };
            let score = if holds { 3000. } else if ahead { along * 4. + off } else { 4000. + along * 4. + off * 3. };
            Some((score, *id))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, id)| id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> Vec<(u32, Rect)> {
        vec![
            (1, Rect::new(0., 0., 300., 40.)), // a wide row over two columns
            (2, Rect::new(0., 60., 140., 40.)),
            (3, Rect::new(160., 60., 140., 40.)),
            (4, Rect::new(0., 120., 300., 40.)),
            (5, Rect::new(0., 180., 140., 40.)),
            (6, Rect::new(160., 180., 140., 40.)),
            (7, Rect::new(400., 0., 100., 220.)), // a card beside them all
        ]
    }
    fn go(from: u32, way: Way, lane: f32) -> Option<u32> {
        let p = page();
        next(&p, *p.iter().find(|t| t.0 == from).unwrap(), way, lane)
    }

    #[test]
    fn a_direction_goes_to_what_lies_there() {
        assert_eq!(go(2, Way::Right, 80.), Some(3));
        assert_eq!(go(3, Way::Left, 80.), Some(2));
        assert_eq!(go(3, Way::Right, 80.), Some(7));
        assert_eq!(go(5, Way::Up, 70.), Some(4));
        assert_eq!(go(1, Way::Up, 150.), None, "nothing above: it stays");
        assert_eq!(go(2, Way::Left, 80.), None);
    }

    #[test]
    fn the_column_is_kept_through_a_wide_row() {
        assert_eq!(go(3, Way::Down, 230.), Some(4));
        assert_eq!(go(4, Way::Down, 230.), Some(6));
        assert_eq!(go(4, Way::Down, 70.), Some(5));
        assert_eq!(go(4, Way::Up, 230.), Some(3));
    }

    #[test]
    fn a_button_inside_a_row_is_entered_and_left() {
        let p = vec![(1, Rect::new(0., 0., 300., 40.)), (2, Rect::new(240., 5., 50., 30.)), (3, Rect::new(0., 50., 300., 40.))];
        assert_eq!(next(&p, p[0], Way::Right, 20.), Some(2));
        assert_eq!(next(&p, p[1], Way::Left, 20.), Some(1));
        assert_eq!(next(&p, p[1], Way::Down, 265.), Some(3));
    }
}
