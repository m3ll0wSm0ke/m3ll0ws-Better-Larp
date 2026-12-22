//! What fills the engine's own heap (`--features heap-census`, never in a release): one allocation is remembered for
//! about every [`EVERY`] bytes asked for, with its caller's stack, until it is freed, so what is remembered stands for
//! what is held. `LARP_HEAP_CENSUS=<file>`: the held bytes by stack, written every 30 s as addresses in `larp.exe`.

use std::alloc::{GlobalAlloc, Layout};
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed};

const EVERY: usize = 256 << 10;
const DEPTH: usize = 24;
/// Addresses that may be remembered, by a hash: most frees see a zero and go on.
const MARKS: usize = 1 << 22;

pub(crate) struct Census<A>(pub(crate) A);

type Stack = [usize; DEPTH];
struct Held {
    by: HashMap<usize, (u64, u32)>,
    stacks: Vec<(Stack, u64, u64)>,
    index: HashMap<Stack, u32>,
}

static MARK: [AtomicU8; MARKS] = [const { AtomicU8::new(0) }; MARKS];
static HELD: Mutex<Option<Held>> = Mutex::new(None);
static ASKED: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static LEFT: Cell<usize> = const { Cell::new(EVERY) };
    static INSIDE: Cell<bool> = const { Cell::new(false) };
}

fn mark(at: usize) -> &'static AtomicU8 {
    &MARK[(at >> 4).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 42]
}

fn outside<R>(f: impl FnOnce() -> R) -> Option<R> {
    INSIDE
        .try_with(|inside| {
            if inside.replace(true) {
                return None;
            }
            let r = f();
            inside.set(false);
            Some(r)
        })
        .ok()
        .flatten()
}

fn made(at: *mut u8, size: usize) {
    if at.is_null() {
        return;
    }
    let due = LEFT.try_with(|left| match left.get().checked_sub(size) {
        Some(n) => {
            left.set(n);
            false
        }
        None => {
            left.set(EVERY);
            true
        }
    });
    if due != Ok(true) {
        return;
    }
    outside(|| {
        ASKED.fetch_add(1, Relaxed);
        let mut stack = [0; DEPTH];
        // SAFETY: room for `DEPTH` frames.
        unsafe {
            windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace(
                2, DEPTH as u32, stack.as_mut_ptr().cast(), std::ptr::null_mut(),
            )
        };
        let weight = size.max(EVERY) as u64;
        let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
        let held = held.get_or_insert_with(|| Held { by: HashMap::new(), stacks: Vec::new(), index: HashMap::new() });
        let next = held.stacks.len() as u32;
        let i = *held.index.entry(stack).or_insert(next);
        if i == next {
            held.stacks.push((stack, 0, 0));
        }
        held.stacks[i as usize].1 += weight;
        held.stacks[i as usize].2 += 1;
        held.by.insert(at as usize, (weight, i));
        mark(at as usize).store(1, Relaxed);
    });
}

fn freed(at: *mut u8) {
    if mark(at as usize).load(Relaxed) == 0 {
        return;
    }
    outside(|| {
        let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(held) = held.as_mut()
            && let Some((weight, i)) = held.by.remove(&(at as usize))
        {
            let s = &mut held.stacks[i as usize];
            (s.1, s.2) = (s.1 - weight, s.2 - 1);
        }
    });
}

// SAFETY: every call goes to the allocator inside; the rest only takes notes.
unsafe impl<A: GlobalAlloc> GlobalAlloc for Census<A> {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { self.0.alloc(l) };
        made(p, l.size());
        p
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        let p = unsafe { self.0.alloc_zeroed(l) };
        made(p, l.size());
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        freed(p);
        unsafe { self.0.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, size: usize) -> *mut u8 {
        freed(p);
        let n = unsafe { self.0.realloc(p, l, size) };
        made(if n.is_null() { p } else { n }, if n.is_null() { l.size() } else { size });
        n
    }
}

pub(crate) fn start() {
    let Some(path) = std::env::var_os("LARP_HEAP_CENSUS").filter(|p| !p.is_empty()) else { return };
    // SAFETY: the running module.
    let base = unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null()) } as usize;
    let _ = std::thread::Builder::new().name("larp-census".into()).spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(30));
            let text = outside(|| {
                let held = HELD.lock().unwrap_or_else(|e| e.into_inner());
                let Some(held) = held.as_ref() else { return String::new() };
                let mut all: Vec<_> = held.stacks.iter().filter(|s| s.1 > 0).collect();
                all.sort_by_key(|s| std::cmp::Reverse(s.1));
                let total: u64 = all.iter().map(|s| s.1).sum();
                let mut text = format!("held {} MB in {} stacks\n", total >> 20, all.len());
                for (stack, bytes, n) in all.into_iter().take(400) {
                    let at: Vec<String> =
                        stack.iter().take_while(|&&a| a != 0).map(|a| format!("{:x}", a.wrapping_sub(base))).collect();
                    text += &format!("{:.1} {n} {}\n", *bytes as f64 / 1048576.0, at.join(" "));
                }
                text
            });
            if let Some(text) = text {
                let _ = std::fs::write(&path, text);
            }
        }
    });
}
