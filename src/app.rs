//! The window: load order on the left, inactive mods in the middle, details on the right.

use crate::lsx::{version_string, ModRef};
use crate::mods::{self, human_size, DepIssue, Library};
use crate::pack;
use crate::paths::{self, Config, Locations};
use crate::profiles;
use crate::se::{self, GameBuild, Release};
use crate::selfupdate::{self, AppRelease};
use crate::whatsnew;
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};


// MoonLantern brand: Moonlight #EADFB4 on Midnight #1F1B3F, with darker and lighter Midnight shades.
/// Height of one mod row in the lists.
const ROW_HEIGHT: f32 = 42.0;
const MOON: Color32 = Color32::from_rgb(0xEA, 0xDF, 0xB4);
const MIDNIGHT: Color32 = Color32::from_rgb(0x1F, 0x1B, 0x3F);
const MOON_DIM: Color32 = Color32::from_rgb(0x4A, 0x43, 0x6E);
const BG: Color32 = Color32::from_rgb(0x15, 0x12, 0x2C);
const PANEL: Color32 = MIDNIGHT;
const ROW: Color32 = Color32::from_rgb(0x29, 0x24, 0x50);
const ROW_HOVER: Color32 = Color32::from_rgb(0x34, 0x2E, 0x62);
const BUTTON: Color32 = Color32::from_rgb(0x2E, 0x28, 0x58);
const BUTTON_HOVER: Color32 = Color32::from_rgb(0x3C, 0x35, 0x70);
const TEXT: Color32 = Color32::from_rgb(0xEE, 0xE9, 0xD6);
const TEXT_DIM: Color32 = Color32::from_rgb(0xA6, 0xA0, 0xC4);
const WARN_BG: Color32 = Color32::from_rgb(0x45, 0x30, 0x2E);
const RED: Color32 = Color32::from_rgb(232, 98, 88);
const AMBER: Color32 = Color32::from_rgb(236, 170, 70);
const GREEN: Color32 = Color32::from_rgb(120, 200, 130);
const BLUE: Color32 = Color32::from_rgb(110, 160, 230);

#[derive(Clone, PartialEq)]
enum Sel {
    Mod(String),
    File(PathBuf),
}

/// What is being dragged: one or more mods, by ID, in list order.
struct Drag {
    uuids: Vec<String>,
    label: String,
}

/// Which list a mod row is in; multi-selection stays within one list, like a file manager.
#[derive(Clone, Copy, PartialEq)]
enum List {
    Active,
    Inactive,
}

enum Confirm {
    Remove(PathBuf, String),
    /// Moving to the trash failed (the reason): offer to delete for good.
    DeleteForever(PathBuf, String, String),
    Reload,
    Quit,
    SwitchProfile(String),
    DeleteProfile(String),
}

/// The profile name window: making a new profile, or renaming one.
enum ProfileAction {
    New,
    Rename(String),
}

struct ProfilePrompt {
    action: ProfileAction,
    name: String,
    error: Option<String>,
}

/// Progress sent back by a background job (adding mods, or packing/installing a multiplayer pack).
enum ImportMsg {
    /// Started on item `index` of `total`, with this name.
    Progress(usize, usize, String),
    Finished(JobDone),
}

enum JobDone {
    Mods(mods::ImportResult),
    PackRead(Result<PackPreview, String>),
    PackExported(Result<PathBuf, String>),
    PackInstalled(Result<(PackPreview, usize), String>),
}

struct ImportJob {
    rx: mpsc::Receiver<ImportMsg>,
    title: &'static str,
    total: usize,
    index: usize,
    current: String,
}

/// A multiplayer pack that was read and checked, waiting for "Import as new profile".
struct PackPreview {
    path: PathBuf,
    manifest: pack::Manifest,
    items: Vec<pack::Item>,
    /// The new profile's name.
    name: String,
    error: Option<String>,
}

/// Results of the background MoonLantern update check/install.
enum AppUpdateMsg {
    /// `manual`: the person pressed "Check for updates" (so "up to date" is worth saying).
    Checked { result: Result<Option<AppRelease>, String>, manual: bool },
    Installed(Result<PathBuf, String>),
}

/// Results sent back by the background Script Extender check/download.
enum SeMsg {
    Latest(Result<Release, String>),
    Installed(Result<String, String>),
}

struct Shot {
    path: PathBuf,
    frame: u32,
    requested: bool,
    image: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
}

pub struct ModManagerApp {
    cfg: Config,
    data_override: Option<PathBuf>,
    locs: Locations,
    lib: Library,
    /// What the details panel shows, and the starting point for Shift-click.
    sel: Option<Sel>,
    /// Every selected mod (Ctrl/Shift-click picks more than one), all in `picked_list`.
    picked: Vec<String>,
    picked_list: List,
    search_active: String,
    search_inactive: String,
    status: Option<(String, bool)>,
    settings: Option<Config>,
    confirm: Option<Confirm>,
    allow_quit: bool,
    shot: Option<Shot>,
    se_open: bool,
    se_latest: Option<Release>,
    se_job: Option<(&'static str, mpsc::Receiver<SeMsg>)>,
    se_note: Option<(String, bool)>,
    hide_stray: bool,
    about_open: bool,
    /// The "What's new" window is open with these releases.
    whats_new: Vec<whatsnew::Release>,
    /// A newer MoonLantern, once found.
    app_update: Option<AppRelease>,
    app_update_job: Option<(&'static str, mpsc::Receiver<AppUpdateMsg>)>,
    app_update_note: Option<(String, bool)>,
    app_update_open: bool,
    /// Installed and waiting for a restart.
    app_updated: Option<PathBuf>,
    /// For each mod installed more than once (by mod ID): which file to keep.
    dup_pick: std::collections::HashMap<String, usize>,
    import_job: Option<ImportJob>,
    /// Files dropped or picked while an import was already running; added next.
    import_queue: Vec<PathBuf>,
    /// Saved profile names, read from the profiles folder.
    profiles: Vec<String>,
    profile_prompt: Option<ProfilePrompt>,
    /// The "Export pack" window is open; the value is the "Load order + mod files" choice.
    pack_export: Option<bool>,
    pack_preview: Option<PackPreview>,
    logo: egui::TextureHandle,
}

/// How wide `add_contents` is when laid out on one unwrapped row. Drawn invisibly and disabled,
/// so nothing shows and nothing can be clicked.
fn natural_width(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) -> f32 {
    let rect = Rect::from_min_size(ui.cursor().min, Vec2::new(f32::INFINITY, ui.available_height()));
    let builder = egui::UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)).sizing_pass().invisible();
    let mut child = ui.new_child(builder);
    add_contents(&mut child);
    child.min_rect().width()
}

/// The horizontal MoonLantern lockup, scaled down once to twice its on-screen height for crisp edges.
fn load_logo(ctx: &egui::Context) -> egui::TextureHandle {
    let png = include_bytes!("../assets/logo-horizontal-moonlight.png");
    let img = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .expect("bundled logo is a valid PNG")
        .to_rgba8();
    let h = 62u32;
    let w = img.width() * h / img.height();
    let small = image::imageops::resize(&img, w, h, image::imageops::FilterType::Lanczos3);
    let color = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], small.as_raw());
    ctx.load_texture("moonlantern-logo", color, egui::TextureOptions::LINEAR)
}

fn style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    let mut v = egui::Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = Color32::from_rgb(0x2A, 0x25, 0x52);
    v.override_text_color = Some(TEXT);
    v.faint_bg_color = ROW;
    v.selection.bg_fill = MOON_DIM;
    v.selection.stroke = Stroke::new(1.0, MOON);
    v.hyperlink_color = MOON;
    v.widgets.inactive.weak_bg_fill = BUTTON;
    v.widgets.inactive.bg_fill = BUTTON;
    v.widgets.hovered.weak_bg_fill = BUTTON_HOVER;
    v.widgets.hovered.bg_fill = BUTTON_HOVER;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x3A, 0x34, 0x66));
    v.widgets.active.weak_bg_fill = MOON_DIM;
    v.window_corner_radius = CornerRadius::same(10);
    ctx.set_visuals_of(egui::Theme::Dark, v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 6.0);
        s.spacing.button_padding = Vec2::new(10.0, 5.0);
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(11.5));
        s.text_styles.insert(egui::TextStyle::Heading, FontId::proportional(20.0));
    });
}

fn open_path(target: &std::ffi::OsStr) -> bool {
    std::process::Command::new("xdg-open").arg(target).spawn().is_ok()
}

fn matches(search: &str, m: &ModRef, author: &str) -> bool {
    let s = search.trim().to_lowercase();
    s.is_empty()
        || m.name.to_lowercase().contains(&s)
        || m.folder.to_lowercase().contains(&s)
        || author.to_lowercase().contains(&s)
}

impl ModManagerApp {
    pub fn new(cc: &eframe::CreationContext, screenshot: Option<PathBuf>, data_override: Option<PathBuf>) -> Self {
        style(&cc.egui_ctx);
        // Read before loading: no settings file yet means a fresh install, which gets no "What's new".
        let fresh_install = !paths::config_dir().join("config.json").exists();
        let cfg = Config::load();
        let locs = Locations::resolve(&cfg, data_override.as_ref());
        let lib = Library::scan(&locs);
        let mut app = ModManagerApp {
            cfg,
            data_override,
            locs,
            lib,
            sel: None,
            picked: Vec::new(),
            picked_list: List::Active,
            search_active: String::new(),
            search_inactive: String::new(),
            status: None,
            settings: None,
            confirm: None,
            allow_quit: false,
            shot: screenshot.map(|path| Shot { path, frame: 0, requested: false, image: Default::default() }),
            se_open: false,
            se_latest: None,
            se_job: None,
            se_note: None,
            hide_stray: false,
            about_open: false,
            whats_new: Vec::new(),
            app_update: None,
            app_update_job: None,
            app_update_note: None,
            app_update_open: false,
            app_updated: None,
            dup_pick: Default::default(),
            import_job: None,
            import_queue: Vec::new(),
            profiles: Vec::new(),
            profile_prompt: None,
            pack_export: None,
            pack_preview: None,
            logo: load_logo(&cc.egui_ctx),
        };
        app.sync_profiles();
        if app.shot.is_none() && app.cfg.last_seen_version != selfupdate::CURRENT {
            if !fresh_install {
                app.whats_new = whatsnew::since(&app.cfg.last_seen_version);
            }
            app.cfg.last_seen_version = selfupdate::CURRENT.to_string();
            let _ = app.cfg.save();
        }
        // The only network use on start; one Settings switch turns both off.
        if app.shot.is_none() && !app.cfg.skip_update_checks {
            app.app_update_check(&cc.egui_ctx, false);
            // Look for a Script Extender update in the background when one is installed.
            if app.locs.script_extender_installed() == Some(true) {
                app.se_start(&cc.egui_ctx, false);
            }
        }
        app
    }

    fn info(&mut self, msg: impl Into<String>) {
        self.status = Some((msg.into(), false));
    }
    fn error(&mut self, msg: impl Into<String>) {
        self.status = Some((msg.into(), true));
    }

    fn reload(&mut self) {
        self.locs = Locations::resolve(&self.cfg, self.data_override.as_ref());
        self.lib = Library::scan(&self.locs);
        self.sync_profiles();
        if let Some(Sel::File(p)) = &self.sel {
            if !p.exists() {
                self.select(None);
            }
        }
        self.info(format!("Found {} mod packages.", self.lib.installed.len()));
    }

    fn save(&mut self) -> bool {
        match self.lib.save(&self.locs, self.cfg.lock_after_save) {
            Ok(m) => {
                // The active profile follows what was last saved to the game.
                match profiles::write(&profiles::dir(), &self.cfg.active_profile, &self.lib) {
                    Ok(()) => self.info(m),
                    Err(e) => self.error(format!("{m} But the profile “{}” couldn't be updated: {e}", self.cfg.active_profile)),
                }
                true
            }
            Err(e) => {
                self.error(e);
                false
            }
        }
    }

    // ───────────────────────────── Profiles ─────────────────────────────

    /// Read the profile list and make sure the active one exists (a first start makes "Default"
    /// from the game's current order). Only once the game's data folder is known, so an empty
    /// order is never stored as someone's Default.
    fn sync_profiles(&mut self) {
        if self.locs.data_dir.is_none() {
            return;
        }
        let dir = profiles::dir();
        match profiles::ensure_active(&dir, &self.cfg.active_profile, &self.lib) {
            Ok(name) if name != self.cfg.active_profile => self.set_active_profile(name),
            Ok(_) => {}
            Err(e) => self.error(format!("Couldn't create the Default profile: {e}")),
        }
        self.profiles = profiles::list(&dir);
    }

    fn set_active_profile(&mut self, name: String) {
        self.cfg.active_profile = name;
        if let Err(e) = self.cfg.save() {
            self.error(format!("Couldn't store settings: {e}"));
        }
    }

    /// Load a profile's order and write it to the game straight away.
    fn switch_profile(&mut self, name: String) {
        let missing = match self.lib.import_order(&profiles::path(&profiles::dir(), &name)) {
            Ok(n) => n,
            Err(e) => {
                // import_order fails before touching the list, so nothing changed.
                self.error(format!("Couldn't open the profile “{name}”: {e}"));
                return;
            }
        };
        // The list now shows this profile's order, so it's the active one even if writing to the
        // game fails below; a later Save order then stores this order under the right name.
        self.set_active_profile(name.clone());
        self.select(None);
        if !self.save() {
            return;
        }
        if missing > 0 {
            self.error(format!("Switched to “{name}”, but {missing} of its mods aren't installed (shown in red)."));
        } else {
            self.info(format!("Switched to “{name}” and saved its order to the game."));
        }
    }

    fn profile_menu(&mut self, ui: &mut egui::Ui) {
        let active = self.cfg.active_profile.clone();
        let label = if active.is_empty() { "Profiles".to_string() } else { active.clone() };
        let enabled = self.locs.data_dir.is_some();
        ui.add_enabled_ui(enabled, |ui| {
            ui.menu_button(format!("👤  {label}"), |ui| {
                for name in self.profiles.clone() {
                    let is_active = name == active;
                    let text = if is_active { format!("✓  {name}") } else { format!("     {name}") };
                    if ui.add_enabled(!is_active, egui::Button::new(text)).clicked() {
                        ui.close();
                        if self.lib.dirty {
                            self.confirm = Some(Confirm::SwitchProfile(name));
                        } else {
                            self.switch_profile(name);
                        }
                    }
                }
                ui.separator();
                if ui.button("New profile from this order…").clicked() {
                    ui.close();
                    self.profile_prompt = Some(ProfilePrompt { action: ProfileAction::New, name: String::new(), error: None });
                }
                if ui.button(format!("Rename “{active}”…")).clicked() {
                    ui.close();
                    self.profile_prompt = Some(ProfilePrompt { action: ProfileAction::Rename(active.clone()), name: active.clone(), error: None });
                }
                let others: Vec<String> = self.profiles.iter().filter(|n| **n != active).cloned().collect();
                ui.add_enabled_ui(!others.is_empty(), |ui| {
                    ui.menu_button("Delete…", |ui| {
                        for name in others {
                            if ui.button(&name).clicked() {
                                ui.close();
                                self.confirm = Some(Confirm::DeleteProfile(name));
                            }
                        }
                    });
                })
                .response
                .on_disabled_hover_text("The active profile can't be deleted. Switch to another one first.");
            })
            .response
            .on_hover_text("Profiles are named load orders. Pick one to apply it to the game; Save order updates the active one.");
        });
    }

    fn profile_window(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.profile_prompt.take() else { return };
        let title = match &p.action {
            ProfileAction::New => "New profile",
            ProfileAction::Rename(_) => "Rename profile",
        };
        let mut answer = None;
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                if matches!(p.action, ProfileAction::New) {
                    ui.label("The new profile starts with the load order shown now.");
                }
                let r = ui.text_edit_singleline(&mut p.name);
                if !r.has_focus() && !r.lost_focus() && answer.is_none() {
                    r.request_focus();
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    answer = Some(true);
                }
                if let Some(e) = &p.error {
                    ui.label(RichText::new(e).color(RED));
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new("OK").color(MIDNIGHT)).fill(MOON)).clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        answer = Some(false);
                    }
                });
            });
        match answer {
            None => self.profile_prompt = Some(p),
            Some(false) => {}
            Some(true) => {
                let dir = profiles::dir();
                let except = match &p.action {
                    ProfileAction::Rename(old) => Some(old.as_str()),
                    ProfileAction::New => None,
                };
                let result = profiles::validate_name(&dir, &p.name, except).and_then(|name| match &p.action {
                    ProfileAction::New => profiles::write(&dir, &name, &self.lib).map(|()| (name, None)),
                    ProfileAction::Rename(old) => profiles::rename(&dir, old, &name).map(|()| (name, Some(old.clone()))),
                });
                match result {
                    Err(e) => {
                        p.error = Some(e);
                        self.profile_prompt = Some(p);
                    }
                    Ok((name, None)) => {
                        // Same order as the game (plus any unsaved changes), so only the name moves.
                        self.set_active_profile(name.clone());
                        self.profiles = profiles::list(&dir);
                        self.info(format!("Made the profile “{name}”. It's now active."));
                    }
                    Ok((name, Some(old))) => {
                        if self.cfg.active_profile == old {
                            self.set_active_profile(name.clone());
                        }
                        self.profiles = profiles::list(&dir);
                        self.info(format!("Renamed “{old}” to “{name}”."));
                    }
                }
            }
        }
    }

    /// Copy/unpack mods in the background; the progress window shows while it runs.
    fn add_mods(&mut self, ctx: &egui::Context, files: Vec<PathBuf>) {
        let Some(dir) = self.locs.mods_dir() else {
            self.error("Choose the game's data folder in Settings before adding mods.");
            return;
        };
        if files.is_empty() {
            return;
        }
        if self.import_job.is_some() || self.pack_preview.is_some() {
            self.import_queue.extend(files);
            return;
        }
        // A multiplayer pack opens its own import window; anything else waits until that's done.
        if let Some(i) = files.iter().position(|p| pack::is_pack(p)) {
            let mut files = files;
            let pack = files.remove(i);
            self.import_queue.extend(files);
            self.read_pack(ctx, pack);
            return;
        }
        let total = files.len();
        self.start_job(ctx, "Adding mods…", move |progress| {
            JobDone::Mods(mods::import_files_with_progress(&files, &dir, |i, name| progress(i, total, name)))
        });
    }

    /// Run `work` on a background thread; the progress window shows while it runs.
    fn start_job(&mut self, ctx: &egui::Context, title: &'static str, work: impl FnOnce(&mut dyn FnMut(usize, usize, &str)) -> JobDone + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let (ptx, pctx) = (tx.clone(), ctx.clone());
            let mut progress = move |i: usize, total: usize, name: &str| {
                let _ = ptx.send(ImportMsg::Progress(i, total, name.to_string()));
                pctx.request_repaint();
            };
            let done = work(&mut progress);
            let _ = tx.send(ImportMsg::Finished(done));
            ctx.request_repaint();
        });
        self.import_job = Some(ImportJob { rx, title, total: 0, index: 0, current: String::new() });
    }

    fn poll_import(&mut self, ctx: &egui::Context) {
        let Some(job) = &mut self.import_job else { return };
        let mut finished = None;
        while let Ok(msg) = job.rx.try_recv() {
            match msg {
                ImportMsg::Progress(i, total, name) => {
                    job.index = i;
                    job.total = total;
                    job.current = name;
                }
                ImportMsg::Finished(done) => finished = Some(done),
            }
        }
        let Some(done) = finished else { return };
        self.import_job = None;
        match done {
            JobDone::Mods(result) => self.finish_import(result),
            JobDone::PackRead(Ok(preview)) => self.pack_preview = Some(preview),
            JobDone::PackRead(Err(e)) => self.error(format!("Couldn't open that pack: {e}")),
            JobDone::PackExported(Ok(path)) => self.info(format!("Pack saved to {}. Send it to your co-op group; they import it from 👥 Multiplayer.", path.display())),
            JobDone::PackExported(Err(e)) => self.error(format!("Couldn't export the pack: {e}")),
            JobDone::PackInstalled(result) => self.finish_pack_install(result),
        }
        if self.pack_preview.is_none() {
            let next = std::mem::take(&mut self.import_queue);
            self.add_mods(ctx, next);
        }
    }

    fn import_window(&self, ctx: &egui::Context) {
        let Some(job) = &self.import_job else { return };
        egui::Modal::new(egui::Id::unique("import-progress")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(22.0).color(MOON));
                ui.label(RichText::new(job.title).size(17.0).strong().color(MOON));
            });
            ui.add_space(8.0);
            let shown = (job.index + 1).min(job.total);
            ui.add(
                egui::ProgressBar::new(job.index as f32 / job.total.max(1) as f32)
                    .fill(MOON_DIM)
                    .text(format!("{shown} of {}", job.total)),
            );
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(&job.current).small().color(TEXT_DIM)).truncate());
            if !self.import_queue.is_empty() {
                ui.label(RichText::new(format!("{} more waiting", self.import_queue.len())).small().color(TEXT_DIM));
            }
            if job.title == "Adding mods…" {
                ui.label(RichText::new("Big .rar and .7z files can take a few seconds each.").small().color(TEXT_DIM));
            }
        });
    }

    fn finish_import(&mut self, result: mods::ImportResult) {
        let mods::ImportResult { done, errs, .. } = result;
        self.lib = Library::scan(&self.locs);
        let mut turned_on = 0;
        for name in &done {
            let uuid = self.lib.installed.iter().find(|m| &m.file_name == name).and_then(|m| m.uuid()).map(str::to_string);
            if let Some(u) = uuid {
                if self.lib.active_pos(&u).is_none() {
                    self.lib.activate(&u, None);
                    turned_on += 1;
                }
                self.select(Some(Sel::Mod(u)));
            }
        }
        if !errs.is_empty() {
            self.error(format!("Added {}; problems: {}", done.len(), errs.join("; ")));
        } else {
            self.info(format!(
                "Added {} package(s){}. Press Save order to apply.",
                done.len(),
                if turned_on > 0 { format!(", {turned_on} turned on at the end of the order") } else { String::new() }
            ));
        }
        // Downloads often hold several alternative versions of one mod: point to the chooser.
        let new_dupes = self
            .lib
            .duplicates
            .iter()
            .filter(|g| g.iter().any(|&i| done.contains(&self.lib.installed[i].file_name)))
            .count();
        if new_dupes > 0 {
            self.info(format!(
                "Added {} package(s). The download had several versions of the same mod: choose the one you want at the top.",
                done.len()
            ));
        }
    }

    // ───────────────────────────── Multiplayer packs ─────────────────────────────

    fn multiplayer_menu(&mut self, ui: &mut egui::Ui) {
        let ready = self.locs.mods_dir().is_some();
        ui.menu_button("👥  Multiplayer", |ui| {
            if ui.add_enabled(ready, egui::Button::new("Export pack…"))
                .on_hover_text("Save your active mods, their exact versions and the load order as one file for your co-op group")
                .clicked()
            {
                ui.close();
                self.pack_export = Some(true);
            }
            if ui.add_enabled(ready, egui::Button::new("Import pack…"))
                .on_hover_text("Install a pack someone sent you as a new profile: a MoonLantern pack or a BG3 Mod Manager zip (you can also drop it on this window)")
                .clicked()
            {
                ui.close();
                if let Some(p) = rfd::FileDialog::new().add_filter("MoonLantern pack", &["zip"]).set_title("Import multiplayer pack").pick_file() {
                    self.add_mods(ui.ctx(), vec![p]);
                }
            }
        })
        .response
        .on_hover_text("Share your exact mod setup with your co-op group");
    }

    /// Read and check a pack in the background, then show what importing it would change.
    fn read_pack(&mut self, ctx: &egui::Context, path: PathBuf) {
        let locs = self.locs.clone();
        let dir = profiles::dir();
        self.start_job(ctx, "Checking pack…", move |progress| {
            JobDone::PackRead(pack::read_manifest(&path, &mut *progress).map(|manifest| {
                let items = pack::plan(&manifest, &Library::scan(&locs), progress);
                let name = profiles::unique_name(&dir, &manifest.name);
                PackPreview { path, manifest, items, name, error: None }
            }))
        });
    }

    fn pack_export_window(&mut self, ctx: &egui::Context) {
        let Some(mut include) = self.pack_export else { return };
        let overrides = self.lib.overrides();
        let installed: Vec<&mods::InstalledMod> = self
            .lib
            .active
            .iter()
            .filter_map(|a| self.lib.find_installed(&a.uuid))
            .chain(overrides.iter().map(|&i| &self.lib.installed[i]))
            .collect();
        let size: u64 = installed.iter().map(|m| m.size).sum();
        let not_installed = self.lib.active.len() + overrides.len() - installed.len();
        let mut answer = None;
        egui::Window::new("Export multiplayer pack")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.label(format!(
                    "Packs the {} active mods in load order{}, with their exact versions, so your co-op group can import the same setup.",
                    self.lib.active.len(),
                    if overrides.is_empty() { String::new() } else { format!(" and {} always-loaded package(s)", overrides.len()) }
                ));
                if self.lib.dirty {
                    ui.label(RichText::new("It uses the order shown, including changes you haven't saved.").small().color(TEXT_DIM));
                }
                if not_installed > 0 {
                    ui.label(RichText::new(format!("{not_installed} mod(s) in the order aren't installed. Install them or turn them off first.")).color(RED));
                }
                ui.label(RichText::new("Friends on Windows can load it in BG3 Mod Manager too: File → Import Order & Mods from Archive (not Import Mod…). Only MoonLantern checks the exact versions.").small().color(TEXT_DIM));
                ui.add_space(6.0);
                ui.radio_value(&mut include, true, format!("Load order + mod files ({})", human_size(size)));
                ui.radio_value(&mut include, false, "Load order only (small; friends need the same mods already)");
                ui.label(
                    RichText::new(if include {
                        "Share packs only with your co-op group. Mods belong to their authors; check each mod's permissions."
                    } else {
                        "Only the list goes in the pack. The others download the mods themselves; importing checks that their versions match."
                    })
                    .small()
                    .color(TEXT_DIM),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.add_enabled(not_installed == 0, egui::Button::new(RichText::new("Export…").color(MIDNIGHT)).fill(MOON)).clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        answer = Some(false);
                    }
                });
            });
        match answer {
            None => self.pack_export = Some(include),
            Some(false) => self.pack_export = None,
            Some(true) => {
                self.pack_export = None;
                let name = if self.cfg.active_profile.is_empty() { "My mods".to_string() } else { self.cfg.active_profile.clone() };
                let Some(path) = rfd::FileDialog::new()
                    .add_filter("MoonLantern pack", &["zip"])
                    .set_file_name(pack::file_name(&name))
                    .set_title("Export multiplayer pack")
                    .save_file()
                else {
                    return;
                };
                // Pack exactly the order shown, read from a fresh scan on the background thread.
                let (locs, order) = (self.locs.clone(), self.lib.active.clone());
                // Even without the files, every mod is read once to fingerprint its exact version.
                let title = if include { "Packing mods…" } else { "Checking mod versions…" };
                self.start_job(ctx, title, move |progress| {
                    let mut lib = Library::scan(&locs);
                    lib.active = order;
                    JobDone::PackExported(pack::export(&lib, &name, include, &path, progress).map(|()| path))
                });
            }
        }
    }

    fn pack_preview_window(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.pack_preview.take() else { return };
        let count = |f: &dyn Fn(&pack::Status) -> bool| p.items.iter().filter(|i| f(&i.status)).count();
        let (new, same) = (count(&|s| *s == pack::Status::New), count(&|s| *s == pack::Status::Same));
        let list = |ui: &mut egui::Ui, f: &dyn Fn(&pack::Status) -> bool, color: Color32| {
            for i in p.items.iter().filter(|i| f(&i.status)) {
                ui.label(RichText::new(format!("   • {}  ({})", i.name, i.file)).small().color(color));
                // Name the installed files that go to the trash: they may be named differently.
                if let pack::Status::Replace(old) = &i.status {
                    let names: Vec<String> = old.iter().map(|o| o.file_name().map_or_else(|| o.display().to_string(), |n| n.to_string_lossy().into_owned())).collect();
                    ui.label(RichText::new(format!("        replaces your {}", names.join(", "))).small().color(TEXT_DIM));
                }
            }
        };
        let replace = |s: &pack::Status| matches!(s, pack::Status::Replace(_));
        let missing = |s: &pack::Status| *s == pack::Status::Missing;
        let different = |s: &pack::Status| *s == pack::Status::Different;
        let needs_se = p.manifest.needs_script_extender && self.locs.script_extender_installed() == Some(false);
        let mut answer = None;
        egui::Window::new("Import multiplayer pack")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_max_width(480.0);
                let m = &p.manifest;
                ui.label(RichText::new(if m.name.is_empty() { "Multiplayer pack" } else { &m.name }).size(17.0).strong().color(MOON));
                ui.label(RichText::new(format!(
                    "{} mods in load order{}. Made with {}.",
                    m.mods.len(),
                    if m.files.is_empty() { String::new() } else { format!(", {} other package file(s)", m.files.len()) },
                    m.made_with
                )).small().color(TEXT_DIM));
                if !m.includes_files {
                    ui.label(RichText::new("This pack has only the mod list, not the files.").small().color(AMBER));
                }
                if m.from_bg3mm() {
                    ui.label(RichText::new("BG3 Mod Manager doesn't export always-loaded mods (overrides). If the sender uses any, ask them to send those files separately.").small().color(AMBER));
                }
                ui.add_space(6.0);
                egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    if new > 0 {
                        ui.label(format!("{new} will be installed."));
                    }
                    if same > 0 {
                        ui.label(format!("{same} already installed with the same version."));
                    }
                    if count(&replace) > 0 {
                        ui.label(RichText::new(format!("{} have a different version installed. The pack's version replaces it (the old file goes to the trash), and your other profiles will use it too:", count(&replace))).color(AMBER));
                        list(ui, &replace, AMBER);
                    }
                    if count(&different) > 0 {
                        ui.label(RichText::new(format!("{} have a different version installed. Get the version your group uses to match exactly:", count(&different))).color(AMBER));
                        list(ui, &different, AMBER);
                    }
                    if count(&missing) > 0 {
                        ui.label(RichText::new(format!("{} aren't installed and aren't in the pack. Download them, then import again:", count(&missing))).color(RED));
                        list(ui, &missing, RED);
                    }
                });
                if needs_se {
                    ui.label(RichText::new("Some of these mods need Script Extender, which isn't installed. Install it from the Script Extender button.").color(AMBER));
                }
                ui.add_space(8.0);
                ui.label("New profile name:");
                ui.text_edit_singleline(&mut p.name);
                if let Some(e) = &p.error {
                    ui.label(RichText::new(e).color(RED));
                }
                if self.lib.dirty {
                    ui.label(RichText::new("The changes you haven't saved will be lost.").small().color(AMBER));
                }
                ui.label(RichText::new("The new profile becomes active and its order is saved to the game (the old order is backed up).").small().color(TEXT_DIM));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new("Import as new profile").color(MIDNIGHT)).fill(MOON)).clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        answer = Some(false);
                    }
                });
            });
        match answer {
            None => self.pack_preview = Some(p),
            Some(false) => {
                let next = std::mem::take(&mut self.import_queue);
                self.add_mods(ctx, next);
            }
            Some(true) => {
                let Some(dir) = self.locs.mods_dir() else {
                    self.error("Choose the game's data folder in Settings first.");
                    return;
                };
                match profiles::validate_name(&profiles::dir(), &p.name, None) {
                    Err(e) => {
                        p.error = Some(e);
                        self.pack_preview = Some(p);
                    }
                    Ok(name) => {
                        p.name = name;
                        self.start_job(ctx, "Installing pack…", move |progress| {
                            JobDone::PackInstalled(pack::install(&p.path, &p.manifest, &p.items, &dir, progress).map(|n| (p, n)))
                        });
                    }
                }
            }
        }
    }

    /// The pack's files are in place: make its profile and apply it like any profile switch.
    fn finish_pack_install(&mut self, result: Result<(PackPreview, usize), String>) {
        let (p, installed) = match result {
            Ok(r) => r,
            Err(e) => {
                self.lib = Library::scan(&self.locs);
                self.error(format!("Couldn't import the pack: {e}"));
                return;
            }
        };
        let kept = std::mem::take(&mut self.lib.active);
        self.lib = Library::scan(&self.locs);
        self.lib.active = p.manifest.order();
        let dir = profiles::dir();
        if let Err(e) = profiles::write(&dir, &p.name, &self.lib) {
            self.lib.active = kept;
            self.error(format!("Installed {installed} package(s), but couldn't make the profile “{}”: {e}", p.name));
            return;
        }
        self.profiles = profiles::list(&dir);
        self.switch_profile(p.name.clone());
        if matches!(&self.status, Some((_, false))) {
            let different = p.items.iter().filter(|i| i.status == pack::Status::Different).count();
            self.info(format!(
                "Imported the pack as “{}”: {installed} package(s) installed, order saved to the game.{}",
                p.name,
                if different > 0 { format!(" {different} mod(s) are a different version than the pack's.") } else { String::new() }
            ));
        }
    }

    fn launch(&mut self) {
        if self.lib.dirty && !self.save() {
            return;
        }
        if open_path(format!("steam://rungameid/{}", paths::STEAM_APP_ID).as_ref()) {
            self.info("Starting the game through Steam…");
        } else {
            self.error("Couldn't ask Steam to start the game (xdg-open is missing).");
        }
    }

    // ───────────────────────────── top bar ─────────────────────────────

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        // Wide: one row. Medium: actions wrap onto a second row. Narrow: everything wraps under the logo.
        // The choice uses the buttons' measured widths, so adding or relabelling a button can't make them overlap.
        let width = ui.available_width();
        let gap = ui.spacing().item_spacing.x;
        let logo = natural_width(ui, |ui| self.top_logo(ui));
        let actions = natural_width(ui, |ui| self.top_actions(ui));
        let main = natural_width(ui, |ui| self.top_main_buttons(ui, false));
        let main_on_top = logo + gap + main <= width;
        let one_row = logo + 18.0 + gap + actions + gap + main <= width;
        ui.horizontal(|ui| {
            self.top_logo(ui);
            if one_row {
                ui.add_space(18.0);
                self.top_actions(ui);
            }
            if main_on_top {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.top_main_buttons(ui, true));
            }
        });
        if !one_row {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if !main_on_top {
                    self.top_main_buttons(ui, false);
                    ui.separator();
                }
                self.top_actions(ui);
            });
        }
        ui.add_space(6.0);
    }

    fn top_logo(&self, ui: &mut egui::Ui) {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            // Horizontal lockup, Moonlight on Midnight; 164 px wide keeps it above the 160 px minimum.
            let h = 31.0;
            let size = self.logo.size_vec2();
            ui.add(egui::Image::new((self.logo.id(), Vec2::new(h * size.x / size.y, h))));
            ui.label(RichText::new("Baldur's Gate 3 mod manager for Linux").small().color(TEXT_DIM));
        });
    }

    /// Save, Reload, Add mods, Orders, Mods folder.
    fn top_actions(&mut self, ui: &mut egui::Ui) {
        let dirty = self.lib.dirty;
        let save = egui::Button::new(RichText::new("💾  Save order").color(if dirty { MIDNIGHT } else { TEXT }))
            .fill(if dirty { MOON } else { BUTTON });
        if ui.add_enabled(self.locs.data_dir.is_some(), save)
            .on_hover_text("Write the active mods and their order to the game (Ctrl+S)")
            .clicked()
        {
            self.save();
        }
        self.profile_menu(ui);
        if ui.button("🔄  Reload").on_hover_text("Read the Mods folder and the game's order again").clicked() {
            if self.lib.dirty {
                self.confirm = Some(Confirm::Reload);
            } else {
                self.reload();
            }
        }
        if ui.button("➕  Add mods…").on_hover_text("Copy .pak mods, or .zip/.7z/.rar archives with mods inside, into the game (you can also drop files on this window)").clicked() {
            if let Some(files) = rfd::FileDialog::new().add_filter("Mods", &["pak", "zip", "7z", "rar"]).set_title("Add mods").pick_files() {
                self.add_mods(ui.ctx(), files);
            }
        }
        ui.menu_button("📋  Orders", |ui| {
            if ui.button("Save this order to a file…").on_hover_text("Keep a copy of this order, e.g. before trying something new. To share with friends, use 👥 Multiplayer → Export pack…").clicked() {
                ui.close();
                if let Some(p) = rfd::FileDialog::new().add_filter("Load order", &["json"]).set_file_name("my-load-order.json").save_file() {
                    match self.lib.export_order(&p) {
                        Ok(()) => self.info(format!("Order saved to {}", p.display())),
                        Err(e) => self.error(format!("Couldn't save the order: {e}")),
                    }
                }
            }
            if ui.button("Load an order from a file…").on_hover_text("A MoonLantern or BG3 Mod Manager order (.json), or the game's modsettings.lsx").clicked() {
                ui.close();
                if let Some(p) = rfd::FileDialog::new().add_filter("Load order", &["json", "lsx"]).pick_file() {
                    match self.lib.import_order(&p) {
                        Ok(0) => self.info("Order loaded. Press Save order to apply."),
                        Ok(n) => self.error(format!("Order loaded, but {n} of its mods aren't installed (shown in red).")),
                        Err(e) => self.error(format!("Couldn't load that order: {e}")),
                    }
                }
            }
            if ui.button("Copy order as text").clicked() {
                ui.close();
                let text: Vec<String> = self.lib.active.iter().enumerate().map(|(i, m)| format!("{}. {}", i + 1, m.name)).collect();
                ui.ctx().copy_text(text.join("\n"));
                self.info("Order copied to the clipboard.");
            }
            ui.separator();
            if ui.button("Open backups folder").clicked() {
                ui.close();
                let d = paths::config_dir().join("backups");
                let _ = std::fs::create_dir_all(&d);
                open_path(d.as_os_str());
            }
        });
        self.multiplayer_menu(ui);
        if ui.add_enabled(self.locs.mods_dir().is_some(), egui::Button::new("📂  Mods folder")).clicked() {
            if let Some(d) = self.locs.mods_dir() {
                let _ = std::fs::create_dir_all(&d);
                open_path(d.as_os_str());
            }
        }
    }

    /// Play, Script Extender, Settings (and the app-update button). `right_to_left`: placed from
    /// the right edge, so they're added in reverse.
    fn top_main_buttons(&mut self, ui: &mut egui::Ui, right_to_left: bool) {
        let order: [u8; 4] = if right_to_left { [0, 1, 2, 3] } else { [3, 2, 1, 0] };
        for which in order {
            match which {
                0 => {
                if ui.button("⚙  Settings").clicked() {
                    self.settings = Some(self.cfg.clone());
                }
                }
                1 => {
                let update = self.se_update_available();
                let label = if update { "⬆  Script Extender update" } else { "🔧  Script Extender" };
                let mut b = egui::Button::new(RichText::new(label).color(if update { MIDNIGHT } else { TEXT }));
                if update {
                    b = b.fill(AMBER);
                }
                if ui.add(b).on_hover_text("Install, update or remove the Script Extender").clicked() {
                    self.se_open = true;
                }
                }
                2 => {
                let play = egui::Button::new(RichText::new("▶  Play").strong().color(MIDNIGHT)).fill(MOON);
                if ui.add(play).on_hover_text("Save if needed, then start the game through Steam").clicked() {
                    self.launch();
                }
                }
                _ => {
                if let Some(rel) = &self.app_update {
                    let label = if self.app_updated.is_some() { "↻  Restart to update".to_string() } else { format!("⬆  MoonLantern {}", rel.version) };
                    let b = egui::Button::new(RichText::new(label).strong().color(MIDNIGHT)).fill(GREEN);
                    if ui.add(b).on_hover_text("A new version of MoonLantern is available").clicked() {
                        self.app_update_open = true;
                    }
                }
                }
            }
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let narrow = ui.available_width() < 900.0;
        ui.horizontal_wrapped(|ui| {
            let dot = |ui: &mut egui::Ui, ok: bool, text: &str, hover: String| {
                ui.label(RichText::new("●").color(if ok { GREEN } else { RED }));
                ui.label(RichText::new(text).small()).on_hover_text(hover);
                ui.add_space(8.0);
            };
            match &self.locs.game_dir {
                Some(g) => dot(ui, true, "Game found", g.display().to_string()),
                None => dot(ui, false, "Game not found", "Set the game folder in Settings".into()),
            }
            match &self.locs.data_dir {
                Some(d) => dot(ui, true, "Mod folders found", d.display().to_string()),
                None => dot(ui, false, "Mod folders not found", "Start the game once, or set the folder in Settings".into()),
            }
            match self.locs.script_extender_installed() {
                Some(true) => dot(ui, true, "Script Extender installed", format!("Steam launch option needed with Proton:\n{}", se::LAUNCH_OPTION)),
                _ => dot(ui, false, "No Script Extender", "Some mods need it. Use the Script Extender button to install it.".into()),
            }
            if let Some(p) = self.locs.modsettings() {
                if mods::is_read_only(&p) {
                    ui.label(RichText::new("🔒 order file locked").small().color(AMBER))
                        .on_hover_text("The order file is read-only, so the game can't reset it");
                }
            }
            if !narrow {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.status_message(ui));
            }
        });
        if narrow {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.status_message(ui));
        }
    }

    /// The version (opens About) and the latest status message.
    fn status_message(&mut self, ui: &mut egui::Ui) {
        let version = egui::Label::new(RichText::new(concat!("MoonLantern v", env!("CARGO_PKG_VERSION"))).small().color(TEXT_DIM)).sense(Sense::click());
        if ui.add(version).on_hover_text("About MoonLantern").clicked() {
            self.about_open = true;
        }
        if let Some((msg, err)) = &self.status {
            ui.add(egui::Label::new(RichText::new(msg).color(if *err { RED } else { TEXT_DIM })).truncate());
        }
    }

    // ───────────────────────────── lists ─────────────────────────────

    /// Select one thing (or nothing), dropping any multi-selection.
    fn select(&mut self, sel: Option<Sel>) {
        self.picked = match &sel {
            Some(Sel::Mod(u)) => vec![u.clone()],
            _ => Vec::new(),
        };
        if let Some(Sel::Mod(u)) = &sel {
            self.picked_list = if self.lib.active_pos(u).is_some() { List::Active } else { List::Inactive };
        }
        self.sel = sel;
    }

    /// A mod row was clicked: plain click selects it, Ctrl adds or removes it, Shift selects
    /// everything from the last clicked mod to this one. `shown` is the list's visible rows, in order.
    fn click_mod(&mut self, list: List, shown: &[String], uuid: String, mods: egui::Modifiers) {
        let same_list = self.picked_list == list && !self.picked.is_empty();
        let anchor = match &self.sel {
            Some(Sel::Mod(a)) if same_list => shown.iter().position(|u| u == a),
            _ => None,
        };
        let here = shown.iter().position(|u| *u == uuid);
        if let (true, Some(a), Some(h)) = (mods.shift, anchor, here) {
            let range = shown[a.min(h)..=a.max(h)].to_vec();
            if mods.command {
                for u in range {
                    if !self.picked.contains(&u) {
                        self.picked.push(u);
                    }
                }
            } else {
                self.picked = range;
            }
            // The anchor stays where it is, so another Shift-click measures from the same mod.
        } else if mods.command && same_list {
            if let Some(i) = self.picked.iter().position(|u| *u == uuid) {
                self.picked.remove(i);
                if self.sel == Some(Sel::Mod(uuid)) {
                    self.sel = self.picked.last().cloned().map(Sel::Mod);
                }
            } else {
                self.picked.push(uuid.clone());
                self.sel = Some(Sel::Mod(uuid));
            }
        } else {
            self.select(Some(Sel::Mod(uuid)));
        }
    }

    /// The selected mods that are in `list`, in the order they're shown there.
    fn picked_in(&self, list: List, order: &[String]) -> Vec<String> {
        if self.picked_list != list {
            return Vec::new();
        }
        order.iter().filter(|u| self.picked.contains(u)).cloned().collect()
    }

    /// What dragging this row carries: the whole selection if the row is part of it, else just the row.
    fn drag_payload(group: &[String], uuid: &str, name: &str) -> Drag {
        if group.len() > 1 && group.iter().any(|u| u == uuid) {
            Drag { uuids: group.to_vec(), label: format!("{} mods", group.len()) }
        } else {
            Drag { uuids: vec![uuid.to_string()], label: name.to_string() }
        }
    }

    /// One mod row. Returns the row's response.
    #[allow(clippy::too_many_arguments)]
    fn row(
        ui: &mut egui::Ui,
        id: egui::Id,
        number: Option<usize>,
        name: &str,
        sub: &str,
        selected: bool,
        badges: &[(String, Color32)],
        missing: bool,
    ) -> egui::Response {
        let w = ui.available_width();
        let (_, rect) = ui.allocate_space(Vec2::new(w, ROW_HEIGHT));
        let resp = ui.interact(rect, id, Sense::click_and_drag());
        if ui.is_rect_visible(rect) {
            let p = ui.painter();
            let fill = if selected { MOON_DIM } else if resp.hovered() { ROW_HOVER } else { ROW };
            p.rect_filled(rect, 6.0, fill);
            if selected {
                p.rect_stroke(rect, 6.0, Stroke::new(1.0, MOON), StrokeKind::Inside);
            }
            let mut x = rect.left() + 10.0;
            if let Some(n) = number {
                p.text(Pos2::new(x + 18.0, rect.center().y), egui::Align2::RIGHT_CENTER, n.to_string(), FontId::monospace(12.0), TEXT_DIM);
                x += 28.0;
            }
            // badges, right to left
            let mut right = rect.right() - 8.0;
            for (text, color) in badges.iter().rev() {
                let galley = p.layout_no_wrap(text.clone(), FontId::proportional(11.0), *color);
                let br = Rect::from_min_size(Pos2::new(right - galley.size().x - 12.0, rect.center().y - 9.0), Vec2::new(galley.size().x + 12.0, 18.0));
                p.rect_stroke(br, 9.0, Stroke::new(1.0, *color), StrokeKind::Inside);
                p.galley(Pos2::new(br.left() + 6.0, br.center().y - galley.size().y / 2.0), galley, *color);
                right = br.left() - 6.0;
            }
            let clip = Rect::from_min_max(Pos2::new(x, rect.top()), Pos2::new(right, rect.bottom()));
            let p = p.with_clip_rect(clip.intersect(ui.clip_rect()));
            let name_color = if missing { RED } else { TEXT };
            p.text(Pos2::new(x, rect.top() + 7.0), egui::Align2::LEFT_TOP, name, FontId::proportional(14.5), name_color);
            p.text(Pos2::new(x, rect.top() + 25.0), egui::Align2::LEFT_TOP, sub, FontId::proportional(11.5), TEXT_DIM);
        }
        resp
    }

    fn list_header(ui: &mut egui::Ui, title: &str, count: usize, search: &mut String) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).size(16.0).strong());
            ui.label(RichText::new(count.to_string()).color(TEXT_DIM));
        });
        ui.add(egui::TextEdit::singleline(search).hint_text("🔍  Search by name or author").desired_width(f32::INFINITY));
        ui.add_space(2.0);
    }

    fn active_list(&mut self, ui: &mut egui::Ui) {
        Self::list_header(ui, "Load order", self.lib.active.len(), &mut self.search_active);
        let issues = self.lib.total_issues();
        if issues > 0 {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("⚠ {issues} problem(s) with requirements")).color(AMBER));
                if ui.small_button("Fix order").on_hover_text("Move requirements above the mods that need them").clicked() {
                    self.lib.sort_by_dependencies();
                }
                if ui.small_button("Turn on requirements").on_hover_text("Turn on installed mods that active mods need").clicked() {
                    let n = self.lib.activate_dependencies();
                    self.info(format!("Turned on {n} required mod(s)."));
                }
            });
        }

        // buttons: they work on every selected mod
        let order: Vec<String> = self.lib.active.iter().map(|m| m.uuid.clone()).collect();
        let group = self.picked_in(List::Active, &order);
        let first = group.first().and_then(|u| self.lib.active_pos(u));
        let last = group.last().and_then(|u| self.lib.active_pos(u));
        ui.horizontal_wrapped(|ui| {
            let en = !group.is_empty();
            let len = self.lib.active.len();
            if ui.add_enabled(en && first != Some(0), egui::Button::new("⏶")).on_hover_text("Move up").clicked() {
                self.lib.place(&group, first.unwrap() - 1);
            }
            if ui.add_enabled(en && last != Some(len.saturating_sub(1)), egui::Button::new("⏷")).on_hover_text("Move down").clicked() {
                self.lib.place(&group, last.unwrap() + 2);
            }
            if ui.add_enabled(en, egui::Button::new("To top")).clicked() {
                self.lib.place(&group, 0);
            }
            if ui.add_enabled(en, egui::Button::new("To bottom")).clicked() {
                self.lib.place(&group, len);
            }
            if ui.add_enabled(en, egui::Button::new("Turn off ➡")).clicked() {
                self.lib.deactivate_uuids(&group);
            }
            if ui.add_enabled(len > 0, egui::Button::new("Turn all off")).clicked() {
                self.lib.deactivate_all();
            }
        });

        let drag = egui::DragAndDrop::payload::<Drag>(ui.ctx());
        let pointer = ui.ctx().pointer_latest_pos();
        let mut rows: Vec<(usize, Rect)> = Vec::new();
        let mut actions: Vec<Box<dyn FnOnce(&mut Self)>> = Vec::new();
        let mut shown: Vec<String> = Vec::new();
        let mut clicked: Option<(String, egui::Modifiers)> = None;
        let frame_rect = ui.available_rect_before_wrap();

        egui::ScrollArea::vertical().id_salt("active").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            if self.lib.active.is_empty() {
                ui.add_space(20.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("No active mods").color(TEXT_DIM));
                    ui.label(RichText::new("Double-click a mod on the right, or drag it here.").small().color(TEXT_DIM));
                });
            }
            for pos in 0..self.lib.active.len() {
                let m = &self.lib.active[pos];
                let inst = self.lib.find_installed(&m.uuid);
                let author = inst.and_then(|i| i.meta.as_ref()).map(|m| m.author.as_str()).unwrap_or("");
                if !matches(&self.search_active, m, author) {
                    continue;
                }
                let version = inst.and_then(|i| i.meta.as_ref()).map(|x| version_string(&x.module.version64)).unwrap_or_else(|| version_string(&m.version64));
                let mut sub = String::new();
                if !author.is_empty() {
                    sub.push_str(&format!("by {author}"));
                }
                if !version.is_empty() {
                    if !sub.is_empty() {
                        sub.push_str("  ·  ");
                    }
                    sub.push_str(&format!("v{version}"));
                }
                let mut badges = Vec::new();
                let missing = inst.is_none();
                if missing {
                    sub = "Not installed — add its .pak file or turn it off".into();
                }
                if inst.is_some_and(|i| i.needs_script_extender) {
                    badges.push(("SE".to_string(), BLUE));
                }
                let n = self.lib.dep_issues(pos).len();
                if n > 0 {
                    badges.push((format!("⚠ {n}"), AMBER));
                }
                let name = if m.name.is_empty() { m.folder.clone() } else { m.name.clone() };
                let selected = group.contains(&m.uuid);
                let resp = Self::row(ui, egui::Id::unique(("active", &m.uuid)), Some(pos + 1), &name, &sub, selected, &badges, missing);
                resp.dnd_set_drag_payload(Self::drag_payload(&group, &m.uuid, &name));
                let uuid = m.uuid.clone();
                shown.push(uuid.clone());
                if resp.double_clicked() {
                    actions.push(Box::new(move |s| s.lib.deactivate(pos)));
                } else if resp.clicked() {
                    clicked = Some((uuid, ui.input(|i| i.modifiers)));
                }
                rows.push((pos, resp.rect));
            }
            ui.add_space(40.0);
        });
        for a in actions {
            a(self);
        }
        if let Some((uuid, mods)) = clicked {
            self.click_mod(List::Active, &shown, uuid, mods);
        }

        // Drop target: where in the order would the dragged mod go?
        let clip = frame_rect;
        if let (Some(drag), Some(ptr)) = (drag, pointer) {
            if clip.contains(ptr) {
                let visible: Vec<&(usize, Rect)> = rows.iter().filter(|(_, r)| r.intersects(clip)).collect();
                let insert = visible
                    .iter()
                    .find(|(_, r)| r.center().y > ptr.y)
                    .map(|(i, _)| *i)
                    .unwrap_or_else(|| visible.last().map(|(i, _)| i + 1).unwrap_or(self.lib.active.len()));
                let y = rows
                    .iter()
                    .find(|(i, _)| *i == insert)
                    .map(|(_, r)| r.top() - 2.0)
                    .or_else(|| visible.last().map(|(_, r)| r.bottom() + 2.0))
                    .unwrap_or(clip.top() + 4.0);
                let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("dropline")));
                painter.line_segment([Pos2::new(clip.left(), y), Pos2::new(clip.right(), y)], Stroke::new(2.5, MOON));
                if ui.input(|i| i.pointer.any_released()) {
                    egui::DragAndDrop::clear_payload(ui.ctx());
                    self.lib.place(&drag.uuids, insert);
                    // The moved mods stay selected, now in the load order.
                    self.select(drag.uuids.first().cloned().map(Sel::Mod));
                    self.picked = drag.uuids.clone();
                }
            }
        }
    }

    /// Packages without mod info: they're always loaded and have no place in the order.
    /// Pinned below the inactive list, so a long list of inactive mods can't push them out of view.
    /// Returns false when the column is too short to pin them; the caller then lists them inline.
    fn always_loaded_pinned(&mut self, ui: &mut egui::Ui) -> bool {
        let n = self.lib.overrides().len();
        if n == 0 {
            return true;
        }
        let available = ui.available_height();
        if available < 220.0 {
            return false;
        }
        // Panels size themselves from the previous frame, so give it its height up front:
        // room for every row, but at most 40% of the column.
        let (margin, header) = (8.0, ui.spacing().interact_size.y + 6.0);
        let rows = (n as f32 * (ROW_HEIGHT + 4.0)).min(available * 0.4 - margin - header);
        let height = margin + header + rows;
        egui::Panel::bottom("always_loaded")
            .resizable(false)
            .size_range(height..=height)
            .frame(egui::Frame::new().inner_margin(egui::Margin { top: margin as i8, ..Default::default() }))
            .show(ui, |ui| self.always_loaded(ui, Some(rows)));
        true
    }

    /// The "Always loaded" heading and rows; with `scroll_height`, the rows scroll within that height.
    fn always_loaded(&mut self, ui: &mut egui::Ui, scroll_height: Option<f32>) {
        let overrides = self.lib.overrides();
        if overrides.is_empty() {
            return;
        }
        ui.label(RichText::new(format!("Always loaded ({})", overrides.len())).strong())
            .on_hover_text("These packages have no mod info. They replace game files directly and don't need a place in the order.");
        ui.add_space(2.0);
        let rows = |ui: &mut egui::Ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for i in overrides {
                let m = &self.lib.installed[i];
                let sub = match &m.error {
                    Some(e) => format!("Can't read: {e}"),
                    None => format!("Replaces game files  ·  {}", human_size(m.size)),
                };
                let selected = self.sel == Some(Sel::File(m.file.clone()));
                let resp = Self::row(ui, egui::Id::unique(("ovr", &m.file)), None, &m.file_name, &sub, selected, &[], m.error.is_some());
                if resp.clicked() {
                    let f = m.file.clone();
                    self.select(Some(Sel::File(f)));
                }
            }
        };
        match scroll_height {
            Some(h) => {
                egui::ScrollArea::vertical().id_salt("always_loaded").max_height(h).auto_shrink([false, true]).show(ui, rows);
            }
            None => rows(ui),
        }
    }

    fn inactive_list(&mut self, ui: &mut egui::Ui) {
        let inactive = self.lib.inactive();
        Self::list_header(ui, "Installed, not active", inactive.len(), &mut self.search_inactive);
        let order: Vec<String> = inactive.iter().filter_map(|&i| self.lib.installed[i].uuid().map(str::to_string)).collect();
        let group = self.picked_in(List::Inactive, &order);
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(!group.is_empty(), egui::Button::new("⬅ Turn on")).clicked() {
                self.lib.place(&group, self.lib.active.len());
            }
            if ui.add_enabled(!inactive.is_empty(), egui::Button::new("Turn all on")).clicked() {
                for i in &inactive {
                    if let Some(u) = self.lib.installed[*i].uuid().map(str::to_string) {
                        self.lib.activate(&u, None);
                    }
                }
            }
        });

        let pinned = self.always_loaded_pinned(ui);

        let drag = egui::DragAndDrop::payload::<Drag>(ui.ctx());
        let frame_rect = ui.available_rect_before_wrap();
        let mut actions: Vec<Box<dyn FnOnce(&mut Self)>> = Vec::new();
        let mut shown: Vec<String> = Vec::new();
        let mut clicked: Option<(String, egui::Modifiers)> = None;
        egui::ScrollArea::vertical().id_salt("inactive").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            if inactive.is_empty() {
                ui.add_space(20.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(if self.lib.installed.is_empty() { "No mods installed yet" } else { "Every mod is active" }).color(TEXT_DIM));
                    ui.label(RichText::new("Add .pak, .zip, .7z or .rar mods with “Add mods…”, or drop them on this window.").small().color(TEXT_DIM));
                });
            }
            for &i in &inactive {
                let m = &self.lib.installed[i];
                let meta = m.meta.as_ref().unwrap();
                if !matches(&self.search_inactive, &meta.module, &meta.author) {
                    continue;
                }
                let v = version_string(&meta.module.version64);
                let mut sub = if meta.author.is_empty() { m.file_name.clone() } else { format!("by {}", meta.author) };
                if !v.is_empty() {
                    sub.push_str(&format!("  ·  v{v}"));
                }
                let mut badges = Vec::new();
                if m.needs_script_extender {
                    badges.push(("SE".to_string(), BLUE));
                }
                let uuid = meta.module.uuid.clone();
                let selected = group.contains(&uuid);
                let resp = Self::row(ui, egui::Id::unique(("inactive", &m.file)), None, m.display_name(), &sub, selected, &badges, false);
                resp.dnd_set_drag_payload(Self::drag_payload(&group, &uuid, m.display_name()));
                shown.push(uuid.clone());
                if resp.double_clicked() {
                    actions.push(Box::new(move |s| s.lib.activate(&uuid, None)));
                } else if resp.clicked() {
                    clicked = Some((uuid, ui.input(|i| i.modifiers)));
                }
            }

            if !pinned {
                ui.add_space(10.0);
                self.always_loaded(ui, None);
            }
            ui.add_space(40.0);
        });
        for a in actions {
            a(self);
        }
        if let Some((uuid, mods)) = clicked {
            self.click_mod(List::Inactive, &shown, uuid, mods);
        }
        if let (Some(drag), Some(ptr)) = (drag, ui.ctx().pointer_latest_pos()) {
            if frame_rect.contains(ptr) && drag.uuids.iter().any(|u| self.lib.active_pos(u).is_some()) {
                let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("dropzone")));
                painter.rect_stroke(frame_rect.shrink(2.0), 8.0, Stroke::new(2.0, MOON), StrokeKind::Inside);
                if ui.input(|i| i.pointer.any_released()) {
                    egui::DragAndDrop::clear_payload(ui.ctx());
                    self.lib.deactivate_uuids(&drag.uuids);
                    // They stay selected, now in this list.
                    self.select(drag.uuids.first().cloned().map(Sel::Mod));
                    self.picked = drag.uuids.clone();
                }
            }
        }
    }

    // ───────────────────────────── details ─────────────────────────────

    fn details(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        let Some(sel) = self.sel.clone() else {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Select a mod to see its details").color(TEXT_DIM));
            });
            ui.add_space(20.0);
            self.help(ui);
            return;
        };
        egui::ScrollArea::vertical().id_salt("details").auto_shrink([false, false]).show(ui, |ui| match sel {
            Sel::File(path) => {
                let Some(m) = self.lib.installed.iter().find(|m| m.file == path) else { return };
                ui.label(RichText::new(&m.file_name).heading().color(MOON));
                ui.label(RichText::new("Always loaded").color(TEXT_DIM));
                ui.add_space(6.0);
                ui.label("This package has no mod info, so the game loads it on its own. It usually replaces textures, models or other game files.");
                if let Some(e) = &m.error {
                    ui.colored_label(RED, format!("Problem: {e}"));
                }
                ui.add_space(6.0);
                ui.label(RichText::new(format!("Size: {}", human_size(m.size))).small());
                ui.add_space(10.0);
                if ui.button("🗑  Move to trash…").clicked() {
                    self.confirm = Some(Confirm::Remove(m.file.clone(), m.file_name.clone()));
                }
            }
            Sel::Mod(uuid) => self.mod_details(ui, &uuid),
        });
    }

    fn mod_details(&mut self, ui: &mut egui::Ui, uuid: &str) {
        // A clicked requirement link; selected at the end, once the mod's details aren't borrowed.
        let mut go_to: Option<String> = None;
        let pos = self.lib.active_pos(uuid);
        let inst = self.lib.find_installed(uuid);
        let r = inst.and_then(|i| i.meta.as_ref()).map(|m| m.module.clone()).or_else(|| pos.map(|p| self.lib.active[p].clone()));
        let Some(r) = r else {
            ui.label("This mod is no longer here.");
            return;
        };
        let meta = inst.and_then(|i| i.meta.clone());
        ui.label(RichText::new(if r.name.is_empty() { &r.folder } else { &r.name }).heading().color(MOON));
        ui.horizontal_wrapped(|ui| {
            match pos {
                Some(p) => ui.label(RichText::new(format!("Active · #{} in the order", p + 1)).color(GREEN)),
                None => ui.label(RichText::new("Not active").color(TEXT_DIM)),
            };
            if inst.is_none() {
                ui.label(RichText::new("· not installed").color(RED));
            }
        });
        ui.add_space(6.0);

        egui::Grid::new("facts").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
            let fact = |ui: &mut egui::Ui, k: &str, v: String| {
                ui.label(RichText::new(k).color(TEXT_DIM));
                ui.add(egui::Label::new(v).wrap());
                ui.end_row();
            };
            if let Some(m) = &meta {
                if !m.author.is_empty() {
                    fact(ui, "Author", m.author.clone());
                }
            }
            let v = version_string(&r.version64);
            if !v.is_empty() {
                fact(ui, "Version", v);
            }
            fact(ui, "Folder", r.folder.clone());
            if let Some(i) = inst {
                fact(ui, "File", format!("{}  ({})", i.file_name, human_size(i.size)));
                if i.needs_script_extender {
                    fact(ui, "Needs", "Script Extender".into());
                }
            }
            ui.label(RichText::new("Mod ID").color(TEXT_DIM));
            ui.horizontal(|ui| {
                ui.label(RichText::new(&r.uuid).monospace().small());
                if ui.small_button("Copy").clicked() {
                    ui.ctx().copy_text(r.uuid.clone());
                }
            });
            ui.end_row();
        });

        if let Some(m) = &meta {
            if !m.description.is_empty() {
                ui.add_space(8.0);
                ui.label(&m.description);
            }
        }

        // Requirements
        let deps = self.lib.dependencies(uuid);
        ui.add_space(10.0);
        ui.label(RichText::new(format!("Requires ({})", deps.len())).strong());
        if deps.is_empty() {
            ui.label(RichText::new("Nothing besides the base game.").small().color(TEXT_DIM));
        }
        let issues: Vec<(ModRef, DepIssue)> = pos.map(|p| self.lib.dep_issues(p)).unwrap_or_default();
        for d in &deps {
            let issue = issues.iter().find(|(x, _)| x.uuid == d.uuid).map(|(_, i)| *i);
            let installed = self.lib.find_installed(&d.uuid).is_some();
            let (icon, color, note) = match (issue, installed) {
                (Some(DepIssue::NotInstalled), _) | (None, false) => ("✖", RED, "not installed"),
                (Some(DepIssue::Inactive), _) => ("⚠", AMBER, "installed but not active"),
                (Some(DepIssue::LoadsLater), _) => ("⚠", AMBER, "must be above this mod"),
                (None, true) => ("✔", GREEN, if pos.is_some() { "ok" } else { "installed" }),
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(icon).color(color));
                let name = if d.name.is_empty() { &d.folder } else { &d.name };
                if installed {
                    if ui.link(name).clicked() {
                        go_to = Some(d.uuid.clone());
                    }
                } else {
                    ui.label(name);
                }
                ui.label(RichText::new(note).small().color(color));
            });
        }
        let needed_by: Vec<ModRef> = self
            .lib
            .active
            .iter()
            .filter(|a| self.lib.dependencies(&a.uuid).iter().any(|d| d.uuid == uuid))
            .cloned()
            .collect();
        if !needed_by.is_empty() {
            ui.add_space(8.0);
            ui.label(RichText::new(format!("Needed by ({})", needed_by.len())).strong());
            for n in needed_by {
                if ui.link(&n.name).clicked() {
                    go_to = Some(n.uuid.clone());
                }
            }
        }

        let package = inst.map(|i| (i.file.clone(), i.display_name().to_string()));
        ui.add_space(14.0);
        ui.horizontal_wrapped(|ui| {
            match pos {
                Some(p) => {
                    if ui.button("Turn off").clicked() {
                        self.lib.deactivate(p);
                    }
                }
                None => {
                    if package.is_some() && ui.button("Turn on").clicked() {
                        self.lib.activate(uuid, None);
                    }
                }
            }
            if let Some((file, name)) = package {
                if ui.button("🗑  Move to trash…").clicked() {
                    self.confirm = Some(Confirm::Remove(file, name));
                }
            }
        });
        if let Some(u) = go_to {
            self.select(Some(Sel::Mod(u)));
        }
    }

    fn help(&self, ui: &mut egui::Ui) {
        egui::Frame::new().fill(ROW).corner_radius(8.0).inner_margin(12.0).show(ui, |ui| {
            ui.label(RichText::new("How it works").strong());
            ui.add_space(4.0);
            for line in [
                "• Mods on the left are active. They load from top to bottom, so put requirements first.",
                "• Double-click a mod to turn it on or off, or drag it between the lists and up and down.",
                "• Ctrl-click or Shift-click to select several mods, then drag them or use the buttons.",
                "• Press Save order to write it to the game. The old order is backed up first.",
                "• 👥 Multiplayer packs hold your mods, their exact versions and the load order, so a co-op group can match it. Importing one makes a new profile.",
                "• 👤 Profiles are named load orders. Pick one to apply it to the game; Save order updates the active one.",
                "• SE means the mod needs Script Extender. ⚠ means a requirement is missing or below it.",
                "• Larian's launcher warns about a “data mismatch” when mods or the Script Extender are installed. That's expected and harmless.",
            ] {
                ui.label(RichText::new(line).small());
            }
        });
    }

    fn missing_data_dir(&mut self, ui: &mut egui::Ui) {
        ui.add_space(40.0);
        ui.vertical_centered(|ui| {
            ui.set_max_width(560.0);
            egui::Frame::new().fill(ROW).corner_radius(10.0).inner_margin(20.0).show(ui, |ui| {
                ui.label(RichText::new("The game's mod folders weren't found").size(18.0).strong().color(MOON));
                ui.add_space(8.0);
                if self.locs.game_dir.is_some() {
                    ui.label("The game is installed, but it hasn't created its save and mod folders yet.");
                    ui.add_space(4.0);
                    ui.label("Start the game once through Steam, quit at the main menu, then press Reload.");
                } else {
                    ui.label("MoonLantern looked in Steam (normal, Flatpak and Snap), Heroic, Lutris and Bottles.");
                    ui.add_space(4.0);
                    ui.label("If the game is somewhere else, choose its folders in Settings.");
                }
                ui.add_space(4.0);
                ui.label(RichText::new("Native version: ~/.local/share/Larian Studios/Baldur's Gate 3 · Proton: …/AppData/Local/Larian Studios/Baldur's Gate 3").small().color(TEXT_DIM));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.button("🔄  Reload").clicked() {
                        self.reload();
                    }
                    if ui.button("⚙  Settings").clicked() {
                        self.settings = Some(self.cfg.clone());
                    }
                });
            });
        });
    }

    // ───────────────────────────── dialogs ─────────────────────────────

    fn settings_window(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.settings.take() else { return };
        let mut open = true;
        let mut done = None;
        egui::Window::new("Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(620.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                let folder = |ui: &mut egui::Ui, label: &str, hint: &str, value: &mut String, found: Vec<PathBuf>| {
                    ui.label(RichText::new(label).strong());
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(value).hint_text("Find automatically").desired_width(440.0));
                        if ui.button("Browse…").clicked() {
                            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                *value = p.display().to_string();
                            }
                        }
                        if ui.button("Auto").on_hover_text("Find it automatically").clicked() {
                            value.clear();
                        }
                    });
                    ui.label(RichText::new(hint).small().color(TEXT_DIM));
                    for f in found {
                        if ui.small_button(format!("Use {}", f.display())).clicked() {
                            *value = f.display().to_string();
                        }
                    }
                    ui.add_space(8.0);
                };
                folder(ui, "Game data folder (mods and profiles)", "~/.local/share/Larian Studios/Baldur's Gate 3 for the native game, or …/AppData/Local/Larian Studios/Baldur's Gate 3 inside a Proton prefix", &mut draft.data_dir, paths::detect_data_dirs());
                folder(ui, "Game install folder", "The folder that holds bin and Data, e.g. …/steamapps/common/Baldurs Gate 3", &mut draft.game_dir, paths::detect_game_dirs());
                ui.checkbox(&mut draft.lock_after_save, "Lock the order file after saving")
                    .on_hover_text("Makes it read-only so the game can't reset your mods when it starts");
                let mut check = !draft.skip_update_checks;
                ui.checkbox(&mut check, "Check for updates when MoonLantern starts")
                    .on_hover_text("Asks GitHub for a newer MoonLantern and, if it's installed, a newer Script Extender. Turned off, MoonLantern only goes online when you press a button.");
                draft.skip_update_checks = !check;
                ui.add_space(10.0);
                ui.separator();
                if ui.button("ⓘ  About MoonLantern…").clicked() {
                    self.about_open = true;
                }
                if ui.button("🔧  Script Extender…").on_hover_text("Install, update or remove it").clicked() {
                    self.se_open = true;
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new("Save settings").color(MIDNIGHT)).fill(MOON)).clicked() {
                        done = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        done = Some(false);
                    }
                });
            });
        match done {
            Some(true) => {
                draft.data_dir = draft.data_dir.trim().to_string();
                draft.game_dir = draft.game_dir.trim().to_string();
                // Profiles may have changed while Settings were open.
                draft.active_profile = std::mem::take(&mut self.cfg.active_profile);
                self.cfg = draft;
                if let Err(e) = self.cfg.save() {
                    self.error(format!("Couldn't store settings: {e}"));
                }
                let keep = self.lib.dirty;
                self.reload();
                if keep {
                    self.info("Settings saved. Unsaved order changes were discarded by the reload.");
                }
            }
            Some(false) => {}
            None if open => self.settings = Some(draft),
            None => {}
        }
    }

    // ───────────────────────────── MoonLantern updates ─────────────────────────────

    fn app_update_spawn(&mut self, ctx: &egui::Context, what: &'static str, work: impl FnOnce() -> AppUpdateMsg + Send + 'static) {
        if self.app_update_job.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
        self.app_update_job = Some((what, rx));
        self.app_update_note = None;
    }

    fn app_update_check(&mut self, ctx: &egui::Context, manual: bool) {
        self.app_update_spawn(ctx, "Checking for a new version…", move || AppUpdateMsg::Checked { result: selfupdate::check(), manual });
    }

    fn app_update_install(&mut self, ctx: &egui::Context) {
        let Some(rel) = self.app_update.clone() else { return };
        self.app_update_spawn(ctx, "Downloading the new version…", move || AppUpdateMsg::Installed(selfupdate::install(&rel)));
    }

    fn app_update_poll(&mut self) {
        let Some((_, rx)) = &self.app_update_job else { return };
        let Ok(msg) = rx.try_recv() else { return };
        self.app_update_job = None;
        match msg {
            AppUpdateMsg::Checked { result: Ok(Some(rel)), .. } => {
                self.info(format!("MoonLantern {} is available. Use the green button at the top to update.", rel.version));
                self.app_update = Some(rel);
            }
            AppUpdateMsg::Checked { result: Ok(None), manual } => {
                if manual {
                    self.app_update_note = Some((format!("You have the newest version ({}).", selfupdate::CURRENT), false));
                }
            }
            // A failed check on start isn't worth bothering anyone about (e.g. offline).
            AppUpdateMsg::Checked { result: Err(e), manual } => {
                if manual {
                    self.app_update_note = Some((format!("Couldn't check: {e}"), true));
                }
            }
            AppUpdateMsg::Installed(Ok(exe)) => {
                self.app_updated = Some(exe);
                self.app_update_note = Some(("Installed. Restart MoonLantern to start using it.".into(), false));
            }
            AppUpdateMsg::Installed(Err(e)) => self.app_update_note = Some((format!("Update failed: {e}"), true)),
        }
    }

    fn app_update_window(&mut self, ctx: &egui::Context) {
        if !self.app_update_open {
            return;
        }
        let Some(rel) = self.app_update.clone() else { return };
        let mut open = true;
        let mut install = false;
        let mut restart = false;
        egui::Window::new("MoonLantern update")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(420.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(RichText::new(format!("Version {} is available", rel.version)).size(17.0).strong().color(MOON));
                ui.label(RichText::new(format!("You have version {}.", selfupdate::CURRENT)).color(TEXT_DIM));
                if ui.link("What's new in this version").clicked() {
                    open_path(rel.page.as_ref());
                }
                ui.add_space(10.0);
                let busy = self.app_update_job.as_ref().map(|(w, _)| *w);
                ui.horizontal(|ui| {
                    if self.app_updated.is_some() {
                        let b = egui::Button::new(RichText::new("Restart now").color(MIDNIGHT)).fill(MOON);
                        if ui.add_enabled(!self.lib.dirty, b).on_disabled_hover_text("Save or undo your order changes first").clicked() {
                            restart = true;
                        }
                    } else {
                        let b = egui::Button::new(RichText::new("Update now").color(MIDNIGHT)).fill(MOON);
                        if ui.add_enabled(busy.is_none(), b).clicked() {
                            install = true;
                        }
                    }
                });
                if let Some(what) = busy {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().color(MOON));
                        ui.label(what);
                    });
                }
                if let Some((msg, err)) = &self.app_update_note {
                    ui.colored_label(if *err { RED } else { GREEN }, msg);
                }
                ui.add_space(4.0);
                ui.label(RichText::new("The download comes from MoonLantern's GitHub releases and is checked against its published fingerprint before it's used. Your mods and settings stay as they are.").small().color(TEXT_DIM));
            });
        if install {
            self.app_update_install(ctx);
        }
        if restart {
            if let Some(exe) = &self.app_updated {
                if std::process::Command::new(exe).spawn().is_ok() {
                    self.allow_quit = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                } else {
                    self.app_update_note = Some(("Couldn't start the new version; close MoonLantern and open it again.".into(), true));
                }
            }
        }
        self.app_update_open = open;
    }

    /// One line per mod that is installed more than once, to choose the version to keep.
    fn duplicates_bar(&mut self, ui: &mut egui::Ui) {
        let mut keep = None;
        for group in &self.lib.duplicates {
            let first = &self.lib.installed[group[0]];
            let uuid = first.uuid().unwrap_or_default().to_string();
            let pick = self.dup_pick.entry(uuid.clone()).or_insert(group[0]);
            if !group.contains(pick) {
                *pick = group[0];
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("⚠ “{}” is installed {} times.", first.display_name(), group.len())).color(AMBER).strong());
                ui.label(RichText::new("They're versions of the same mod and the game can only use one. Keep:").color(AMBER));
                egui::ComboBox::from_id_salt(("dup", &uuid))
                    .width(320.0)
                    .selected_text(self.lib.installed[*pick].file_name.as_str())
                    .show_ui(ui, |ui| {
                        for &i in group {
                            ui.selectable_value(pick, i, self.lib.installed[i].file_name.as_str());
                        }
                    });
                if ui.button("Keep only this one").on_hover_text("Moves the other versions to the trash").clicked() {
                    keep = Some(*pick);
                }
            });
        }
        if let Some(i) = keep {
            let name = self.lib.installed[i].file_name.clone();
            match self.lib.keep_only(&self.locs, i) {
                Ok(n) => self.info(format!("Kept {name}; moved {n} other version(s) to the trash.")),
                Err(e) => self.error(format!("Couldn't remove every other version: {e}")),
            }
        }
    }

    /// After an update (or from About): what changed, so people who updated with the button see it too.
    fn whats_new_window(&mut self, ctx: &egui::Context) {
        if self.whats_new.is_empty() {
            return;
        }
        let mut close = false;
        let title = format!("What's new in MoonLantern {}", self.whats_new[0].version);
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_max_width(520.0);
                egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                    let several = self.whats_new.len() > 1;
                    for r in &self.whats_new {
                        if several {
                            ui.label(RichText::new(format!("Version {}", r.version)).strong().color(MOON));
                        }
                        for e in &r.entries {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 0.0;
                                ui.label("•  ");
                                if !e.title.is_empty() {
                                    ui.label(RichText::new(format!("{}: ", e.title)).strong());
                                }
                                ui.label(&e.text);
                            });
                            ui.add_space(4.0);
                        }
                        ui.add_space(6.0);
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new("OK").color(MIDNIGHT)).fill(MOON)).clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        close = true;
                    }
                    if ui.button("Full changelog").on_hover_text("Opens the releases on GitHub").clicked() {
                        open_path(concat!(env!("CARGO_PKG_REPOSITORY"), "/releases").as_ref());
                    }
                });
            });
        if close {
            self.whats_new.clear();
        }
    }

    fn about_window(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let mut open = self.about_open;
        egui::Window::new("About MoonLantern")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(480.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    let size = self.logo.size_vec2();
                    ui.add(egui::Image::new((self.logo.id(), Vec2::new(40.0 * size.x / size.y, 40.0))));
                    ui.label(RichText::new(concat!("Version ", env!("CARGO_PKG_VERSION"))).color(TEXT_DIM));
                    ui.label("A mod manager for Baldur's Gate 3 on Linux.");
                });
                ui.add_space(10.0);
                ui.label(RichText::new("© 2026 Knixel. MoonLantern is free software under the GNU General Public License, version 3 or later. It comes with no warranty.").small());
                ui.add_space(4.0);
                ui.label(RichText::new("Not an official product. MoonLantern is not made by, affiliated with or endorsed by Larian Studios. Baldur's Gate 3 is a trademark of its owners.").small().color(TEXT_DIM));
                ui.label(RichText::new("The Script Extender is a separate project by Norbyte, downloaded from its own release page.").small().color(TEXT_DIM));
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    for (label, file) in [("Licence", "LICENSE"), ("Third-party licences", "THIRD-PARTY-LICENSES.txt")] {
                        match crate::paths::bundled_doc(file) {
                            Some(p) => {
                                if ui.button(label).clicked() {
                                    open_path(p.as_os_str());
                                }
                            }
                            None => {
                                ui.add_enabled(false, egui::Button::new(label)).on_disabled_hover_text("Not found next to the program");
                            }
                        }
                    }
                    if ui.button("Source code").on_hover_text(env!("CARGO_PKG_REPOSITORY")).clicked() {
                        open_path(env!("CARGO_PKG_REPOSITORY").as_ref());
                    }
                    if ui.button("What's new").on_hover_text("The changes in this version").clicked() {
                        self.whats_new = whatsnew::current();
                    }
                    if ui.button("Report a problem").on_hover_text("Opens the issue tracker on GitHub").clicked() {
                        open_path(concat!(env!("CARGO_PKG_REPOSITORY"), "/issues").as_ref());
                    }
                    let busy = self.app_update_job.is_some();
                    if ui.add_enabled(!busy, egui::Button::new("Check for updates")).clicked() {
                        let ctx = ui.ctx().clone();
                        self.app_update_check(&ctx, true);
                    }
                    if ui.button("Settings folder").on_hover_text("Settings and order backups").clicked() {
                        let d = paths::config_dir();
                        let _ = std::fs::create_dir_all(&d);
                        open_path(d.as_os_str());
                    }
                });
                if let Some(what) = self.app_update_job.as_ref().map(|(w, _)| *w) {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().color(MOON));
                        ui.label(RichText::new(what).small());
                    });
                } else if let Some((msg, err)) = &self.app_update_note {
                    ui.label(RichText::new(msg).small().color(if *err { RED } else { TEXT_DIM }));
                }
            });
        self.about_open = open;
    }

    /// A mod's file is gone: rescan, keeping the edited order minus that mod.
    fn mod_removed(&mut self, path: &Path, message: String) {
        let uuid = self.lib.installed.iter().find(|m| m.file == path).and_then(|m| m.uuid()).map(str::to_string);
        let was_dirty = self.lib.dirty;
        let active = std::mem::take(&mut self.lib.active);
        self.lib = Library::scan(&self.locs);
        self.lib.active = active.into_iter().filter(|a| Some(&a.uuid) != uuid.as_ref()).collect();
        self.lib.dirty = was_dirty || uuid.is_some();
        self.select(None);
        self.info(message);
    }

    fn confirm_window(&mut self, ctx: &egui::Context) {
        let Some(c) = self.confirm.take() else { return };
        let (title, text, yes) = match &c {
            Confirm::Remove(_, name) => ("Remove mod", format!("Move “{name}” to the trash? You can restore it from the trash later."), "Move to trash"),
            Confirm::DeleteForever(_, name, why) => (
                "Can't use the trash",
                format!("Couldn't move “{name}” to the trash: {why}.\n\nDelete it permanently instead? This can't be undone."),
                "Delete permanently",
            ),
            Confirm::Reload => ("Unsaved changes", "Reload and lose the changes you haven't saved?".to_string(), "Reload"),
            Confirm::Quit => ("Unsaved changes", "Quit without saving the new order?".to_string(), "Quit without saving"),
            Confirm::SwitchProfile(name) => ("Unsaved changes", format!("Switch to “{name}” and lose the changes you haven't saved?"), "Switch without saving"),
            Confirm::DeleteProfile(name) => ("Delete profile", format!("Move the profile “{name}” to the trash? You can restore it from the trash later."), "Move to trash"),
        };
        let mut answer = None;
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(text);
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new(yes).color(MIDNIGHT)).fill(AMBER)).clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
        match answer {
            None => self.confirm = Some(c),
            Some(false) => {}
            Some(true) => match c {
                Confirm::Remove(path, name) => match mods::move_to_trash(&path) {
                    Ok(()) => self.mod_removed(&path, format!("Moved “{name}” to the trash. Press Save order to update the game.")),
                    Err(why) => self.confirm = Some(Confirm::DeleteForever(path, name, why)),
                },
                Confirm::DeleteForever(path, name, _) => match std::fs::remove_file(&path) {
                    Ok(()) => self.mod_removed(&path, format!("Deleted “{name}”. Press Save order to update the game.")),
                    Err(e) => self.error(format!("Couldn't delete “{name}”: {e}")),
                },
                Confirm::Reload => self.reload(),
                Confirm::Quit => {
                    self.allow_quit = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Confirm::SwitchProfile(name) => self.switch_profile(name),
                Confirm::DeleteProfile(name) => {
                    let dir = profiles::dir();
                    match mods::move_to_trash(&profiles::path(&dir, &name)) {
                        Ok(()) => self.info(format!("Moved the profile “{name}” to the trash.")),
                        Err(e) => self.error(format!("Couldn't delete “{name}”: {e}")),
                    }
                    self.profiles = profiles::list(&dir);
                }
            },
        }
    }

    // ───────────────────────────── Script Extender ─────────────────────────────

    /// Check the newest release in the background, and install it too when `install` is set.
    fn se_start(&mut self, ctx: &egui::Context, install: bool) {
        if self.se_job.is_some() {
            return;
        }
        let game = self.locs.game_dir.clone();
        let known = self.se_latest.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let rel = match known {
                Some(r) if install => Ok(r),
                _ => se::latest(),
            };
            let _ = tx.send(SeMsg::Latest(rel.clone()));
            if install {
                let res = match (rel, game) {
                    (Ok(r), Some(g)) => se::install(&g, &r),
                    (Err(e), _) => Err(e),
                    (_, None) => Err("the game folder isn't set (see Settings)".into()),
                };
                let _ = tx.send(SeMsg::Installed(res));
            }
            ctx.request_repaint();
        });
        self.se_job = Some((if install { "Downloading and installing…" } else { "Checking for the newest version…" }, rx));
        self.se_note = None;
    }

    fn se_poll(&mut self) {
        let Some((_, rx)) = &self.se_job else { return };
        let mut msgs = Vec::new();
        let finished = loop {
            match rx.try_recv() {
                Ok(m) => msgs.push(m),
                Err(mpsc::TryRecvError::Empty) => break false,
                Err(mpsc::TryRecvError::Disconnected) => break true,
            }
        };
        for m in msgs {
            match m {
                SeMsg::Latest(Ok(r)) => self.se_latest = Some(r),
                SeMsg::Latest(Err(e)) => self.se_note = Some((format!("Couldn't check for updates: {e}"), true)),
                SeMsg::Installed(Ok(tag)) => {
                    let msg = format!("Script Extender {tag} installed.");
                    self.se_note = Some((msg.clone(), false));
                    self.info(msg);
                }
                SeMsg::Installed(Err(e)) => {
                    self.se_note = Some((format!("Install failed: {e}"), true));
                    self.error("Script Extender install failed (see the Script Extender window).");
                }
            }
        }
        if finished {
            self.se_job = None;
        }
    }

    /// True when MoonLantern installed a version and a newer one is out.
    fn se_update_available(&self) -> bool {
        let installed = self.locs.script_extender_installed() == Some(true);
        match (se::installed_record(), &self.se_latest) {
            (Some(rec), Some(latest)) => installed && rec.tag != latest.tag,
            _ => false,
        }
    }

    fn se_window(&mut self, ctx: &egui::Context) {
        if !self.se_open {
            return;
        }
        let mut open = true;
        let game = self.locs.game_dir.clone();
        let build = game.as_deref().map(se::game_build).unwrap_or(GameBuild::Unknown);
        let installed = self.locs.script_extender_installed() == Some(true);
        let record = se::installed_record();
        let busy = self.se_job.as_ref().map(|(what, _)| *what);
        let mut start: Option<bool> = None;
        let mut remove = false;
        egui::Window::new("Script Extender")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(560.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(RichText::new("Some mods need the Script Extender to work. MoonLantern downloads it from its official release page and puts it in the game's bin folder. After that it keeps itself up to date each time the game starts.").small());
                ui.add_space(8.0);

                egui::Grid::new("se_facts").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                    ui.label(RichText::new("Installed").color(TEXT_DIM));
                    let text = match (installed, &record) {
                        (true, Some(r)) => RichText::new(format!("Yes, {}", r.tag)).color(GREEN),
                        (true, None) => RichText::new("Yes (version unknown)").color(GREEN),
                        (false, _) => RichText::new("No").color(RED),
                    };
                    ui.label(text);
                    ui.end_row();
                    ui.label(RichText::new("Newest").color(TEXT_DIM));
                    ui.label(match &self.se_latest {
                        Some(r) => r.tag.clone(),
                        None => "not checked yet".into(),
                    });
                    ui.end_row();
                    ui.label(RichText::new("Game version").color(TEXT_DIM));
                    ui.label(match build {
                        GameBuild::Windows => "Windows version through Proton",
                        GameBuild::NativeLinux => "Native Linux version",
                        GameBuild::Unknown => "Unknown",
                    });
                    ui.end_row();
                });

                if build == GameBuild::NativeLinux {
                    ui.add_space(8.0);
                    egui::Frame::new().fill(WARN_BG).corner_radius(6.0).inner_margin(10.0).show(ui, |ui| {
                        ui.label(RichText::new("Your game runs as the native Linux version").strong().color(AMBER));
                        ui.label(RichText::new("The Script Extender is a Windows add-on, so the native version doesn't load it. To use it, switch the game to Proton: in Steam, right-click the game → Properties → Compatibility → tick “Force the use of a specific Steam Play compatibility tool” and choose Proton. Steam then downloads the Windows version and this button works.").small());
                    });
                }
                if game.is_none() {
                    ui.colored_label(RED, "The game folder wasn't found. Set it in Settings first.");
                }

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let can_install = game.is_some() && build != GameBuild::NativeLinux && busy.is_none();
                    let label = if !installed {
                        "Download and install".to_string()
                    } else if self.se_update_available() {
                        format!("Update to {}", self.se_latest.as_ref().map(|r| r.tag.as_str()).unwrap_or(""))
                    } else {
                        "Reinstall newest".to_string()
                    };
                    let b = egui::Button::new(RichText::new(label).color(MIDNIGHT)).fill(MOON);
                    if ui.add_enabled(can_install, b).clicked() {
                        start = Some(true);
                    }
                    if ui.add_enabled(busy.is_none(), egui::Button::new("Check for updates")).clicked() {
                        start = Some(false);
                    }
                    if ui.add_enabled(installed && busy.is_none(), egui::Button::new("Remove")).clicked() {
                        remove = true;
                    }
                });
                if let Some(what) = busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(what);
                    });
                }
                if let Some((msg, err)) = &self.se_note {
                    ui.colored_label(if *err { RED } else { GREEN }, msg);
                }

                if build != GameBuild::NativeLinux {
                    ui.add_space(10.0);
                    ui.separator();
                    ui.label(RichText::new("One-time step for Proton").strong());
                    ui.label(RichText::new("In Steam, right-click the game → Properties → General → Launch options, and paste:").small());
                    ui.label(RichText::new("The first part loads the Script Extender. --skip-launcher skips Larian's launcher, whose file check reports the Script Extender as a “data mismatch” (expected, not a broken game).").small().color(TEXT_DIM));
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(se::LAUNCH_OPTION).monospace().color(MOON));
                        if ui.small_button("Copy").clicked() {
                            ui.ctx().copy_text(se::LAUNCH_OPTION.into());
                        }
                    });
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if let Some(g) = &game {
                        if ui.small_button("Open the game's bin folder").clicked() {
                            open_path(g.join("bin").as_os_str());
                        }
                    }
                    if ui.small_button("Release page").clicked() {
                        open_path(se::RELEASES_PAGE.as_ref());
                    }
                });
            });
        if let Some(install) = start {
            self.se_start(ctx, install);
        }
        if remove {
            if let Some(g) = &game {
                match se::uninstall(g) {
                    Ok(()) => self.se_note = Some(("Script Extender removed.".into(), false)),
                    Err(e) => self.se_note = Some((format!("Couldn't remove it: {e}"), true)),
                }
            }
        }
        self.se_open = open;
    }

    fn screenshot_step(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else { return };
        shot.frame += 1;
        ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
        ctx.request_repaint();
        if shot.frame >= 120 && !shot.requested {
            shot.requested = true;
            let slot = shot.image.clone();
            ctx.request_screenshot(move |img| *slot.lock().unwrap() = Some(img));
        }
        let img = shot.image.lock().unwrap().take();
        if let Some(img) = img {
            let [w, h] = img.size;
            let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| [c.r(), c.g(), c.b(), 255]).collect();
            match image::save_buffer(&shot.path, &bytes, w as u32, h as u32, image::ColorType::Rgba8) {
                Ok(()) => eprintln!("saved screenshot to {}", shot.path.display()),
                Err(e) => eprintln!("could not save screenshot: {e}"),
            }
            self.allow_quit = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if shot.frame > 1200 {
            eprintln!("screenshot never arrived");
            std::process::exit(1);
        }
    }
}

impl eframe::App for ModManagerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.screenshot_step(&ctx);

        // Files dropped on the window are added as mods.
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if !dropped.is_empty() {
            self.add_mods(&ctx, dropped);
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::S)) && self.locs.data_dir.is_some() {
            self.save();
        }
        // Don't quit halfway through copying a mod or writing a pack.
        if let Some(job) = self.import_job.as_ref().filter(|_| ctx.input(|i| i.viewport().close_requested())) {
            let what = job.title.trim_end_matches('…').to_lowercase();
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.info(format!("Still {what}. Close MoonLantern again once that has finished."));
        } else if ctx.input(|i| i.viewport().close_requested()) && self.lib.dirty && !self.allow_quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm = Some(Confirm::Quit);
        }

        egui::Panel::top("top").frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::symmetric(14, 4))).show(ui, |ui| self.top_bar(ui));
        egui::Panel::bottom("status").frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::symmetric(14, 6))).show(ui, |ui| self.status_bar(ui));

        if let Some((src, n)) = self.locs.stray_mods.clone().filter(|_| !self.hide_stray && self.locs.data_dir.is_some()) {
            let proton = self.locs.game_dir.as_deref().map(se::game_build) == Some(GameBuild::Windows);
            egui::Panel::top("stray").frame(egui::Frame::new().fill(ROW).inner_margin(egui::Margin::symmetric(14, 8))).show(ui, |ui| {
                ui.label(RichText::new(format!("{n} mod(s) are in another game folder, so the game can't see them")).strong().color(MOON));
                ui.label(RichText::new(if proton {
                    "The game now runs through Proton, which reads mods from its own folder, not the native Linux version's."
                } else {
                    "The game reads mods from the folder shown on the bottom bar; these are in a different one."
                }).small());
                ui.label(RichText::new(format!("From: {}", src.display())).small().color(TEXT_DIM));
                ui.horizontal(|ui| {
                    let b = egui::Button::new(RichText::new("Copy them here with their order").color(MIDNIGHT)).fill(MOON);
                    if ui.add(b).on_hover_text("Copies the .pak files; the originals stay where they are").clicked() {
                        match self.lib.copy_mods_from(&self.locs, &src) {
                            Ok(c) => {
                                self.locs = Locations::resolve(&self.cfg, self.data_override.as_ref());
                                self.info(format!("Copied {c} mod(s) and added their order. Press Save order to apply."));
                            }
                            Err(e) => self.error(format!("Couldn't copy the mods: {e}")),
                        }
                    }
                    if ui.button("Not now").clicked() {
                        self.hide_stray = true;
                    }
                });
            });
        }

        if !self.lib.duplicates.is_empty() && self.import_job.is_none() {
            egui::Panel::top("duplicates").frame(egui::Frame::new().fill(WARN_BG).inner_margin(egui::Margin::symmetric(14, 6))).show(ui, |ui| self.duplicates_bar(ui));
        }

        if !self.lib.warnings.is_empty() {
            egui::Panel::top("warnings").frame(egui::Frame::new().fill(WARN_BG).inner_margin(egui::Margin::symmetric(14, 6))).show(ui, |ui| {
                for w in &self.lib.warnings {
                    ui.label(RichText::new(format!("⚠ {w}")).color(AMBER));
                }
            });
        }

        if self.locs.data_dir.is_none() {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(14)).show(ui, |ui| self.missing_data_dir(ui));
        } else {
            // Wide windows: details on the right. Medium: a narrower right panel. Narrow: details
            // slide up from the bottom when a mod is selected.
            let window_w = ctx.content_rect().width();
            if window_w >= 720.0 {
                let (default, range) = if window_w >= 1100.0 { (340.0, 260.0..=560.0) } else { (260.0, 220.0..=360.0) };
                egui::Panel::right("details")
                    .default_size(default)
                    .size_range(range)
                    .frame(egui::Frame::new().fill(PANEL).inner_margin(14))
                    .show(ui, |ui| self.details(ui));
            } else if self.sel.is_some() {
                egui::Panel::bottom("details-bottom")
                    .resizable(true)
                    .default_size(260.0)
                    .size_range(140.0..=600.0)
                    .frame(egui::Frame::new().fill(PANEL).inner_margin(12))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Details").strong().color(TEXT_DIM));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("✕").on_hover_text("Close the details").clicked() {
                                    self.select(None);
                                }
                            });
                        });
                        self.details(ui);
                    });
            }
            egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(14)).show(ui, |ui| {
                if self.lib.dirty {
                    ui.label(RichText::new("● Unsaved changes — press Save order to apply them to the game").color(MOON));
                    ui.add_space(4.0);
                }
                if ui.available_width() >= 680.0 {
                    ui.columns(2, |cols| {
                        cols[0].push_id("left", |ui| self.active_list(ui));
                        cols[1].push_id("right", |ui| self.inactive_list(ui));
                    });
                } else {
                    // Not enough room side by side: the load order on top, the rest below.
                    let w = ui.available_width();
                    let top = (ui.available_height() * 0.58).max(160.0);
                    ui.push_id("left", |ui| {
                        ui.allocate_ui(Vec2::new(w, top), |ui| {
                            ui.set_min_size(Vec2::new(w, top));
                            self.active_list(ui)
                        })
                    });
                    ui.separator();
                    ui.push_id("right", |ui| self.inactive_list(ui));
                }
            });
        }

        // While dragging, show the mod's name next to the pointer.
        if let (Some(d), Some(p)) = (egui::DragAndDrop::payload::<Drag>(&ctx), ctx.pointer_latest_pos()) {
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("draglabel")));
            let g = painter.layout_no_wrap(d.label.clone(), FontId::proportional(13.0), MIDNIGHT);
            let r = Rect::from_min_size(p + Vec2::new(14.0, 6.0), g.size() + Vec2::new(16.0, 8.0));
            painter.rect_filled(r, 6.0, MOON);
            painter.galley(r.min + Vec2::new(8.0, 4.0), g, MIDNIGHT);
            if ctx.input(|i| i.pointer.any_released()) {
                egui::DragAndDrop::clear_payload(&ctx);
            }
        }

        // While files are dragged over the window, show where they'll go.
        let hovering = ctx.input(|i| i.raw.hovered_files.len());
        if hovering > 0 {
            let screen = ctx.content_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("file-drop")));
            painter.rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(0x15, 0x12, 0x2C, 220));
            painter.rect_stroke(screen.shrink(16.0), 14.0, Stroke::new(2.0, MOON), StrokeKind::Inside);
            let text = match self.locs.mods_dir() {
                Some(_) if hovering == 1 => "Drop to add this mod".to_string(),
                Some(_) => format!("Drop to add these {hovering} mods"),
                None => "Choose the game's data folder in Settings before adding mods".into(),
            };
            painter.text(screen.center() - Vec2::new(0.0, 12.0), egui::Align2::CENTER_CENTER, text, FontId::proportional(22.0), MOON);
            painter.text(screen.center() + Vec2::new(0.0, 18.0), egui::Align2::CENTER_CENTER, ".pak files, .zip, .7z or .rar archives with .pak files inside, or a multiplayer pack", FontId::proportional(14.0), TEXT_DIM);
        }

        self.se_poll();
        self.poll_import(&ctx);
        self.import_window(&ctx);
        self.settings_window(&ctx);
        self.se_window(&ctx);
        self.app_update_poll();
        self.app_update_window(&ctx);
        self.about_window(&ctx);
        self.whats_new_window(&ctx);
        self.confirm_window(&ctx);
        self.profile_window(&ctx);
        self.pack_export_window(&ctx);
        self.pack_preview_window(&ctx);
    }
}
