//! "What's new" after an update: the CHANGELOG sections of the versions the person hasn't seen yet.
//! The changelog is built into the program, so this works offline and needs no request.

use crate::selfupdate::{is_newer, CURRENT};

const CHANGELOG: &str = include_str!("../CHANGELOG.md");

/// One change: its bold title (may be empty) and the rest of the line.
pub struct Entry {
    pub title: String,
    pub text: String,
}

pub struct Release {
    pub version: String,
    pub entries: Vec<Entry>,
}

/// The releases after `last_seen`, up to the running version, newest first.
/// With no `last_seen` (an update from before MoonLantern remembered it) only the running version.
pub fn since(last_seen: &str) -> Vec<Release> {
    pick(parse(CHANGELOG), last_seen, CURRENT)
}

fn pick(releases: Vec<Release>, last_seen: &str, current: &str) -> Vec<Release> {
    releases
        .into_iter()
        .filter(|r| !is_newer(&r.version, current))
        .filter(|r| if last_seen.is_empty() { !is_newer(current, &r.version) } else { is_newer(&r.version, last_seen) })
        .collect()
}

/// The running version's release, for "What's new" in About.
pub fn current() -> Vec<Release> {
    since("")
}

/// `## vX.Y.Z` sections and their `- ` items. "Unreleased" and other headings are skipped, and
/// so are lines that aren't items (like the download line).
fn parse(text: &str) -> Vec<Release> {
    let mut out: Vec<Release> = Vec::new();
    let mut in_release = false;
    for line in text.lines() {
        if let Some(h) = line.strip_prefix("## ") {
            let v = h.trim().trim_start_matches(['v', 'V']);
            in_release = v.chars().next().is_some_and(|c| c.is_ascii_digit());
            if in_release {
                out.push(Release { version: v.to_string(), entries: Vec::new() });
            }
        } else if let (true, Some(item)) = (in_release, line.strip_prefix("- ")) {
            let (title, text) = match item.strip_prefix("**").and_then(|r| r.split_once("**")) {
                // "**Title**: text", or "**Title** (detail): text" with the detail kept in the title.
                Some((t, rest)) => match rest.strip_prefix(':') {
                    Some(text) => (t.to_string(), text.trim_start().to_string()),
                    None => match rest.split_once(": ").filter(|(pre, _)| pre.len() <= 30) {
                        Some((pre, text)) => (format!("{t}{pre}"), text.to_string()),
                        None => (t.to_string(), rest.trim_start().to_string()),
                    },
                },
                None => (String::new(), item.to_string()),
            };
            out.last_mut().unwrap().entries.push(Entry { title: plain(&title), text: plain(&text) });
        }
    }
    out
}

/// Markdown marks shown as plain text.
fn plain(s: &str) -> String {
    s.replace("**", "").replace('`', "")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# Changelog\n\n## Unreleased\n\n- **Draft**: not yet.\n\n## v0.3.0\n\n**Download:** `x.tar.gz`.\n\n- **Packs**: share `.zip` files with **friends**.\n- Plain line.\n\n## v0.2.2\n\n- **Icon**: fixed.\n- **Works with BG3 Mod Manager** (Windows): friends can share.\n\n## v0.2.1\n\n- **Old**: older.\n";

    #[test]
    fn parses_releases() {
        let r = parse(SAMPLE);
        assert_eq!(r.iter().map(|r| r.version.as_str()).collect::<Vec<_>>(), ["0.3.0", "0.2.2", "0.2.1"]);
        assert_eq!(r[0].entries.len(), 2, "the download line isn't an item");
        assert_eq!((r[0].entries[0].title.as_str(), r[0].entries[0].text.as_str()), ("Packs", "share .zip files with friends."));
        assert_eq!((r[0].entries[1].title.as_str(), r[0].entries[1].text.as_str()), ("", "Plain line."));
    }

    #[test]
    fn detail_after_the_title() {
        let e = &parse(SAMPLE)[1].entries[1];
        assert_eq!((e.title.as_str(), e.text.as_str()), ("Works with BG3 Mod Manager (Windows)", "friends can share."));
    }

    #[test]
    fn picks_unseen_versions() {
        let versions = |seen, cur| pick(parse(SAMPLE), seen, cur).into_iter().map(|r| r.version).collect::<Vec<_>>();
        assert_eq!(versions("0.2.1", "0.3.0"), ["0.3.0", "0.2.2"], "skipped versions are shown too");
        assert_eq!(versions("0.2.2", "0.3.0"), ["0.3.0"]);
        assert_eq!(versions("", "0.3.0"), ["0.3.0"], "unknown last version: only the running one");
        assert_eq!(versions("0.2.1", "0.2.2"), ["0.2.2"], "nothing newer than the running version");
        assert!(versions("0.3.0", "0.3.0").is_empty());
    }

    #[test]
    fn running_version_is_in_the_changelog() {
        let r = current();
        assert_eq!(r.len(), 1, "CHANGELOG.md needs a section for v{CURRENT}");
        assert!(!r[0].entries.is_empty());
        assert!(since(CURRENT).is_empty());
    }
}
