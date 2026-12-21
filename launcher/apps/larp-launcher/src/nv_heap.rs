//! Shell-only adapter. No setup or elevation is reachable from play().
use super::*;
use serde::{Deserialize, Serialize};
#[derive(PartialEq, Eq, Copy, Clone, Debug, Serialize, Deserialize)]
pub enum State {
    Unknown,
    Adequate,
    Offer,
    Requested,
    Verified,
    Declined,
    Failed,
}
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub adapter_id: String,
    pub driver: String,
    pub leaf: String,
    pub target: u32,
    pub last_read: Option<u32>,
    pub state: State,
    pub attempted_at: Option<i64>,
}
pub fn target(vendor: Option<u32>, mib: Option<usize>) -> Option<u32> {
    match (vendor, mib) {
        (Some(0x10de), Some(n)) if n > 0 => Some(if n <= 8704 { 1024 } else { 2048 }),
        _ => None,
    }
}
pub fn parse_heap(output: &str, leaf: &str) -> Option<u32> {
    let mut hits = output.lines().filter_map(|line| {
        let (name, info) = line.split_once(':')?;
        if !name.trim().eq_ignore_ascii_case(leaf) {
            return None;
        }
        let mut tokens = info.split_once("shader heap ")?.1.split_whitespace();
        let n = tokens.next()?.parse().ok()?;
        (tokens.next()? == "MiB").then_some(n)
    });
    let n = hits.next()?;
    hits.next().is_none().then_some(n)
}
pub fn profile_dir() -> Result<PathBuf> {
    let root = std::env::var_os(if cfg!(windows) {
        "LOCALAPPDATA"
    } else {
        "HOME"
    })
    .context("missing user profile")?;
    Ok(PathBuf::from(root).join("LarpLauncher/nv-profile"))
}
impl Record {
    fn path(&self, dir: &Path) -> PathBuf {
        dir.join(format!(
            "{}.json",
            digest(format!("{}:{}", self.adapter_id, self.leaf).as_bytes())
        ))
    }
    pub fn observe(
        dir: &Path,
        adapter: &str,
        driver: &str,
        leaf: &str,
        target: Option<u32>,
        value: Option<u32>,
    ) -> Result<Self> {
        ensure!(
            matches!(leaf, "larp.exe" | "larp-znver5.exe" | "larp-alderlake.exe")
                && !adapter.is_empty()
                && matches!(target, None | Some(1024 | 2048))
        );
        let mut r = Record {
            adapter_id: adapter.into(),
            driver: driver.into(),
            leaf: leaf.into(),
            target: target.unwrap_or(0),
            last_read: value,
            state: State::Unknown,
            attempted_at: None,
        };
        let p = r.path(dir);
        clean(&p)?;
        let prev = if p.try_exists()? {
            Some(parse::<Record>(&read(&p, 8192)?)?)
        } else {
            None
        };
        if let Some(old) = &prev {
            r.attempted_at = old.attempted_at
        }
        r.state = match (target, value, prev.map(|old| old.state)) {
            (None, _, _) => State::Unknown,
            (Some(t), Some(n), old) if n >= t => {
                if matches!(old, Some(State::Verified | State::Requested)) {
                    State::Verified
                } else {
                    State::Adequate
                }
            }
            (_, _, Some(State::Declined)) => State::Declined,
            (_, None, Some(State::Requested)) => State::Requested,
            (_, _, Some(State::Requested | State::Failed | State::Verified | State::Adequate)) => {
                State::Failed
            }
            (_, None, _) => State::Unknown,
            _ => State::Offer,
        };
        r.save(dir)?;
        Ok(r)
    }
    fn save(&self, dir: &Path) -> Result<()> {
        clean(dir)?;
        fs::create_dir_all(dir)?;
        atomic(&self.path(dir), &canonical(self)?)
    }
    pub fn decline(&mut self, dir: &Path) -> Result<()> {
        ensure!(self.state == State::Offer, "{}", not_now(self.state));
        self.state = State::Declined;
        self.save(dir)
    }
    #[cfg(any(windows, test))]
    fn request(
        &mut self,
        dir: &Path,
        retry: bool,
        action: impl FnOnce() -> Result<Option<u32>>,
    ) -> Result<()> {
        ensure!(
            self.state == State::Offer
                || retry && matches!(self.state, State::Declined | State::Failed),
            "{}",
            not_now(self.state)
        );
        ensure!(
            matches!(self.target, 1024 | 2048) && self.last_read.is_some_and(|n| n < self.target)
        );
        let _guard = lock(dir, ".heap.lock")?;
        let current: Self = parse(&read(&self.path(dir), 8192)?)?;
        ensure!(canonical(&current)? == canonical(self)?);
        self.state = State::Requested;
        self.attempted_at = Some(time::OffsetDateTime::now_utc().unix_timestamp());
        self.save(dir)?;
        let result = action();
        if result.as_ref().is_err_and(|e| {
            e.downcast_ref::<std::io::Error>()
                .is_some_and(|io| io.kind() == std::io::ErrorKind::TimedOut)
        }) {
            return result.map(|_| ());
        }
        self.last_read = result.as_ref().ok().copied().flatten();
        self.state = if self.last_read.is_some_and(|n| n >= self.target) {
            State::Verified
        } else {
            State::Failed
        };
        self.save(dir)?;
        result.map(|_| ())
    }
    #[cfg(windows)]
    pub fn fix_once(&mut self, root: &Path, dir: &Path, retry: bool) -> Result<()> {
        use windows::{
            Win32::{
                Foundation::*,
                System::Threading::*,
                UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL},
            },
            core::{HSTRING, PCWSTR, w},
        };
        let t = self.target;
        let leaf = self.leaf.clone();
        let (tool, extra, _guard) = verified_tool(root, &leaf)?;
        let file = HSTRING::from(tool.as_path());
        let args = HSTRING::from(format!("nv-profile --mb {t}{extra}"));
        let cwd = HSTRING::from(root);
        self.request(dir, retry, || {
            let mut op = SHELLEXECUTEINFOW {
                cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
                lpVerb: w!("runas"),
                lpFile: PCWSTR(file.as_ptr()),
                lpParameters: PCWSTR(args.as_ptr()),
                lpDirectory: PCWSTR(cwd.as_ptr()),
                // Use SW_SHOWNORMAL (never SW_HIDE) on elevated runas to avoid AV/EDR heuristics.
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };
            unsafe {
                ShellExecuteExW(&mut op)?;
                let wait = WaitForSingleObject(op.hProcess, 30000);
                let _ = CloseHandle(op.hProcess);
                if wait == WAIT_TIMEOUT {
                    return Err(std::io::Error::from(std::io::ErrorKind::TimedOut).into());
                }
                ensure!(wait == WAIT_OBJECT_0, "heap wait failed")
            }
            query(root, &leaf)
        })
    }
}
#[cfg(windows)]
fn verified_tool(root: &Path, leaf: &str) -> Result<(PathBuf, &'static str, fs::File)> {
    ensure!(root.is_absolute());
    let mut r = discover::verify_for_launch(root)?;
    take_tool(root, leaf, &mut r)
}
#[cfg(windows)]
fn take_tool(
    root: &Path,
    leaf: &str,
    r: &mut discover::Release,
) -> Result<(PathBuf, &'static str, fs::File)> {
    ensure!(
        (r.legacy || r.is_v07) && r.exe.file_name().is_some_and(|n| n == leaf),
        "NVIDIA profile unavailable for this build"
    );
    let tool = root.join("bin/larp.exe");
    let guard = r
        .profile_image
        .take()
        .or_else(|| r.image.take())
        .context("Missing NVIDIA tool")?;
    Ok((
        tool,
        match leaf {
            "larp.exe" => "",
            "larp-znver5.exe" => " --exe larp-znver5.exe",
            "larp-alderlake.exe" => " --exe larp-alderlake.exe",
            _ => bail!("unknown profile"),
        },
        guard,
    ))
}
#[cfg(windows)]
pub fn query(root: &Path, leaf: &str) -> Result<Option<u32>> {
    run_query(root, leaf, verified_tool(root, leaf)?)
}
#[cfg(windows)]
pub fn open(root: &Path) -> Result<(discover::Release, Option<Probe>)> {
    let mut r = discover::verify_for_launch(root)?;
    let probe = if r.legacy || r.is_v07 {
        let leaf = r
            .exe
            .file_name()
            .and_then(|s| s.to_str())
            .context("Missing executable")?
            .to_owned();
        Some(Probe {
            args: take_tool(root, &leaf, &mut r)?,
            root: root.to_owned(),
            leaf,
        })
    } else {
        None
    };
    r.image.take();
    Ok((r, probe))
}
#[cfg(windows)]
pub struct Probe {
    args: (PathBuf, &'static str, fs::File),
    root: PathBuf,
    leaf: String,
}
#[cfg(windows)]
impl Probe {
    pub fn query(self) -> Result<Option<u32>> {
        run_query(&self.root, &self.leaf, self.args)
    }
}
#[cfg(windows)]
fn run_query(
    root: &Path,
    leaf: &str,
    (tool, extra, _guard): (PathBuf, &'static str, fs::File),
) -> Result<Option<u32>> {
    use std::io::Seek;
    use std::os::windows::process::CommandExt;
    let mut capture = tempfile::tempfile()?;
    let mut child = std::process::Command::new(tool)
        .current_dir(root)
        .arg("nv-profile")
        .args(extra.split_whitespace())
        .creation_flags(0x08000000)
        .stdout(capture.try_clone()?)
        .stderr(std::process::Stdio::null())
        .spawn()?;
    let status = bounded(&mut child, std::time::Duration::from_secs(10))?;
    capture.rewind()?;
    let mut text = String::new();
    capture.take(1 << 20).read_to_string(&mut text)?;
    ensure!(status.success(), "NVIDIA profile check failed ({status})");
    Ok(parse_heap(&text, leaf))
}
/// Why the shader heap button does nothing in this state, in words a player understands (it was a raw
/// "Condition failed: `self.state == State::Offer || ...`").
fn not_now(state: State) -> &'static str {
    match state {
        State::Requested => "The NVIDIA profile change is already made: restart the PC (or the driver) and check again",
        State::Verified | State::Adequate => "The NVIDIA shader heap is already large enough: nothing to change",
        State::Declined => "You turned this fix down: press Fix to change the NVIDIA profile after all",
        State::Failed => "The last change did not take: press Fix to try again",
        State::Unknown => "The NVIDIA profile could not be read on this PC",
        State::Offer => "The NVIDIA profile can be changed now",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_leaf() {
        let s = "larp.exe: profile, shader heap 1024 MiB\nlarp-znver5.exe: shader heap 2048 MiB";
        assert_eq!(parse_heap(s, "larp.exe"), Some(1024));
        assert_eq!(
            parse_heap(
                "larp.exe: shader heap not set (the driver's 512 MiB)",
                "larp.exe"
            ),
            None
        );
        assert_eq!(target(Some(0x10de), Some(8704)), Some(1024));
        assert_eq!(target(Some(0x10de), Some(8705)), Some(2048));
        assert_eq!(target(None, None), None)
    }
    #[test]
    fn twenty_restarts() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let open =
            || Record::observe(dir, "gpu", "driver", "larp.exe", Some(2048), Some(512)).unwrap();
        let mut r = open();
        r.decline(dir).unwrap();
        for _ in 0..20 {
            assert_eq!(open().state, State::Declined)
        }
        let mut r = open();
        assert!(r.request(dir, false, || panic!()).is_err());
        assert!(r.request(dir, true, || bail!("cancel")).is_err());
        for _ in 0..20 {
            assert_eq!(open().state, State::Failed)
        }
        r = open();
        r.request(dir, true, || Ok(Some(2048))).unwrap();
        assert_eq!(r.state, State::Verified)
    }
}

#[cfg(any(windows, test))]
pub(crate) fn bounded(
    child: &mut std::process::Child,
    limit: std::time::Duration,
) -> Result<std::process::ExitStatus> {
    use wait_timeout::ChildExt;
    if let Some(status) = child.wait_timeout(limit)? {
        return Ok(status);
    }
    let _ = child.kill();
    let _ = child.wait();
    Err(std::io::Error::from(std::io::ErrorKind::TimedOut).into())
}
#[test]
fn timeout_pending() {
    if std::env::var_os("LARP_SLEEP").is_some() {
        std::thread::sleep(std::time::Duration::from_secs(20));
        return;
    }
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    let mut r = Record::observe(dir, "gpu", "driver", "larp.exe", Some(2048), Some(512)).unwrap();
    assert!(
        r.request(dir, false, || {
            let mut child = std::process::Command::new(std::env::current_exe()?)
                .args(["--exact", "nv_heap::timeout_pending"])
                .env("LARP_SLEEP", "1")
                .spawn()?;
            bounded(&mut child, std::time::Duration::from_millis(50))?;
            Ok(None)
        })
        .is_err()
    );
    assert_eq!(r.state, State::Requested);
    assert_eq!(
        Record::observe(dir, "gpu", "driver", "larp.exe", Some(2048), Some(2048))
            .unwrap()
            .state,
        State::Verified
    )
}

#[cfg(test)]
mod message_tests {
    use super::*;
    #[test]
    fn every_state_says_why_in_plain_words() {
        for state in [State::Unknown, State::Adequate, State::Offer, State::Requested, State::Verified, State::Declined, State::Failed] {
            let text = not_now(state);
            assert!(!text.contains("State::") && !text.contains("self.") && text.len() > 20, "{state:?}: {text}");
        }
    }
}
