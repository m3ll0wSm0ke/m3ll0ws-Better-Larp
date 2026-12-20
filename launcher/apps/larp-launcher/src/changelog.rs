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

#[cfg(test)]
mod tests {
    use super::*;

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
