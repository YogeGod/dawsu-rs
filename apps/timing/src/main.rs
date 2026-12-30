//! Standalone timing window. The editor is never started.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod controls;
mod drums;
mod export;
mod inspector;
mod meter;
mod retime;
mod shell;
#[cfg(test)]
mod smoke_tests;
mod theme;
mod timeline;

use dawsu_timing_session::{Filter, Scope, Session, Source};
use eframe::egui;
use std::{
    env,
    path::PathBuf,
    sync::{Weak, mpsc::Receiver},
};

const TEST: Option<&str> = option_env!("DAWSU_TEST_BUILD_NUMBER");
const APP: &str = "dawsu! Timing";

fn data_dir() -> std::io::Result<PathBuf> {
    if (cfg!(debug_assertions) || TEST.is_some())
        && let Some(path) = env::var_os("DAWSU_TIMING_DATA").map(PathBuf::from).filter(|p| p.is_absolute())
    {
        return Ok(path);
    }
    let base = if cfg!(windows) {
        env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share")))
    };
    Ok(base.filter(|p| p.is_absolute()).ok_or_else(|| std::io::Error::other("Cannot locate the local data folder"))?.join(if TEST.is_some() {
        "dawsu-timing-test"
    } else {
        "dawsu-timing"
    }))
}

fn main() -> eframe::Result {
    let title = if let Some(number) = TEST {
        std::hint::black_box("DAWSU_TEST_HELPER_MARKER");
        format!("{APP}  •  Test {number}  {}", option_env!("DAWSU_BUILD_COMMIT").unwrap_or_default())
    } else {
        APP.to_owned()
    };
    let viewport = egui::ViewportBuilder::default()
        .with_app_id("dawsu-timing")
        .with_title(&title)
        .with_icon(theme::icon())
        .with_inner_size([1440., 810.])
        .with_min_inner_size([1000., 600.]);
    eframe::run_native(
        &title,
        eframe::NativeOptions { viewport, ..Default::default() },
        Box::new(|cc| {
            theme::apply(&cc.egui_ctx);
            let mut session = Session::new(data_dir()?);
            if let Some(path) = env::args_os().nth(1) {
                session.open(path.into());
            }
            Ok(Box::new(TimingApp::new(session)))
        }),
    )
}

pub(crate) struct TimingApp {
    session: Session,
    source: Weak<Source>,
    conflict: Option<shell::Conflict>,
    timeline: timeline::Timeline,
    picker: Option<Receiver<shell::Picked>>,
    preview: Option<export::Preview>,
    retime: Option<retime::Dialog>,
    meter_editor: Option<meter::Editor>,
    drum_dialog: bool,
    export_metadata: Option<(String, String, String)>,
    scope: Scope,
    speed: f64,
    filter: Filter,
    song_gain: f32,
    click_gain: f32,
    click: bool,
    hint: Option<f64>,
    nudge: i32,
    bpm: Option<f64>,
    meter: Option<u8>,
    shift_drag: Option<f64>,
    tolerance: f64,
    help: bool,
    closing: Option<shell::Closing>,
}

impl TimingApp {
    fn new(session: Session) -> Self {
        Self {
            session,
            source: Weak::new(),
            conflict: None,
            timeline: Default::default(),
            picker: None,
            preview: None,
            retime: None,
            meter_editor: None,
            drum_dialog: false,
            export_metadata: None,
            scope: Scope::FromHere,
            speed: 1.,
            filter: Filter::All,
            song_gain: 0.75,
            click_gain: 0.65,
            click: true,
            hint: None,
            nudge: 1,
            bpm: None,
            meter: None,
            shift_drag: None,
            tolerance: 8.,
            help: false,
            closing: None,
        }
    }
}
impl eframe::App for TimingApp {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.draw(ui);
    }
    fn on_exit(&mut self) {
        if let Err(message) = self.session.flush() {
            rfd::MessageDialog::new().set_title(APP).set_level(rfd::MessageLevel::Error).set_description(message).show();
        }
    }
}
