//! The card's timeline of a few frames, for finding where it stands idle: what the processor did to each queue and when, and when
//! the card began and ended each list, on one clock. Taken with a Mini-PIX burst (`LARP_MINI_PIX_DUMP`; with `LARP_MINI_PIX_LIGHT=1`
//! the burst notes no draws, which would slow the frames it measures) and written beside it as `timeline.jsonl`. Nothing but a
//! relaxed load otherwise.

use std::fmt::Write as _;
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::ID3D12CommandQueue;
use windows::core::Interface;

/// Something the processor did from `from` to `to` (its counter's ticks).
struct Event {
    what: &'static str,
    from: u64,
    to: u64,
    thread: u32,
    queue: usize,
    value: u64,
}

/// A list on the card: its begin and end by its queue's clock.
struct Span {
    order: u64,
    list: u64,
    queue: usize,
    fence: u64,
    begin: u64,
    end: u64,
}

/// More than a burst makes; a bound, should one never end.
const MOST: usize = 1 << 17;

static EVENTS: Mutex<Vec<Event>> = Mutex::new(Vec::new());
static SPANS: Mutex<Vec<Span>> = Mutex::new(Vec::new());

fn push<T>(all: &Mutex<Vec<T>>, one: T) {
    let mut all = all.lock().unwrap_or_else(|e| e.into_inner());
    if all.len() < MOST {
        all.push(one);
    }
}

/// Bursts note lists and times only, no draws.
pub(crate) fn light() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_MINI_PIX_LIGHT").is_ok_and(|v| v.trim() == "1"))
}

/// Now, while a burst is taken; 0 otherwise.
#[inline]
pub(crate) fn now() -> u64 {
    if crate::mini_pix::active() { crate::host::mini_pix_qpc() } else { 0 }
}

/// `what` was done from `from` ([`now`]) until now.
#[inline]
pub(crate) fn note(what: &'static str, from: u64, queue: usize, value: u64) {
    if from != 0 {
        noted(what, from, queue, value);
    }
}

#[cold]
#[inline(never)]
fn noted(what: &'static str, from: u64, queue: usize, value: u64) {
    // SAFETY: a plain query.
    let thread = unsafe { windows::Win32::System::Threading::GetCurrentThreadId() };
    push(&EVENTS, Event { what, from, to: crate::host::mini_pix_qpc(), thread, queue, value });
}

pub(crate) fn span(order: u64, list: u64, queue: usize, fence: u64, (begin, end): (u64, u64)) {
    push(&SPANS, Span { order, list, queue, fence, begin, end });
}

/// A burst begins: nothing of one before it.
pub(crate) fn begin() {
    EVENTS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    SPANS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// The burst's lines: both queues' clocks, then lists and events.
pub(crate) fn lines(queues: &[(ID3D12CommandQueue, u64)]) -> String {
    let mut out = String::new();
    let mut ours = 0i64;
    // SAFETY: plain queries.
    unsafe {
        windows_sys::Win32::System::Performance::QueryPerformanceFrequency(&mut ours);
    }
    for (i, (queue, frequency)) in queues.iter().enumerate() {
        let (mut card, mut counter) = (0, 0);
        // SAFETY: as above.
        let known = unsafe { queue.GetClockCalibration(&mut card, &mut counter) }.is_ok();
        let _ = writeln!(
            out,
            "{{\"t\":\"clock\",\"queue\":{i},\"at\":{},\"card\":{card},\"counter\":{counter},\"card_hz\":{frequency},\"counter_hz\":{ours},\"known\":{known}}}",
            queue.as_raw() as usize
        );
    }
    for s in std::mem::take(&mut *SPANS.lock().unwrap_or_else(|e| e.into_inner())) {
        let Span { order, list, queue, fence, begin, end } = s;
        let _ = writeln!(
            out,
            "{{\"t\":\"list\",\"order\":{order},\"id\":{list},\"queue\":{queue},\"fence\":{fence},\"begin\":{begin},\"end\":{end}}}"
        );
    }
    for e in std::mem::take(&mut *EVENTS.lock().unwrap_or_else(|e| e.into_inner())) {
        let Event { what, from, to, thread, queue, value } = e;
        let _ = writeln!(
            out,
            "{{\"t\":\"cpu\",\"what\":\"{what}\",\"from\":{from},\"to\":{to},\"thread\":{thread},\"queue\":{queue},\"value\":{value}}}"
        );
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn nothing_is_noted_outside_a_burst_and_a_burst_starts_empty() {
        assert_eq!(super::now(), 0);
        super::begin();
        super::note("x", super::now(), 0, 0);
        assert_eq!(super::lines(&[]), "");
        super::note("x", 5, 1, 7);
        super::span(3, 9, 0, 4, (10, 20));
        let text = super::lines(&[]);
        assert!(text.contains("\"what\":\"x\",\"from\":5") && text.contains("\"fence\":4,\"begin\":10,\"end\":20"), "{text}");
        assert_eq!(text.lines().count(), 2);
        assert_eq!(super::lines(&[]), "", "taken once");
    }
}
