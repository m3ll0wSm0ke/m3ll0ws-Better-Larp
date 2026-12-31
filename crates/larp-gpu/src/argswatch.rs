//! The argument watch (`LARP_ARGS_WATCH`, off by default): what the card is
//! asked to run by the draws and dispatches of named programs.
//!
//! `LARP_ARGS_WATCH=ed734c953c0eac78,369cbe906ea72764` names programs by the
//! hash of their first stage (a draw's vertex program, a dispatch's compute
//! program). For each of their indirect executions the first records (up to
//! four) and the count are copied, just before the execution, into memory the
//! CPU reads; once the list's fence has passed, the work they asked for
//! (vertices or indices times instances, or groups) is summed. Direct
//! dispatches of a named program are noted as recorded. A record that asks
//! for a lot of work is said at once with its words; every five seconds a
//! summary per program says how many executions ran, the most work one
//! asked for, and the sum. Counting only: nothing the card runs changes.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::{D3D12_RANGE, ID3D12Resource};

use crate::host::HostList;

/// Records read of one execution.
const RECORDS: u64 = 4;
/// Bytes read of the records; the count follows.
const RECORD_BYTES: u64 = 256;
/// Work from which one execution is said at once: vertex instances or
/// threads (a group counted as 64).
const BIG: u64 = 1 << 22;
/// Lines said at once in a run, at most.
const MOST_LINES: u32 = 400;

pub(crate) const DRAW: u32 = 0;
pub(crate) const INDEXED: u32 = 1;
pub(crate) const DISPATCH: u32 = 2;

fn watched() -> &'static [u64] {
    static LIST: OnceLock<Vec<u64>> = OnceLock::new();
    LIST.get_or_init(|| parse(std::env::var("LARP_ARGS_WATCH").ok().as_deref()))
}

fn parse(value: Option<&str>) -> Vec<u64> {
    value
        .unwrap_or_default()
        .split(',')
        .filter_map(|h| u64::from_str_radix(h.trim(), 16).ok())
        .collect()
}

/// The program's hash if the watch names it.
pub(crate) fn watching(hash: &str) -> Option<u64> {
    let list = watched();
    if list.is_empty() {
        return None;
    }
    let h = u64::from_str_radix(hash.get(..16)?, 16).ok()?;
    list.contains(&h).then_some(h)
}

#[derive(Default)]
struct Sum {
    runs: u64,
    read: u64,
    largest: u64,
    total: u64,
    big: u64,
    direct: u64,
}

struct Pending {
    fence: crate::host::QueueFence,
    buffer: ID3D12Resource,
    hash: u64,
    kind: u32,
    stride: u64,
    max: u32,
    counted: bool,
    frame: u64,
}

/// Constants read of a dispatch, still on the card.
struct Read {
    fence: crate::host::QueueFence,
    /// The words the card's copy held, if the constants have one.
    card: Option<ID3D12Resource>,
    hash: u64,
    address: u64,
    recorded: Option<[u32; 4]>,
    frame: u64,
}

#[derive(Default)]
struct State {
    pending: Vec<Pending>,
    reads: Vec<Read>,
    /// Per program: dispatches whose constants were read, those odd, and the largest words.
    constants: HashMap<u64, (u64, u64, [u32; 4], u64)>,
    sums: HashMap<(u64, u32), Sum>,
    lines: u32,
    since: Option<Instant>,
}

fn state() -> std::sync::MutexGuard<'static, State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// The work one record asks for: vertex instances, or threads with a group
/// counted as 64.
fn work(kind: u32, words: &[u32]) -> u64 {
    let w = |i: usize| u64::from(words.get(i).copied().unwrap_or(0));
    match kind {
        DRAW | INDEXED => w(0) * w(1),
        _ => w(0) * w(1) * w(2) * 64,
    }
}

/// Before an indirect execution of a watched program: its records as the
/// card will read them.
pub(crate) fn indirect(
    list: &HostList, hash: u64, kind: u32, source: (&ID3D12Resource, u64), stride: u32, max: u32,
    count: Option<(&ID3D12Resource, u64)>,
) {
    let stride = u64::from(stride.max(4));
    let bytes = (RECORDS.min(u64::from(max.max(1))) * stride).min(RECORD_BYTES);
    let Some(readback) =
        crate::host::host().and_then(|host| host.read_back_buffer(crate::hostmem::Pool::ReadBack, RECORD_BYTES + 16))
    else {
        return;
    };
    crate::barriers::flush(list);
    crate::barriers::wait(list, crate::barriers::Wait::BufferCopyBefore);
    // SAFETY: the execution that follows reads these bytes, so they lie in
    // the buffers, which the list keeps alive.
    unsafe {
        list.list().CopyBufferRegion(&readback, 0, source.0, source.1, bytes);
        if let Some((counter, offset)) = count {
            list.list().CopyBufferRegion(&readback, RECORD_BYTES, counter, offset, 4);
        }
    }
    crate::barriers::wait(list, crate::barriers::Wait::BufferCopyAfter);
    crate::barriers::flush(list);
    list.keep(&readback);
    let frame = crate::frame::current();
    let counted = count.is_some();
    list.after_signal(move |fence| {
        state().pending.push(Pending { fence, buffer: readback, hash, kind, stride, max, counted, frame })
    });
}

/// A direct dispatch of a watched program.
pub(crate) fn direct(hash: u64, groups: [u32; 3]) {
    let w = work(DISPATCH, &groups);
    let mut s = state();
    let sum = s.sums.entry((hash, DISPATCH)).or_default();
    sum.direct += 1;
    sum.runs += 1;
    sum.total += w;
    sum.largest = sum.largest.max(w);
    if w >= BIG {
        sum.big += 1;
        if s.lines < MOST_LINES {
            s.lines += 1;
            tracing::warn!(
                program = %format_args!("{hash:016x}"), groups = ?groups, threads = w,
                "argument watch: a direct dispatch asks for a lot of work (LARP_ARGS_WATCH)"
            );
        }
    }
}

/// CS_Visibility: its loops run words 0 (planes) times word 1 (emitters, by 64) of the constants
/// at dword 96 of its table.
const VISIBILITY: u64 = 0x369c_be90_6ea7_2764;
/// Its plane test reads one bit of 32, and more emitters than this were never meant.
const MOST: [u32; 2] = [32, 4096];

/// The dword of root table 0 at which a watched program's loop counts lie.
pub(crate) fn constants_at(hash: u64) -> Option<u32> {
    (hash == VISIBILITY).then_some(96)
}

fn odd(words: &[u32; 4]) -> bool {
    words[0] > MOST[0] || words[1] > MOST[1]
}

/// The pages the async batches sent up last that their contexts still held.
static ASYNC: Mutex<std::collections::VecDeque<(u64, u64, u64)>> = Mutex::new(std::collections::VecDeque::new());

pub(crate) fn async_page(address: usize, len: usize) {
    if watched().is_empty() {
        return;
    }
    let mut pages = ASYNC.lock().unwrap_or_else(|e| e.into_inner());
    if pages.len() == 1024 {
        pages.pop_front();
    }
    pages.push_back((address as u64, (address + len) as u64, crate::frame::current()));
}

/// Whether the constants lie in a page sent up so within two frames of their dispatch: without that
/// the card would have read what the page held before.
fn in_async_page(address: u64, frame: u64) -> bool {
    let pages = ASYNC.lock().unwrap_or_else(|e| e.into_inner());
    pages.iter().any(|&(from, to, at)| (from..to).contains(&address) && at.abs_diff(frame) <= 2)
}

fn title_words(address: u64) -> Option<[u32; 4]> {
    let mut words = [0u32; 4];
    crate::safecopy::copy_known(address as *const u8, words.as_mut_ptr().cast(), 16).then_some(words)
}

/// Before a dispatch of a watched program: its constants as the title has them now, and a copy of
/// what the card holds.
pub(crate) fn constants(list: &HostList, hash: u64, address: u64) {
    let recorded = title_words(address);
    let card = crate::shadow::peek_existing(address, 16).and_then(|copy| {
        let readback = crate::host::host()?.read_back_buffer(crate::hostmem::Pool::ReadBack, 16)?;
        crate::barriers::flush(list);
        crate::barriers::wait(list, crate::barriers::Wait::BufferCopyBefore);
        // SAFETY: the copy holds the 16 bytes at the address, and the list keeps both buffers.
        unsafe { list.list().CopyBufferRegion(&readback, 0, &copy.buffer, copy.buffer_offset(address), 16) };
        crate::barriers::wait(list, crate::barriers::Wait::BufferCopyAfter);
        crate::barriers::flush(list);
        list.keep(&copy.buffer);
        list.keep(&readback);
        Some(readback)
    });
    let frame = crate::frame::current();
    list.after_signal(move |fence| state().reads.push(Read { fence, card, hash, address, recorded, frame }));
}

fn poll_constants(s: &mut State) {
    let mut done = Vec::new();
    let mut k = 0;
    while k < s.reads.len() {
        if s.reads[k].fence.is_complete() { done.push(s.reads.swap_remove(k)) } else { k += 1 }
    }
    for read in done {
        let card = read.card.as_ref().and_then(|buffer| {
            let mut ptr = std::ptr::null_mut();
            // SAFETY: the fence has passed the copy into this read-back buffer of 16 bytes.
            unsafe { buffer.Map(0, Some(&D3D12_RANGE { Begin: 0, End: 16 }), Some(&mut ptr)) }.ok()?;
            let words = (!ptr.is_null()).then(|| unsafe { ptr.cast::<[u32; 4]>().read_unaligned() });
            unsafe { buffer.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 })) };
            words
        });
        let after = title_words(read.address);
        let all = [read.recorded, card, after];
        let is_odd = all[..2].iter().flatten().any(odd) || card.is_some() && read.recorded.is_some() && card != read.recorded;
        let entry = s.constants.entry(read.hash).or_default();
        entry.0 += 1;
        entry.1 += u64::from(is_odd);
        entry.3 += u64::from(in_async_page(read.address, read.frame));
        for words in all[..2].iter().flatten() {
            for (most, word) in entry.2.iter_mut().zip(words) { *most = (*most).max(*word) }
        }
        if is_odd && s.lines < MOST_LINES {
            s.lines += 1;
            tracing::warn!(
                program = %format_args!("{:016x}", read.hash), title_frame = read.frame, address = %format_args!("{:#x}", read.address),
                recorded = ?read.recorded, card = ?card, after = ?after,
                "argument watch: odd constants for a dispatch (LARP_ARGS_WATCH)"
            );
        }
    }
}

/// Reads what finished, says big records at once and a summary every 5 s.
pub(crate) fn poll() {
    if watched().is_empty() {
        return;
    }
    let mut s = state();
    poll_constants(&mut s);
    let mut done = Vec::new();
    s.pending.retain(|p| {
        if !p.fence.is_complete() {
            return true;
        }
        let size = (RECORD_BYTES + 4) as usize;
        let mut ptr = std::ptr::null_mut();
        let range = D3D12_RANGE { Begin: 0, End: size };
        // SAFETY: the fence has passed the copy into this read-back buffer.
        if unsafe { p.buffer.Map(0, Some(&range), Some(&mut ptr)) }.is_ok() && !ptr.is_null() {
            let all = unsafe { std::slice::from_raw_parts(ptr.cast::<u32>(), size / 4) };
            done.push((p.hash, p.kind, p.stride, p.max, p.counted.then(|| all[RECORD_BYTES as usize / 4]), p.frame, all.to_vec()));
            unsafe { p.buffer.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 })) };
        }
        false
    });
    for (hash, kind, stride, max, count, frame, words) in done {
        let read = u64::from(max.min(count.unwrap_or(u32::MAX))).min(RECORDS).min(RECORD_BYTES / stride);
        let step = (stride / 4) as usize;
        let records: Vec<&[u32]> = (0..read as usize).map(|i| &words[i * step..(i * step + step.min(5))]).collect();
        let w: u64 = records.iter().map(|r| work(kind, r)).sum();
        let lines = s.lines;
        let sum = s.sums.entry((hash, kind)).or_default();
        sum.runs += 1;
        sum.read += read;
        sum.total += w;
        sum.largest = sum.largest.max(w);
        if w >= BIG {
            sum.big += 1;
            if lines < MOST_LINES {
                s.lines += 1;
                tracing::warn!(
                    program = %format_args!("{hash:016x}"), kind, max, count = ?count, work = w, title_frame = frame,
                    records = ?records,
                    "argument watch: an indirect execution asks for a lot of work (LARP_ARGS_WATCH)"
                );
            }
        }
    }
    let now = Instant::now();
    let since = *s.since.get_or_insert(now);
    if now.duration_since(since).as_secs() < 5 {
        return;
    }
    s.since = Some(now);
    for (hash, (read, odd, most, async_page)) in s.constants.drain() {
        tracing::info!(
            program = %format_args!("{hash:016x}"), read, odd, async_page, most = ?most,
            "argument watch: constants read in the last 5 s (LARP_ARGS_WATCH)"
        );
    }
    let mut sums: Vec<_> = s.sums.drain().collect();
    sums.sort_by_key(|((h, k), _)| (*h, *k));
    for ((hash, kind), sum) in sums {
        tracing::info!(
            program = %format_args!("{hash:016x}"), kind, runs = sum.runs, direct = sum.direct, records_read = sum.read,
            largest = sum.largest, total = sum.total, big = sum.big,
            "argument watch: work asked in the last 5 s (LARP_ARGS_WATCH)"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_are_read_from_a_comma_list() {
        assert_eq!(parse(Some("ed734c953c0eac78, 369cbe906ea72764")), vec![0xed73_4c95_3c0e_ac78, 0x369c_be90_6ea7_2764]);
        assert!(parse(None).is_empty());
        assert!(parse(Some("")).is_empty());
    }

    #[test]
    fn constants_past_what_the_loops_can_mean_are_odd() {
        assert!(!odd(&[6, 200, 65536, 0]));
        assert!(!odd(&[32, 4096, u32::MAX, 0]));
        assert!(odd(&[33, 1, 0, 0]));
        assert!(odd(&[1, 4097, 0, 0]));
    }

    #[test]
    fn work_is_vertex_instances_or_threads() {
        assert_eq!(work(DRAW, &[3, 1000, 0, 0]), 3000);
        assert_eq!(work(INDEXED, &[36, 2, 0, 0, 0]), 72);
        assert_eq!(work(DISPATCH, &[10, 2, 1]), 1280);
    }
}
