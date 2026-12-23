//! Lighting Part A1's heavy pass (`title+0x3375c50`), which in a fight with many lights and
//! fires records up to 1,600 small dispatches on one recorder (30 ms) while Part C waits for
//! it. It runs two loops, one after another (`title+0x3374ff1`, `0x3375002`).
//!
//! `LARP_A1_DIFF=1` (off by default): what A1 changed in its drawing context and its thread's
//! block between marker 0x3f and the first loop, said a few times in the log. It is what a
//! second recorder needs before it can record the second loop.

use std::cell::RefCell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// The title's drawing context, as far as its last field used here.
const CONTEXT: usize = 0x47a40;
/// The part of the title's thread block with its drawing state.
const THREAD: std::ops::Range<usize> = 0x900..0x1400;

static BASE: AtomicUsize = AtomicUsize::new(0);
static SEEN: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static BEFORE: RefCell<Option<(usize, Vec<u64>, Vec<u64>)>> = const { RefCell::new(None) };
}

fn diff_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_A1_DIFF").as_deref() == Ok("1"))
}

/// SAFETY: `tls` is this thread's title block, its context this thread's own.
unsafe fn read(tls: usize) -> (usize, Vec<u64>, Vec<u64>) {
    unsafe {
        let context = ((tls + 0x12a8) as *const usize).read();
        let words = |at: usize, bytes: usize| std::slice::from_raw_parts(at as *const u64, bytes / 8).to_vec();
        (context, words(context, CONTEXT), words(tls + THREAD.start, THREAD.len()))
    }
}

/// Marker 0x3f on Part A1's recorder.
pub(crate) fn at_start(tls: usize) {
    if diff_on() && BASE.load(Ordering::Relaxed) != 0 {
        // SAFETY: the caller runs on that recorder.
        BEFORE.with_borrow_mut(|b| *b = Some(unsafe { read(tls) }));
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

extern "system" fn first_loop(list: usize, context: usize) -> u64 {
    if let Some((was, old, thread)) = BEFORE.with_borrow_mut(Option::take) {
        let n = SEEN.fetch_add(1, Ordering::Relaxed);
        if n % 900 == 600 && n < 4500 {
            // SAFETY: on the recorder whose block it is.
            let (now, new, thread_now) = unsafe { read(crate::subrender::read_tls_base()) };
            tracing::info!(n, same_context = was == now, "A1 context before the heavy pass:{}", runs(&old, &new, 0));
            tracing::info!(n, "A1 thread block before the heavy pass:{}", runs(&thread, &thread_now, THREAD.start));
        }
    }
    // SAFETY: the title's own callee.
    let f: extern "system" fn(usize, usize) -> u64 = unsafe { std::mem::transmute(BASE.load(Ordering::Relaxed) + 0x04AD_EB10) };
    f(list, context)
}

/// Once the 4-way split is in.
pub(crate) fn install(base: usize) {
    if !diff_on() {
        return;
    }
    const OLD: [u8; 5] = [0xE8, 0x1A, 0x9B, 0x76, 0x01];
    BASE.store(base, Ordering::Relaxed);
    // SAFETY: the call's own bytes are checked first; the thunk keeps its two arguments and result.
    if let Err(error) = unsafe { larp_loader::call_site(base + 0x0337_4FF1, &OLD, first_loop as *const () as usize) } {
        BASE.store(0, Ordering::Relaxed);
        tracing::warn!(%error, "A1: the heavy pass's first loop is not where it was; nothing is compared");
    }
}
