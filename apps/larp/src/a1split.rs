//! Lighting Part A1's heavy pass (`title+0x3375c50`), which in a fight with many lights and
//! fires records up to 1,600 small dispatches on one recorder (30 ms) while Part C waits for
//! it. It runs two loops one after the other (`title+0x3374ff1`, `0x3375002`), about equally
//! long. While it is long ([`wanted`]), Part D, a task of ours right behind A1 in the title's
//! list, records the second loop and the rest of A1 on another recorder (`LARP_A1_SPLIT`).
//!
//! The card gets the same commands in the same order: A1's list ends after the first loop,
//! D's begins with the second. What the second loop finds in its drawing context is A1's: the
//! tables the title's own reset of a context (`title+0x4e8aa10`) clears are copied from A1's
//! right before the first loop, and the pass's camera is set on D's thread as A1 sets it.
//! Constants a context filled itself lie in pages that count their users by a plain
//! decrement: A1's thread adds a user to each for D and takes it back once D has ended, and D
//! takes the borrowed ones out of its context again without a decrement.
//!
//! Only the two loops run at once: D records the rest of A1 after A1's own loop has ended.
//!
//! `LARP_A1_DIFF=1`: what A1 changed in its context before the pass, and what the first loop
//! leaves in those tables, said a few times in the log.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Instant;

/// The title's drawing context, as far as its last field used here.
const CONTEXT: usize = 0x47a40;
/// The part of the title's thread block with its drawing state.
const THREAD: Range<usize> = 0x900..0x1400;
/// What a context's draws read of it by global variable: views the shaders write (0x40),
/// views they read (0x39c0), constant buffers (0x5540), and the offsets of the first and last.
const TABLES: Range<usize> = 0x40..0x7440;
/// The constants the context filled itself, for the same constant buffers and written views.
const FILLED: Range<usize> = 0xdb40..0x12180;
/// The context's word of what must be bound again, and all of it as the title's reset sets it.
const DIRTY: usize = 0x20;
const ALL_DIRTY: u64 = 0xff_ffff_ffff;

const HEAVY_PASS: usize = 0x0337_5C50;
const FIRST_LOOP: usize = 0x04AD_EB10;
const SECOND_LOOP: usize = 0x0337_5050;
const AFTER_LOOPS: usize = 0x006C_E2B0;
const BOTH_LOOPS: usize = 0x0337_4FD0;
const SET_CAMERA: usize = 0x0500_3F30;
const DRAWING_FACE: usize = 0x04E6_B090;
const SCOPE_BEGIN: usize = 0x0249_D140;
const SCOPE_END: usize = 0x0249_D1B0;
const SCOPE: u32 = 0x1473_4B8B;
const DROP_FILLED: usize = 0x04DA_9F50;
const PAGES: usize = 0x075D_F1C0;
const PAGES_FROM: usize = 0x075D_F1B8;
const PAGE_BYTES: usize = 0x075D_F1CC;
/// Where the phase goes on after the pass, and its end.
const REST: usize = 0x015B_4E81;
const EPILOG: usize = 0x015B_6D84;

/// The pass's time (microseconds, smoothed) from which Part D is added, and below which not.
const START_US: u32 = 3_000;
const STOP_US: u32 = 1_500;

static BASE: AtomicUsize = AtomicUsize::new(0);
/// All four of the title's calls are ours.
static READY: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static PASS_US: AtomicU32 = AtomicU32::new(0);
static ON_NOW: AtomicBool = AtomicBool::new(false);
static SEEN: AtomicU64 = AtomicU64::new(0);
static SPLIT: AtomicU64 = AtomicU64::new(0);
/// Borrowed constants D's part replaced itself.
static REPLACED: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    /// Part D waits for what A1 finds.
    Asked,
    /// A1 does not run the pass this frame: Part D has nothing to do.
    Nothing,
    /// A1's context is copied, it records the first loop.
    Go,
    /// A1's loop has ended.
    FirstDone,
    /// Part D has ended.
    Ended,
}

struct Handed {
    stage: Stage,
    /// The phase's two flags A1 has in registers at the pass (`dil`, `bpl`).
    flags: [u8; 2],
    camera: usize,
    tables: Vec<u64>,
    filled: Vec<u64>,
    /// The places in `filled` that Part D gave back untouched.
    given_back: Vec<usize>,
}

static HANDED: (Mutex<Handed>, Condvar) = (
    Mutex::new(Handed { stage: Stage::Ended, flags: [0; 2], camera: 0, tables: Vec::new(), filled: Vec::new(), given_back: Vec::new() }),
    Condvar::new(),
);

thread_local! {
    static BEFORE: RefCell<Option<(usize, Vec<u64>, Vec<u64>)>> = const { RefCell::new(None) };
    /// 1: this thread is A1 in a frame with a Part D, in the pass; 2: Part D.
    static PART: Cell<u8> = const { Cell::new(0) };
    static FLAGS: Cell<[u8; 2]> = const { Cell::new([0; 2]) };
}

fn handed() -> std::sync::MutexGuard<'static, Handed> {
    HANDED.0.lock().unwrap_or_else(|e| e.into_inner())
}

fn step(to: Stage) {
    handed().stage = to;
    HANDED.1.notify_all();
}

fn wait(until: impl Fn(Stage) -> bool) -> std::sync::MutexGuard<'static, Handed> {
    let mut h = handed();
    while !until(h.stage) {
        h = HANDED.1.wait(h).unwrap_or_else(|e| e.into_inner());
    }
    h
}

fn diff_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_A1_DIFF").as_deref() == Ok("1"))
}

/// SAFETY: the title's function at `rva` has the type `F`.
unsafe fn title<F: Copy>(rva: usize) -> F {
    const { assert!(size_of::<F>() == size_of::<usize>()) };
    let address = BASE.load(Ordering::Relaxed) + rva;
    // SAFETY: by the caller.
    unsafe { std::mem::transmute_copy(&address) }
}

/// SAFETY: `at..at + range.len()` of the block at `at` is readable and this thread's own.
unsafe fn words(at: usize, range: Range<usize>) -> Vec<u64> {
    // SAFETY: by the caller.
    unsafe { std::slice::from_raw_parts((at + range.start) as *const u64, range.len() / 8).to_vec() }
}

/// SAFETY: on a title thread with a thread block.
unsafe fn context() -> usize {
    // SAFETY: by the caller.
    unsafe { ((crate::subrender::read_tls_base() + 0x12a8) as *const usize).read() }
}

/// Marker 0x3f on Part A1's recorder.
pub(crate) fn at_start(tls: usize) {
    if diff_on() && BASE.load(Ordering::Relaxed) != 0 {
        // SAFETY: the caller runs on that recorder.
        let read = unsafe {
            let context = ((tls + 0x12a8) as *const usize).read();
            (context, words(context, 0..CONTEXT), words(tls, THREAD))
        };
        BEFORE.with_borrow_mut(|b| *b = Some(read));
    }
}

fn runs(old: &[u64], new: &[u64], first: usize) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for (i, (a, b)) in old.iter().zip(new).enumerate().filter(|(_, (a, b))| a != b) {
        let _ = write!(out, " {:x}:{a:x}>{b:x}", first + i * 8);
    }
    out
}

/// Whether the pass is long enough for a Part D, by its time before and whether there was one.
fn long_enough(pass_us: u32, on: bool) -> bool {
    pass_us >= if on { STOP_US } else { START_US }
}

/// Whether this frame gets a Part D; asked once a frame, before the phases are handed out.
pub(crate) fn wanted(recorders: u32) -> bool {
    let on = READY.load(Ordering::Acquire)
        && larp_gpu::live::A1_SPLIT.on()
        && recorders >= 6
        && long_enough(PASS_US.load(Ordering::Relaxed), ON_NOW.load(Ordering::Relaxed));
    if on != ON_NOW.swap(on, Ordering::Relaxed) {
        static SAID: AtomicU32 = AtomicU32::new(0);
        if SAID.fetch_add(1, Ordering::Relaxed) < 40 {
            tracing::info!(
                on,
                pass_us = PASS_US.load(Ordering::Relaxed),
                frames = SPLIT.load(Ordering::Relaxed),
                replaced = REPLACED.load(Ordering::Relaxed),
                "lighting A1: its heavy pass on two recorders"
            );
        }
    }
    on
}

/// The frame's phases are about to be handed out, with a Part D or without.
pub(crate) fn begin(with_second: bool) {
    let mut h = handed();
    h.stage = if with_second { Stage::Asked } else { Stage::Ended };
    h.given_back.clear();
    drop(h);
    ACTIVE.store(with_second, Ordering::Release);
}

fn smooth(old: u32, new: u32) -> u32 {
    if old == 0 { new } else { (old * 7 + new) / 8 }
}

/// Part A1 at the pass. Returns where the phase goes on.
fn first_part(recursive: u32, flags: [u8; 2]) -> usize {
    // SAFETY: the pass takes one byte.
    let pass: extern "system" fn(u32) = unsafe { title(HEAVY_PASS) };
    let base = BASE.load(Ordering::Relaxed);
    let split = ACTIVE.load(Ordering::Acquire);
    let start = Instant::now();
    if split {
        FLAGS.set(flags);
        PART.set(1);
    }
    pass(recursive);
    if !split {
        PASS_US.store(smooth(PASS_US.load(Ordering::Relaxed), start.elapsed().as_micros() as u32), Ordering::Relaxed);
        return base + REST;
    }
    PART.set(0);
    if handed().stage == Stage::Asked {
        // The pass left before its loops.
        step(Stage::Nothing);
        return base + REST;
    }
    // Both halves count: the pass is as long as it would be in one piece.
    let half = start.elapsed().as_micros() as u32;
    PASS_US.store(smooth(PASS_US.load(Ordering::Relaxed), half * 2), Ordering::Relaxed);
    step(Stage::FirstDone);
    let h = wait(|s| s == Stage::Ended);
    // SAFETY: the pages of this thread's own context, which counted a user more for Part D.
    unsafe {
        let drop_filled: extern "system" fn(usize, u64) -> u64 = title(DROP_FILLED);
        let context = context();
        for &i in &h.given_back {
            drop_filled(context, h.filled[i]);
        }
    }
    base + EPILOG
}

/// The word that counts the users of the page `filled` lies in, as `title+0x4da9f50` finds it.
///
/// SAFETY: `filled` is one of a context's own constants.
unsafe fn users(filled: u64) -> *mut i32 {
    let base = BASE.load(Ordering::Relaxed);
    // SAFETY: by the caller; the three fields are set before anything is drawn.
    unsafe {
        let from = ((base + PAGES_FROM) as *const u64).read();
        let bytes = u64::from(((base + PAGE_BYTES) as *const u32).read());
        let pages = ((base + PAGES) as *const u64).read();
        (pages + ((filled - from) / bytes) * 0x58 + 0x20) as *mut i32
    }
}

/// A1, right before its first loop: everything the pass prepares is there.
fn hand_over() {
    let mut h = handed();
    // SAFETY: on A1's recorder, whose context and pages these are.
    unsafe {
        let context = context();
        h.camera = ((crate::subrender::read_tls_base() + 0x12b8) as *const usize).read();
        h.tables = words(context, TABLES);
        h.filled = words(context, FILLED);
        for &f in h.filled.iter().filter(|&&f| f != 0) {
            let users = users(f);
            users.write(users.read() + 1);
        }
    }
    h.flags = FLAGS.get();
    h.stage = Stage::Go;
    drop(h);
    HANDED.1.notify_all();
}

/// Part D on its recorder, after the phase's prologue: records the second loop.
/// `None`: there is nothing for it in this frame, it goes to the phase's end.
pub(crate) fn second_part() -> Option<(usize, [u8; 2])> {
    let h = wait(|s| s != Stage::Asked);
    if h.stage == Stage::Nothing || h.stage == Stage::Ended {
        return None;
    }
    let (flags, camera, tables, filled) = (h.flags, h.camera, h.tables.clone(), h.filled.clone());
    drop(h);
    SPLIT.fetch_add(1, Ordering::Relaxed);
    // SAFETY: on Part D's recorder; its own context, the title's own functions.
    unsafe {
        let set_camera: extern "system" fn(usize, u8) -> usize = title(SET_CAMERA);
        let face: extern "system" fn(usize) -> usize = title(DRAWING_FACE);
        let scope_begin: extern "system" fn(u8, usize, u32) = title(SCOPE_BEGIN);
        let scope_end: extern "system" fn(usize, u32) = title(SCOPE_END);
        let loops: extern "system" fn(usize) = title(BOTH_LOOPS);
        let drop_filled: extern "system" fn(usize, u64) -> u64 = title(DROP_FILLED);
        let context = context();
        let before = words(context, FILLED);
        let camera_before = set_camera(camera, 1);
        let own = words(context, FILLED);
        std::ptr::copy_nonoverlapping(tables.as_ptr(), (context + TABLES.start) as *mut u64, tables.len());
        let at = |i: usize| (context + FILLED.start + i * 8) as *mut u64;
        for (i, (&mine, &theirs)) in own.iter().zip(&filled).enumerate() {
            if mine != 0 {
                drop_filled(context, mine);
            }
            if mine != theirs {
                at(i).write(theirs);
            }
        }
        let dirty = (context + DIRTY) as *mut u64;
        dirty.write(dirty.read() | ALL_DIRTY);

        let face = face(context);
        scope_begin(1, face, SCOPE);
        PART.set(2);
        loops(face);
        PART.set(0);
        scope_end(face, SCOPE);

        // The camera's constants are this context's own again from here on.
        let mut given_back = Vec::new();
        let mut give = |i: usize| {
            if filled[i] != 0 && at(i).read() == filled[i] {
                at(i).write(0);
                given_back.push(i);
            }
        };
        (0..filled.len()).filter(|&i| before[i] != own[i]).for_each(&mut give);
        handed().given_back = given_back;
        set_camera(camera_before, 1);
    }
    drop(wait(|s| s != Stage::Go));
    Some((BASE.load(Ordering::Relaxed) + REST, flags))
}

/// Part D at the end of A1's code: gives back what it borrowed.
pub(crate) fn second_rest_done() {
    let mut h = handed();
    // SAFETY: on Part D's recorder, its own context.
    unsafe {
        let context = context();
        for i in 0..h.filled.len() {
            let at = (context + FILLED.start + i * 8) as *mut u64;
            if h.filled[i] == 0 || h.given_back.contains(&i) {
                continue;
            }
            if at.read() == h.filled[i] {
                at.write(0);
                h.given_back.push(i);
            } else {
                REPLACED.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

/// Part D's task has ended, by whatever way.
pub(crate) fn second_ended() {
    step(Stage::Ended);
}

/// A1's task has ended, by whatever way: a Part D still waiting for it has nothing to do.
pub(crate) fn first_ended() {
    PART.set(0);
    if ACTIVE.load(Ordering::Acquire) {
        let mut h = handed();
        if matches!(h.stage, Stage::Asked | Stage::Go) {
            h.stage = if h.stage == Stage::Asked { Stage::Nothing } else { Stage::FirstDone };
            drop(h);
            HANDED.1.notify_all();
        }
    }
}

extern "system" fn first_loop(list: usize, face: usize) -> u64 {
    if PART.get() == 2 {
        return 0;
    }
    if PART.get() == 1 {
        hand_over();
    }
    let n = if diff_on() { SEEN.fetch_add(1, Ordering::Relaxed) } else { 0 };
    let say = diff_on() && n % 900 == 600 && n < 4500;
    let mut at_loop = Vec::new();
    if let Some((was, old, thread)) = BEFORE.with_borrow_mut(Option::take)
        && say
    {
        // SAFETY: on the recorder whose block it is.
        unsafe {
            let (now, tls) = (context(), crate::subrender::read_tls_base());
            tracing::info!(n, same_context = was == now, "A1 context before the heavy pass:{}", runs(&old, &words(now, 0..CONTEXT), 0));
            tracing::info!(n, "A1 thread block before the heavy pass:{}", runs(&thread, &words(tls, THREAD), THREAD.start));
            at_loop = words(now, TABLES);
        }
    }
    // SAFETY: the title's own callee.
    let first: extern "system" fn(usize, usize) -> u64 = unsafe { title(FIRST_LOOP) };
    let result = first(list, face);
    if !at_loop.is_empty() {
        // SAFETY: as above.
        let now = unsafe { words(context(), TABLES) };
        tracing::info!(n, "A1 tables the first loop changed:{}", runs(&at_loop, &now, TABLES.start));
    }
    result
}

extern "system" fn second_loop(face: usize) -> u64 {
    if PART.get() == 1 {
        return 0;
    }
    // SAFETY: the title's own callee.
    let second: extern "system" fn(usize) -> u64 = unsafe { title(SECOND_LOOP) };
    second(face)
}

extern "system" fn after_loops(a: usize, b: usize, c: usize, d: usize) -> u64 {
    if PART.get() == 1 {
        return 0;
    }
    // SAFETY: the title's own callee.
    let after: extern "system" fn(usize, usize, usize, usize) -> u64 = unsafe { title(AFTER_LOOPS) };
    after(a, b, c, d)
}

/// Called by `larp_light_at_pass` (`title+0x15b4e7c: call 0x3375c50`): where to go on, or 0
/// for the pass as the title has it.
extern "C" fn on_pass(recursive: u32, first: u32, second: u32) -> usize {
    if crate::subrender::light_role() == 1 { first_part(recursive, [first as u8, second as u8]) } else { 0 }
}

#[unsafe(no_mangle)]
static LARP_A1_PASS_TARGET: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" {
    fn larp_light_at_pass();
}

std::arch::global_asm!(
    "
    .globl larp_light_at_pass
larp_light_at_pass:
    push rcx
    sub rsp, 0x20
    mov edx, edi
    mov r8d, ebp
    call {on_pass}
    add rsp, 0x20
    pop rcx
    test rax, rax
    jnz 1f
    mov rax, [rip + {target}]
    jmp rax
1:
    add rsp, 8
    jmp rax
    ",
    on_pass = sym on_pass,
    target = sym LARP_A1_PASS_TARGET,
);

/// Once the 4-way split is in: the pass and its three calls are ours, or all stay the title's.
pub(crate) fn install(base: usize) {
    const PASS_OLD: [u8; 5] = [0xE8, 0xCF, 0x0D, 0xDC, 0x01];
    const FIRST_OLD: [u8; 5] = [0xE8, 0x1A, 0x9B, 0x76, 0x01];
    const SECOND_OLD: [u8; 5] = [0xE8, 0x49, 0x00, 0x00, 0x00];
    const AFTER_OLD: [u8; 5] = [0xE8, 0x6C, 0x92, 0x35, 0xFD];
    LARP_A1_PASS_TARGET.store(base + HEAVY_PASS, Ordering::Relaxed);
    BASE.store(base, Ordering::Relaxed);
    // SAFETY: each call's own bytes are checked first. The thunks run the title's callee with
    // its own arguments unless a Part D is there; the pass's own call is taken last.
    let done = unsafe {
        larp_loader::call_site(base + 0x0337_4FF1, &FIRST_OLD, first_loop as *const () as usize)
            .and_then(|()| larp_loader::call_site(base + 0x0337_5002, &SECOND_OLD, second_loop as *const () as usize))
            .and_then(|()| larp_loader::call_site(base + 0x0337_503F, &AFTER_OLD, after_loops as *const () as usize))
            .and_then(|()| larp_loader::call_site(base + 0x015B_4E7C, &PASS_OLD, larp_light_at_pass as *const () as usize))
    };
    match done {
        Ok(()) => {
            READY.store(true, Ordering::Release);
            tracing::info!("lighting A1: its heavy pass can be recorded on two recorders (LARP_A1_SPLIT)");
        }
        // The thunks already in run the title's callee; without `READY` there is never a Part D.
        Err(error) => tracing::warn!(%error, "lighting A1: the heavy pass is not where it was, it stays on one recorder"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_recorder_comes_with_a_long_pass_and_stays_until_it_is_short() {
        assert!(!long_enough(START_US - 1, false));
        assert!(long_enough(START_US, false));
        assert!(long_enough(STOP_US, true));
        assert!(!long_enough(STOP_US - 1, true));
    }

    #[test]
    fn the_pass_time_is_smoothed_and_starts_at_the_first_one() {
        assert_eq!(smooth(0, 800), 800);
        assert_eq!(smooth(800, 1_600), 900);
    }

    /// The stages are one state for the process: one test walks through all of them.
    #[test]
    fn part_d_never_waits_for_a_pass_that_does_not_come() {
        begin(true);
        let second = std::thread::spawn(second_part);
        first_ended();
        assert!(second.join().unwrap().is_none(), "A1 left without the pass");
        second_ended();
        begin(false);
        assert!(second_part().is_none(), "a frame without a Part D");
        first_ended();
        assert_eq!(handed().stage, Stage::Ended);
        begin(true);
        handed().stage = Stage::Go;
        first_ended();
        assert_eq!(handed().stage, Stage::FirstDone, "A1 left in its loop: D goes on to the rest");
        second_ended();
        assert_eq!(wait(|s| s == Stage::Ended).stage, Stage::Ended);
        begin(false);
    }
}
