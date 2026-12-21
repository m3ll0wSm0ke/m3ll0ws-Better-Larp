//! The install folder follows the version the launcher shows: `Better-Larp-0.4.0` becomes
//! `Better-Larp-0.5.0` after an update or a version switch. Only a folder that is already named
//! `Better-Larp-…` is touched, and only to a plain name that does not exist yet.
//!
//! Windows cannot rename a folder with a running program inside it, so after an update the
//! launcher closes and a small script waits for it, renames the folder (trying again while the
//! game or the update helper winds down), points the shortcuts that led into the folder at the new
//! name, and opens the launcher again from there. If the rename never succeeds the launcher opens
//! again from the old folder and nothing is lost.

use anyhow::Result;
use std::path::{Path, PathBuf};

const PREFIX: &str = "Better-Larp-";
/// The update helper's pending batch (updater.rs PENDING) and the mark that says this rename reopens the launcher.
const PENDING: &str = ".launcher-update";
const MARK: &str = crate::updater::RENAME_MARK;

/// CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP. Never DETACHED_PROCESS: Windows then ignores
/// CREATE_NO_WINDOW and `cmd` opens a console of its own, which showed as a visible "ping" window.
#[cfg_attr(not(windows), allow(dead_code))]
const SCRIPT_FLAGS: u32 = 0x0800_0000 | 0x0000_0200;

/// The folder the install should be renamed to for `version` (an id such as `0.7.0-better.4`), when
/// it is not named that already.
pub fn target(root: &Path, version: &str) -> Option<PathBuf> {
    let name = root.file_name()?.to_str()?;
    if !name.get(..PREFIX.len())?.eq_ignore_ascii_case(PREFIX) {
        return None;
    }
    let new = format!("{PREFIX}{}", crate::brand::shown(version));
    if new.eq_ignore_ascii_case(name)
        || !new
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return None;
    }
    let dest = root.parent()?.join(new);
    (!dest.exists()).then_some(dest)
}

/// Whether a path can go into a batch file between quotes unchanged.
fn plain(path: &Path) -> bool {
    path.to_str().is_some_and(|s| {
        !s.is_empty() && !s.chars().any(|c| matches!(c, '%' | '^' | '&' | '"' | '!' | '|' | '<' | '>' | '\r' | '\n'))
    })
}

pub fn batch(parent_pid: u32, old: &Path, new: &Path, shortcuts: &Path) -> String {
    let exe = crate::launcher_exe(old).file_name().map_or_else(|| crate::OLD_LAUNCHER_EXE.into(), |n| n.to_string_lossy().into_owned());
    let (old, new, shortcuts) = (old.display(), new.display(), shortcuts.display());
    [
        "@echo off".to_string(),
        "setlocal".into(),
        format!("set \"OLD={old}\""),
        format!("set \"NEW={new}\""),
        ":wait".into(),
        format!("tasklist /FI \"PID eq {parent_pid}\" /NH 2>nul | find \"{parent_pid}\" >nul"),
        "if not errorlevel 1 (ping -n 2 127.0.0.1 >nul & goto wait)".into(),
        // The update helper may still be replacing files: wait for it (at most about 3 minutes).
        "set /a tries=0".into(),
        ":helper".into(),
        format!("if not exist \"%OLD%\\{PENDING}\" goto ready"),
        "set /a tries+=1".into(),
        "if %tries% GEQ 180 goto ready".into(),
        "ping -n 2 127.0.0.1 >nul".into(),
        "goto helper".into(),
        ":ready".into(),
        // A failed update takes the mark away: the folder keeps its name and the helper opens the launcher.
        format!("if not exist \"%OLD%\\{MARK}\" goto done"),
        "set /a tries=0".into(),
        ":try".into(),
        "move \"%OLD%\" \"%NEW%\" >nul 2>&1".into(),
        "if not errorlevel 1 goto moved".into(),
        "set /a tries+=1".into(),
        "if %tries% GEQ 90 goto failed".into(),
        "ping -n 2 127.0.0.1 >nul".into(),
        "goto try".into(),
        ":moved".into(),
        format!("del \"%NEW%\\{MARK}\" >nul 2>&1"),
        format!("powershell -NoProfile -ExecutionPolicy Bypass -File \"{shortcuts}\" -Old \"%OLD%\" -New \"%NEW%\" >nul 2>&1"),
        format!("start \"\" /D \"%NEW%\" \"%NEW%\\{exe}\""),
        "goto done".into(),
        ":failed".into(),
        format!("del \"%OLD%\\{MARK}\" >nul 2>&1"),
        format!("start \"\" /D \"%OLD%\" \"%OLD%\\{exe}\""),
        ":done".into(),
        format!("del \"{shortcuts}\" >nul 2>&1"),
        "(goto) 2>nul & del \"%~f0\"".into(),
        String::new(),
    ]
    .join("\r\n")
}

pub const SHORTCUTS: &str = r#"param([string]$Old,[string]$New)
$shell = New-Object -ComObject WScript.Shell
$folders = @('Desktop','CommonDesktopDirectory','Programs','CommonPrograms') | ForEach-Object { [Environment]::GetFolderPath($_) } | Where-Object { $_ } | Select-Object -Unique
function Inside($v) { $v -and $v.StartsWith($Old, [StringComparison]::OrdinalIgnoreCase) -and ($v.Length -eq $Old.Length -or $v[$Old.Length] -eq '\') }
foreach ($folder in $folders) {
  Get-ChildItem -LiteralPath $folder -Filter *.lnk -Recurse -ErrorAction SilentlyContinue | ForEach-Object {
    try {
      $link = $shell.CreateShortcut($_.FullName); $changed = $false
      foreach ($prop in 'TargetPath','WorkingDirectory') {
        $v = [string]$link.$prop
        if (Inside $v) { $link.$prop = $New + $v.Substring($Old.Length); $changed = $true }
      }
      if ($changed) { $link.Save() }
    } catch {}
  }
}
"#;

/// Starts the rename for after this launcher closes. `Some(new folder)` means: quit now.
#[cfg(windows)]
pub fn schedule(root: &Path, version: &str) -> Result<Option<PathBuf>> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    let Some(new) = target(root, version) else {
        return Ok(None);
    };
    let Some(parent) = root.parent() else {
        return Ok(None);
    };
    if !plain(root) || !plain(&new) || !plain(parent) {
        return Ok(None);
    }
    let nonce = format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    );
    let script = parent.join(format!(".larp-rename-{nonce}.cmd"));
    let shortcuts = parent.join(format!(".larp-rename-{nonce}.ps1"));
    // Before the script starts: the update helper reads it to know the script, not the helper, reopens the launcher.
    std::fs::write(root.join(MARK), b"1")?;
    std::fs::write(&shortcuts, SHORTCUTS)?;
    std::fs::write(&script, batch(std::process::id(), root, &new, &shortcuts))?;
    // The script has to outlive this launcher (a child does, with its own process group) and show no window.
    Command::new("cmd")
        .args(["/d", "/c"])
        .arg(&script)
        .current_dir(parent)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(SCRIPT_FLAGS)
        .spawn()?;
    Ok(Some(new))
}

#[cfg(not(windows))]
pub fn schedule(_root: &Path, _version: &str) -> Result<Option<PathBuf>> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_follows_the_shown_version() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("Better-Larp-0.7.0-better.2");
        std::fs::create_dir(&old).unwrap();
        assert_eq!(
            target(&old, "0.7.0-better.4"),
            Some(dir.path().join("Better-Larp-0.4.0"))
        );
        assert_eq!(
            target(&old, "v0.7.0-better.4.1"),
            Some(dir.path().join("Better-Larp-0.4.1"))
        );
    }

    #[test]
    fn other_names_and_taken_names_are_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["BetterLarp", "My Game", "LarpMoreBetter-0.7.0-hotfix2"] {
            let root = dir.path().join(name);
            std::fs::create_dir(&root).unwrap();
            assert_eq!(target(&root, "0.7.0-better.4"), None, "{name}");
        }
        let current = dir.path().join("Better-Larp-0.4.0");
        std::fs::create_dir(&current).unwrap();
        assert_eq!(target(&current, "0.7.0-better.4"), None, "already right");
        let old = dir.path().join("Better-Larp-0.3.0");
        std::fs::create_dir(&old).unwrap();
        assert_eq!(target(&old, "0.7.0-better.4"), None, "the new name exists");
    }

    #[test]
    fn paths_that_a_batch_file_would_misread_are_refused() {
        assert!(plain(Path::new(r"E:\Better-Larp-0.4.0")));
        assert!(plain(Path::new(r"E:\My Games\Better-Larp-0.4.0")));
        for bad in [r"E:\a&b", r"E:\100%", r"E:\a^b", r"E:\wow!", "E:\\a\"b"] {
            assert!(!plain(Path::new(bad)), "{bad}");
        }
    }

    #[test]
    fn the_script_never_gets_a_console_window() {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
        assert_ne!(SCRIPT_FLAGS & CREATE_NO_WINDOW, 0);
        assert_eq!(SCRIPT_FLAGS & (DETACHED_PROCESS | CREATE_NEW_CONSOLE), 0);
    }

    #[test]
    fn the_batch_waits_then_moves_then_reopens() {
        let text = batch(
            4242,
            Path::new(r"E:\Better-Larp-0.3.0"),
            Path::new(r"E:\Better-Larp-0.4.0"),
            Path::new(r"E:\.larp-rename-1.ps1"),
        );
        let at = |needle: &str| text.find(needle).unwrap_or_else(|| panic!("missing {needle}"));
        assert!(at("PID eq 4242") < at("move \"%OLD%\" \"%NEW%\""));
        assert!(at("move \"%OLD%\" \"%NEW%\"") < at(":moved"));
        assert!(at(":moved") < at("start \"\" /D \"%NEW%\""));
        assert!(at(":failed") < at("start \"\" /D \"%OLD%\""));
        assert!(text.contains("set \"OLD=E:\\Better-Larp-0.3.0\""));
        assert!(text.contains("\r\n") && !text.contains("\n\n"));
        // It waits for the update helper's batch to go, and renames only while the mark says the update went in.
        assert!(at("PID eq 4242") < at("if not exist \"%OLD%\\.launcher-update\" goto ready"));
        assert!(at(":ready") < at("if not exist \"%OLD%\\.launcher-rename-pending\" goto done"));
        assert!(at("goto done") < at("move \"%OLD%\" \"%NEW%\""));
        assert!(at(":moved") < at("del \"%NEW%\\.launcher-rename-pending\""));
        assert!(at(":failed") < at("del \"%OLD%\\.launcher-rename-pending\""));
    }

    /// The real script, run by cmd: a failed update (no mark) leaves the folder alone; with the mark it is renamed
    /// and the mark goes with it. The launcher it reopens does not exist here, so `start` only fails quietly.
    #[cfg(windows)]
    #[test]
    fn the_script_renames_only_with_the_mark() -> anyhow::Result<()> {
        for marked in [false, true] {
            let dir = tempfile::tempdir()?;
            let old = dir.path().join("Better-Larp-0.3.0");
            let new = dir.path().join("Better-Larp-0.4.0");
            std::fs::create_dir(&old)?;
            if marked {
                std::fs::write(old.join(MARK), b"1")?;
            }
            let shortcuts = dir.path().join(".larp-rename-t.ps1");
            std::fs::write(&shortcuts, "param([string]$Old,[string]$New)\n")?;
            let script = dir.path().join(".larp-rename-t.cmd");
            // Parent 0 is never a running process: the script goes straight on.
            std::fs::write(&script, batch(0, &old, &new, &shortcuts).replace("start \"\"", "rem start"))?;
            let status = std::process::Command::new("cmd").args(["/d", "/c"]).arg(&script).status()?;
            assert!(status.success());
            assert_eq!(new.exists(), marked, "marked {marked}");
            assert_eq!(old.exists(), !marked, "marked {marked}");
            if marked {
                assert!(!new.join(MARK).exists(), "the mark goes after the rename");
            }
        }
        Ok(())
    }
}
