//! Script Extender: find the latest official release, and install its `DWrite.dll` loader
//! into the game's `bin` folder. The loader updates the extender itself when the game starts.

use crate::paths::config_dir;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

const LATEST_RELEASE_API: &str = "https://api.github.com/repos/Norbyte/bg3se/releases/latest";
const USER_AGENT: &str = concat!("MoonLantern/", env!("CARGO_PKG_VERSION"));
const DLL: &str = "DWrite.dll";
const MAX_DOWNLOAD: u64 = 64 * 1024 * 1024;

pub const RELEASES_PAGE: &str = "https://github.com/Norbyte/bg3se/releases";
/// Loads the extender under Proton, and skips Larian's launcher, whose file check reports the
/// extender's DWrite.dll as a "data mismatch".
pub const LAUNCH_OPTION: &str = "WINEDLLOVERRIDES=\"DWrite=n,b\" %command% --skip-launcher";

#[derive(Clone, Debug)]
pub struct Release {
    pub tag: String,
    asset_url: String,
    /// The download's SHA-256 (lowercase hex), as GitHub lists it for the release file.
    sha256: String,
}

/// What Lantern last installed, so it can tell when an update is out.
#[derive(Serialize, Deserialize, Default)]
pub struct InstallRecord {
    pub tag: String,
}

#[derive(Clone, Copy, PartialEq)]
pub enum GameBuild {
    /// The Windows version run through Proton: the extender works here.
    Windows,
    /// The native Linux version: the extender (a Windows DLL) is not loaded.
    NativeLinux,
    Unknown,
}

pub fn game_build(game_dir: &Path) -> GameBuild {
    let bin = game_dir.join("bin");
    if bin.join("bg3.exe").is_file() || bin.join("bg3_dx11.exe").is_file() {
        GameBuild::Windows
    } else if bin.join("bg3").is_file() {
        GameBuild::NativeLinux
    } else {
        GameBuild::Unknown
    }
}

pub fn dll_path(game_dir: &Path) -> PathBuf {
    game_dir.join("bin").join(DLL)
}

fn record_path() -> PathBuf {
    config_dir().join("script-extender.json")
}

pub fn installed_record() -> Option<InstallRecord> {
    std::fs::read_to_string(record_path()).ok().and_then(|t| serde_json::from_str(&t).ok())
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
    /// `sha256:<hex>`, filled in by GitHub for files uploaded since mid-2025.
    #[serde(default)]
    digest: Option<String>,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(120)))
        .build()
        .into()
}

/// Ask the official release page for the newest version.
pub fn latest() -> Result<Release, String> {
    let text = agent()
        .get(LATEST_RELEASE_API)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("couldn't reach the release page: {e}"))?
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("couldn't read the release page: {e}"))?;
    let api: ApiRelease = serde_json::from_str(&text).map_err(|e| format!("unexpected release info: {e}"))?;
    pick_release(api)
}

fn pick_release(api: ApiRelease) -> Result<Release, String> {
    let zips: Vec<&ApiAsset> = api.assets.iter().filter(|a| a.name.to_lowercase().ends_with(".zip")).collect();
    let asset = zips
        .iter()
        .find(|a| a.name.to_lowercase().contains("updater"))
        .or(zips.first())
        .ok_or("the newest release has no download file")?;
    // Only ever download from the project's own GitHub releases.
    if !asset.browser_download_url.starts_with("https://github.com/Norbyte/bg3se/releases/download/") {
        return Err("the download link points somewhere unexpected, so it was not used".into());
    }
    // Without a fingerprint a broken or swapped download can't be spotted, so don't install it.
    let sha256 = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("the release doesn't list a SHA-256 fingerprint for its download, so it can't be checked and was not used")?
        .to_ascii_lowercase();
    Ok(Release { tag: api.tag_name, asset_url: asset.browser_download_url.clone(), sha256 })
}

/// Refuse a download whose SHA-256 differs from the one the release lists.
fn check_sha256(bytes: &[u8], expected: &str) -> Result<(), String> {
    let actual: String = Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
    if actual != expected {
        return Err("the download doesn't match the release's SHA-256 fingerprint (it may be broken or altered), so nothing was installed".into());
    }
    Ok(())
}

/// Pull `DWrite.dll` out of the release zip.
fn dll_from_zip(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| format!("download is not a zip: {e}"))?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().map_err(|e| e.to_string())?.to_string();
        if Path::new(&name).file_name().is_some_and(|n| n.eq_ignore_ascii_case(DLL)) {
            let mut out = Vec::new();
            entry.by_ref().take(MAX_DOWNLOAD).read_to_end(&mut out).map_err(|e| e.to_string())?;
            if !out.starts_with(b"MZ") {
                return Err("DWrite.dll in the download isn't a Windows program file".into());
            }
            return Ok(out);
        }
    }
    Err("the download doesn't contain DWrite.dll".into())
}

/// Write the loader into `bin/`, replacing an older one only once the new one is fully written.
fn place_dll(game_dir: &Path, dll: &[u8], tag: &str, record: &Path) -> Result<(), String> {
    let bin = game_dir.join("bin");
    if !bin.is_dir() {
        return Err(format!("the game's bin folder wasn't found in {}", game_dir.display()));
    }
    let tmp = bin.join("DWrite.dll.lantern-tmp");
    std::fs::write(&tmp, dll).map_err(|e| format!("couldn't write to the game's bin folder: {e}"))?;
    std::fs::rename(&tmp, dll_path(game_dir)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("couldn't put DWrite.dll in place: {e}")
    })?;
    if let Some(dir) = record.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let rec = serde_json::to_string_pretty(&InstallRecord { tag: tag.to_string() }).map_err(|e| e.to_string())?;
    std::fs::write(record, rec).map_err(|e| e.to_string())
}

/// Download the given release and install it. Returns the installed version.
pub fn install(game_dir: &Path, rel: &Release) -> Result<String, String> {
    let bytes = agent()
        .get(&rel.asset_url)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|e| format!("download failed: {e}"))?
        .body_mut()
        .with_config()
        .limit(MAX_DOWNLOAD)
        .read_to_vec()
        .map_err(|e| format!("download failed: {e}"))?;
    check_sha256(&bytes, &rel.sha256)?;
    place_dll(game_dir, &dll_from_zip(&bytes)?, &rel.tag, &record_path())?;
    Ok(rel.tag.clone())
}

/// Remove the loader (to the desktop trash when possible). It can be downloaded again any time,
/// so it's deleted when the trash isn't available.
pub fn uninstall(game_dir: &Path) -> Result<(), String> {
    let dll = dll_path(game_dir);
    crate::mods::move_to_trash(&dll).or_else(|_| std::fs::remove_file(&dll).map_err(|e| e.to_string()))?;
    let _ = std::fs::remove_file(record_path());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zip_with(name: &str, data: &[u8]) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        let mut z = zip::ZipWriter::new(&mut buf);
        z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut z, data).unwrap();
        z.finish().unwrap();
        buf.into_inner()
    }

    const OFFICIAL: &str = "https://github.com/Norbyte/bg3se/releases/download/v33/BG3SE-Updater-1.zip";
    const HASH: &str = "EDC6CF20D5EE4E2529390251FA5783CFD0F1F378650ECCED3D5D7F39E6B47C8F";

    fn api(url: &str, digest: Option<&str>) -> ApiRelease {
        ApiRelease {
            tag_name: "v33".into(),
            assets: vec![
                ApiAsset { name: "notes.txt".into(), browser_download_url: "https://github.com/Norbyte/bg3se/releases/download/v33/notes.txt".into(), digest: None },
                ApiAsset { name: "BG3SE-Updater-1.zip".into(), browser_download_url: url.into(), digest: digest.map(String::from) },
            ],
        }
    }

    #[test]
    fn picks_updater_zip_from_official_releases_only() {
        let r = pick_release(api(OFFICIAL, Some(&format!("sha256:{HASH}")))).unwrap();
        assert_eq!(r.tag, "v33");
        assert!(r.asset_url.ends_with("BG3SE-Updater-1.zip"));
        assert_eq!(r.sha256, HASH.to_ascii_lowercase());
        assert!(pick_release(api("https://example.com/evil.zip", Some(&format!("sha256:{HASH}")))).is_err());
    }

    #[test]
    fn refuses_release_without_usable_fingerprint() {
        assert!(pick_release(api(OFFICIAL, None)).is_err());
        assert!(pick_release(api(OFFICIAL, Some("sha512:abcd"))).is_err());
        assert!(pick_release(api(OFFICIAL, Some("sha256:1234"))).is_err());
        assert!(pick_release(api(OFFICIAL, Some(&format!("sha256:{}", "z".repeat(64))))).is_err());
    }

    #[test]
    fn checks_download_fingerprint() {
        let zip = zip_with("DWrite.dll", b"MZfake");
        let good: String = Sha256::digest(&zip).iter().map(|b| format!("{b:02x}")).collect();
        assert!(check_sha256(&zip, &good).is_ok());
        let mut tampered = zip.clone();
        *tampered.last_mut().unwrap() ^= 1;
        assert!(check_sha256(&tampered, &good).is_err());
    }

    #[test]
    fn installs_dll_from_zip() {
        let game = std::env::temp_dir().join("lantern-se-game");
        let _ = std::fs::remove_dir_all(&game);
        std::fs::create_dir_all(game.join("bin")).unwrap();
        std::fs::write(game.join("bin/bg3.exe"), b"MZ").unwrap();
        assert!(game_build(&game) == GameBuild::Windows);
        assert!(dll_from_zip(&zip_with("readme.txt", b"x")).is_err());
        assert!(dll_from_zip(&zip_with("DWrite.dll", b"not a dll")).is_err());
        let dll = dll_from_zip(&zip_with("DWrite.dll", b"MZfake")).unwrap();
        let record = game.join("config/script-extender.json");
        place_dll(&game, &dll, "v33", &record).unwrap();
        assert_eq!(std::fs::read(dll_path(&game)).unwrap(), b"MZfake");
        assert!(std::fs::read_to_string(&record).unwrap().contains("v33"));
    }

    #[test]
    fn spots_native_build() {
        let game = std::env::temp_dir().join("lantern-se-native");
        std::fs::create_dir_all(game.join("bin")).unwrap();
        std::fs::write(game.join("bin/bg3"), b"\x7fELF").unwrap();
        assert!(game_build(&game) == GameBuild::NativeLinux);
    }

    /// Hits the network: `cargo test real_download -- --ignored`.
    #[test]
    #[ignore]
    fn real_download() {
        let game = std::env::temp_dir().join("lantern-se-real");
        let _ = std::fs::remove_dir_all(&game);
        std::fs::create_dir_all(game.join("bin")).unwrap();
        let rel = latest().unwrap();
        let bytes = agent().get(&rel.asset_url).header("User-Agent", USER_AGENT).call().unwrap()
            .body_mut().with_config().limit(MAX_DOWNLOAD).read_to_vec().unwrap();
        check_sha256(&bytes, &rel.sha256).unwrap();
        let dll = dll_from_zip(&bytes).unwrap();
        place_dll(&game, &dll, &rel.tag, &game.join("record.json")).unwrap();
        println!("installed {} ({} bytes)", rel.tag, std::fs::metadata(dll_path(&game)).unwrap().len());
    }
}
