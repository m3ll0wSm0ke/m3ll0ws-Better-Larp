//! The player's pad for a mod's menu (`LarpPadState`): every pad the engine reads, put together, before anything is held
//! back from the title. A mod that asks XInput or SDL itself misses a DualSense or DualShock 4: those are read over HID
//! here and kept from SDL, so a mod's menu could not be opened with one (owner, 2026-12-25).

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use super::{A, B, DOWN, LEFT, PADS, PadState, RIGHT, UP};

/// What a small menu takes of the pad while one plays on: the D-pad, A and B.
pub(super) const NAV: u32 = UP | DOWN | LEFT | RIGHT | A | B;

/// Laid out as `XINPUT_GAMEPAD`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModPad {
    pub buttons: u16,
    pub left_trigger: u8,
    pub right_trigger: u8,
    /// Left x, y, right x, y; up positive.
    pub sticks: [i16; 4],
}

/// Buttons, triggers and that a pad is there; the sticks. Two words: a stick one reading older than a button does no harm.
static BUTTONS: AtomicU64 = AtomicU64::new(0);
static STICKS: AtomicU64 = AtomicU64::new(0);
const THERE: u64 = 1 << 32;

fn together(pads: &[Option<PadState>; PADS]) -> Option<ModPad> {
    let mut all: Option<ModPad> = None;
    for pad in pads.iter().flatten() {
        let all = all.get_or_insert_default();
        let trigger = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u8;
        all.buttons |= super::host::xinput_buttons(pad.buttons);
        all.left_trigger = all.left_trigger.max(trigger(pad.left_trigger));
        all.right_trigger = all.right_trigger.max(trigger(pad.right_trigger));
        for (to, v) in all.sticks.iter_mut().zip([pad.left_x, pad.left_y, pad.right_x, pad.right_y]) {
            let v = (v.clamp(-1.0, 1.0) * 32767.0) as i16;
            if v.abs() > to.abs() {
                *to = v;
            }
        }
    }
    all
}

pub(super) fn publish(pads: &[Option<PadState>; PADS]) {
    let Some(p) = together(pads) else { return BUTTONS.store(0, Relaxed) };
    let word = u64::from(p.buttons) | u64::from(p.left_trigger) << 16 | u64::from(p.right_trigger) << 24 | THERE;
    STICKS.store(p.sticks.iter().rev().fold(0, |all, &v| all << 16 | u64::from(v as u16)), Relaxed);
    BUTTONS.store(word, Relaxed);
}

/// The pad now; `None` with none connected.
pub fn state() -> Option<ModPad> {
    let (word, sticks) = (BUTTONS.load(Relaxed), STICKS.load(Relaxed));
    (word & THERE != 0).then(|| ModPad {
        buttons: word as u16,
        left_trigger: (word >> 16) as u8,
        right_trigger: (word >> 24) as u8,
        sticks: std::array::from_fn(|i| (sticks >> (16 * i)) as i16),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pad_in_any_slot_reaches_a_mod_with_everything_it_holds() {
        assert_eq!(size_of::<ModPad>(), 12);
        let mut pads = [None; PADS];
        publish(&pads);
        assert_eq!(state(), None);
        // RB and left on the D-pad, on a pad that is not in the first slot; the other one rests
        pads[0] = Some(PadState::default());
        pads[PADS - 1] = Some(PadState {
            buttons: super::super::RIGHT_SHOULDER | LEFT,
            right_trigger: 1.0,
            left_x: -1.0,
            right_y: 0.5,
            ..PadState::default()
        });
        publish(&pads);
        let p = state().expect("a pad is there");
        assert_eq!((p.buttons, p.left_trigger, p.right_trigger), (0x0200 | 0x0004, 0, 255));
        assert_eq!(p.sticks, [-32767, 0, 0, 16383]);
        publish(&[None; PADS]);
        assert_eq!(state(), None);
    }

    #[test]
    fn a_small_menu_takes_the_d_pad_a_and_b_only() {
        assert_eq!(super::super::host::xinput_buttons(NAV), 0x000F | 0x1000 | 0x2000);
    }
}
