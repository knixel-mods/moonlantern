mod app;
mod desktop;
mod lsx;
mod mods;
mod pack;
mod pak;
mod paths;
mod profiles;
mod se;
mod selfupdate;
mod whatsnew;

use std::path::PathBuf;

fn main() -> eframe::Result {
    let mut screenshot: Option<PathBuf> = None;
    let mut data_dir: Option<PathBuf> = None;
    // For trying layouts: --window-size 700x700
    let mut size = [1280.0f32, 800.0];
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--screenshot" => screenshot = args.next().map(PathBuf::from),
            "--data-dir" => data_dir = args.next().map(PathBuf::from),
            "--window-size" => {
                let v = args.next().unwrap_or_default();
                if let Some((w, h)) = v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))) {
                    size = [w, h];
                }
            }
            "-h" | "--help" => {
                println!("moonlantern [--data-dir <game data folder>] [--window-size <W>x<H>] [--screenshot <file.png>]");
                return Ok(());
            }
            other => eprintln!("ignoring unknown option {other}"),
        }
    }

    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("MoonLantern — Baldur's Gate 3 mod manager")
        .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../assets/app-icon-256.png")).expect("bundled icon is a valid PNG"))
        .with_app_id("moonlantern")
        .with_inner_size(size)
        .with_min_inner_size([640.0, 480.0])
        .with_drag_and_drop(true);
    if screenshot.is_some() {
        viewport = viewport.with_active(false);
        #[cfg(windows)]
        {
            viewport = viewport.with_window_level(eframe::egui::WindowLevel::AlwaysOnBottom);
        }
    }
    let mut options = eframe::NativeOptions { viewport, ..Default::default() };
    if screenshot.is_some() {
        // A window that isn't in front is only allowed to show about one frame per second by
        // the desktop, which would stretch the picture's 120 frames to two minutes. Don't wait
        // for the screen before each frame while taking the picture.
        options.wgpu_options.surface.present_mode = eframe::egui_wgpu::wgpu::PresentMode::AutoNoVsync;
    }
    // The window library only receives dropped files through X11, not native Wayland.
    // Desktops like GNOME and KDE pass drag-and-drop between Wayland apps and X11 windows,
    // so open the window through X11 (XWayland) whenever it's available.
    #[cfg(target_os = "linux")]
    if std::env::var_os("DISPLAY").is_some() {
        options.event_loop_builder = Some(Box::new(|builder| {
            use winit::platform::x11::EventLoopBuilderExtX11;
            builder.with_x11();
        }));
    }
    paths::migrate_old_config();
    if screenshot.is_none() {
        desktop::ensure_menu_entry();
    }
    eframe::run_native(
        "moonlantern",
        options,
        Box::new(move |cc| Ok(Box::new(app::ModManagerApp::new(cc, screenshot, data_dir)))),
    )
}
