//! Updates for MoonLantern itself, from the project's GitHub releases.
//!
//! A release has two files: `moonlantern-<version>-linux-x86_64.tar.gz` and its fingerprint
//! `….tar.gz.sha256` (both made by `packaging/make-release.sh`). The download is only used
//! when it matches the fingerprint, and the new program replaces the running one in one step.

use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
const REPO: &str = env!("CARGO_PKG_REPOSITORY");
const MAX_DOWNLOAD: u64 = 200 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct AppRelease {
    pub version: String,
    /// The release's page, with what's new.
    pub page: String,
    tarball: String,
    checksum: String,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(300))).build().into()
}

fn user_agent() -> String {
    format!("MoonLantern/{CURRENT}")
}

/// "v1.2.10" → [1, 2, 10]; anything after a '-' (like "-beta") is ignored.
fn parse_version(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches(['v', 'V']).split('-').next().unwrap_or("").split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

pub fn is_newer(remote: &str, current: &str) -> bool {
    let (mut r, mut c) = (parse_version(remote), parse_version(current));
    let n = r.len().max(c.len());
    r.resize(n, 0);
    c.resize(n, 0);
    r > c
}

fn pick(api: ApiRelease) -> Result<Option<AppRelease>, String> {
    if api.draft || api.prerelease || !is_newer(&api.tag_name, CURRENT) {
        return Ok(None);
    }
    let prefix = format!("{REPO}/releases/download/");
    let find = |suffix: &str| {
        api.assets
            .iter()
            .find(|a| a.name.starts_with("moonlantern-") && a.name.ends_with(suffix) && a.browser_download_url.starts_with(&prefix))
            .map(|a| a.browser_download_url.clone())
    };
    match (find("-linux-x86_64.tar.gz"), find("-linux-x86_64.tar.gz.sha256")) {
        (Some(tarball), Some(checksum)) => Ok(Some(AppRelease {
            version: api.tag_name.trim_start_matches(['v', 'V']).to_string(),
            // Only ever open this project's own release pages in the browser.
            page: if api.html_url.starts_with(&format!("{REPO}/releases/")) { api.html_url } else { format!("{REPO}/releases") },
            tarball,
            checksum,
        })),
        _ => Err(format!("version {} is out, but its download files are missing; get it from the releases page", api.tag_name)),
    }
}

/// The newest release, if it's newer than this program. No releases yet counts as "up to date".
pub fn check() -> Result<Option<AppRelease>, String> {
    let api_url = REPO.replacen("https://github.com/", "https://api.github.com/repos/", 1) + "/releases/latest";
    let text = match agent()
        .get(&api_url)
        .header("User-Agent", &user_agent())
        .header("Accept", "application/vnd.github+json")
        .call()
    {
        Ok(mut r) => r.body_mut().read_to_string().map_err(|e| format!("couldn't read the release info: {e}"))?,
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(e) => return Err(format!("couldn't reach GitHub: {e}")),
    };
    pick(serde_json::from_str(&text).map_err(|e| format!("unexpected release info: {e}"))?)
}

fn download(url: &str) -> Result<Vec<u8>, String> {
    agent()
        .get(url)
        .header("User-Agent", &user_agent())
        .call()
        .map_err(|e| format!("download failed: {e}"))?
        .body_mut()
        .with_config()
        .limit(MAX_DOWNLOAD)
        .read_to_vec()
        .map_err(|e| format!("download failed: {e}"))
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Check the download against its fingerprint file ("<hex>  <name>" or just "<hex>").
fn verify(tarball: &[u8], checksum_file: &str) -> Result<(), String> {
    let expected = checksum_file.split_whitespace().next().unwrap_or("").to_lowercase();
    if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("the release's fingerprint file is unreadable".into());
    }
    if sha256_hex(tarball) != expected {
        return Err("the download doesn't match its fingerprint, so it wasn't used".into());
    }
    Ok(())
}

/// The `moonlantern` program inside the release download.
fn program_from_tarball(tarball: &[u8]) -> Result<Vec<u8>, String> {
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(tarball));
    for entry in archive.entries().map_err(|e| format!("the download is damaged: {e}"))? {
        let mut entry = entry.map_err(|e| format!("the download is damaged: {e}"))?;
        let path = entry.path().map_err(|e| e.to_string())?.into_owned();
        if entry.header().entry_type().is_file() && path.file_name().is_some_and(|n| n == "moonlantern") && path.components().count() <= 2 {
            let mut out = Vec::new();
            entry.by_ref().take(MAX_DOWNLOAD).read_to_end(&mut out).map_err(|e| e.to_string())?;
            if !out.starts_with(b"\x7fELF") {
                return Err("the download doesn't contain a Linux program".into());
            }
            return Ok(out);
        }
    }
    Err("the download doesn't contain the MoonLantern program".into())
}

/// Put `program` in place of the file at `exe`: written next to it first, then swapped in
/// one step (the running program keeps working until it restarts).
fn replace_program(exe: &Path, program: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let tmp = exe.with_file_name(".moonlantern-update.tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o755);
    }
    let result = opts
        .open(&tmp)
        .and_then(|mut f| f.write_all(program).and_then(|()| f.sync_all()))
        .and_then(|()| std::fs::rename(&tmp, exe));
    if let Err(e) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(if e.kind() == std::io::ErrorKind::PermissionDenied {
            "MoonLantern isn't allowed to replace its own program file here; download the new version from the releases page".into()
        } else {
            format!("couldn't replace the program: {e}")
        });
    }
    Ok(())
}

/// Download, verify and install a release. Returns the program path to restart.
pub fn install(rel: &AppRelease) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let checksum = String::from_utf8_lossy(&download(&rel.checksum)?).to_string();
    let tarball = download(&rel.tarball)?;
    verify(&tarball, &checksum)?;
    replace_program(&exe, &program_from_tarball(&tarball)?)?;
    Ok(exe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("0.1.10", "0.1.9"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.0-beta", "0.1.0"));
        assert!(!is_newer("0.0.9", "0.1.0"));
    }

    fn release(tag: &str, prefix: &str) -> ApiRelease {
        let file = format!("moonlantern-{}-linux-x86_64.tar.gz", tag.trim_start_matches('v'));
        ApiRelease {
            tag_name: tag.into(),
            html_url: "page".into(),
            draft: false,
            prerelease: false,
            assets: vec![
                ApiAsset { name: file.clone(), browser_download_url: format!("{prefix}{tag}/{file}") },
                ApiAsset { name: format!("{file}.sha256"), browser_download_url: format!("{prefix}{tag}/{file}.sha256") },
            ],
        }
    }

    #[test]
    fn only_newer_releases_from_this_project() {
        let ours = format!("{REPO}/releases/download/");
        assert!(pick(release("v99.0.0", &ours)).unwrap().is_some());
        assert!(pick(release(&format!("v{CURRENT}"), &ours)).unwrap().is_none());
        assert!(pick(release("v99.0.0", "https://example.com/")).is_err(), "downloads from elsewhere are refused");
        let mut own = release("v99.0.0", &ours);
        own.html_url = format!("{REPO}/releases/tag/v99.0.0");
        assert_eq!(pick(own).unwrap().unwrap().page, format!("{REPO}/releases/tag/v99.0.0"));
        let mut other = release("v99.0.0", &ours);
        other.html_url = "https://example.com/notes".into();
        assert_eq!(pick(other).unwrap().unwrap().page, format!("{REPO}/releases"), "pages elsewhere aren't opened");
    }

    #[test]
    fn checks_fingerprint_and_unpacks_program() {
        let mut tarball = Vec::new();
        {
            let gz = flate2::write::GzEncoder::new(&mut tarball, flate2::Compression::fast());
            let mut b = tar::Builder::new(gz);
            let prog = b"\x7fELF fake program";
            let mut h = tar::Header::new_gnu();
            h.set_size(prog.len() as u64);
            h.set_mode(0o755);
            h.set_cksum();
            b.append_data(&mut h, "moonlantern-9.0.0-linux-x86_64/moonlantern", &prog[..]).unwrap();
            b.into_inner().unwrap().finish().unwrap();
        }
        let sum = format!("{}  moonlantern-9.0.0-linux-x86_64.tar.gz\n", sha256_hex(&tarball));
        verify(&tarball, &sum).unwrap();
        assert!(verify(&tarball, &"0".repeat(64)).is_err());
        assert_eq!(program_from_tarball(&tarball).unwrap(), b"\x7fELF fake program");

        let dir = std::env::temp_dir().join("lantern-selfupdate");
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("moonlantern");
        std::fs::write(&exe, b"old").unwrap();
        replace_program(&exe, b"\x7fELF new").unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"\x7fELF new");
        assert!(!dir.join(".moonlantern-update.tmp").exists());
    }
}

