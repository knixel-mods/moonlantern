//! Multiplayer packs: one `.zip` holding a load order with the exact version (size + SHA-256) of
//! every package the game loads, and optionally the `.pak` files themselves. Co-op players import
//! it to get the same mods, versions and order as the person who made it.
//!
//! Works both ways with BG3 Mod Manager (Windows): a pack also holds `<name>.json` in the format
//! its "Import Order & Mods from Archive" reads (it picks up every `.pak` and order `.json` in a
//! zip), and its own exported zips (`<order>.json` + `.pak` files) can be imported here.
//!
//! The pack is untrusted input: only the manifest's plain `.pak` names are ever written, every
//! file is checked against its SHA-256 before anything is put in place, and unpacking shares the
//! 8 GB limit of normal mod archives.

use crate::lsx::ModRef;
use crate::mods::{self, Library, Staging};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// Not `.json`: BG3 Mod Manager reads every `.json` in a zip as a load order.
pub const MANIFEST: &str = "moonlantern-pack.manifest";
pub const EXTENSION: &str = ".moonlantern-pack.zip";
/// A readable list of the pack's mods, for people (e.g. friends on Windows). Nothing reads it back.
pub const MOD_LIST: &str = "Mod list.txt";
/// `made_with` of a zip exported by BG3 Mod Manager.
const BG3MM: &str = "BG3 Mod Manager";
const FORMAT: u32 = 1;
const MAX_MANIFEST: u64 = 1024 * 1024;

/// One package file, as it is on the disk of the person who made the pack.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PackFile {
    pub file: String,
    pub size: u64,
    pub sha256: String,
}

/// An active mod: its place in the load order plus the package it comes from (unknown for
/// BG3 Mod Manager zips, whose order only names the mod).
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PackMod {
    #[serde(flatten)]
    pub module: ModRef,
    #[serde(flatten)]
    pub package: Option<PackFile>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Manifest {
    pub format: u32,
    /// e.g. "MoonLantern 0.3.0" or "BG3 Mod Manager".
    pub made_with: String,
    pub name: String,
    /// Whether the `.pak` files are in the pack, or only their names and fingerprints.
    pub includes_files: bool,
    pub needs_script_extender: bool,
    /// Active mods, in load order.
    pub mods: Vec<PackMod>,
    /// Other packages: always-loaded ones in MoonLantern packs, every package in BG3 Mod Manager zips.
    pub files: Vec<PackFile>,
}

impl Manifest {
    /// Every package in the pack with the name to show for it.
    pub fn packages(&self) -> impl Iterator<Item = (&str, Option<&str>, &PackFile)> {
        let mods = self.mods.iter().filter_map(|m| Some((m.module.name.as_str(), Some(m.module.uuid.as_str()), m.package.as_ref()?)));
        mods.chain(self.files.iter().map(|o| (o.file.as_str(), None, o)))
    }

    /// Exported by BG3 Mod Manager, which leaves out always-loaded packages (overrides).
    pub fn from_bg3mm(&self) -> bool {
        self.made_with == BG3MM
    }

    pub fn order(&self) -> Vec<ModRef> {
        self.mods.iter().map(|m| m.module.clone()).collect()
    }
}

/// Counts bytes and computes the SHA-256 of everything written through it.
struct Hashing<W> {
    inner: W,
    hasher: Sha256,
}

impl<W: Write> Hashing<W> {
    fn new(inner: W) -> Self {
        Hashing { inner, hasher: Sha256::new() }
    }
    fn hex(self) -> String {
        self.hasher.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }
}

impl<W: Write> Write for Hashing<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hasher.update(&buf[..n]);
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

fn hash_file(path: &Path) -> Result<(u64, String), String> {
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut h = Hashing::new(std::io::sink());
    let size = std::io::copy(&mut f, &mut h).map_err(|e| e.to_string())?;
    Ok((size, h.hex()))
}

/// A pack file name for this profile name: no folders, no leading dot.
pub fn file_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c == '/' || c == '\\' || c.is_control() { '-' } else { c }).collect();
    let clean = clean.trim().trim_start_matches('.');
    format!("{}{EXTENSION}", if clean.is_empty() { "mods" } else { clean })
}

/// Write the game's current mods (the active order plus always-loaded packages) as a pack.
/// `progress(index, total, name)` is called as each package starts.
pub fn export(lib: &Library, name: &str, include_files: bool, path: &Path, mut progress: impl FnMut(usize, usize, &str)) -> Result<(), String> {
    let mut sources = Vec::new();
    for a in &lib.active {
        let m = lib.find_installed(&a.uuid).ok_or_else(|| format!("“{}” is in the order but isn't installed, so it can't be packed. Install or turn it off first.", a.name))?;
        // The installed package's details are the most current (as when saving to the game).
        let module = m.meta.as_ref().map(|x| x.module.clone()).unwrap_or_else(|| a.clone());
        sources.push((Some(module), m));
    }
    for i in lib.overrides() {
        sources.push((None, &lib.installed[i]));
    }
    let needs_script_extender = sources.iter().any(|(_, m)| m.needs_script_extender);

    let part = PathBuf::from(format!("{}.part", path.display()));
    let result = (|| {
        let out = std::fs::File::create(&part).map_err(|e| format!("Can't create the pack: {e}"))?;
        let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(out));
        let mut manifest = Manifest {
            format: FORMAT,
            made_with: format!("MoonLantern {}", env!("CARGO_PKG_VERSION")),
            name: name.into(),
            includes_files: include_files,
            needs_script_extender,
            mods: Vec::new(),
            files: Vec::new(),
        };
        let total = sources.len();
        for (i, (module, m)) in sources.iter().enumerate() {
            progress(i, total, m.display_name());
            let mut src = std::fs::File::open(&m.file).map_err(|e| format!("{}: {e}", m.file_name))?;
            let (size, sha256) = if include_files {
                // .pak files are compressed already: store them as they are.
                let opts = zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored)
                    .large_file(m.size >= u32::MAX as u64);
                zip.start_file(format!("Mods/{}", m.file_name), opts).map_err(|e| e.to_string())?;
                let mut h = Hashing::new(&mut zip);
                let size = std::io::copy(&mut src, &mut h).map_err(|e| format!("{}: {e}", m.file_name))?;
                (size, h.hex())
            } else {
                let mut h = Hashing::new(std::io::sink());
                let size = std::io::copy(&mut src, &mut h).map_err(|e| format!("{}: {e}", m.file_name))?;
                (size, h.hex())
            };
            let package = PackFile { file: m.file_name.clone(), size, sha256 };
            match module {
                Some(module) => manifest.mods.push(PackMod { module: module.clone(), package: Some(package) }),
                None => manifest.files.push(package),
            }
        }
        zip.start_file(MANIFEST, zip::write::SimpleFileOptions::default()).map_err(|e| e.to_string())?;
        let text = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
        zip.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        zip.start_file(MOD_LIST, zip::write::SimpleFileOptions::default()).map_err(|e| e.to_string())?;
        let authors: Vec<&str> = sources.iter().filter(|(module, _)| module.is_some()).map(|(_, m)| m.meta.as_ref().map_or("", |x| x.author.as_str())).collect();
        zip.write_all(mod_list(&manifest, &authors).as_bytes()).map_err(|e| e.to_string())?;
        // The load order for BG3 Mod Manager users (it names the order after the file).
        let order_file = format!("{}.json", file_name(name).trim_end_matches(EXTENSION));
        zip.start_file(order_file, zip::write::SimpleFileOptions::default()).map_err(|e| e.to_string())?;
        zip.write_all(mods::order_json(name, &manifest.order()).as_bytes()).map_err(|e| e.to_string())?;
        zip.finish().map_err(|e| e.to_string())?.flush().map_err(|e| e.to_string())?;
        std::fs::rename(&part, path).map_err(|e| format!("Can't save the pack: {e}"))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

/// The pack's contents as text a person can follow: mods in load order with version, author,
/// file and size. `authors` lines up with `manifest.mods`.
fn mod_list(manifest: &Manifest, authors: &[&str]) -> String {
    let mut t = format!(
        "{}: {} mod(s), load order from top to bottom\nMade with {}.\n",
        manifest.name,
        manifest.mods.len(),
        manifest.made_with
    );
    t += if manifest.includes_files {
        "The mod files are in this pack (Mods folder).\n"
    } else {
        "The mod files are NOT in this pack: download each mod below yourself, in the version shown.\n"
    };
    if manifest.needs_script_extender {
        t += "Needs the Script Extender.\n";
    }
    t += "\n";
    for (i, m) in manifest.mods.iter().enumerate() {
        let version = crate::lsx::version_string(&m.module.version64);
        t += &format!("{:>3}. {}", i + 1, m.module.name);
        if !version.is_empty() {
            t += &format!(" - version {version}");
        }
        match authors.get(i) {
            Some(a) if !a.is_empty() => t += &format!(" - by {a}\n"),
            _ => t += "\n",
        }
        if let Some(p) = &m.package {
            t += &format!("     File: {} ({})\n", p.file, mods::human_size(p.size));
        }
    }
    if !manifest.files.is_empty() {
        t += "\nAlways loaded (not part of the order, but needed too):\n";
        for f in &manifest.files {
            t += &format!("     File: {} ({})\n", f.file, mods::human_size(f.size));
        }
    }
    t += "\nHow to import:\n";
    t += "  BG3 Mod Manager (Windows): File > Import Order & Mods from Archive, then pick this zip.\n";
    t += "  MoonLantern (Linux): Multiplayer > Import pack..., or drop this zip on the window. It also checks every version.\n";
    t
}

type Zip = zip::ZipArchive<std::fs::File>;

fn open_zip(path: &Path) -> Result<Zip, String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    zip::ZipArchive::new(f).map_err(|e| format!("not a readable .zip file: {e}"))
}

/// A small text entry (a manifest or an order file), or `None` if it's too large or unreadable.
fn read_text(zip: &mut Zip, index: usize) -> Option<String> {
    let entry = zip.by_index(index).ok()?;
    if entry.size() > MAX_MANIFEST {
        return None;
    }
    let mut text = String::new();
    entry.take(MAX_MANIFEST).read_to_string(&mut text).ok()?;
    Some(text)
}

/// The first load order `.json` in a zip (as BG3 Mod Manager exports them): its name and mods.
fn find_order(zip: &mut Zip) -> Option<(String, Vec<ModRef>)> {
    let jsons: Vec<(usize, String)> = (0..zip.len())
        .filter_map(|i| Some((i, zip.name_for_index(i)?.ok()?.to_string())))
        .filter(|(_, n)| n.to_lowercase().ends_with(".json"))
        .collect();
    jsons.into_iter().find_map(|(i, n)| {
        let order = mods::parse_order_json(&read_text(zip, i)?).ok()?;
        let stem = n.rsplit(['/', '\\']).next().unwrap_or(&n);
        Some((stem[..stem.len() - 5].to_string(), order))
    })
}

/// Every `.pak` in a zip by its bare file name (lowercase), first one wins, wherever it sits.
fn pak_entries(zip: &Zip) -> std::collections::HashMap<String, (usize, String)> {
    let mut map = std::collections::HashMap::new();
    for i in 0..zip.len() {
        if let Some(name) = zip.name_for_index(i).and_then(|n| mods::pak_file_name(&n.ok()?)) {
            map.entry(name.to_lowercase()).or_insert((i, name));
        }
    }
    map
}

/// Whether this file is a multiplayer pack: a `.zip` with a MoonLantern manifest, or with a
/// BG3 Mod Manager load order inside.
pub fn is_pack(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"))
        && open_zip(path).is_ok_and(|mut z| z.index_for_name(MANIFEST).is_some() || find_order(&mut z).is_some())
}

fn valid_file(f: &PackFile) -> bool {
    mods::pak_file_name(&f.file).as_deref() == Some(f.file.as_str())
        && f.sha256.len() == 64
        && f.sha256.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Read and check a pack's manifest (nothing is unpacked). A BG3 Mod Manager zip has no
/// fingerprints, so its `.pak` files are read through once to make them (`progress` per file).
pub fn read_manifest(path: &Path, progress: impl FnMut(usize, usize, &str)) -> Result<Manifest, String> {
    let mut zip = open_zip(path)?;
    let mut m = match zip.index_for_name(MANIFEST) {
        Some(i) => {
            let text = read_text(&mut zip, i).ok_or("the pack's mod list is too large or unreadable")?;
            serde_json::from_str::<Manifest>(&text).map_err(|e| format!("the pack's mod list is damaged: {e}"))?
        }
        None => bg3mm_manifest(&mut zip, progress)?,
    };
    if m.format > FORMAT {
        return Err(format!("this pack was made with a newer MoonLantern ({}). Update MoonLantern first.", m.made_with));
    }
    let mut seen = std::collections::HashSet::new();
    for (_, _, f) in m.packages() {
        if !valid_file(f) {
            return Err(format!("the pack lists an invalid file name or fingerprint: {:?}", f.file));
        }
        if !seen.insert(f.file.to_lowercase()) {
            return Err(format!("the pack lists {} twice", f.file));
        }
    }
    if m.mods.iter().any(|x| x.module.uuid.trim().is_empty()) {
        return Err("the pack lists a mod without an ID".into());
    }
    for f in m.mods.iter_mut().filter_map(|x| x.package.as_mut()).chain(m.files.iter_mut()) {
        f.sha256.make_ascii_lowercase();
    }
    m.name = m.name.trim().to_string();
    Ok(m)
}

/// A manifest for a zip exported by BG3 Mod Manager: its order, and every `.pak` in it.
fn bg3mm_manifest(zip: &mut Zip, mut progress: impl FnMut(usize, usize, &str)) -> Result<Manifest, String> {
    let (name, order) = find_order(zip).ok_or("this isn't a multiplayer pack: it has no MoonLantern or BG3 Mod Manager load order inside")?;
    let mut paks: Vec<(usize, String)> = pak_entries(zip).into_values().collect();
    paks.sort();
    let mut files = Vec::new();
    let mut left = mods::MAX_UNPACKED;
    for (n, (i, file)) in paks.iter().enumerate() {
        progress(n, paks.len(), file);
        let mut entry = zip.by_index(*i).map_err(|e| e.to_string())?;
        let mut h = Hashing::new(std::io::sink());
        let size = std::io::copy(&mut (&mut entry).take(left + 1), &mut h).map_err(|e| format!("{file}: {e}"))?;
        left = left.checked_sub(size).ok_or("the pack unpacks to more than 8 GB, so it was stopped")?;
        files.push(PackFile { file: file.clone(), size, sha256: h.hex() });
    }
    Ok(Manifest {
        format: FORMAT,
        made_with: BG3MM.into(),
        name,
        includes_files: !files.is_empty(),
        needs_script_extender: false,
        mods: order.into_iter().map(|module| PackMod { module, package: None }).collect(),
        files,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// Already installed, identical.
    Same,
    /// Not installed; comes from the pack.
    New,
    /// Another version is installed (these files); the pack's version replaces it.
    Replace(Vec<PathBuf>),
    /// Not in the pack and not installed: the person has to get it themselves.
    Missing,
    /// Not in the pack, and the installed version differs.
    Different,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub file: String,
    pub status: Status,
}

/// What importing the pack would change, package by package. Hashes installed packages that may
/// be the same, so it can take a moment with big mods. `progress(index, total, name)`.
pub fn plan(m: &Manifest, lib: &Library, mut progress: impl FnMut(usize, usize, &str)) -> Vec<Item> {
    let total = m.packages().count();
    let mut items = Vec::new();
    for (i, (name, uuid, f)) in m.packages().enumerate() {
        progress(i, total, name);
        let candidates: Vec<&mods::InstalledMod> = lib
            .installed
            .iter()
            .filter(|x| x.file_name.eq_ignore_ascii_case(&f.file) || (uuid.is_some() && x.uuid() == uuid))
            .collect();
        let same = candidates.iter().any(|x| x.size == f.size && hash_file(&x.file).is_ok_and(|(_, h)| h == f.sha256));
        let status = match (same, m.includes_files, candidates.is_empty()) {
            (true, _, _) => Status::Same,
            (false, true, true) => Status::New,
            (false, true, false) => Status::Replace(candidates.iter().map(|x| x.file.clone()).collect()),
            (false, false, true) => Status::Missing,
            (false, false, false) => Status::Different,
        };
        items.push(Item { name: name.to_string(), file: f.file.clone(), status });
    }
    items
}

/// Unpack the packages the plan marks New or Replace into the Mods folder. Each is checked
/// against its fingerprint first; if any is missing or differs, nothing is installed. Older
/// versions are moved to the trash. Returns how many packages were installed.
pub fn install(path: &Path, m: &Manifest, items: &[Item], mods_dir: &Path, mut progress: impl FnMut(usize, usize, &str)) -> Result<usize, String> {
    std::fs::create_dir_all(mods_dir).map_err(|e| format!("Can't create the Mods folder: {e}"))?;
    let wanted: Vec<(&Item, &PackFile)> = items
        .iter()
        .zip(m.packages())
        .filter(|(it, _)| matches!(it.status, Status::New | Status::Replace(_)))
        .map(|(it, (_, _, f))| (it, f))
        .collect();
    if wanted.is_empty() {
        return Ok(0);
    }
    let mut zip = open_zip(path)?;
    let entries = pak_entries(&zip);
    let mut staging = Staging::new(mods_dir);
    let unpacked = (|| {
        for (i, (it, f)) in wanted.iter().enumerate() {
            progress(i, wanted.len(), &it.name);
            let index = entries.get(&f.file.to_lowercase()).map(|e| e.0).ok_or_else(|| format!("the pack is incomplete: {} is missing", f.file))?;
            let mut entry = zip.by_index(index).map_err(|e| e.to_string())?;
            let dest = staging.create(f.file.clone()).map_err(|e| e.to_string())?.ok_or("the pack lists a file twice")?;
            let mut h = Hashing::new(dest);
            let size = std::io::copy(&mut entry, &mut h).map_err(|e| format!("{}: {e}", f.file))?;
            if size != f.size || h.hex() != f.sha256 {
                return Err(format!("{} in the pack is damaged or was changed (its fingerprint doesn't match), so nothing was installed", f.file));
            }
        }
        // Everything checked out: move the old versions aside before the new files go in place.
        for (it, _) in &wanted {
            if let Status::Replace(old) = &it.status {
                for p in old {
                    mods::move_to_trash(p).map_err(|e| {
                        format!("Couldn't move the old {} to the trash: {e}. Nothing was installed. Move or delete that file yourself, then import the pack again.", p.display())
                    })?;
                }
            }
        }
        Ok(())
    })();
    staging.finish(unpacked).map(|v| v.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lsx;
    use crate::pak::tests::build_pak;
    use crate::paths::Locations;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("moonlantern-pack-{name}"));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Mods")).unwrap();
        d
    }

    fn module(n: u32, ver: &str) -> ModRef {
        ModRef { uuid: format!("22222222-0000-0000-0000-00000000000{n}"), name: format!("Mod {n}"), folder: format!("Mod{n}"), version64: ver.into(), ..Default::default() }
    }

    fn write_mod(data: &Path, file: &str, m: &ModRef, extra: &[u8]) {
        let meta = lsx::sample_meta(m, "Me", "", &[]);
        let path = format!("Mods/{}/meta.lsx", m.folder);
        std::fs::write(data.join("Mods").join(file), build_pak(&[(&path, meta.as_bytes()), ("x.bin", extra)])).unwrap();
    }

    fn lib(data: &Path, order: &[ModRef]) -> Library {
        let locs = Locations { game_dir: None, data_dir: Some(data.to_path_buf()), stray_mods: None };
        let mut l = Library::scan(&locs);
        l.active = order.to_vec();
        l
    }

    fn statuses(items: &[Item]) -> Vec<Status> {
        items.iter().map(|i| i.status.clone()).collect()
    }

    #[test]
    fn round_trip() {
        let (a, b) = (temp("rt-a"), temp("rt-b"));
        let (m1, m2) = (module(1, "1"), module(2, "1"));
        write_mod(&a, "One.pak", &m1, b"one");
        write_mod(&a, "Two.pak", &m2, b"two");
        std::fs::write(a.join("Mods/Portraits.pak"), build_pak(&[("Public/x.dds", b"img")])).unwrap();
        let pack = a.join(file_name("Co-op/run"));
        assert!(pack.ends_with("Co-op-run.moonlantern-pack.zip"));
        export(&lib(&a, &[m2.clone(), m1.clone()]), "Co-op", true, &pack, |_, _, _| {}).unwrap();
        assert!(is_pack(&pack));

        let man = read_manifest(&pack, |_, _, _| {}).unwrap();
        assert_eq!(man.name, "Co-op");
        // BG3 Mod Manager reads `Co-op.json`: {"Order":[{"UUID","Name"}]}; the manifest isn't a .json.
        let mut z = zip::ZipArchive::new(std::fs::File::open(&pack).unwrap()).unwrap();
        let mut text = String::new();
        z.by_name("Co-op.json").unwrap().read_to_string(&mut text).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["Order"][0]["UUID"], m2.uuid.as_str());
        assert_eq!(v["Order"][1]["Name"], "Mod 1");
        let jsons = (0..z.len()).filter(|&i| z.name_for_index(i).unwrap().unwrap().ends_with(".json")).count();
        assert_eq!(jsons, 1);
        assert_eq!(man.order().iter().map(|m| m.uuid.clone()).collect::<Vec<_>>(), [m2.uuid.clone(), m1.uuid.clone()]);
        assert_eq!(man.files.len(), 1);

        let target = lib(&b, &[]);
        let items = plan(&man, &target, |_, _, _| {});
        assert_eq!(statuses(&items), [Status::New, Status::New, Status::New]);
        assert_eq!(install(&pack, &man, &items, &b.join("Mods"), |_, _, _| {}).unwrap(), 3);
        for f in ["One.pak", "Two.pak", "Portraits.pak"] {
            assert_eq!(std::fs::read(a.join("Mods").join(f)).unwrap(), std::fs::read(b.join("Mods").join(f)).unwrap(), "{f}");
        }
        // Importing again changes nothing.
        let items = plan(&man, &lib(&b, &[]), |_, _, _| {});
        assert_eq!(statuses(&items), [Status::Same, Status::Same, Status::Same]);
    }

    #[test]
    fn list_only_and_versions() {
        let (a, b) = (temp("lo-a"), temp("lo-b"));
        let (m1, m2) = (module(1, "1"), module(2, "1"));
        write_mod(&a, "One.pak", &m1, b"one");
        write_mod(&a, "Two.pak", &m2, b"two");
        let pack = a.join("p.zip");
        export(&lib(&a, &[m1.clone(), m2.clone()]), "P", false, &pack, |_, _, _| {}).unwrap();
        let man = read_manifest(&pack, |_, _, _| {}).unwrap();
        assert!(!man.includes_files);
        let z = zip::ZipArchive::new(std::fs::File::open(&pack).unwrap()).unwrap();
        assert_eq!(z.len(), 3, "only the manifest, the BG3 Mod Manager order and the mod list");
        let mut list = String::new();
        zip::ZipArchive::new(std::fs::File::open(&pack).unwrap()).unwrap().by_name(MOD_LIST).unwrap().read_to_string(&mut list).unwrap();
        assert!(list.contains("NOT in this pack"), "{list}");
        assert!(list.contains("  1. ") && list.contains("  2. ") && list.contains("File: One.pak"), "{list}");
        assert!(list.find("File: One.pak").unwrap() < list.find("File: Two.pak").unwrap(), "load order kept");

        std::fs::copy(a.join("Mods/One.pak"), b.join("Mods/One.pak")).unwrap();
        write_mod(&b, "Two-older.pak", &module(2, "0"), b"old two");
        let items = plan(&man, &lib(&b, &[]), |_, _, _| {});
        assert_eq!(statuses(&items), [Status::Same, Status::Different]);
        assert_eq!(install(&pack, &man, &items, &b.join("Mods"), |_, _, _| {}).unwrap(), 0);
        std::fs::remove_file(b.join("Mods/Two-older.pak")).unwrap();
        let items = plan(&man, &lib(&b, &[]), |_, _, _| {});
        assert_eq!(statuses(&items), [Status::Same, Status::Missing]);
    }

    #[test]
    fn replaces_other_version() {
        let (a, b) = (temp("rv-a"), temp("rv-b"));
        let m1 = module(1, "2");
        write_mod(&a, "One-v2.pak", &m1, b"new");
        write_mod(&b, "One-v1.pak", &module(1, "1"), b"old");
        let pack = a.join("p.zip");
        export(&lib(&a, &[m1.clone()]), "P", true, &pack, |_, _, _| {}).unwrap();
        let man = read_manifest(&pack, |_, _, _| {}).unwrap();
        let items = plan(&man, &lib(&b, &[]), |_, _, _| {});
        assert_eq!(items[0].status, Status::Replace(vec![b.join("Mods/One-v1.pak")]));
        match install(&pack, &man, &items, &b.join("Mods"), |_, _, _| {}) {
            Ok(_) => {
                assert!(b.join("Mods/One-v2.pak").exists());
                assert!(!b.join("Mods/One-v1.pak").exists());
            }
            // Folders without a trash (like /tmp): the old version is never deleted, and nothing is installed.
            Err(e) => {
                assert!(e.contains("trash"), "{e}");
                assert!(b.join("Mods/One-v1.pak").exists(), "old version kept");
                assert!(!b.join("Mods/One-v2.pak").exists(), "nothing installed");
            }
        }
    }

    /// Rewrite a pack with a changed manifest and/or changed file contents.
    fn forge(path: &Path, man: &Manifest, files: &[(&str, &[u8])]) {
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (n, data) in files {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(data).unwrap();
        }
        z.start_file(MANIFEST, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(serde_json::to_string(man).unwrap().as_bytes()).unwrap();
        z.finish().unwrap();
    }

    #[test]
    fn imports_bg3_mod_manager_zip() {
        let (a, b) = (temp("bg-a"), temp("bg-b"));
        let (m1, m2) = (module(1, "1"), module(2, "1"));
        write_mod(&a, "One.pak", &m1, b"one");
        write_mod(&a, "Two.pak", &m2, b"two");
        // As BG3 Mod Manager exports it: `<order>.json` and the .pak files at the top of the zip.
        let pack = a.join("Honour run-12-03-2026_10-00-00.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&pack).unwrap());
        z.start_file("Honour run.json", zip::write::SimpleFileOptions::default()).unwrap();
        let order = format!(r#"{{"Order":[{{"UUID":"{}","Name":"Mod 2"}},{{"UUID":"{}","Name":"Mod 1"}},{{"UUID":"gone","Name":"Gone"}}]}}"#, m2.uuid, m1.uuid);
        z.write_all(order.as_bytes()).unwrap();
        for f in ["One.pak", "Two.pak"] {
            z.start_file(f, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(&std::fs::read(a.join("Mods").join(f)).unwrap()).unwrap();
        }
        z.finish().unwrap();
        assert!(is_pack(&pack));

        let man = read_manifest(&pack, |_, _, _| {}).unwrap();
        assert_eq!((man.name.as_str(), man.made_with.as_str()), ("Honour run", "BG3 Mod Manager"));
        assert!(man.from_bg3mm());
        assert_eq!(man.order().iter().map(|m| m.uuid.as_str()).collect::<Vec<_>>(), [m2.uuid.as_str(), m1.uuid.as_str(), "gone"]);
        assert_eq!(man.files.len(), 2);
        let items = plan(&man, &lib(&b, &[]), |_, _, _| {});
        assert_eq!(statuses(&items), [Status::New, Status::New]);
        assert_eq!(install(&pack, &man, &items, &b.join("Mods"), |_, _, _| {}).unwrap(), 2);
        assert_eq!(std::fs::read(a.join("Mods/Two.pak")).unwrap(), std::fs::read(b.join("Mods/Two.pak")).unwrap());

        // A plain mod download with a .json that isn't an order is not a pack.
        let plain = a.join("plain.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&plain).unwrap());
        z.start_file("info.json", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(br#"{"Mods":[{"UUID":"x"}]}"#).unwrap();
        z.start_file("One.pak", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b"pak").unwrap();
        z.finish().unwrap();
        assert!(!is_pack(&plain));
    }

    #[test]
    fn tampered_file_installs_nothing() {
        let (a, b) = (temp("tf-a"), temp("tf-b"));
        let (m1, m2) = (module(1, "1"), module(2, "1"));
        write_mod(&a, "One.pak", &m1, b"one");
        write_mod(&a, "Two.pak", &m2, b"two");
        let pack = a.join("p.zip");
        export(&lib(&a, &[m1.clone(), m2.clone()]), "P", true, &pack, |_, _, _| {}).unwrap();
        let man = read_manifest(&pack, |_, _, _| {}).unwrap();
        let one = std::fs::read(a.join("Mods/One.pak")).unwrap();
        forge(&pack, &man, &[("Mods/One.pak", &one), ("Mods/Two.pak", b"evil")]);
        let items = plan(&man, &lib(&b, &[]), |_, _, _| {});
        let err = install(&pack, &man, &items, &b.join("Mods"), |_, _, _| {}).unwrap_err();
        assert!(err.contains("Two.pak"), "{err}");
        let left: Vec<_> = std::fs::read_dir(b.join("Mods")).unwrap().flatten().collect();
        assert!(left.is_empty(), "nothing installed, no part files left: {left:?}");
    }

    #[test]
    fn rejects_unsafe_names() {
        let a = temp("un");
        let base = Manifest { format: 1, made_with: "x".into(), name: "x".into(), includes_files: true, needs_script_extender: false, mods: vec![], files: vec![] };
        let pack = a.join("p.zip");
        for bad in ["../x.pak", "a/b.pak", "a\\b.pak", "x.txt", ".pak"] {
            let mut man = base.clone();
            man.files.push(PackFile { file: bad.into(), size: 1, sha256: "a".repeat(64) });
            forge(&pack, &man, &[]);
            assert!(read_manifest(&pack, |_, _, _| {}).is_err(), "{bad}");
        }
        let mut man = base.clone();
        man.files.push(PackFile { file: "ok.pak".into(), size: 1, sha256: "zz".into() });
        forge(&pack, &man, &[]);
        assert!(read_manifest(&pack, |_, _, _| {}).is_err(), "bad fingerprint");
        let mut man = base.clone();
        man.format = 2;
        forge(&pack, &man, &[]);
        assert!(read_manifest(&pack, |_, _, _| {}).unwrap_err().contains("newer"));
        std::fs::write(&pack, b"not a zip").unwrap();
        assert!(!is_pack(&pack));
    }
}
