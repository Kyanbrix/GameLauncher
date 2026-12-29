#![allow(non_snake_case)]
// The package is named `GameLauncher`.
// Without this, Windows opens a console window next to the launcher.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod art;
mod artwork;
mod exe_info;
mod files;
mod igdb;
mod info;
mod launch;
mod library;
mod password;
mod password_form;
mod playtime;
mod running;
mod theme;
mod updates;

use std::sync::Arc;

use directories::ProjectDirs;
use eframe::{
    NativeOptions,
    egui::ViewportBuilder,
    egui_wgpu::{WgpuConfiguration, WgpuSetup},
    icon_data::from_png_bytes,
    wgpu::MemoryHints,
};

const ICON: &[u8] = include_bytes!("../assets/icon.png");

/// The launcher draws little, so it leaves the memory to the games.
fn frugal_graphics() -> WgpuConfiguration {
    let mut graphics = WgpuConfiguration::default();
    if let WgpuSetup::CreateNew(setup) = &mut graphics.wgpu_setup {
        let describe = setup.device_descriptor.clone();
        setup.device_descriptor = Arc::new(move |adapter| {
            let mut device = describe(adapter);
            device.memory_hints = MemoryHints::MemoryUsage;
            device
        });
    }
    graphics
}

fn main() -> eframe::Result {
    let options = NativeOptions {
        viewport: ViewportBuilder::default()
            .with_app_id("game-launcher")
            .with_icon(from_png_bytes(ICON).expect("the icon is a valid picture"))
            .with_inner_size([1200.0, 720.0])
            .with_min_inner_size(app::MIN_WINDOW_SIZE),
        wgpu_options: frugal_graphics(),
        ..Default::default()
    };
    eframe::run_native(
        "Game Launcher",
        options,
        Box::new(|cc| {
            let folders = ProjectDirs::from("", "", "GameLauncher")
                .ok_or("could not find your home folder")?;
            let data_folder = folders.data_dir();
            let mut app = app::App::new(&cc.egui_ctx, data_folder);
            app.watch_running_programs(&cc.egui_ctx);
            app.go_online();
            Ok(Box::new(app))
        }),
    )
}
