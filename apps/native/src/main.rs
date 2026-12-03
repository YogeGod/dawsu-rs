//! dawsu-native desktop binary entrypoint.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> eframe::Result {
    dawsu_native::run_app()
}
