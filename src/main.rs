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

use directories::ProjectDirs;
use eframe::{NativeOptions, egui::ViewportBuilder, icon_data::from_png_bytes};

const ICON: &[u8] = include_bytes!("../assets/icon.png");

fn main() -> eframe::Result {
    let options = NativeOptions {
        viewport: ViewportBuilder::default()
            .with_app_id("game-launcher")
            .with_icon(from_png_bytes(ICON).expect("the icon is a valid picture"))
            .with_inner_size([1200.0, 720.0])
            .with_min_inner_size(app::MIN_WINDOW_SIZE),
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
