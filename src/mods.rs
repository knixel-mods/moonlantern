//! The installed mods and the load order, and every change made to them.

use crate::lsx::{self, ModMeta, ModRef, ModSettings};
use crate::pak::Pak;
use crate::paths::{config_dir, Locations};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

pub struct InstalledMod {
    pub file: PathBuf,
    pub file_name: String,
    pub size: u64,
    /// `None` for packages without a `meta.lsx`: those replace game files and are always loaded.
    pub meta: Option<ModMeta>,
    pub needs_script_extender: bool,
    pub error: Option<String>,
}

impl InstalledMod {
    pub fn uuid(&self) -> Option<&str> {
        self.meta.as_ref().map(|m| m.module.uuid.as_str())
    }
    pub fn display_name(&self) -> &str {
        match &self.meta {
            Some(m) if !m.module.name.is_empty() => &m.module.name,
            _ => &self.file_name,
        }
    }
}

fn read_mod(path: &Path) -> InstalledMod {
    let file_name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let mut m = InstalledMod { file: path.to_path_buf(), file_name, size, meta: None, needs_script_extender: false, error: None };
    let mut pak = match Pak::open(path) {
        Ok(p) => p,
        Err(e) => {
            m.error = Some(e);
            return m;
        }
    };
    let is_meta = |n: &str| {
        let parts: Vec<&str> = n.split('/').collect();
        parts.len() == 3 && parts[0].eq_ignore_ascii_case("Mods") && parts[2].eq_ignore_ascii_case("meta.lsx")
    };
    m.needs_script_extender = pak.entries.iter().any(|e| {
        let n = e.name.to_ascii_lowercase();
        n.starts_with("mods/") && n.contains("/scriptextender/")
    });
    let metas: Vec<usize> = (0..pak.entries.len()).filter(|&i| is_meta(&pak.entries[i].name)).collect();
    for i in metas {
        match pak.read(i).and_then(|b| lsx::parse_meta(&String::from_utf8_lossy(&b))) {
            Ok(meta) if !lsx::is_built_in(&meta.module.folder) => {
                m.meta = Some(meta);
                m.error = None;
                break;
            }
            Ok(_) => {}
            Err(e) => m.error = Some(e),
        }
    }
    m
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum DepIssue {
    NotInstalled,
    Inactive,
    LoadsLater,
}

#[derive(Default)]
pub struct Library {
    pub installed: Vec<InstalledMod>,
    /// Active mods in load order (built-in game modules excluded).
    pub active: Vec<ModRef>,
    /// Built-in modules found at the top of the order file; written back untouched.
    base: Vec<ModRef>,
    version: Option<[String; 4]>,
    pub dirty: bool,
    pub warnings: Vec<String>,
    /// Packages that are the same mod (same mod ID), e.g. a download's alternative versions.
    /// Each group lists indices into `installed`; the game can only use one of them.
    pub duplicates: Vec<Vec<usize>>,
}

/// A saved order as JSON. MoonLantern reads `mods` (full details); BG3 Mod Manager reads `Order`
/// (mod ID and name) and ignores the rest, so one file loads in both.
#[derive(Serialize, Deserialize)]
struct OrderFile {
    #[serde(default)]
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mods: Option<Vec<ModRef>>,
    #[serde(rename = "Order", default, skip_serializing_if = "Option::is_none")]
    bg3mm: Option<Vec<Bg3mmEntry>>,
}

#[derive(Serialize, Deserialize)]
struct Bg3mmEntry {
    #[serde(rename = "UUID")]
    uuid: String,
    #[serde(rename = "Name", default)]
    name: String,
}

/// An order as JSON that both MoonLantern and BG3 Mod Manager can load.
pub fn order_json(name: &str, mods: &[ModRef]) -> String {
    let f = OrderFile {
        name: name.into(),
        mods: Some(mods.to_vec()),
        bg3mm: Some(mods.iter().map(|m| Bg3mmEntry { uuid: m.uuid.clone(), name: m.name.clone() }).collect()),
    };
    serde_json::to_string_pretty(&f).unwrap_or_default()
}

/// Read an order saved by MoonLantern or by BG3 Mod Manager.
pub fn parse_order_json(text: &str) -> Result<Vec<ModRef>, String> {
    let f: OrderFile = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("Not a saved order: {e}"))?;
    match (f.mods, f.bg3mm) {
        (Some(mods), _) => Ok(mods),
        (None, Some(order)) => Ok(order
            .into_iter()
            .filter(|e| !e.uuid.trim().is_empty())
            .map(|e| ModRef { uuid: e.uuid.trim().to_string(), name: e.name, ..Default::default() })
            .collect()),
        (None, None) => Err("Not a saved order: it has no list of mods".into()),
    }
}

impl Library {
    pub fn scan(locs: &Locations) -> Library {
        if let Some(game) = &locs.game_dir {
            lsx::set_game_modules(crate::paths::game_modules(game));
        }
        let mut lib = Library::default();
        if let Some(dir) = locs.mods_dir() {
            let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
                .map(|rd| {
                    rd.flatten()
                        .map(|e| e.path())
                        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("pak")))
                        .collect()
                })
                .unwrap_or_default();
            files.sort();
            lib.installed = files.iter().map(|p| read_mod(p)).collect();
        }
        let mut by_uuid: std::collections::BTreeMap<&str, Vec<usize>> = std::collections::BTreeMap::new();
        for (i, m) in lib.installed.iter().enumerate() {
            if let Some(u) = m.uuid() {
                by_uuid.entry(u).or_default().push(i);
            }
        }
        lib.duplicates = by_uuid.into_values().filter(|g| g.len() > 1).collect();
        if let Some(path) = locs.modsettings() {
            match std::fs::read_to_string(&path) {
                Ok(text) => match lsx::parse_modsettings(&text) {
                    Ok(s) => {
                        lib.version = Some(s.version);
                        for r in s.mods {
                            if lsx::is_built_in(&r.folder) {
                                lib.base.push(r);
                            } else if !lib.active.iter().any(|a| a.uuid == r.uuid) {
                                lib.active.push(r);
                            }
                        }
                    }
                    Err(e) => lib.warnings.push(format!("Could not read the current load order: {e}")),
                },
                Err(_) if path.exists() => lib.warnings.push("The load order file can't be read.".into()),
                Err(_) => {}
            }
        }
        lib
    }

    /// Read the Mods folder again, keeping the current (possibly unsaved) order.
    pub fn rescan(&mut self, locs: &Locations) {
        let (active, dirty) = (std::mem::take(&mut self.active), self.dirty);
        *self = Library::scan(locs);
        self.active = active;
        self.dirty = dirty;
    }

    /// Keep one package of a duplicate group and move the others to the trash.
    pub fn keep_only(&mut self, locs: &Locations, keep: usize) -> Result<usize, String> {
        let group = self.duplicates.iter().find(|g| g.contains(&keep)).cloned().ok_or("that mod has no other versions")?;
        let mut removed = 0;
        let mut problem = None;
        for i in group.into_iter().filter(|&i| i != keep) {
            match move_to_trash(&self.installed[i].file) {
                Ok(()) => removed += 1,
                Err(e) => problem = Some(format!("{}: {e}", self.installed[i].file_name)),
            }
        }
        self.rescan(locs);
        problem.map_or(Ok(removed), Err)
    }

    pub fn find_installed(&self, uuid: &str) -> Option<&InstalledMod> {
        self.installed.iter().find(|m| m.uuid() == Some(uuid))
    }

    pub fn active_pos(&self, uuid: &str) -> Option<usize> {
        self.active.iter().position(|a| a.uuid == uuid)
    }

    /// Installed mods with a `meta.lsx` that are not in the load order, by name.
    pub fn inactive(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.installed.len())
            .filter(|&i| self.installed[i].uuid().is_some_and(|u| self.active_pos(u).is_none()))
            .collect();
        v.sort_by_key(|&i| self.installed[i].display_name().to_lowercase());
        v.dedup_by(|a, b| self.installed[*a].uuid() == self.installed[*b].uuid());
        v
    }

    /// Packages without mod info: they always load and have no place in the order.
    pub fn overrides(&self) -> Vec<usize> {
        (0..self.installed.len()).filter(|&i| self.installed[i].meta.is_none()).collect()
    }

    pub fn activate(&mut self, uuid: &str, at: Option<usize>) {
        if self.active_pos(uuid).is_some() {
            return;
        }
        let Some(m) = self.find_installed(uuid).and_then(|m| m.meta.as_ref()) else { return };
        let r = m.module.clone();
        let at = at.unwrap_or(self.active.len()).min(self.active.len());
        self.active.insert(at, r);
        self.dirty = true;
    }

    pub fn deactivate(&mut self, pos: usize) {
        if pos < self.active.len() {
            self.active.remove(pos);
            self.dirty = true;
        }
    }

    /// Put these mods (active or not) together, in the given order, before the mod now at `at`
    /// in the load order (`at` may equal len). Mods that aren't installed and aren't active are skipped.
    pub fn place(&mut self, uuids: &[String], at: usize) {
        let moving = |u: &str| uuids.iter().any(|x| x == u);
        // The first mod at or after `at` that stays put; the group goes right before it.
        let anchor = self.active.iter().skip(at).find(|m| !moving(&m.uuid)).map(|m| m.uuid.clone());
        let mut group = Vec::new();
        for u in uuids {
            if group.iter().any(|g: &ModRef| &g.uuid == u) {
                continue;
            }
            let r = match self.active_pos(u) {
                Some(p) => Some(self.active[p].clone()),
                None => self.find_installed(u).and_then(|m| m.meta.as_ref()).map(|m| m.module.clone()),
            };
            group.extend(r);
        }
        if group.is_empty() {
            return;
        }
        let before: Vec<String> = self.active.iter().map(|m| m.uuid.clone()).collect();
        self.active.retain(|m| !moving(&m.uuid));
        let at = anchor.and_then(|a| self.active_pos(&a)).unwrap_or(self.active.len());
        self.active.splice(at..at, group);
        if self.active.iter().map(|m| &m.uuid).ne(before.iter()) {
            self.dirty = true;
        }
    }

    /// Turn these mods off (the ones that are active).
    pub fn deactivate_uuids(&mut self, uuids: &[String]) {
        let n = self.active.len();
        self.active.retain(|m| !uuids.contains(&m.uuid));
        if self.active.len() != n {
            self.dirty = true;
        }
    }

    pub fn deactivate_all(&mut self) {
        if !self.active.is_empty() {
            self.active.clear();
            self.dirty = true;
        }
    }

    pub fn dependencies(&self, uuid: &str) -> Vec<ModRef> {
        self.find_installed(uuid)
            .and_then(|m| m.meta.as_ref())
            .map(|m| m.dependencies.iter().filter(|d| !lsx::is_built_in(&d.folder)).cloned().collect())
            .unwrap_or_default()
    }

    pub fn dep_issues(&self, pos: usize) -> Vec<(ModRef, DepIssue)> {
        let me = &self.active[pos];
        self.dependencies(&me.uuid)
            .into_iter()
            .filter_map(|d| {
                let issue = match self.active_pos(&d.uuid) {
                    Some(p) if p > pos => DepIssue::LoadsLater,
                    Some(_) => return None,
                    None if self.find_installed(&d.uuid).is_some() => DepIssue::Inactive,
                    None => DepIssue::NotInstalled,
                };
                Some((d, issue))
            })
            .collect()
    }

    pub fn total_issues(&self) -> usize {
        (0..self.active.len()).map(|p| self.dep_issues(p).len()).sum::<usize>()
            + self.active.iter().filter(|a| self.find_installed(&a.uuid).is_none()).count()
    }

    /// Turn on every installed dependency of the active mods, placed before what needs it.
    pub fn activate_dependencies(&mut self) -> usize {
        let mut added = 0;
        loop {
            let mut next = None;
            'outer: for p in 0..self.active.len() {
                for (d, issue) in self.dep_issues(p) {
                    if issue == DepIssue::Inactive {
                        next = Some((d.uuid, p));
                        break 'outer;
                    }
                }
            }
            let Some((uuid, p)) = next else { break };
            self.activate(&uuid, Some(p));
            added += 1;
        }
        added
    }

    /// Reorder so every dependency loads before the mods that need it, keeping the rest of the order.
    pub fn sort_by_dependencies(&mut self) -> bool {
        let n = self.active.len();
        let deps: Vec<Vec<usize>> = (0..n)
            .map(|i| {
                self.dependencies(&self.active[i].uuid)
                    .iter()
                    .filter_map(|d| self.active_pos(&d.uuid))
                    .collect()
            })
            .collect();
        let mut placed = vec![false; n];
        let mut visiting = vec![false; n];
        let mut order = Vec::with_capacity(n);
        fn visit(i: usize, deps: &[Vec<usize>], placed: &mut [bool], visiting: &mut [bool], order: &mut Vec<usize>) {
            if placed[i] || visiting[i] {
                return; // already placed, or a dependency loop: keep the current place
            }
            visiting[i] = true;
            for &d in &deps[i] {
                visit(d, deps, placed, visiting, order);
            }
            visiting[i] = false;
            placed[i] = true;
            order.push(i);
        }
        for i in 0..n {
            visit(i, &deps, &mut placed, &mut visiting, &mut order);
        }
        let changed = order.iter().enumerate().any(|(a, &b)| a != b);
        if changed {
            let old = std::mem::take(&mut self.active);
            self.active = order.into_iter().map(|i| old[i].clone()).collect();
            self.dirty = true;
        }
        changed
    }

    fn settings(&self) -> ModSettings {
        let mut s = ModSettings::default();
        if let Some(v) = &self.version {
            s.version = v.clone();
        }
        s.mods = if self.base.is_empty() { vec![lsx::default_base_module()] } else { self.base.clone() };
        for a in &self.active {
            // Prefer the details from the installed package, which are the most current.
            let r = self.find_installed(&a.uuid).and_then(|m| m.meta.as_ref()).map(|m| m.module.clone());
            s.mods.push(r.unwrap_or_else(|| a.clone()));
        }
        s
    }

    /// Write the order to the game's profile, keeping a timestamped backup of the old file.
    pub fn save(&mut self, locs: &Locations, lock: bool) -> Result<String, String> {
        let path = locs.modsettings().ok_or("The game's data folder isn't set. Open Settings to choose it.")?;
        let parent = path.parent().unwrap();
        std::fs::create_dir_all(parent).map_err(|e| format!("Can't create the profile folder: {e}"))?;
        let mut note = String::new();
        if path.exists() {
            let backups = config_dir().join("backups");
            std::fs::create_dir_all(&backups).map_err(|e| format!("Can't create the backup folder: {e}"))?;
            let mut stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0);
            // Never overwrite an earlier backup (two saves in the same millisecond).
            while backups.join(format!("modsettings-{stamp}.lsx")).exists() {
                stamp += 1;
            }
            std::fs::copy(&path, backups.join(format!("modsettings-{stamp}.lsx")))
                .map_err(|e| format!("Couldn't back up the old order, nothing was changed: {e}"))?;
            prune_backups(&backups, 30);
            set_read_only(&path, false);
            note = " (old order backed up)".into();
        }
        let tmp = path.with_extension("lsx.tmp");
        std::fs::write(&tmp, lsx::write_modsettings(&self.settings())).map_err(|e| format!("Can't write the order: {e}"))?;
        std::fs::rename(&tmp, &path).map_err(|e| format!("Can't replace the order file: {e}"))?;
        if lock {
            set_read_only(&path, true);
        }
        self.dirty = false;
        Ok(format!("Saved {} active mods to the game{note}.", self.active.len()))
    }

    pub fn export_order(&self, path: &Path) -> Result<(), String> {
        let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        std::fs::write(path, order_json(&name, &self.active)).map_err(|e| e.to_string())
    }

    /// Replace the active list with a saved order; returns how many listed mods aren't installed.
    pub fn import_order(&mut self, path: &Path) -> Result<usize, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let mods: Vec<ModRef> = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lsx")) {
            lsx::parse_modsettings(&text)?.mods.into_iter().filter(|m| !lsx::is_built_in(&m.folder)).collect()
        } else {
            parse_order_json(&text)?
        };
        let mut missing = 0;
        self.active.clear();
        for m in mods {
            if self.active_pos(&m.uuid).is_some() {
                continue;
            }
            // BG3 Mod Manager orders only have the ID and name: take the rest from the package.
            let m = match self.find_installed(&m.uuid) {
                None => {
                    missing += 1;
                    m
                }
                Some(i) if m.folder.is_empty() => i.meta.as_ref().map_or(m, |x| x.module.clone()),
                Some(_) => m,
            };
            self.active.push(m);
        }
        self.dirty = true;
        Ok(missing)
    }

    /// Copy the mod packages from another data folder (originals stay where they are), then add
    /// that folder's active mods to the end of this order. Returns how many packages were copied.
    pub fn copy_mods_from(&mut self, locs: &Locations, src_data: &Path) -> Result<usize, String> {
        let dst = locs.mods_dir().ok_or("The game's data folder isn't set.")?;
        std::fs::create_dir_all(&dst).map_err(|e| format!("Can't create the Mods folder: {e}"))?;
        let have = crate::paths::pak_names(locs.data_dir.as_ref().unwrap());
        let mut copied = 0;
        for name in crate::paths::pak_names(src_data) {
            if have.contains(&name) {
                continue;
            }
            std::fs::copy(src_data.join("Mods").join(&name), dst.join(&name)).map_err(|e| format!("{name}: {e}"))?;
            copied += 1;
        }
        let order = std::fs::read_to_string(src_data.join("PlayerProfiles/Public/modsettings.lsx"))
            .ok()
            .and_then(|t| lsx::parse_modsettings(&t).ok())
            .map(|s| s.mods)
            .unwrap_or_default();
        let kept = std::mem::take(&mut self.active);
        *self = Library::scan(locs);
        self.active = kept;
        for m in order.into_iter().filter(|m| !lsx::is_built_in(&m.folder)) {
            if self.active_pos(&m.uuid).is_none() && self.find_installed(&m.uuid).is_some() {
                self.active.push(m);
            }
        }
        self.dirty = true;
        Ok(copied)
    }
}

fn set_read_only(path: &Path, ro: bool) {
    if let Ok(meta) = std::fs::metadata(path) {
        let mut p = meta.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(ro);
        let _ = std::fs::set_permissions(path, p);
    }
}

pub fn is_read_only(path: &Path) -> bool {
    std::fs::metadata(path).map(|m| m.permissions().readonly()).unwrap_or(false)
}

fn prune_backups(dir: &Path, keep: usize) {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    files.sort();
    if files.len() > keep {
        for f in &files[..files.len() - keep] {
            let _ = std::fs::remove_file(f);
        }
    }
}

/// Copy `.pak` files (or the `.pak` files inside `.zip` archives) into the Mods folder.
/// Returns the installed file names and any per-file problems.
#[cfg(test)]
pub fn import_files(paths: &[PathBuf], mods_dir: &Path) -> (Vec<String>, Vec<String>) {
    let r = import_files_with_progress(paths, mods_dir, |_, _| {});
    (r.done, r.errs)
}

#[derive(Default)]
pub struct ImportResult {
    /// Installed `.pak` file names.
    pub done: Vec<String>,
    pub errs: Vec<String>,
}

/// Like [`import_files`], calling `progress(index, file name)` as each file starts.
pub fn import_files_with_progress(
    paths: &[PathBuf],
    mods_dir: &Path,
    mut progress: impl FnMut(usize, &str),
) -> ImportResult {
    let mut r = ImportResult::default();
    let (done, errs) = (&mut r.done, &mut r.errs);
    if let Err(e) = std::fs::create_dir_all(mods_dir) {
        errs.push(format!("Can't create the Mods folder: {e}"));
        return r;
    }
    for (i, p) in paths.iter().enumerate() {
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let shown = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        progress(i, &shown);
        match ext.as_str() {
            "pak" => match std::fs::copy(p, mods_dir.join(&shown)) {
                Ok(_) => done.push(shown.clone()),
                Err(e) => errs.push(format!("{shown}: {e}")),
            },
            "zip" | "7z" | "rar" => {
                let result = match ext.as_str() {
                    "zip" => import_zip(p, mods_dir),
                    "7z" => import_7z(p, mods_dir),
                    _ => import_rar(p, mods_dir),
                };
                match result {
                    Ok(v) if v.is_empty() => errs.push(format!("{shown}: no .pak files inside")),
                    Ok(v) => done.extend(v),
                    Err(e) => errs.push(format!("{shown}: {e}")),
                }
            }
            _ => errs.push(format!("{shown}: only .pak, .zip, .7z and .rar files can be added")),
        }
    }
    r
}

/// The most one download may unpack to. The biggest mods are a few GB; anything past this is
/// treated as a broken or rigged archive ("zip bomb") and stopped before it can fill the disk.
pub(crate) const MAX_UNPACKED: u64 = 8 * 1024 * 1024 * 1024;

/// Writes into one unpacked file while counting against the download's shared size budget.
pub(crate) struct Limited {
    file: std::fs::File,
    left: Arc<AtomicU64>,
}

impl std::io::Write for Limited {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = buf.len() as u64;
        if self.left.try_update(Ordering::SeqCst, Ordering::SeqCst, |left| left.checked_sub(n)).is_err() {
            return Err(std::io::Error::other("the download unpacks to more than 8 GB, so it was stopped"));
        }
        self.file.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

/// Unpacked `.pak` files go to temporary names first; only when the whole archive unpacked
/// cleanly are they renamed into place. Otherwise they're removed, so a damaged or oversized
/// download never leaves half a mod behind.
pub(crate) struct Staging {
    mods_dir: PathBuf,
    parts: Vec<(PathBuf, String)>,
    left: Arc<AtomicU64>,
}

impl Staging {
    pub(crate) fn new(mods_dir: &Path) -> Staging {
        Staging { mods_dir: mods_dir.to_path_buf(), parts: Vec::new(), left: Arc::new(AtomicU64::new(MAX_UNPACKED)) }
    }

    /// A writer for this `.pak`, or `None` when the archive already had one by that name.
    pub(crate) fn create(&mut self, name: String) -> std::io::Result<Option<Limited>> {
        if self.parts.iter().any(|(_, n)| *n == name) {
            return Ok(None);
        }
        let part = self.mods_dir.join(format!("{name}.moonlantern-part"));
        let file = std::fs::File::create(&part)?;
        self.parts.push((part, name));
        Ok(Some(Limited { file, left: self.left.clone() }))
    }

    pub(crate) fn finish(self, unpacked: Result<(), String>) -> Result<Vec<String>, String> {
        let result = unpacked.and_then(|()| {
            for (part, name) in &self.parts {
                std::fs::rename(part, self.mods_dir.join(name)).map_err(|e| format!("{name}: {e}"))?;
            }
            Ok(self.parts.iter().map(|(_, n)| n.clone()).collect())
        });
        if result.is_err() {
            for (part, _) in &self.parts {
                let _ = std::fs::remove_file(part);
            }
        }
        result
    }
}

fn import_zip(path: &Path, mods_dir: &Path) -> Result<Vec<String>, String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
    let mut staging = Staging::new(mods_dir);
    let unpacked = (|| {
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
            if !entry.is_file() {
                continue;
            }
            let entry_name = entry.name().map_err(|e| e.to_string())?.to_string();
            let Some(name) = pak_file_name(&entry_name) else { continue };
            if let Some(mut dest) = staging.create(name).map_err(|e| e.to_string())? {
                std::io::copy(&mut entry, &mut dest).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    })();
    staging.finish(unpacked)
}

/// The bare file name of an archive entry if it's a `.pak`. Only the name is ever used, never the
/// folder path stored in the archive, so nothing can be written outside the Mods folder.
pub(crate) fn pak_file_name(entry_name: &str) -> Option<String> {
    let name = entry_name.rsplit(['/', '\\']).next()?.trim();
    (name.to_lowercase().ends_with(".pak") && name.len() > 4 && name != "." && name != "..").then(|| name.to_string())
}

fn import_7z(path: &Path, mods_dir: &Path) -> Result<Vec<String>, String> {
    let mut reader = sevenz_rust2::ArchiveReader::open(path, sevenz_rust2::Password::empty())
        .map_err(|e| format!("can't open the .7z file: {e}"))?;
    let mut staging = Staging::new(mods_dir);
    let unpacked = reader
        .for_each_entries(|entry, data| {
            let dest = match pak_file_name(entry.name()).filter(|_| !entry.is_directory()) {
                Some(name) => staging.create(name)?,
                None => None,
            };
            match dest {
                Some(mut dest) => std::io::copy(data, &mut dest)?,
                // Other files are read past (needed for solid archives) and dropped.
                None => std::io::copy(data, &mut std::io::sink())?,
            };
            Ok(true)
        })
        .map_err(|e| format!("can't unpack the .7z file: {e}"));
    staging.finish(unpacked)
}

/// Unpack the `.pak` files from a .rar (RAR 1.x–7, read entirely inside the app).
fn import_rar(path: &Path, mods_dir: &Path) -> Result<Vec<String>, String> {
    let archive = rars::ArchiveReader::read_path(path).map_err(|e| format!("can't open the .rar file: {e}"))?;
    let mut staging = Staging::new(mods_dir);
    let unpacked = archive
        .extract_to(None, |entry| {
            let name = String::from_utf8_lossy(&entry.name);
            let dest = match pak_file_name(&name).filter(|_| !entry.is_directory) {
                Some(name) => staging.create(name)?,
                None => None,
            };
            Ok(match dest {
                Some(dest) => Box::new(dest) as Box<dyn std::io::Write>,
                None => Box::new(std::io::sink()) as Box<dyn std::io::Write>,
            })
        })
        .map_err(|e| match e {
            rars::Error::FeatureDisabled { .. } => "this .rar is password-protected, which isn't supported".to_string(),
            e => format!("can't unpack the .rar file: {e}"),
        });
    staging.finish(unpacked)
}

/// Move a file to the desktop trash. Never deletes: when the trash isn't available (e.g. a Steam
/// library on another drive), it fails and the file stays where it is.
pub fn move_to_trash(path: &Path) -> Result<(), String> {
    let out = std::process::Command::new("gio")
        .arg("trash")
        .arg(path)
        .output()
        .map_err(|e| format!("the trash isn't available ({e})"))?;
    if out.status.success() {
        Ok(())
    } else {
        let why = String::from_utf8_lossy(&out.stderr);
        let why = why.trim().rsplit(": ").next().unwrap_or("").trim();
        Err(if why.is_empty() { "the trash isn't available for this folder".into() } else { format!("the trash isn't available for this folder ({why})") })
    }
}

/// A file size for people: "12.3 GB", "537.0 MB", "2 KB".
pub fn human_size(b: u64) -> String {
    match b {
        b if b >= 1 << 30 => format!("{:.1} GB", b as f64 / (1u64 << 30) as f64),
        b if b >= 1 << 20 => format!("{:.1} MB", b as f64 / (1u64 << 20) as f64),
        b => format!("{:.0} KB", (b as f64 / 1024.0).max(1.0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(u: &str) -> ModRef {
        ModRef { uuid: u.into(), name: u.into(), folder: u.into(), ..Default::default() }
    }

    #[test]
    fn move_and_sort() {
        let mut lib = Library::default();
        lib.active = vec![r("a"), r("b"), r("c")];
        lib.place(&["a".into()], 3);
        assert_eq!(lib.active.iter().map(|m| m.uuid.as_str()).collect::<Vec<_>>(), ["b", "c", "a"]);
        lib.place(&["a".into()], 0);
        assert_eq!(lib.active.iter().map(|m| m.uuid.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
    }

    fn v(major: u64, minor: u64, rev: u64) -> String {
        ((major << 55) | (minor << 47) | (rev << 31)).to_string()
    }

    /// A pretend game data folder with a few sample mods.
    fn write_demo(dir: &Path) {
        use crate::pak::tests::build_pak;
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir.join("Mods")).unwrap();
        std::fs::create_dir_all(dir.join("PlayerProfiles/Public")).unwrap();
        let mk = |uuid: &str, name: &str, folder: &str, ver: String| ModRef { uuid: uuid.into(), name: name.into(), folder: folder.into(), version64: ver, ..Default::default() };
        let lib = mk("11111111-0000-0000-0000-000000000001", "Shared Spell Library", "SpellLib", v(2, 1, 0));
        let mods = [
            (lib.clone(), "Rune", "Common spells and helpers other mods build on.", vec![], true),
            (mk("11111111-0000-0000-0000-000000000002", "Camp Clothes Plus", "CampClothes", v(1, 4, 2)), "Mira", "More outfits to wear around camp.", vec![], false),
            (mk("11111111-0000-0000-0000-000000000003", "Wild Magic Tweaks", "WildMagic", v(0, 9, 1)), "Thorn", "Rebalances wild magic surges.", vec![lib.clone()], true),
            (mk("11111111-0000-0000-0000-000000000004", "Party Limit Begone", "PartyLimit", v(3, 0, 0)), "Oak", "Lets you bring more companions.", vec![], true),
            (mk("11111111-0000-0000-0000-000000000005", "Extra Hairstyles", "ExtraHair", v(1, 0, 0)), "Mira", "Forty new hairstyles for character creation.", vec![], false),
            (mk("11111111-0000-0000-0000-000000000006", "Better Merchants", "BetterMerchants", v(1, 2, 0)), "Quill", "Merchants restock more often and sell rarer items.", vec![lib.clone()], false),
        ];
        for (m, author, desc, deps, se) in &mods {
            let meta = lsx::sample_meta(m, author, desc, deps);
            let meta_path = format!("Mods/{}/meta.lsx", m.folder);
            let se_path = format!("Mods/{}/ScriptExtender/Config.json", m.folder);
            let mut files: Vec<(&str, &[u8])> = vec![(&meta_path, meta.as_bytes())];
            if *se {
                files.push((&se_path, b"{}"));
            }
            std::fs::write(dir.join("Mods").join(format!("{}.pak", m.folder)), build_pak(&files)).unwrap();
        }
        std::fs::write(dir.join("Mods/HD_Portraits.pak"), build_pak(&[("Public/Game/GUI/x.dds", b"img")])).unwrap();
        let mut s = ModSettings::default();
        s.mods = vec![lsx::default_base_module(), mods[2].0.clone(), mods[1].0.clone(), mods[3].0.clone(), mk("11111111-0000-0000-0000-000000000009", "Old Removed Mod", "OldMod", v(1, 0, 0))];
        std::fs::write(dir.join("PlayerProfiles/Public/modsettings.lsx"), lsx::write_modsettings(&s)).unwrap();
    }

    #[test]
    fn order_files_work_with_bg3_mod_manager() {
        // BG3 Mod Manager's own format: only ID and name.
        let theirs = parse_order_json("\u{feff}{\"Order\":[{\"UUID\":\"a\",\"Name\":\"A\"},{\"UUID\":\" \",\"Name\":\"?\"}]}").unwrap();
        assert_eq!(theirs, vec![ModRef { uuid: "a".into(), name: "A".into(), ..Default::default() }]);
        // Ours carries both: full details for MoonLantern, `Order` for BG3 Mod Manager.
        let ours = order_json("x", &[r("b")]);
        let v: serde_json::Value = serde_json::from_str(&ours).unwrap();
        assert_eq!(v["Order"][0]["UUID"], "b");
        assert_eq!(parse_order_json(&ours).unwrap()[0].folder, "b");
        assert!(parse_order_json("{\"name\":\"x\"}").is_err());
        assert!(parse_order_json("{\"name\":\"old\",\"mods\":[]}").unwrap().is_empty(), "older MoonLantern files");
    }

    #[test]
    fn moves_several_mods_at_once() {
        let mut lib = Library::default();
        lib.active = ["a", "b", "c", "d", "e"].iter().map(|u| ModRef { uuid: u.to_string(), ..Default::default() }).collect();
        let order = |l: &Library| l.active.iter().map(|m| m.uuid.as_str()).collect::<String>();
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        lib.place(&ids(&["b", "d"]), 0);
        assert_eq!(order(&lib), "bdace");
        assert!(lib.dirty);
        lib.place(&ids(&["b", "d"]), 5); // to the bottom
        assert_eq!(order(&lib), "acebd");
        lib.place(&ids(&["a", "e"]), 4); // before "d", counted in the old order
        assert_eq!(order(&lib), "cbaed");
        lib.place(&ids(&["c", "x"]), 3); // "x" isn't installed or active: skipped
        assert_eq!(order(&lib), "baced");
        lib.dirty = false;
        lib.place(&ids(&["a", "c"]), 1); // already in place
        assert!(!lib.dirty);
        lib.deactivate_uuids(&ids(&["a", "d", "x"]));
        assert_eq!(order(&lib), "bce");
    }

    #[test]
    fn end_to_end() {
        let root = std::env::temp_dir().join("lantern-e2e");
        let data = root.join("data");
        write_demo(&data);
        // SAFETY: tests touching the environment run in this one test only.
        unsafe { std::env::set_var("XDG_CONFIG_HOME", root.join("config")) };
        let locs = Locations { game_dir: None, data_dir: Some(data.clone()), stray_mods: None };
        let mut lib = Library::scan(&locs);
        assert_eq!(lib.installed.len(), 7);
        assert_eq!(lib.overrides().len(), 1);
        assert_eq!(lib.active.len(), 4, "base module must not be listed");
        assert_eq!(lib.inactive().len(), 3);
        assert!(lib.find_installed(&lib.active[3].uuid).is_none(), "removed mod shows as missing");
        // Wild Magic needs the spell library, which is installed but off.
        assert_eq!(lib.dep_issues(0)[0].1, DepIssue::Inactive);
        assert_eq!(lib.activate_dependencies(), 1);
        assert_eq!(lib.active[0].name, "Shared Spell Library");
        assert_eq!(lib.total_issues(), 1); // only the missing mod remains
        lib.place(&[lib.active[0].uuid.clone()], lib.active.len());
        assert_eq!(lib.dep_issues(0)[0].1, DepIssue::LoadsLater);
        assert!(lib.sort_by_dependencies());
        assert_eq!(lib.active[0].name, "Shared Spell Library");
        lib.save(&locs, true).unwrap();
        assert!(is_read_only(&locs.modsettings().unwrap()));
        lib.save(&locs, false).unwrap(); // saving over a locked file works
        let back = Library::scan(&locs);
        assert_eq!(back.active.iter().map(|m| &m.uuid).collect::<Vec<_>>(), lib.active.iter().map(|m| &m.uuid).collect::<Vec<_>>());
        let text = std::fs::read_to_string(locs.modsettings().unwrap()).unwrap();
        assert!(text.find("GustavX").unwrap() < text.find("Shared Spell Library").unwrap(), "base module stays first");
        assert!(std::fs::read_dir(root.join("config/moonlantern/backups")).unwrap().count() >= 2);
        // Saved orders round-trip.
        let order = root.join("order.json");
        lib.export_order(&order).unwrap();
        let mut other = Library::scan(&locs);
        other.deactivate_all();
        assert_eq!(other.import_order(&order).unwrap(), 1);
        assert_eq!(other.active.len(), lib.active.len());
        // Profiles: store, wipe, switch back, save, and the game's order matches again.
        let pdir = root.join("profiles");
        let _ = std::fs::remove_dir_all(&pdir);
        crate::profiles::write(&pdir, "Full", &lib).unwrap();
        let mut sw = Library::scan(&locs);
        sw.deactivate_all();
        sw.save(&locs, false).unwrap();
        assert!(Library::scan(&locs).active.is_empty());
        sw.import_order(&crate::profiles::path(&pdir, "Full")).unwrap();
        sw.save(&locs, false).unwrap();
        let uuids = |l: &Library| l.active.iter().map(|m| m.uuid.clone()).collect::<Vec<_>>();
        assert_eq!(uuids(&Library::scan(&locs)), uuids(&lib));
        // Importing a zip copies only the .pak inside, by file name.
        let zpath = root.join("m.zip");
        {
            let mut z = zip::ZipWriter::new(std::fs::File::create(&zpath).unwrap());
            z.start_file("Some Folder/NewMod.pak", zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut z, &std::fs::read(data.join("Mods/ExtraHair.pak")).unwrap()).unwrap();
            z.start_file("readme.txt", zip::write::SimpleFileOptions::default()).unwrap();
            z.finish().unwrap();
        }
        let (done, errs) = import_files(&[zpath], &data.join("Mods"));
        assert_eq!(done, vec!["NewMod.pak".to_string()]);
        assert!(errs.is_empty());
    }

    #[test]
    fn copies_mods_and_order_from_other_folder() {
        let root = std::env::temp_dir().join("lantern-copy");
        let src = root.join("native");
        write_demo(&src);
        let dst = root.join("proton");
        let _ = std::fs::remove_dir_all(&dst);
        let locs = Locations { game_dir: None, data_dir: Some(dst.clone()), stray_mods: None };
        let mut lib = Library::scan(&locs);
        assert!(lib.installed.is_empty());
        assert_eq!(lib.copy_mods_from(&locs, &src).unwrap(), 7);
        assert_eq!(lib.installed.len(), 7);
        // The three installed active mods come over in order; the missing one is left out.
        let names: Vec<&str> = lib.active.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["Wild Magic Tweaks", "Camp Clothes Plus", "Party Limit Begone"]);
        assert!(lib.dirty);
        assert_eq!(crate::paths::pak_names(&src).len(), 7, "originals stay");
        assert_eq!(lib.copy_mods_from(&locs, &src).unwrap(), 0, "nothing copied twice");
    }

    #[test]
    fn pak_names_never_escape_the_mods_folder() {
        assert_eq!(pak_file_name("Some Folder/Mod.pak").as_deref(), Some("Mod.pak"));
        assert_eq!(pak_file_name("..\\..\\evil\\Mod.PAK").as_deref(), Some("Mod.PAK"));
        assert_eq!(pak_file_name("../../x/readme.txt"), None);
        assert_eq!(pak_file_name("folder/"), None);
        assert_eq!(pak_file_name(".pak"), None);
    }

    /// A .7z holding one mod in a subfolder plus a readme.
    fn make_7z(root: &Path) -> PathBuf {
        let src = root.join("src");
        let _ = std::fs::remove_dir_all(root);
        std::fs::create_dir_all(src.join("Inner Folder")).unwrap();
        let pak = crate::pak::tests::build_pak(&[("Mods/Seven/meta.lsx", b"x")]);
        std::fs::write(src.join("Inner Folder/SevenMod.pak"), pak).unwrap();
        std::fs::write(src.join("readme.txt"), b"hi").unwrap();
        let archive = root.join("mod.7z");
        sevenz_rust2::compress_to_path(&src, &archive).unwrap();
        archive
    }

    #[test]
    fn imports_paks_from_7z() {
        let root = std::env::temp_dir().join("lantern-7z");
        let archive = make_7z(&root);
        let mods = root.join("Mods");
        let (done, errs) = import_files(&[archive], &mods);
        assert!(errs.is_empty(), "{errs:?}");
        assert_eq!(done, vec!["SevenMod.pak".to_string()]);
        assert!(mods.join("SevenMod.pak").is_file());
        assert!(!mods.join("readme.txt").exists());
    }

    #[test]
    fn imports_paks_from_rar() {
        let root = std::env::temp_dir().join("lantern-rar");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let pak = crate::pak::tests::build_pak(&[("Mods/Rar/meta.lsx", b"x")]);
        for (i, version) in [rars::ArchiveVersion::Rar50, rars::ArchiveVersion::Rar29].into_iter().enumerate() {
            let mut b = rars::builder::Builder::new(version);
            b.add_bytes(b"Ethereal Threads/RarMod.pak".to_vec(), pak.clone(), None, None).unwrap();
            b.add_bytes(b"info.json".to_vec(), b"{}".to_vec(), None, None).unwrap();
            let archive = root.join(format!("mod{i}.rar"));
            b.write_to_path(&archive, None).unwrap();
            let mods = root.join(format!("Mods{i}"));
            let (done, errs) = import_files(&[archive], &mods);
            assert!(errs.is_empty(), "{errs:?}");
            assert_eq!(done, vec!["RarMod.pak".to_string()]);
            assert_eq!(std::fs::read(mods.join("RarMod.pak")).unwrap(), pak);
            let names: Vec<String> = std::fs::read_dir(&mods).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
            assert_eq!(names, ["RarMod.pak"], "no extras or leftover temporary files");
        }
        // A damaged archive adds nothing.
        let bad = root.join("bad.rar");
        std::fs::write(&bad, b"Rar!\x1a\x07\x01\x00garbage").unwrap();
        let (done, errs) = import_files(&[bad], &root.join("ModsBad"));
        assert!(done.is_empty() && errs.len() == 1);
    }

    /// `MOONLANTERN_RAR=/path/file.rar cargo test real_rar -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_rar() {
        let rar = PathBuf::from(std::env::var("MOONLANTERN_RAR").expect("set MOONLANTERN_RAR"));
        let mods = std::env::temp_dir().join("lantern-real-rar");
        let _ = std::fs::remove_dir_all(&mods);
        let start = std::time::Instant::now();
        let (done, errs) = import_files(&[rar], &mods);
        println!("done={done:?} errs={errs:?} in {:?}", start.elapsed());
        assert!(errs.is_empty() && !done.is_empty());
    }

    #[test]
    fn oversized_unpack_stops_and_leaves_nothing() {
        use std::io::Write;
        let dir = std::env::temp_dir().join("lantern-limit");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut staging = Staging::new(&dir);
        staging.left.store(1000, Ordering::SeqCst); // a tiny budget instead of 8 GB
        let mut a = staging.create("A.pak".into()).unwrap().unwrap();
        a.write_all(&[0u8; 600]).unwrap();
        assert!(staging.create("A.pak".into()).unwrap().is_none(), "same name twice is skipped");
        let mut b = staging.create("B.pak".into()).unwrap().unwrap();
        let err = b.write_all(&[0u8; 600]).unwrap_err();
        assert!(err.to_string().contains("more than 8 GB"));
        drop((a, b));
        assert!(staging.finish(Err(err.to_string())).is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "partial files are removed");
    }

    #[test]
    fn alternative_versions_are_one_group() {
        let data = std::env::temp_dir().join("lantern-dupes");
        write_demo(&data);
        // A download with three alternative versions of one mod (same mod ID).
        let meta = lsx::sample_meta(&ModRef { uuid: "same-id".into(), name: "Preset Collection".into(), folder: "Presets".into(), ..Default::default() }, "M", "", &[]);
        for v in ["Presets.pak", "Presets - EOTB.pak", "Presets - UNIQUE TAV.pak"] {
            std::fs::write(data.join("Mods").join(v), crate::pak::tests::build_pak(&[("Mods/Presets/meta.lsx", meta.as_bytes())])).unwrap();
        }
        let locs = Locations { game_dir: None, data_dir: Some(data), stray_mods: None };
        let lib = Library::scan(&locs);
        assert_eq!(lib.duplicates.len(), 1, "one group, not one warning per extra copy");
        assert_eq!(lib.duplicates[0].len(), 3);
        assert!(lib.warnings.is_empty());
        assert_eq!(lib.inactive().iter().filter(|&&i| lib.installed[i].uuid() == Some("same-id")).count(), 1);
    }

    /// `LANTERN_DEMO_DIR=/some/dir cargo test demo_data -- --ignored` writes sample data for trying the app.
    #[test]
    #[ignore]
    fn demo_data() {
        let dir = PathBuf::from(std::env::var("LANTERN_DEMO_DIR").expect("set LANTERN_DEMO_DIR"));
        write_demo(&dir);
    }
}
