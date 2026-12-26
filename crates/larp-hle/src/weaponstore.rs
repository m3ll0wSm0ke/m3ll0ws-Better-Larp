//! `LARP_WEAPON_STORE=0` leaves it alone (on by default): room for every weapon.
//!
//! **The bug.** The title keeps a fixed store of 1,600 places for one kind of part of a weapon. Each kind of weapon the
//! player has had out keeps about four of them for good, and the story alone fills 1,355. When none is left the
//! allocator at `0x1407423b0` runs into its `int3` (`0x140742446`) and the game closes, after some 60 different weapons.
//!
//! **The change.** The size is asked for once, before the store is made: `call find(kind, default)` at `0x145adc41a`,
//! its answer in `eax`. The same five bytes become `mov eax, 6400`. A place is 256 bytes, so 1.2 MB more; a handle has
//! room for 131,070. Only where every byte around it is the one we know, and before any title code runs.

use larp_loader::callhook;

const ASK: usize = 0x05ad_c41a;
/// The call, then `xor ecx,ecx; mov dl,5; mov esi,eax`: only `eax` is used of what it gives back.
const WAS: [u8; 11] = [0xe8, 0x21, 0x2b, 0x5f, 0xff, 0x31, 0xc9, 0xb2, 0x05, 0x89, 0xc6];
pub const PLACES: u32 = 6400;

/// `mov eax, places`, then what was there.
fn code(places: u32) -> [u8; 11] {
    let mut new = WAS;
    new[0] = 0xb8;
    new[1..5].copy_from_slice(&places.to_le_bytes());
    new
}

/// # Safety
/// `base` is the mapped title image of `size` bytes, and no title code runs yet.
pub unsafe fn install(base: usize, size: usize) {
    if std::env::var("LARP_WEAPON_STORE").is_ok_and(|v| v.trim() == "0") || size < ASK + WAS.len() {
        return;
    }
    // SAFETY: inside the image by the check above; the bytes are compared before anything is written.
    match unsafe { callhook::patch_bytes(base + ASK, &WAS, &code(PLACES)) } {
        Ok(()) => tracing::info!(places = PLACES, "weapon store: room for every weapon"),
        Err(e) => tracing::warn!(error = %e, "weapon store: left as it was"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_call_changes() {
        assert_eq!(code(PLACES), [0xb8, 0x00, 0x19, 0, 0, 0x31, 0xc9, 0xb2, 0x05, 0x89, 0xc6]);
    }

    #[test]
    fn an_image_that_is_not_known_stays_as_it_is() {
        let mut image = vec![0x90u8; ASK + 64];
        let was = image.clone();
        // SAFETY: memory of our own, as large as said.
        unsafe { install(image.as_mut_ptr() as usize, image.len()) };
        assert!(image == was);
        image[ASK..ASK + WAS.len()].copy_from_slice(&WAS);
        // SAFETY: as above.
        unsafe { install(image.as_mut_ptr() as usize, image.len()) };
        assert_eq!(image[ASK..ASK + WAS.len()], code(PLACES));
    }
}
