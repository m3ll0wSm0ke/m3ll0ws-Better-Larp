//! Controllers for the launcher, read as the game reads them: SDL 3's gamepads (a DualSense or DualShock without
//! Steam Input, Switch pads, Xbox pads and the rest), from the game's own `bin/SDL3.dll`. Without it, XInput as
//! before. One thread owns SDL. It holds SDL only while the launcher is in front and no game is starting or running:
//! the game opens the same pads itself (PlayStation pads exclusively, for their haptics), so the launcher then closes
//! every pad and quits SDL, and starts it again when it is wanted again.
//!
//! The state is what XInput gives (its button bits, sticks up and right positive), every pad merged, so that the
//! window's handling stays one for both.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage};
use windows::core::{HSTRING, PCSTR};

const SDL_INIT_GAMEPAD: u32 = 0x2000;
/// SDL_GamepadButton (south, east, west, north, back, guide, start, left stick, right stick, left shoulder, right
/// shoulder, d-pad up, down, left, right) as XInput's bits.
const BUTTONS: [(c_int, u16); 14] = [
    (0, 0x1000),
    (1, 0x2000),
    (2, 0x4000),
    (3, 0x8000),
    (4, 0x0020),
    (6, 0x0010),
    (7, 0x0040),
    (8, 0x0080),
    (9, 0x0100),
    (10, 0x0200),
    (11, 0x0001),
    (12, 0x0002),
    (13, 0x0004),
    (14, 0x0008),
];
/// The game's hints (`larp-hle` `gameinput/sdl.rs`): no timer change, no signal handlers, pads read whatever window
/// is in front (the launcher judges that itself), Steam and PlayStation pads through SDL's own drivers.
const HINTS: [(&CStr, &CStr); 8] = [
    (c"SDL_TIMER_RESOLUTION", c"0"),
    (c"SDL_NO_SIGNAL_HANDLERS", c"1"),
    (c"SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", c"1"),
    (c"SDL_JOYSTICK_HIDAPI_STEAM", c"1"),
    (c"SDL_JOYSTICK_HIDAPI_STEAMDECK", c"1"),
    (c"SDL_JOYSTICK_HIDAPI_STEAM_HORI", c"1"),
    (c"SDL_JOYSTICK_HIDAPI_PS4", c"1"),
    (c"SDL_JOYSTICK_HIDAPI_PS5", c"1"),
];
const TICK: Duration = Duration::from_millis(8);
const IDLE: Duration = Duration::from_millis(100);

type Gamepad = *mut c_void;
struct Api {
    set_main_ready: unsafe extern "C" fn(),
    set_hint: unsafe extern "C" fn(*const c_char, *const c_char) -> bool,
    init: unsafe extern "C" fn(u32) -> bool,
    quit: unsafe extern "C" fn(),
    free: unsafe extern "C" fn(*mut c_void),
    set_joystick_events_enabled: unsafe extern "C" fn(bool),
    set_gamepad_events_enabled: unsafe extern "C" fn(bool),
    update_gamepads: unsafe extern "C" fn(),
    get_gamepads: unsafe extern "C" fn(*mut c_int) -> *mut u32,
    open_gamepad: unsafe extern "C" fn(u32) -> Gamepad,
    close_gamepad: unsafe extern "C" fn(Gamepad),
    gamepad_connected: unsafe extern "C" fn(Gamepad) -> bool,
    get_gamepad_button: unsafe extern "C" fn(Gamepad, c_int) -> bool,
    get_gamepad_axis: unsafe extern "C" fn(Gamepad, c_int) -> i16,
}

impl Api {
    fn load(dll: &Path) -> Option<Api> {
        // SAFETY: a path; SDL3.dll's exports bound by name, with SDL 3's signatures.
        unsafe {
            let module: HMODULE = LoadLibraryW(&HSTRING::from(dll.as_os_str())).ok()?;
            macro_rules! f {
                ($name:literal) => {
                    std::mem::transmute(GetProcAddress(module, PCSTR($name.as_ptr()))?)
                };
            }
            Some(Api {
                set_main_ready: f!(b"SDL_SetMainReady\0"),
                set_hint: f!(b"SDL_SetHint\0"),
                init: f!(b"SDL_Init\0"),
                quit: f!(b"SDL_Quit\0"),
                free: f!(b"SDL_free\0"),
                set_joystick_events_enabled: f!(b"SDL_SetJoystickEventsEnabled\0"),
                set_gamepad_events_enabled: f!(b"SDL_SetGamepadEventsEnabled\0"),
                update_gamepads: f!(b"SDL_UpdateGamepads\0"),
                get_gamepads: f!(b"SDL_GetGamepads\0"),
                open_gamepad: f!(b"SDL_OpenGamepad\0"),
                close_gamepad: f!(b"SDL_CloseGamepad\0"),
                gamepad_connected: f!(b"SDL_GamepadConnected\0"),
                get_gamepad_button: f!(b"SDL_GetGamepadButton\0"),
                get_gamepad_axis: f!(b"SDL_GetGamepadAxis\0"),
            })
        }
    }
}

/// What every pad together holds: XInput's buttons and the left stick, packed (`unpack`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub buttons: u16,
    pub left_x: i16,
    pub left_y: i16,
}

fn pack(s: State) -> u64 {
    1 << 63 | (s.buttons as u64) << 32 | (s.left_x as u16 as u64) << 16 | s.left_y as u16 as u64
}
fn unpack(v: u64) -> Option<State> {
    (v >> 63 == 1).then(|| State { buttons: (v >> 32) as u16, left_x: (v >> 16) as u16 as i16, left_y: v as u16 as i16 })
}

/// Merges one pad into the state: buttons together, the stick pushed furthest.
pub fn merge(into: &mut State, buttons: u16, x: i16, y: i16) {
    into.buttons |= buttons;
    let far = |a: i16, b: i16| (a as i32).pow(2) + (b as i32).pow(2);
    if far(x, y) > far(into.left_x, into.left_y) {
        (into.left_x, into.left_y) = (x, y);
    }
}

pub struct Pads {
    wanted: Arc<AtomicBool>,
    state: Arc<AtomicU64>,
    /// SDL3.dll is there and started once: XInput is not read.
    pub sdl: Arc<AtomicBool>,
}

impl Pads {
    /// Starts the thread when the game's SDL3.dll is in `root/bin`; else every read is `None` and XInput is used.
    pub fn start(root: &Path) -> Self {
        let pads = Self { wanted: Default::default(), state: Default::default(), sdl: Default::default() };
        let dll: PathBuf = root.join("bin").join("SDL3.dll");
        if std::env::var_os("LARP_LAUNCHER_SDL").is_some_and(|v| v == "0") || !dll.is_file() {
            return pads;
        }
        let (wanted, state, sdl) = (pads.wanted.clone(), pads.state.clone(), pads.sdl.clone());
        let _ = std::thread::Builder::new().name("pads".into()).spawn(move || {
            // A copy of it, never the game's own file: a loaded DLL cannot be replaced, so loading bin\SDL3.dll kept
            // every update from going through (2.0.1 and 2.0.2: "File in use: bin\SDL3.dll").
            let Some(copy) = larp_launcher::state_dir().ok().and_then(|d| private_copy(&dll, &d.join("sdl"))) else { return };
            let Some(api) = Api::load(&copy) else { return };
            run(&api, &wanted, &state, &sdl);
        });
        pads
    }
    /// Whether the launcher may hold the pads now (in front, no game starting or running).
    pub fn want(&self, on: bool) {
        self.wanted.store(on, Ordering::Release);
    }
    /// The pads' state, `None` while SDL does not read them (XInput's turn).
    pub fn read(&self) -> Option<State> {
        if !self.sdl.load(Ordering::Acquire) {
            return None;
        }
        Some(unpack(self.state.load(Ordering::Acquire)).unwrap_or_default())
    }
}

/// `dll` copied to `dir` under a name from its contents (`SDL3-<sha256 prefix>.dll`): the same file is reused, a new
/// SDL3.dll after an update gets its own copy, and older copies are cleared when not in use.
pub(crate) fn private_copy(dll: &Path, dir: &Path) -> Option<PathBuf> {
    use sha2::{Digest, Sha256};
    let bytes = std::fs::read(dll).ok()?;
    let hash = format!("{:x}", Sha256::digest(&bytes));
    let dst = dir.join(format!("SDL3-{}.dll", &hash[..16]));
    std::fs::create_dir_all(dir).ok()?;
    if std::fs::read(&dst).ok().is_none_or(|have| have != bytes) {
        let tmp = dir.join(format!("SDL3-{}.tmp", std::process::id()));
        std::fs::write(&tmp, &bytes).ok()?;
        if std::fs::rename(&tmp, &dst).is_err() {
            let _ = std::fs::remove_file(&tmp);
            // another launcher wrote and loaded it meanwhile: use it when it is the same
            (std::fs::read(&dst).ok()? == bytes).then_some(())?;
        }
    }
    for old in std::fs::read_dir(dir).ok()?.flatten() {
        let path = old.path();
        if path != dst && path.file_name().is_some_and(|n| n.to_string_lossy().starts_with("SDL3-")) {
            let _ = std::fs::remove_file(path); // fails while another launcher has it loaded: kept then
        }
    }
    Some(dst)
}

fn run(api: &Api, wanted: &AtomicBool, state: &AtomicU64, sdl: &AtomicBool) {
    let mut open: Vec<(u32, Gamepad)> = vec![];
    let mut started = false;
    loop {
        // SDL's joystick code makes message-only windows on this thread.
        // SAFETY: this thread's own queue.
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if !wanted.load(Ordering::Acquire) {
            if started {
                // SAFETY: SDL's functions on the one thread that calls them; pads it opened.
                unsafe {
                    for (_, g) in open.drain(..) {
                        (api.close_gamepad)(g);
                    }
                    (api.quit)();
                }
                started = false;
                state.store(pack(State::default()), Ordering::Release);
            }
            std::thread::sleep(IDLE);
            continue;
        }
        if !started {
            // SAFETY: as above, terminated strings.
            unsafe {
                (api.set_main_ready)();
                for (name, value) in HINTS {
                    (api.set_hint)(name.as_ptr(), value.as_ptr());
                }
                if !(api.init)(SDL_INIT_GAMEPAD) {
                    (api.quit)();
                    return; // XInput, as before
                }
                (api.set_joystick_events_enabled)(false);
                (api.set_gamepad_events_enabled)(false);
            }
            started = true;
            sdl.store(true, Ordering::Release);
        }
        let mut now = State::default();
        // SAFETY: as above.
        unsafe {
            (api.update_gamepads)();
            let mut count = 0;
            let list = (api.get_gamepads)(&mut count);
            let ids: Vec<u32> =
                if list.is_null() { vec![] } else { std::slice::from_raw_parts(list, count.max(0) as usize).to_vec() };
            if !list.is_null() {
                (api.free)(list.cast());
            }
            open.retain(|(id, g)| {
                let keep = ids.contains(id) && (api.gamepad_connected)(*g);
                if !keep {
                    (api.close_gamepad)(*g);
                }
                keep
            });
            for id in ids {
                if !open.iter().any(|(o, _)| *o == id) {
                    let g = (api.open_gamepad)(id);
                    if !g.is_null() {
                        open.push((id, g));
                    }
                }
            }
            for (_, g) in &open {
                let buttons = BUTTONS.iter().filter(|(b, _)| (api.get_gamepad_button)(*g, *b)).fold(0, |all, (_, bit)| all | bit);
                // SDL's y is down positive; XInput's up.
                let (x, y) = ((api.get_gamepad_axis)(*g, 0), (api.get_gamepad_axis)(*g, 1));
                // The triggers (axes 4 and 5, 0 to 32767) as buttons, pressed from about 40 %.
                let buttons = [(4, crate::gui::TRIGGER_LEFT), (5, crate::gui::TRIGGER_RIGHT)]
                    .iter()
                    .filter(|(axis, _)| (api.get_gamepad_axis)(*g, *axis) > 12_900)
                    .fold(buttons, |all, (_, bit)| all | bit);
                merge(&mut now, buttons, x, y.saturating_add(1).saturating_neg());
            }
        }
        state.store(pack(now), Ordering::Release);
        std::thread::sleep(TICK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_survives_its_packing() {
        for s in [
            State::default(),
            State { buttons: 0xF3FF, left_x: i16::MIN, left_y: i16::MAX },
            State { buttons: 0x1000, left_x: -1, left_y: 1 },
        ] {
            assert_eq!(unpack(pack(s)), Some(s));
        }
        assert_eq!(unpack(0), None, "nothing read yet");
    }

    #[test]
    fn two_pads_merge() {
        let mut s = State::default();
        merge(&mut s, 0x1000, 100, 0);
        merge(&mut s, 0x0001, -20000, 3000);
        merge(&mut s, 0, 0, 500);
        assert_eq!(s, State { buttons: 0x1001, left_x: -20000, left_y: 3000 });
    }

    /// With a real install (LARP_TEST_ROOT, its bin/SDL3.dll): SDL starts, reads, lets go when the game would start,
    /// and starts again.
    #[test]
    fn the_real_sdl_starts_reads_and_lets_go() {
        let Some(root) = std::env::var_os("LARP_TEST_ROOT") else { return };
        let p = Pads::start(Path::new(&root));
        p.want(true);
        let at = std::time::Instant::now();
        while p.read().is_none() && at.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(10));
        }
        let first = at.elapsed();
        let s = p.read().expect("SDL read the pads");
        println!("SDL ready in {first:?}; state {s:?}");
        p.want(false);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(p.read(), Some(State::default()), "let go: nothing held");
        p.want(true);
        std::thread::sleep(Duration::from_millis(500));
        assert!(p.read().is_some(), "started again");
    }

    #[test]
    fn without_sdl3_nothing_is_read() {
        let d = tempfile::tempdir().unwrap();
        let p = Pads::start(d.path());
        p.want(true);
        assert_eq!(p.read(), None, "no bin/SDL3.dll: XInput");
    }

    #[test]
    fn sdl_is_loaded_from_a_copy_so_updates_can_replace_the_games_file() {
        let t = std::env::temp_dir().join(format!("pads-copy-{}", std::process::id()));
        let (bin, dir) = (t.join("bin"), t.join("sdl"));
        std::fs::create_dir_all(&bin).unwrap();
        let dll = bin.join("SDL3.dll");
        std::fs::write(&dll, b"sdl one").unwrap();
        let a = private_copy(&dll, &dir).unwrap();
        assert!(a.starts_with(&dir) && a != dll);
        assert_eq!(std::fs::read(&a).unwrap(), b"sdl one");
        // held open the way a loaded DLL is: the game's file can still be replaced
        let held = std::fs::File::open(&a).unwrap();
        std::fs::write(&dll, b"sdl two").unwrap();
        let b = private_copy(&dll, &dir).unwrap();
        assert_ne!(a, b, "a new SDL3.dll gets its own copy");
        assert_eq!(std::fs::read(&b).unwrap(), b"sdl two");
        drop(held);
        assert_eq!(private_copy(&dll, &dir).unwrap(), b, "the same file is reused");
        assert!(!a.exists(), "the old copy is cleared once nothing holds it");
        let _ = std::fs::remove_dir_all(&t);
    }
}
