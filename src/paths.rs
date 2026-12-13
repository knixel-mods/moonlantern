//! Where the game and its mod files live on Linux, and the app's own settings.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const STEAM_APP_ID: &str = "1086940";
const GAME_DIR_NAME: &str = "Baldurs Gate 3";
const DATA_SUFFIX: &str = "AppData/Local/Larian Studios/Baldur's Gate 3";
const NATIVE_DATA_SUFFIX: &str = "Larian Studios/Baldur's Gate 3";

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

fn config_base() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join(".config"))
}

pub fn config_dir() -> PathBuf {
    config_base().join("moonlantern")
}

/// A file shipped with the program (licence texts): next to the binary, in the release
/// folder it was unpacked from, or where the installer puts documentation.
pub fn bundled_doc(name: &str) -> Option<PathBuf> {
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    [
        exe_dir.join(name),
        exe_dir.join("../share/doc/moonlantern").join(name),
        home().join(".local/share/doc/moonlantern").join(name),
        // Running from the source folder (cargo build): app/target/<profile>/
        exe_dir.join("../..").join(name),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

/// Early test versions kept settings and backups under the app's old name.
/// Move them once, so nothing is lost.
pub fn migrate_old_config() {
    let old = config_base().join("lantern-mod-manager");
    let new = config_dir();
    if old.is_dir() && !new.exists() {
        let _ = std::fs::rename(&old, &new);
    }
}

#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Config {
    /// Folder holding `Mods/` and `PlayerProfiles/` (inside the Proton prefix). Empty = detect.
    #[serde(default)]
    pub data_dir: String,
    /// Game install folder (holds `bin/` and `Data/`). Empty = detect.
    #[serde(default)]
    pub game_dir: String,
    /// Make the order file read-only after saving, so the game can't reset it.
    #[serde(default)]
    pub lock_after_save: bool,
    /// Stay offline when MoonLantern starts: no check for a newer MoonLantern or Script Extender.
    /// (Read from the old name too, which only covered MoonLantern's own check.)
    #[serde(default, alias = "skip_app_update_check")]
    pub skip_update_checks: bool,
    /// Name of the profile (saved load order) the game's order belongs to.
    #[serde(default)]
    pub active_profile: String,
    /// The MoonLantern version whose "What's new" was last shown (or that was first installed).
    #[serde(default)]
    pub last_seen_version: String,
}

impl Config {
    pub fn load() -> Config {
        std::fs::read_to_string(config_dir().join("config.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let dir = config_dir();
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        write_private(&dir.join("config.json"), text.as_bytes())
    }
}

/// Write a file only this user can read (settings are personal). It's created
/// private from the first byte under a temporary name, then swapped in, so the contents are never
/// readable by others, not even for a moment, and a crash can't leave a half-written file.
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let tmp = path.with_extension("json.tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let result = opts
        .open(&tmp)
        .and_then(|mut f| f.write_all(bytes).and_then(|()| f.sync_all()))
        .and_then(|()| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result.map_err(|e| e.to_string())
}

/// Steam installs: normal, Flatpak and Snap, plus every extra library listed in `libraryfolders.vdf`.
fn steam_libraries() -> Vec<PathBuf> {
    let h = home();
    let roots = [
        h.join(".local/share/Steam"),
        h.join(".steam/steam"),
        h.join(".steam/root"),
        h.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
        h.join("snap/steam/common/.local/share/Steam"),
    ];
    let mut libs: Vec<PathBuf> = Vec::new();
    let mut push = |p: PathBuf| {
        let canon = p.canonicalize().unwrap_or(p);
        if canon.is_dir() && !libs.contains(&canon) {
            libs.push(canon);
        }
    };
    for root in roots {
        if !root.is_dir() {
            continue;
        }
        push(root.clone());
        if let Ok(vdf) = std::fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) {
            for line in vdf.lines() {
                let parts: Vec<&str> = line.split('"').collect();
                if parts.len() >= 4 && parts[1] == "path" {
                    push(PathBuf::from(parts[3].replace("\\\\", "\\")));
                }
            }
        }
    }
    libs
}

fn subdirs(p: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(p)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect())
        .unwrap_or_default()
}

pub fn detect_game_dirs() -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = steam_libraries()
        .into_iter()
        .map(|l| l.join("steamapps/common").join(GAME_DIR_NAME))
        .filter(|p| p.join("bin").is_dir() || p.join("Data").is_dir())
        .collect();
    // GOG copies through Heroic or Lutris usually live under ~/Games.
    for d in subdirs(&home().join("Games")).into_iter().chain(subdirs(&home().join("Games/Heroic"))) {
        let name = d.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        if name.contains("baldur") && (d.join("bin").is_dir() || d.join("Data").is_dir()) && !found.contains(&d) {
            found.push(d);
        }
    }
    found
}

pub fn detect_data_dirs() -> Vec<PathBuf> {
    let mut prefixes: Vec<PathBuf> = steam_libraries()
        .into_iter()
        .map(|l| l.join("steamapps/compatdata").join(STEAM_APP_ID).join("pfx"))
        .collect();
    // Heroic (one prefix per game) and Lutris/Bottles style folders.
    let h = home();
    prefixes.extend(subdirs(&h.join("Games/Heroic/Prefixes/default")));
    prefixes.extend(subdirs(&h.join("Games/Heroic/Prefixes")));
    prefixes.extend(subdirs(&h.join("Games")));
    prefixes.extend(subdirs(&h.join(".var/app/com.usebottles.bottles/data/bottles/bottles")));
    prefixes.extend(subdirs(&h.join(".local/share/bottles/bottles")));

    let mut found = Vec::new();
    for pfx in prefixes {
        let mut users = vec![pfx.join("drive_c/users/steamuser")];
        users.extend(subdirs(&pfx.join("drive_c/users")));
        for u in users {
            let d = u.join(DATA_SUFFIX);
            if d.is_dir() && !found.contains(&d) {
                found.push(d);
            }
        }
    }
    // The native Linux build keeps its files in the XDG data folder instead of a Wine prefix
    // (also inside the Steam Flatpak's sandbox home).
    let xdg_data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| h.join(".local/share"));
    for base in [
        xdg_data,
        h.join(".local/share"),
        h.join(".var/app/com.valvesoftware.Steam/.local/share"),
        h.join(".var/app/com.valvesoftware.Steam/data"),
    ] {
        let d = base.join(NATIVE_DATA_SUFFIX);
        if d.is_dir() && !found.contains(&d) {
            found.push(d);
        }
    }
    // When several copies exist, the one the game touched last comes first.
    found.sort_by_key(|d| std::cmp::Reverse(last_used(d)));
    found
}

/// When the game last wrote to this data folder (its profiles, or the folder itself).
fn last_used(dir: &Path) -> std::time::SystemTime {
    [dir.join("PlayerProfiles"), dir.join("PlayerProfiles/Public/modsettings.lsx"), dir.to_path_buf()]
        .iter()
        .filter_map(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
        .max()
        .unwrap_or(std::time::UNIX_EPOCH)
}

/// Data folders inside a Wine/Proton prefix (as opposed to the native Linux build's folder).
fn in_prefix(d: &Path) -> bool {
    d.components().any(|c| c.as_os_str() == "drive_c")
}

/// The Proton data folder belonging to a Steam game folder, when Steam has made a prefix for it.
/// It may not exist yet: the game creates it on its first real start.
fn proton_data_dir_for(game_dir: &Path) -> Option<PathBuf> {
    // <library>/steamapps/common/<game>  →  <library>/steamapps/compatdata/<app id>/pfx
    let steamapps = game_dir.parent()?.parent()?;
    let user = steamapps.join("compatdata").join(STEAM_APP_ID).join("pfx/drive_c/users/steamuser");
    user.is_dir().then(|| user.join(DATA_SUFFIX))
}

/// `.pak` file names in a data folder's Mods folder.
pub fn pak_names(data_dir: &Path) -> Vec<String> {
    std::fs::read_dir(data_dir.join("Mods"))
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| n.to_lowercase().ends_with(".pak"))
                .collect()
        })
        .unwrap_or_default()
}

/// The module folders the installed game declares in its own `Data/*.pak` files (e.g. GustavX,
/// CrossplayUI, PhotoMode). Reading them takes a couple of seconds, so the answer is kept in the
/// settings folder and only read again when the game's files change (after a game update).
pub fn game_modules(game_dir: &Path) -> Vec<String> {
    #[derive(Serialize, Deserialize, PartialEq, Default)]
    struct Cache {
        files: Vec<(String, u64, u64)>,
        modules: Vec<String>,
    }
    let data = game_dir.join("Data");
    let mut paks: Vec<PathBuf> = std::fs::read_dir(&data)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("pak"))).collect())
        .unwrap_or_default();
    paks.sort();
    let files: Vec<(String, u64, u64)> = paks
        .iter()
        .filter_map(|p| {
            let m = std::fs::metadata(p).ok()?;
            let mtime = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
            Some((p.file_name()?.to_string_lossy().to_string(), m.len(), mtime))
        })
        .collect();
    if files.is_empty() {
        return Vec::new();
    }
    let cache_path = config_dir().join("game-modules.json");
    if let Some(c) = std::fs::read_to_string(&cache_path).ok().and_then(|t| serde_json::from_str::<Cache>(&t).ok()) {
        if c.files == files {
            return c.modules;
        }
    }
    let mut modules: Vec<String> = Vec::new();
    for p in &paks {
        // Split archives' extra parts ("Textures_1.pak") aren't packages and are skipped.
        let Ok(pak) = crate::pak::Pak::open(p) else { continue };
        for e in &pak.entries {
            let parts: Vec<&str> = e.name.split('/').collect();
            if parts.len() == 3 && parts[0].eq_ignore_ascii_case("Mods") && parts[2].eq_ignore_ascii_case("meta.lsx") && !modules.iter().any(|m| m == parts[1]) {
                modules.push(parts[1].to_string());
            }
        }
    }
    modules.sort();
    if std::fs::create_dir_all(config_dir()).is_ok() {
        if let Ok(text) = serde_json::to_string(&Cache { files, modules: modules.clone() }) {
            let _ = std::fs::write(&cache_path, text);
        }
    }
    modules
}

/// The resolved folders the app works with.
#[derive(Clone, Default)]
pub struct Locations {
    pub game_dir: Option<PathBuf>,
    pub data_dir: Option<PathBuf>,
    /// Another data folder (e.g. the native version's, after switching to Proton) holding mods
    /// that `data_dir` doesn't have, with how many.
    pub stray_mods: Option<(PathBuf, usize)>,
}

impl Locations {
    pub fn resolve(cfg: &Config, data_override: Option<&PathBuf>) -> Locations {
        let pick = |set: &str, detect: fn() -> Vec<PathBuf>| {
            if !set.is_empty() {
                Some(PathBuf::from(set))
            } else {
                detect().into_iter().next()
            }
        };
        let game_dir = pick(&cfg.game_dir, detect_game_dirs);
        let found = detect_data_dirs();
        // Use the folder of the version the game actually runs as: Proton and the native
        // Linux build read mods from different places.
        let auto = match game_dir.as_deref().map(crate::se::game_build) {
            Some(crate::se::GameBuild::Windows) => game_dir
                .as_deref()
                .and_then(proton_data_dir_for)
                .or_else(|| found.iter().find(|d| in_prefix(d)).cloned()),
            Some(crate::se::GameBuild::NativeLinux) => found.iter().find(|d| !in_prefix(d)).cloned(),
            _ => None,
        }
        .or_else(|| found.first().cloned());
        let data_dir = data_override
            .cloned()
            .or_else(|| (!cfg.data_dir.is_empty()).then(|| PathBuf::from(&cfg.data_dir)))
            .or(auto);
        let stray_mods = data_dir.as_ref().and_then(|current| {
            let have = pak_names(current);
            found.iter().filter(|d| *d != current).find_map(|d| {
                let missing = pak_names(d).into_iter().filter(|n| !have.contains(n)).count();
                (missing > 0).then(|| (d.clone(), missing))
            })
        });
        Locations { game_dir, data_dir, stray_mods }
    }

    pub fn mods_dir(&self) -> Option<PathBuf> {
        self.data_dir.as_ref().map(|d| d.join("Mods"))
    }

    pub fn modsettings(&self) -> Option<PathBuf> {
        self.data_dir.as_ref().map(|d| d.join("PlayerProfiles/Public/modsettings.lsx"))
    }

    /// Script Extender is installed as `DWrite.dll` next to the game's executable.
    pub fn script_extender_installed(&self) -> Option<bool> {
        self.game_dir.as_ref().map(|g| g.join("bin/DWrite.dll").is_file())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    #[cfg(unix)]
    fn private_file_is_never_readable_by_others() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join("lantern-private");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        // An older file that others could read is replaced by a private one.
        std::fs::write(&path, b"old").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        super::write_private(&path, b"{\"data_dir\":\"secret\"}").unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert!(std::fs::read_to_string(&path).unwrap().contains("secret"));
        assert!(!dir.join("config.json.tmp").exists());
    }

    #[test]
    fn proton_folder_follows_game_library() {
        let lib = std::env::temp_dir().join("lantern-steamlib/steamapps");
        let game = lib.join("common/Baldurs Gate 3");
        std::fs::create_dir_all(&game).unwrap();
        let user = lib.join("compatdata").join(super::STEAM_APP_ID).join("pfx/drive_c/users/steamuser");
        std::fs::create_dir_all(&user).unwrap();
        let d = super::proton_data_dir_for(&game).unwrap();
        assert_eq!(d, user.join(super::DATA_SUFFIX));
        assert!(super::in_prefix(&d));
    }

    #[test]
    fn finds_native_linux_data_folder() {
        let base = std::env::temp_dir().join("lantern-xdg-data");
        let d = base.join(super::NATIVE_DATA_SUFFIX);
        std::fs::create_dir_all(d.join("PlayerProfiles/Public")).unwrap();
        // SAFETY: only this test reads XDG_DATA_HOME.
        unsafe { std::env::set_var("XDG_DATA_HOME", &base) };
        assert!(super::detect_data_dirs().contains(&d));
    }

    #[test]
    fn old_update_check_setting_still_applies() {
        let old: super::Config = serde_json::from_str(r#"{"skip_app_update_check": true}"#).unwrap();
        assert!(old.skip_update_checks);
        let text = serde_json::to_string(&old).unwrap();
        assert!(text.contains("\"skip_update_checks\":true"));
        assert!(!serde_json::from_str::<super::Config>("{}").unwrap().skip_update_checks);
    }
}
