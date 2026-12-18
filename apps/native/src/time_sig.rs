//! Transport meter (Tauri `openTimeSignatures` in
//! `editor/dialogs-edit.js`): one change per line ("33 7/8" for 7/8 from bar 33), applied to the
//! editor ruler (`set_time_signatures`).

use dawsu_application::{Application, EditorTimeSignature};
use eframe::egui::{self, RichText};
use std::path::PathBuf;
#[cfg(not(test))]
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(not(test))]
static ASK: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
thread_local! {
    static ASK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Set by the transport meter; the window opens on the next frame.
pub fn request_open() {
    #[cfg(not(test))]
    ASK.store(true, Ordering::Relaxed);
    #[cfg(test)]
    ASK.with(|flag| flag.set(true));
}

fn take_open() -> bool {
    #[cfg(not(test))]
    {
        ASK.swap(false, Ordering::Relaxed)
    }
    #[cfg(test)]
    {
        ASK.with(|flag| flag.replace(false))
    }
}

const RULE: &str = "Use bar 1 or later, 1–32 beats, and a beat unit of 1, 2, 4, 8 or 16.";

/// One line as Tauri reads it: `bar numerator/denominator`, spaces allowed around the slash.
fn line(text: &str) -> Option<(u64, u64, u64)> {
    let (bar, meter) = text.trim().split_once(char::is_whitespace)?;
    let (numerator, denominator) = meter.trim().split_once('/')?;
    let number = |s: &str| (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse::<u64>().unwrap_or(u64::MAX));
    Some((number(bar)?, number(numerator.trim())?, number(denominator.trim())?))
}

/// The changes typed, or the rule they break.
pub fn parse(text: &str) -> Result<Vec<EditorTimeSignature>, &'static str> {
    text.trim()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| match line(l) {
            Some((bar, numerator, denominator))
                if (1..=4_294_967_295).contains(&bar) && (1..=32).contains(&numerator) && [1, 2, 4, 8, 16].contains(&denominator) =>
            {
                Ok(EditorTimeSignature { bar: bar as u32, numerator: numerator as u32, denominator: denominator as u32 })
            }
            _ => Err(RULE),
        })
        .collect()
}

/// The changes as the box shows them, one per line.
pub fn format(signatures: &[EditorTimeSignature]) -> String {
    signatures.iter().map(|s| format!("{} {}/{}", s.bar, s.numerator, s.denominator)).collect::<Vec<_>>().join("\n")
}

#[derive(Default)]
pub struct TimeSignatures {
    pub open: bool,
    map: PathBuf,
    text: String,
    error: String,
}

impl TimeSignatures {
    pub fn open(&mut self, app: &Application) {
        let Some(document) = app.document().filter(|_| !app.is_busy()) else { return };
        *self = TimeSignatures { open: true, map: document.path.clone(), text: format(document.time_signatures()), error: String::new() };
    }

    pub fn show(&mut self, ctx: &egui::Context, app: &mut Application) {
        if take_open() {
            self.open(app);
        }
        if !self.open {
            return;
        }
        let mut open = true;
        let mut apply = false;
        let spec = crate::chrome::ModalSpec::new("time-signatures", "Time signatures", 420.0);
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                ui.label("Enter one change per line, such as 33 7/8 for 7/8 from bar 33. These changes affect the editor ruler.");
                ui.add(egui::TextEdit::multiline(&mut self.text).desired_rows(6).desired_width(f32::INFINITY).hint_text("33 7/8"));
                if !self.error.is_empty() {
                    ui.label(RichText::new(&self.error).color(crate::theme::palette().error));
                }
            });
            let mut close_now = false;
            let busy = app.is_busy();
            let can_clear = !self.text.trim().is_empty() && !busy;
            m.footer(|ui| {
                ui.horizontal(|ui| {
                    if crate::chrome::secondary_button(ui, "Clear", can_clear)
                        .on_hover_text("Clear all custom time signatures")
                        .on_disabled_hover_text("No time signatures to clear")
                        .clicked()
                    {
                        self.text.clear();
                        self.error.clear();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::chrome::primary_button(ui, "Apply", !busy).on_disabled_hover_text("Wait for the current task to finish").clicked() {
                            apply = true;
                        }
                        if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                            close_now = true;
                        }
                    });
                });
            });
            if close_now {
                m.close();
            }
        });
        if apply {
            match parse(&self.text) {
                Err(rule) => self.error = rule.into(),
                Ok(value) => {
                    self.open = false;
                    let result = if app.document().is_some_and(|d| d.path == self.map) {
                        app.set_time_signatures(value)
                    } else {
                        Err("The open difficulty changed. Reopen Time signatures to try again.".into())
                    };
                    if let Err(error) = result {
                        app.set_error(Some(error));
                    }
                }
            }
        }
        if !open {
            self.open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rules of Tauri's Apply: bar 1 or later, 1–32 beats, a unit of 1, 2, 4, 8 or 16.
    #[test]
    fn the_lines_read_as_tauri_s() {
        let sig = |bar, numerator, denominator| EditorTimeSignature { bar, numerator, denominator };
        assert_eq!(parse("33 7/8\n\n 1  4 / 4 "), Ok(vec![sig(33, 7, 8), sig(1, 4, 4)]));
        assert_eq!(parse(""), Ok(vec![]));
        for bad in ["0 4/4", "1 0/4", "1 33/4", "1 4/3", "1 4/32", "4/4", "1 4/4 x", "-1 4/4", "1.5 4/4", "4294967296 4/4"] {
            assert_eq!(parse(bad), Err(RULE), "{bad}");
        }
        assert_eq!(parse("4294967295 4/4"), Ok(vec![sig(4_294_967_295, 4, 4)]));
        assert_eq!(format(&[sig(33, 7, 8), sig(1, 4, 4)]), "33 7/8\n1 4/4");
    }
}
