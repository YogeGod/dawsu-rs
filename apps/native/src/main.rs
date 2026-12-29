#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> eframe::Result {
    // Test discovery can encounter the desktop binary alongside the test harness.
    // Do not open a window or initialize the user's profile for a test listing.
    if std::env::args_os().skip(1).any(|arg| arg == "--list") {
        return Ok(());
    }
    dawsu_native::run_app()
}
