//! Keeps background work out of the game's way while it is played (`LARP_BACKGROUND_QUIET`, on by default;
//! `0`, `off`, `false` or `no` turns it off).
//!
//! In busy streets every logical processor is in use, and two kinds of threads take time from the frame without
//! any part in it:
//!
//! - The driver compiles shaders again on eight "D3D Background Thread"s, minutes after they were made. D3D12's
//!   own switch for it (`SetBackgroundProcessingMode`) needs Windows' Developer Mode. Here these threads are held
//!   to the last two logical processors: the work is still done, in one core's time instead of all of them.
//! - The Viper mod asks for every region of the game's memory without a pause (`VirtualQuery`), on a thread of
//!   its own. It keeps running, at idle priority.
//!
//! Measured on 8 cores/16 threads, driving downtown, switched every 12 s within a run (2 runs): 1% low 58.2 to
//! 50.9 ms and 53.9 to 48.4 ms, frames over 50 ms 2.81 to 1.33 % and 1.78 to 0.82 %.

use std::collections::HashSet;
use std::sync::OnceLock;
use std::time::Duration;

const EVERY: Duration = Duration::from_secs(10);
/// With fewer logical processors two of them are too large a share.
const MIN_PROCESSORS: usize = 8;
const DRIVER_THREADS: &str = "D3D Background Thread";
/// Modules whose own threads scan the game's memory without a pause.
const SCANNERS: [&str; 1] = ["viper_core"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// The driver's compiles in the background.
    Driver,
    /// A mod's scan of memory.
    Scanner,
}

fn parse(raw: Option<&str>) -> bool {
    !raw.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

/// What a thread is, by its name and the file name of the module it started in.
fn kind(name: &str, module: &str) -> Option<Kind> {
    if name.starts_with(DRIVER_THREADS) {
        return Some(Kind::Driver);
    }
    let module = module.to_ascii_lowercase();
    SCANNERS.iter().any(|s| module.starts_with(s)).then_some(Kind::Scanner)
}

/// The last two of `processors` logical processors, or none where that is too large a share.
fn driver_mask(processors: usize) -> Option<u64> {
    (MIN_PROCESSORS..=64).contains(&processors).then(|| 0b11u64 << (processors - 2))
}

/// Starts the watch, once; for the moment the game is played.
pub(crate) fn start() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        let on = parse(std::env::var("LARP_BACKGROUND_QUIET").ok().as_deref());
        tracing::info!(on, "background work kept out of the game's way (LARP_BACKGROUND_QUIET)");
        if on {
            let _ = std::thread::Builder::new().name("larp-quiet".into()).spawn(run);
        }
    });
}

fn run() {
    let mask = driver_mask(std::thread::available_parallelism().map_or(0, |n| n.get()));
    let mut done = HashSet::new();
    loop {
        let threads = win::threads();
        // A number is used again once its thread is gone.
        done.retain(|tid| threads.contains(tid));
        for tid in threads {
            if done.contains(&tid) {
                continue;
            }
            let Some(thread) = win::Thread::open(tid) else { continue };
            let (name, module) = (thread.name(), thread.start_module());
            let set = match kind(&name, &module) {
                Some(Kind::Driver) => mask.map(|mask| thread.hold_to(mask)),
                Some(Kind::Scanner) => Some(thread.idle()),
                // Named only after it starts: looked at again next time.
                None => continue,
            };
            done.insert(tid);
            tracing::info!(tid, name, module, set = ?set, "background work: thread kept out of the game's way");
        }
        std::thread::sleep(EVERY);
    }
}

mod win {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, LocalFree};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows_sys::Win32::System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW,
        GetModuleHandleExW,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcessId, GetThreadDescription, OpenThread, SetThreadPriority, THREAD_PRIORITY_IDLE,
        THREAD_QUERY_INFORMATION, THREAD_SET_INFORMATION, THREAD_SET_LIMITED_INFORMATION,
    };

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQueryInformationThread(thread: HANDLE, class: i32, out: *mut c_void, len: u32, got: *mut u32) -> i32;
    }
    const START_ADDRESS: i32 = 9;

    /// The numbers of this process's threads.
    pub(super) fn threads() -> Vec<u32> {
        let mut all = Vec::new();
        // SAFETY: plain calls; the entry carries its own size and the snapshot is closed.
        unsafe {
            let pid = GetCurrentProcessId();
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
            if snapshot == INVALID_HANDLE_VALUE {
                return all;
            }
            let mut entry: THREADENTRY32 = std::mem::zeroed();
            entry.dwSize = size_of::<THREADENTRY32>() as u32;
            let mut more = Thread32First(snapshot, &mut entry) != 0;
            while more {
                if entry.th32OwnerProcessID == pid {
                    all.push(entry.th32ThreadID);
                }
                more = Thread32Next(snapshot, &mut entry) != 0;
            }
            CloseHandle(snapshot);
        }
        all
    }

    pub(super) struct Thread(HANDLE);

    impl Drop for Thread {
        fn drop(&mut self) {
            // SAFETY: a handle this value opened.
            unsafe { CloseHandle(self.0) };
        }
    }

    impl Thread {
        pub(super) fn open(tid: u32) -> Option<Thread> {
            let access = THREAD_QUERY_INFORMATION | THREAD_SET_INFORMATION | THREAD_SET_LIMITED_INFORMATION;
            // SAFETY: a plain call.
            let handle = unsafe { OpenThread(access, 0, tid) };
            (!handle.is_null()).then_some(Thread(handle))
        }

        pub(super) fn name(&self) -> String {
            let mut text = std::ptr::null_mut();
            // SAFETY: a live handle; the string is read up to its end and given back.
            unsafe {
                if GetThreadDescription(self.0, &mut text) < 0 || text.is_null() {
                    return String::new();
                }
                let len = (0..).take_while(|&i| *text.add(i) != 0).count();
                let name = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
                LocalFree(text.cast());
                name
            }
        }

        /// The file name of the module the thread started in; empty when it started in none.
        pub(super) fn start_module(&self) -> String {
            let mut start = 0usize;
            let mut path = [0u16; 512];
            // SAFETY: a live handle and buffers of the lengths given.
            let len = unsafe {
                let out = (&raw mut start).cast();
                if NtQueryInformationThread(self.0, START_ADDRESS, out, size_of::<usize>() as u32, std::ptr::null_mut()) < 0
                    || start == 0
                {
                    return String::new();
                }
                let mut module = std::ptr::null_mut();
                let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
                if GetModuleHandleExW(flags, start as *const u16, &mut module) == 0 {
                    return String::new();
                }
                GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32) as usize
            };
            let path = String::from_utf16_lossy(&path[..len.min(path.len())]);
            path.rsplit(['\\', '/']).next().unwrap_or_default().to_owned()
        }

        pub(super) fn hold_to(&self, mask: u64) -> String {
            format!("{:?}", larp_core::thread_policy::apply_soft_cpuset_mask_to_thread(self.0, "background", mask, true))
        }

        pub(super) fn idle(&self) -> String {
            // SAFETY: a live handle opened to set it.
            let set = unsafe { SetThreadPriority(self.0, THREAD_PRIORITY_IDLE) } != 0;
            if set { "idle priority".into() } else { "refused".into() }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_on_unless_turned_off() {
        assert!(parse(None) && parse(Some("1")) && parse(Some("")));
        assert!(!parse(Some("0")) && !parse(Some(" OFF ")) && !parse(Some("no")));
    }

    #[test]
    fn only_the_drivers_background_threads_and_known_scanners_are_touched() {
        assert_eq!(kind("D3D Background Thread 6", "D3D12Core.dll"), Some(Kind::Driver));
        assert_eq!(kind("", "Viper_Core-25940.dll"), Some(Kind::Scanner));
        for (name, module) in [("", "larp.exe"), ("dstorage 3", "larp.exe"), ("", "ViceHook.dll"), ("", "viper_asi.dll"), ("", "")] {
            assert_eq!(kind(name, module), None, "{name} {module}");
        }
    }

    #[test]
    fn the_driver_gets_the_last_two_of_eight_or_more() {
        assert_eq!(driver_mask(16), Some(0xC000));
        assert_eq!(driver_mask(8), Some(0xC0));
        assert_eq!(driver_mask(64), Some(3 << 62));
        assert_eq!((driver_mask(4), driver_mask(0), driver_mask(128)), (None, None, None));
    }

    #[test]
    fn a_thread_of_this_process_is_found_by_its_name() {
        let (tell, wait) = std::sync::mpsc::channel::<()>();
        let worker = std::thread::Builder::new().name("D3D Background Thread 99".into()).spawn(move || wait.recv()).unwrap();
        let found = || win::threads().into_iter().filter_map(win::Thread::open).find(|t| t.name() == "D3D Background Thread 99");
        let until = std::time::Instant::now() + Duration::from_secs(5);
        let thread = loop {
            if let Some(thread) = found() { break thread; }
            assert!(std::time::Instant::now() < until);
        };
        assert!(!thread.start_module().is_empty());
        assert_eq!(thread.idle(), "idle priority");
        drop(tell);
        let _ = worker.join().unwrap();
    }
}
