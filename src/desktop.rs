//! Desktop integration: a menu entry and icons for the current user, so MoonLantern shows its
//! own icon in the app grid, dock and task switcher even when it wasn't installed with
//! `install.sh` (for example when run straight from the unpacked download).

use std::path::{Path, PathBuf};

const MARKER: &str = "X-MoonLantern-Auto=true";

const ICONS: &[(u32, &[u8])] = &[
    (16, include_bytes!("../packaging/icons/moonlantern-16.png")),
    (24, include_bytes!("../packaging/icons/moonlantern-24.png")),
    (32, include_bytes!("../packaging/icons/moonlantern-32.png")),
    (48, include_bytes!("../packaging/icons/moonlantern-48.png")),
    (64, include_bytes!("../packaging/icons/moonlantern-64.png")),
    (128, include_bytes!("../packaging/icons/moonlantern-128.png")),
    (256, include_bytes!("../packaging/icons/moonlantern-256.png")),
    (512, include_bytes!("../packaging/icons/moonlantern-512.png")),
];

fn data_home() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
}

/// Quote a path for a desktop entry's Exec line (desktop entry spec, "Exec key").
fn exec_quote(path: &Path) -> String {
    let mut out = String::from("\"");
    for c in path.to_string_lossy().chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

fn entry_text(exe: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=MoonLantern\nGenericName=Mod Manager\n\
         Comment=Manage Baldur's Gate 3 mods and load order on Linux\nExec={}\nIcon=moonlantern\n\
         Terminal=false\nCategories=Game;\nKeywords=Baldur's Gate 3;BG3;mods;load order;Script Extender;\n\
         StartupWMClass=moonlantern\n{MARKER}\n",
        exec_quote(exe)
    )
}

/// Add the menu entry and icons if they're missing. An entry made by `install.sh` (or a
/// package) is left alone; one this function made earlier is pointed at the current program.
pub fn ensure_menu_entry() {
    if let (Some(data), Ok(exe)) = (data_home(), std::env::current_exe()) {
        ensure_menu_entry_in(&data, &exe);
    }
}

fn ensure_menu_entry_in(data: &Path, exe: &Path) {
    for (size, png) in ICONS {
        let path = data.join(format!("icons/hicolor/{size}x{size}/apps/moonlantern.png"));
        // Also replaces icons from older versions (the 16–48 px ones used to be a simplified cut).
        let current = std::fs::read(&path).ok();
        if current.as_deref() != Some(*png) && std::fs::create_dir_all(path.parent().unwrap()).is_ok() {
            let _ = std::fs::write(&path, png);
        }
    }
    let entry = data.join("applications/moonlantern.desktop");
    let wanted = entry_text(exe);
    let write = match std::fs::read_to_string(&entry) {
        Ok(current) => current.contains(MARKER) && current != wanted,
        Err(_) => true,
    };
    if write && std::fs::create_dir_all(entry.parent().unwrap()).is_ok() {
        let _ = std::fs::write(&entry, wanted);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_line_survives_spaces_and_quotes() {
        let q = exec_quote(Path::new("/home/me/Craft Anything/a\"b$c/moonlantern"));
        assert_eq!(q, "\"/home/me/Craft Anything/a\\\"b\\$c/moonlantern\"");
        assert!(entry_text(Path::new("/x/moonlantern")).contains("StartupWMClass=moonlantern"));
    }

    #[test]
    fn adds_entry_and_icons_but_respects_installed_one() {
        let data = std::env::temp_dir().join("lantern-desktop");
        let _ = std::fs::remove_dir_all(&data);
        ensure_menu_entry_in(&data, Path::new("/opt/a/moonlantern"));
        let entry = data.join("applications/moonlantern.desktop");
        assert!(std::fs::read_to_string(&entry).unwrap().contains("Exec=\"/opt/a/moonlantern\""));
        assert!(data.join("icons/hicolor/256x256/apps/moonlantern.png").is_file());
        // Moved program: our own entry follows it.
        ensure_menu_entry_in(&data, Path::new("/opt/b/moonlantern"));
        assert!(std::fs::read_to_string(&entry).unwrap().contains("/opt/b/moonlantern"));
        // An entry from install.sh (no marker) is never touched.
        std::fs::write(&entry, "[Desktop Entry]\nExec=moonlantern\n").unwrap();
        ensure_menu_entry_in(&data, Path::new("/opt/c/moonlantern"));
        assert_eq!(std::fs::read_to_string(&entry).unwrap(), "[Desktop Entry]\nExec=moonlantern\n");
    }
}
