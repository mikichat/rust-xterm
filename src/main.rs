#![cfg_attr(not(test), windows_subsystem = "windows")]

mod app;
mod details;
mod files;
mod multiexec;
mod names;
mod routing;
mod serial;
mod sessions;
mod split;
mod sftp;
mod snippets;
mod term;
mod theme;
mod update;
mod vault;

#[cfg(test)]
mod features_test;
#[cfg(test)]
mod mechanics_test;
#[cfg(test)]
mod scrollback_test;

use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let screenshot = args
        .iter()
        .position(|a| a == "--screenshot")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from);

    // Same size as the original window (1348x882 with its title bar).
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(app::APP_NAME)
        .with_inner_size([1348.0, 852.0])
        .with_min_inner_size([640.0, 400.0]);
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }
    if screenshot.is_some() {
        // Open without taking focus and behind other windows, so a check never
        // gets in the way of what the person is doing.
        // SHELLSTATION_FOCUSED=1 takes the focus anyway, to capture how the
        // window looks while it is the one the user works in.
        if std::env::var_os("SHELLSTATION_FOCUSED").is_none() {
            viewport = viewport.with_active(false);
        }
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("ShellStation", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, screenshot)))))
}

/// The terminal-with-SSH icon drawn by `assets/make_icon.py` (the exe gets the
/// same picture as `assets/icon.ico` through build.rs).
fn window_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(include_bytes!("../assets/icon.png")).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData { rgba: img.into_raw(), width, height })
}

#[cfg(test)]
mod icon_tests {
    #[test]
    fn window_icon_decodes() {
        let icon = super::window_icon().expect("icon.png decodes");
        assert_eq!((icon.width, icon.height), (256, 256));
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);
    }
}
