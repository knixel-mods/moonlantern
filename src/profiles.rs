//! Profiles: named load orders kept in `~/.config/moonlantern/profiles/<name>.json`.
//! Each file uses the same format as "Save this order to a file…", so they can be swapped freely.
//! Functions take the folder as an argument so tests can use a temporary one.

use crate::mods::Library;
use std::path::{Path, PathBuf};

pub const DEFAULT: &str = "Default";
const MAX_LEN: usize = 60;

pub fn dir() -> PathBuf {
    crate::paths::config_dir().join("profiles")
}

pub fn path(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.json"))
}

/// Profile names, sorted ignoring case.
pub fn list(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "json"))
                .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
                .collect()
        })
        .unwrap_or_default();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

/// Check a name typed by the person, returning it trimmed. `except` is a profile being renamed,
/// which may keep its own name (e.g. to change capitals).
pub fn validate_name(dir: &Path, name: &str, except: Option<&str>) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Type a name.".into());
    }
    if name.chars().count() > MAX_LEN {
        return Err(format!("Keep the name under {MAX_LEN} characters."));
    }
    if name.starts_with('.') || name.chars().any(|c| c == '/' || c == '\\' || c.is_control()) {
        return Err("Names can't start with a dot or contain / or \\.".into());
    }
    let taken = list(dir)
        .iter()
        .any(|n| n.eq_ignore_ascii_case(name) && !except.is_some_and(|e| e.eq_ignore_ascii_case(n)));
    if taken {
        return Err("A profile with that name already exists.".into());
    }
    Ok(name.to_string())
}

/// A free profile name based on `wanted` (e.g. a multiplayer pack's name): unsafe characters
/// are dropped, and " (2)", " (3)"… is added when the name is taken.
pub fn unique_name(dir: &Path, wanted: &str) -> String {
    let clean: String = wanted.chars().filter(|c| *c != '/' && *c != '\\' && !c.is_control()).take(MAX_LEN - 6).collect();
    let base = clean.trim().trim_start_matches('.').trim();
    let base = if base.is_empty() { "Multiplayer" } else { base };
    std::iter::once(base.to_string())
        .chain((2..).map(|n| format!("{base} ({n})")))
        .find(|n| validate_name(dir, n, None).is_ok())
        .unwrap_or_default()
}

/// Store the library's current order as this profile.
pub fn write(dir: &Path, name: &str, lib: &Library) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("Can't create the profiles folder: {e}"))?;
    lib.export_order(&path(dir, name))
}

pub fn rename(dir: &Path, old: &str, new: &str) -> Result<(), String> {
    let (from, to) = (path(dir, old), path(dir, new));
    // A different file with the new name must not be replaced (a case-only rename is the same profile).
    if to.exists() && !old.eq_ignore_ascii_case(new) {
        return Err("A profile with that name already exists.".into());
    }
    std::fs::rename(&from, &to).map_err(|e| e.to_string())?;
    // The file also records its name; keep it in step.
    if let Ok(text) = std::fs::read_to_string(&to) {
        if let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&text) {
            v["name"] = new.into();
            let _ = std::fs::write(&to, serde_json::to_string_pretty(&v).unwrap_or(text));
        }
    }
    Ok(())
}

/// Make sure there is at least one profile ("Default", from the current order) and that `active`
/// names one that exists. Returns the profile that should be active.
pub fn ensure_active(dir: &Path, active: &str, lib: &Library) -> Result<String, String> {
    let names = list(dir);
    if names.iter().any(|n| n == active) {
        return Ok(active.to_string());
    }
    if let Some(first) = names.into_iter().next() {
        return Ok(first);
    }
    write(dir, DEFAULT, lib)?;
    Ok(DEFAULT.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("moonlantern-profiles-{name}"));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn names() {
        let d = temp("names");
        let lib = Library::default();
        write(&d, "Honour run", &lib).unwrap();
        assert_eq!(validate_name(&d, "  Full mods ", None).unwrap(), "Full mods");
        assert!(validate_name(&d, "", None).is_err());
        assert!(validate_name(&d, "a/b", None).is_err());
        assert!(validate_name(&d, "..", None).is_err());
        assert!(validate_name(&d, "x\n", None).is_ok(), "trailing newline is trimmed");
        assert!(validate_name(&d, &"x".repeat(61), None).is_err());
        assert!(validate_name(&d, "honour RUN", None).is_err());
        assert!(validate_name(&d, "honour RUN", Some("Honour run")).is_ok());
    }

    #[test]
    fn unique_names() {
        let d = temp("unique");
        let lib = Library::default();
        assert_eq!(unique_name(&d, " Co-op/run "), "Co-oprun");
        assert_eq!(unique_name(&d, "..."), "Multiplayer");
        write(&d, "Co-op", &lib).unwrap();
        assert_eq!(unique_name(&d, "co-op"), "co-op (2)");
        write(&d, "Co-op (2)", &lib).unwrap();
        assert_eq!(unique_name(&d, "Co-op"), "Co-op (3)");
        assert!(unique_name(&d, &"x".repeat(200)).chars().count() <= MAX_LEN);
    }

    #[test]
    fn create_list_rename_default() {
        let d = temp("crud");
        let lib = Library::default();
        assert_eq!(ensure_active(&d, "", &lib).unwrap(), DEFAULT);
        assert_eq!(list(&d), vec![DEFAULT]);
        write(&d, "beta", &lib).unwrap();
        assert_eq!(list(&d), vec!["beta", DEFAULT]);
        assert_eq!(ensure_active(&d, "beta", &lib).unwrap(), "beta");
        assert_eq!(ensure_active(&d, "gone", &lib).unwrap(), "beta");
        assert!(rename(&d, "beta", DEFAULT).is_err());
        rename(&d, "beta", "Beta").unwrap();
        rename(&d, "Beta", "Gamma").unwrap();
        assert_eq!(list(&d), vec![DEFAULT, "Gamma"]);
        assert!(std::fs::read_to_string(path(&d, "Gamma")).unwrap().contains("\"name\": \"Gamma\""));
    }
}
