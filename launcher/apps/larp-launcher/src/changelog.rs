//! What's new: the installed release's changes, for the Home screen (owner, 2026-12-20: "change logs on the launcher
//! main screen under the latest update ... keep it organized ... added and changed and fixed").
//!
//! Each release carries `CHANGELOG.txt` beside the launcher, newest release first, so it reads offline:
//!
//! ```text
//! ## 1.0
//! + Something new
//! ~ Something that works differently
//! ! Something that was broken
//! ```
//!
//! Lines starting otherwise are ignored, so the file can carry comments.

use std::path::Path;

/// The name of the file in a release.
pub const FILE: &str = "CHANGELOG.txt";

/// One release's changes, each kind in the file's order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub version: String,
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub fixed: Vec<String>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.changed.is_empty() && self.fixed.is_empty()
    }
}

/// The newest release's changes in `text`, or none.
pub fn newest(text: &str) -> Option<Changes> {
    let mut out: Option<Changes> = None;
    for line in text.lines() {
        let line = line.trim();
        if let Some(head) = line.strip_prefix("## ") {
            if out.is_some() {
                break;
            }
            out = Some(Changes { version: head.trim().to_owned(), ..Changes::default() });
            continue;
        }
        let Some(c) = out.as_mut() else { continue };
        let (list, rest) = match line.split_at_checked(2) {
            Some(("+ ", rest)) => (&mut c.added, rest),
            Some(("~ ", rest)) => (&mut c.changed, rest),
            Some(("! ", rest)) => (&mut c.fixed, rest),
            _ => continue,
        };
        let rest = rest.trim();
        if !rest.is_empty() {
            list.push(rest.to_owned());
        }
    }
    out.filter(|c| !c.is_empty())
}

/// The newest changes of the release installed in `root`.
pub fn installed(root: &Path) -> Option<Changes> {
    let text = std::fs::read_to_string(root.join(FILE)).ok()?;
    newest(&text)
}

/// The changes of one version out of the installed `CHANGELOG.txt`, which carries the earlier ones too.
pub fn of_version(root: &Path, version: &str) -> Option<Changes> {
    let text = std::fs::read_to_string(root.join(FILE)).ok()?;
    let at = text.lines().position(|l| l.trim().strip_prefix("## ").is_some_and(|v| v.trim() == version))?;
    let own: Vec<&str> = text.lines().skip(at).collect();
    newest(&own.join("\n")).filter(|c| c.version == version)
}

/// The changes in a release's notes: lists under headings that say added, new, changed or fixed.
pub fn from_notes(notes: &str) -> Changes {
    #[derive(Clone, Copy)]
    enum Kind {
        Added,
        Changed,
        Fixed,
    }
    let mut out = Changes::default();
    let mut kind = Kind::Changed;
    for line in notes.lines() {
        let line = line.trim();
        let plain = line.trim_start_matches(['#', '*', ' ']).trim_end_matches(['*', ':', ' ']);
        if line.starts_with('#') || (line.starts_with("**") && line.ends_with('*')) {
            let head = plain.to_ascii_lowercase();
            kind = if head.contains("fix") {
                Kind::Fixed
            } else if head.contains("new") || head.contains("add") {
                Kind::Added
            } else {
                Kind::Changed
            };
            continue;
        }
        let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) else { continue };
        let item = item.replace("**", "").replace('`', "");
        if !item.trim().is_empty() {
            match kind {
                Kind::Added => &mut out.added,
                Kind::Changed => &mut out.changed,
                Kind::Fixed => &mut out.fixed,
            }
            .push(item.trim().to_owned());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_earlier_version_and_a_releases_notes_are_read_too() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), "## 2.0\n+ A\n\n## 1.4.5\n! B\n\n## 1.4\n~ C\n").unwrap();
        assert_eq!(of_version(dir.path(), "1.4.5").unwrap().fixed, ["B"]);
        assert!(of_version(dir.path(), "1.3").is_none());
        let c = from_notes("# Better 1.4\nIntro\n### New\n- **One** thing\n### Fixes\n* `Two`\n\n**Changed:**\n- Three\n");
        assert_eq!((c.added, c.fixed, c.changed), (vec!["One thing".to_string()], vec!["Two".to_string()], vec!["Three".to_string()]));
    }

    #[test]
    fn the_newest_release_is_read_by_kind() {
        let text = "# comment\n## 1.0\n+ New launcher name\n~ Version shown as 1.0\n! DLSS 5 stayed off\n+ Changelog\n\n## 0.9.9\n+ Older\n";
        let c = newest(text).unwrap();
        assert_eq!(c.version, "1.0");
        assert_eq!(c.added, ["New launcher name", "Changelog"]);
        assert_eq!(c.changed, ["Version shown as 1.0"]);
        assert_eq!(c.fixed, ["DLSS 5 stayed off"]);
    }

    #[test]
    fn nothing_to_show_is_none() {
        assert_eq!(newest(""), None);
        assert_eq!(newest("## 1.0\njust words\n"), None);
        assert_eq!(newest("+ before any release\n"), None);
    }
}
