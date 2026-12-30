// Notepads - a modern, lightweight text editor with a minimalist design (Rust port).
//
// Based on Notepads 1.5.6.0, Copyright (c) 2019-2024 Jackie (Jiaqi) Liu, MIT License.

// Build a GUI-subsystem executable on Windows so no console window appears.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod diff;
mod editor;
mod encoding;
mod fonts;
mod line_ending;
mod search;
mod session;
mod settings;
mod tab;
mod textops;
mod theme;
mod util;
mod view;

use std::path::PathBuf;

fn load_icon() -> Option<eframe::egui::IconData> {
    let png = include_bytes!("../assets/notepads.png");
    let img = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(eframe::egui::IconData { rgba: img.into_raw(), width, height })
}

fn main() -> eframe::Result {
    // `notepads [--no-session] [file ...]`
    let mut use_session = true;
    let mut files: Vec<PathBuf> = Vec::new();
    for arg in std::env::args_os().skip(1) {
        if arg == "--no-session" {
            use_session = false;
        } else {
            files.push(PathBuf::from(arg));
        }
    }

    let size = settings::Settings::load().window_size.unwrap_or([1000.0, 680.0]);
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Notepads")
        .with_app_id("notepads")
        .with_inner_size([size[0].clamp(480.0, 8000.0), size[1].clamp(320.0, 8000.0)])
        .with_min_inner_size([420.0, 260.0])
        .with_drag_and_drop(true);
    if let Some(icon) = load_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };

    eframe::run_native(
        "Notepads",
        options,
        Box::new(move |cc| Ok(Box::new(app::NotepadsApp::new(cc, files, use_session)))),
    )
}
