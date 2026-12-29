//! Stralar Studio: ein Slicer als eigenständiges Programm.

#![cfg_attr(windows, windows_subsystem = "windows")]
// Zeichenbefehle nehmen Ort, Größe, Schrift und Farbe: Ein Bündel dafür wäre nur länger
#![allow(clippy::too_many_arguments)]

mod app;
mod arrange;
mod camera;
mod compose;
mod cutting;
mod device;
mod font;
mod frame;
mod gfx;
mod icons;
mod mouse;
mod order;
mod parts;
mod shelf;
mod state;
mod stock;
mod store;
mod system;
mod theme;
mod tower;
mod ui;
mod view_compose;
mod view_control;
mod view_device;
mod view_expert;
mod view_filament;
mod view_paint;
mod view_parts;
mod view_preview;
mod view_print;
mod view_profile;
mod view_result;
mod view_side;
mod view_simple;
mod view_tools;
mod view_top;
mod widgets;
mod window;

fn main() {
    let files: Vec<std::path::PathBuf> = std::env::args_os().skip(1).map(Into::into).collect();
    if let Err(e) = window::run(files) {
        eprintln!("stralar-studio: {e}");
        std::process::exit(1);
    }
}
