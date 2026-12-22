//! What the title hears of sound devices coming and going (`LARP_AUDIO_KEEP_OUTPUT`, on unless 0).
//!
//! The title makes its whole sound output again whenever any sound device changes. A DualSense on USB is a sound device: each time its
//! connection dropped for a moment, all sound stopped while the output (another device) was made again, 14 times in 11 s in one fight.
//! (Its microphone was the default input as well, so that changed too.) Here the title's notification client is wrapped: it hears of a device
//! only if that is the default output, and of the default output only if it changed; never of inputs, which it does not take from here.
//! Without a known default output it hears of every device, as before. Listeners of others (a mod's voice chat) are left alone.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use super::{Guid, Hook, Obj, release, table};

type Id = *const u16;
type Register = unsafe extern "system" fn(Obj, Obj) -> i32;
type GetDefault = unsafe extern "system" fn(Obj, u32, u32, *mut Obj) -> i32;
type GetId = unsafe extern "system" fn(Obj, *mut *mut u16) -> i32;

const GET_DEFAULT: usize = 4;
const REGISTER: usize = 6;
const UNREGISTER: usize = 7;
const DEVICE_GET_ID: usize = 5;

const IID_UNKNOWN: Guid = Guid { d1: 0, d2: 0, d3: 0, d4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46] };
const IID_NOTIFICATION_CLIENT: Guid =
    Guid { d1: 0x7991_EEC9, d2: 0x7E89, d3: 0x4D85, d4: [0x83, 0x90, 0x6C, 0x70, 0x3C, 0xEC, 0x60, 0xC0] };

/// `IMMNotificationClient`.
#[repr(C)]
struct Table {
    query: unsafe extern "system" fn(*mut Client, *const Guid, *mut Obj) -> i32,
    add: unsafe extern "system" fn(*mut Client) -> u32,
    release: unsafe extern "system" fn(*mut Client) -> u32,
    state: unsafe extern "system" fn(*mut Client, Id, u32) -> i32,
    added: unsafe extern "system" fn(*mut Client, Id) -> i32,
    removed: unsafe extern "system" fn(*mut Client, Id) -> i32,
    default: unsafe extern "system" fn(*mut Client, u32, u32, Id) -> i32,
    property: unsafe extern "system" fn(*mut Client, Id, Property) -> i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Property {
    set: Guid,
    id: u32,
}

/// The default outputs the title knows, by role; empty: not known.
type Defaults = [Vec<u16>; 3];
/// `eRender`.
const OUTPUT: u32 = 0;

#[repr(C)]
struct Client {
    table: &'static Table,
    refs: AtomicU32,
    inner: Obj,
    defaults: Mutex<Defaults>,
}

static TABLE: Table = Table { query, add, release: drop_ref, state, added, removed, default, property };
static REGISTERED: Hook = Hook::new();
static UNREGISTERED: Hook = Hook::new();
/// The title's clients and what is registered in their place.
static CLIENTS: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());
/// Events passed on and left out.
static EVENTS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| !std::env::var("LARP_AUDIO_KEEP_OUTPUT").is_ok_and(|v| matches!(v.trim(), "0" | "off" | "false" | "no")))
}

/// Whether a device's own event is the title's concern.
fn concerns(defaults: &Defaults, id: &[u16]) -> bool {
    let known = || defaults.iter().filter(|d| !d.is_empty());
    known().next().is_none() || known().any(|d| d == id)
}

/// Whether the default output of `role` is another one now; it is known from here on.
fn changes(defaults: &mut Defaults, flow: u32, role: u32, id: &[u16]) -> bool {
    if flow != OUTPUT {
        return false;
    }
    let Some(known) = defaults.get_mut(role as usize) else { return true };
    if known == id && !id.is_empty() {
        return false;
    }
    *known = id.to_vec();
    true
}

/// # Safety
/// `id` is null or a NUL-terminated text.
unsafe fn text(id: Id) -> Vec<u16> {
    if id.is_null() {
        return Vec::new();
    }
    // SAFETY: as the caller says.
    unsafe {
        let len = (0..).take_while(|&i| id.add(i).read() != 0).count();
        std::slice::from_raw_parts(id, len).to_vec()
    }
}

fn say(passed: bool, what: &'static str, id: &[u16]) {
    let n = EVENTS[usize::from(!passed)].fetch_add(1, Ordering::Relaxed) + 1;
    if n <= 24 || n.is_power_of_two() {
        tracing::info!(what, device = %String::from_utf16_lossy(id), passed, n, "sound devices: a change (LARP_AUDIO_KEEP_OUTPUT)");
    }
}

impl Client {
    /// # Safety
    /// `this` is a client of ours; the title's client is alive with it.
    unsafe fn slot<F: Copy>(&self, at: usize) -> F {
        // SAFETY: an `IMMNotificationClient`'s method, of the type the caller names.
        unsafe { std::mem::transmute_copy::<usize, F>(&*table(self.inner).add(at)) }
    }
    fn heard(&self, what: &'static str, id: &[u16]) -> bool {
        let passed = concerns(&self.defaults.lock().unwrap_or_else(|e| e.into_inner()), id);
        say(passed, what, id);
        passed
    }
}

unsafe extern "system" fn query(this: *mut Client, iid: *const Guid, out: *mut Obj) -> i32 {
    if out.is_null() || iid.is_null() {
        return 0x8000_4003_u32 as i32;
    }
    // SAFETY: checked; a live client of ours.
    unsafe {
        if *iid == IID_UNKNOWN || *iid == IID_NOTIFICATION_CLIENT {
            add(this);
            out.write(this.cast());
            0
        } else {
            out.write(std::ptr::null_mut());
            0x8000_4002_u32 as i32
        }
    }
}
unsafe extern "system" fn add(this: *mut Client) -> u32 {
    // SAFETY: a live client of ours.
    unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}
unsafe extern "system" fn drop_ref(this: *mut Client) -> u32 {
    // SAFETY: a live client of ours, made by `Box::into_raw`; it goes with its last reference, and the title's with it.
    unsafe {
        let left = (*this).refs.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            release((*this).inner);
            drop(Box::from_raw(this));
        }
        left
    }
}
unsafe extern "system" fn state(this: *mut Client, id: Id, state: u32) -> i32 {
    // SAFETY: the system's call on a live client; the title's method gets its arguments.
    unsafe {
        if !(*this).heard("state", &text(id)) {
            return 0;
        }
        (*this).slot::<unsafe extern "system" fn(Obj, Id, u32) -> i32>(3)((*this).inner, id, state)
    }
}
unsafe extern "system" fn added(this: *mut Client, id: Id) -> i32 {
    // SAFETY: as `state`.
    unsafe {
        if !(*this).heard("added", &text(id)) {
            return 0;
        }
        (*this).slot::<unsafe extern "system" fn(Obj, Id) -> i32>(4)((*this).inner, id)
    }
}
unsafe extern "system" fn removed(this: *mut Client, id: Id) -> i32 {
    // SAFETY: as `state`.
    unsafe {
        if !(*this).heard("removed", &text(id)) {
            return 0;
        }
        (*this).slot::<unsafe extern "system" fn(Obj, Id) -> i32>(5)((*this).inner, id)
    }
}
unsafe extern "system" fn default(this: *mut Client, flow: u32, role: u32, id: Id) -> i32 {
    // SAFETY: as `state`.
    unsafe {
        let name = text(id);
        let passed = changes(&mut (*this).defaults.lock().unwrap_or_else(|e| e.into_inner()), flow, role, &name);
        say(passed, if flow == 0 { "default output" } else { "default input" }, &name);
        if !passed {
            return 0;
        }
        (*this).slot::<unsafe extern "system" fn(Obj, u32, u32, Id) -> i32>(6)((*this).inner, flow, role, id)
    }
}
unsafe extern "system" fn property(this: *mut Client, id: Id, key: Property) -> i32 {
    // SAFETY: as `state`. (Many of these come for one change: not said.)
    unsafe {
        if !concerns(&(*this).defaults.lock().unwrap_or_else(|e| e.into_inner()), &text(id)) {
            return 0;
        }
        (*this).slot::<unsafe extern "system" fn(Obj, Id, Property) -> i32>(7)((*this).inner, id, key)
    }
}

/// The defaults as `enumerator` tells them.
///
/// # Safety
/// A live `IMMDeviceEnumerator`.
unsafe fn defaults(enumerator: Obj) -> Defaults {
    let mut all = Defaults::default();
    for (role, id) in all.iter_mut().enumerate() {
        let mut device: Obj = std::ptr::null_mut();
        // SAFETY: plain calls on live objects; the device and its name are given back.
        unsafe {
            let get = std::mem::transmute::<usize, GetDefault>(*table(enumerator).add(GET_DEFAULT));
            if get(enumerator, OUTPUT, role as u32, &mut device) < 0 || device.is_null() {
                continue;
            }
            let mut name: *mut u16 = std::ptr::null_mut();
            if std::mem::transmute::<usize, GetId>(*table(device).add(DEVICE_GET_ID))(device, &mut name) >= 0 {
                *id = text(name);
                windows::Win32::System::Com::CoTaskMemFree(Some(name.cast::<c_void>()));
            }
            release(device);
        }
    }
    all
}

unsafe extern "system" fn h_register(this: Obj, client: Obj) -> i32 {
    // SAFETY: installed on live enumerators only.
    let Some(address) = REGISTERED.original(unsafe { table(this) }) else { return windows::Win32::Foundation::E_FAIL.0 };
    // SAFETY: the recorded method.
    let original = unsafe { std::mem::transmute::<usize, Register>(address) };
    // SAFETY: a live client has a method table.
    if client.is_null() || !on() || !of_the_title(unsafe { table(client) } as usize) {
        // SAFETY: the caller's own call.
        return unsafe { original(this, client) };
    }
    // SAFETY: a live client the caller registers: held until ours goes.
    unsafe {
        std::mem::transmute::<usize, unsafe extern "system" fn(Obj) -> u32>(*table(client).add(1))(client);
        let ours = Box::into_raw(Box::new(Client { table: &TABLE, refs: AtomicU32::new(1), inner: client, defaults: Mutex::new(defaults(this)) }));
        let hr = original(this, ours.cast());
        if hr < 0 {
            drop_ref(ours);
        } else {
            watch_for_the_test();
            let mut all = CLIENTS.lock().unwrap_or_else(|e| e.into_inner());
            all.push((client as usize, ours as usize));
            tracing::info!(hr, clients = all.len(), "sound devices: a listener hears of its own output only (LARP_AUDIO_KEEP_OUTPUT)");
        }
        hr
    }
}

unsafe extern "system" fn h_unregister(this: Obj, client: Obj) -> i32 {
    // SAFETY: as `h_register`.
    let Some(address) = UNREGISTERED.original(unsafe { table(this) }) else { return windows::Win32::Foundation::E_FAIL.0 };
    // SAFETY: the recorded method.
    let original = unsafe { std::mem::transmute::<usize, Register>(address) };
    let ours = {
        let mut all = CLIENTS.lock().unwrap_or_else(|e| e.into_inner());
        all.iter().position(|&(theirs, _)| theirs == client as usize).map(|i| all.swap_remove(i).1)
    };
    // SAFETY: what was registered in its place, else the caller's own; our reference goes after.
    unsafe {
        match ours {
            Some(ours) => {
                let hr = original(this, ours as Obj);
                drop_ref(ours as *mut Client);
                hr
            }
            None => original(this, client),
        }
    }
}

/// Whether a method table lies in the title's image (the loader maps it as `larp-image-<hash>.dll`) and in no other library.
fn of_the_title(at: usize) -> bool {
    use windows_sys::Win32::System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW, GetModuleHandleExW,
    };
    let (mut module, mut name) = (std::ptr::null_mut(), [0u16; 1024]);
    // SAFETY: plain queries.
    let len = unsafe {
        if GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            at as *const u16,
            &mut module,
        ) == 0
        {
            return false;
        }
        GetModuleFileNameW(module, name.as_mut_ptr(), name.len() as u32) as usize
    };
    let path = String::from_utf16_lossy(&name[..len.min(name.len())]);
    let of = path.rsplit(['\\', '/']).next().is_some_and(|f| f.starts_with("larp-image-"));
    tracing::info!(title = of, "sound devices: a listener was registered");
    of
}

/// With a live file (`larp_gpu::live`): the two tests, each time their switch goes on.
fn watch_for_the_test() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if std::env::var_os("LARP_LIVE_FILE").is_none_or(|p| p.is_empty()) {
            return;
        }
        let _ = std::thread::Builder::new().name("larp-sound-test".into()).spawn(|| {
            let mut was = [false; 2];
            loop {
                let now = [larp_gpu::live::SOUND_DROP_TEST.on(), larp_gpu::live::SOUND_DROP_DIRECT.on()];
                for (i, direct) in [false, true].into_iter().enumerate() {
                    if now[i] && !was[i] {
                        pretend_a_controller_drops(direct);
                    }
                }
                was = now;
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        });
    });
}

/// For a test in the running game (`LARP_SOUND_DROP_TEST`, `LARP_SOUND_DROP_DIRECT` in the live file): each listener is told what it is told when a controller's sound
/// device goes and comes back. `direct`: past the filter, as before it.
fn pretend_a_controller_drops(direct: bool) {
    let id: Vec<u16> = "{0.0.0.00000000}.{00000000-0000-0000-0000-00000000c0de}".encode_utf16().chain([0]).collect();
    let all = CLIENTS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    tracing::info!(listeners = all.len(), direct, "sound devices: test, a controller drops and comes back");
    for (theirs, ours) in all {
        for now in [8u32, 1] {
            // SAFETY: registered, so alive; the calls the system makes.
            unsafe {
                if direct {
                    let f = std::mem::transmute::<usize, unsafe extern "system" fn(Obj, Id, u32) -> i32>(*table(theirs as Obj).add(3));
                    f(theirs as Obj, id.as_ptr(), now);
                } else {
                    state(ours as *mut Client, id.as_ptr(), now);
                }
            }
        }
    }
}

/// # Safety
/// A live `IMMDeviceEnumerator`.
pub(super) unsafe fn install(enumerator: Obj) -> bool {
    // SAFETY: as the caller says.
    let t = unsafe { table(enumerator) };
    // The way out first: a client registered through ours must be found when it goes.
    UNREGISTERED.install(t, UNREGISTER, h_unregister as Register as usize) && REGISTERED.install(t, REGISTER, h_register as Register as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn only_the_titles_own_devices_and_a_changed_default_concern_it() {
        let mut d = Defaults::default();
        assert!(concerns(&d, &w("pad")), "nothing known: everything is heard");
        assert!(changes(&mut d, 0, 0, &w("screen")));
        assert!(!changes(&mut d, 0, 0, &w("screen")), "the same again is no change");
        assert!(concerns(&d, &w("screen")) && !concerns(&d, &w("pad")));
        assert!(changes(&mut d, 0, 0, &w("headset")));
        assert!(concerns(&d, &w("headset")) && !concerns(&d, &w("screen")));
        // The last output went: said, and said again when one comes.
        assert!(changes(&mut d, 0, 0, &[]) && changes(&mut d, 0, 0, &w("screen")));
        assert!(!changes(&mut d, 1, 0, &w("pad's microphone")), "inputs are not its concern");
        assert!(!concerns(&d, &w("pad's microphone")));
    }

    /// A listener as the title has one: counts what it hears.
    #[repr(C)]
    struct Theirs {
        table: &'static [usize; 8],
        heard: AtomicU32,
        refs: AtomicU32,
    }
    unsafe extern "system" fn up(t: *mut Theirs) -> u32 {
        unsafe { (*t).refs.fetch_add(1, Ordering::Relaxed) + 1 }
    }
    unsafe extern "system" fn down(t: *mut Theirs) -> u32 {
        unsafe { (*t).refs.fetch_sub(1, Ordering::Relaxed) - 1 }
    }
    unsafe extern "system" fn hear(t: *mut Theirs) -> i32 {
        unsafe { (*t).heard.fetch_add(1, Ordering::Relaxed) };
        0
    }

    #[test]
    fn a_controller_going_and_coming_is_not_heard_but_the_output_and_a_new_default_are() {
        let f = hear as *const () as usize;
        let methods: &'static [usize; 8] = Box::leak(Box::new([f, up as *const () as usize, down as *const () as usize, f, f, f, f, f]));
        let mut theirs = Theirs { table: methods, heard: AtomicU32::new(0), refs: AtomicU32::new(1) };
        let mut d = Defaults::default();
        d[0] = w("screen");
        unsafe { up(&mut theirs) };
        let ours = Box::into_raw(Box::new(Client { table: &TABLE, refs: AtomicU32::new(1), inner: (&raw mut theirs).cast(), defaults: Mutex::new(d) }));
        let z = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
        let (pad, screen, headset) = (z("pad"), z("screen"), z("headset"));
        let heard = || theirs.heard.load(Ordering::Relaxed);
        unsafe {
            for now in [8, 1, 8, 1] {
                assert_eq!(state(ours, pad.as_ptr(), now), 0);
            }
            added(ours, pad.as_ptr());
            removed(ours, pad.as_ptr());
            property(ours, pad.as_ptr(), Property { set: IID_UNKNOWN, id: 2 });
            default(ours, 0, 0, screen.as_ptr());
            default(ours, 1, 0, pad.as_ptr());
            assert_eq!(heard(), 0);
            state(ours, screen.as_ptr(), 8);
            default(ours, 0, 0, headset.as_ptr());
            state(ours, headset.as_ptr(), 1);
            assert_eq!(heard(), 3);
            let mut out: Obj = std::ptr::null_mut();
            assert_eq!(query(ours, &IID_NOTIFICATION_CLIENT, &mut out), 0);
            assert_eq!(out, ours.cast());
            assert_eq!(drop_ref(ours), 1);
            assert_eq!(drop_ref(ours), 0);
        }
        assert_eq!(theirs.refs.load(Ordering::Relaxed), 1, "the title's client is given back");
    }
}
