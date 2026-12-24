//! GPU memory (P2-05 S6): wgpu options that keep eframe's low-latency surface but use small
//! allocator blocks, the F12 allocator report, and the dialog shown when the GPU cannot start.

use eframe::egui;
use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup};
use eframe::wgpu;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The graphics systems dawsu! may pick from: DX12/Vulkan only (owner decision 6.2). On Linux also
/// OpenGL: wgpu takes Vulkan when the graphics card has it, and a card without Vulkan would
/// otherwise be drawn by the processor (Mesa's software Vulkan) or not start at all.
const BACKENDS: wgpu::Backends = if cfg!(target_os = "linux") { wgpu::Backends::PRIMARY.union(wgpu::Backends::GL) } else { wgpu::Backends::PRIMARY };

/// eframe's defaults with [`BACKENDS`], `HighPerformance` (owner decision 6.1) and
/// `MemoryHints::MemoryUsage` (8 MB / 4 MB blocks instead of 128 MB / 64 MB).
/// `WGPU_BACKEND` and `WGPU_POWER_PREF` still override.
pub fn wgpu_options() -> WgpuConfiguration {
    let mut options = eframe::NativeOptions::default().wgpu_options;
    if let WgpuSetup::CreateNew(create) = &mut options.wgpu_setup {
        create.instance_descriptor.backends = wgpu::Backends::from_env().unwrap_or(BACKENDS);
        create.power_preference = wgpu::PowerPreference::from_env().unwrap_or(wgpu::PowerPreference::HighPerformance);
        let base = Arc::clone(&create.device_descriptor);
        create.device_descriptor = Arc::new(move |adapter| with_memory_usage(base(adapter)));
    }
    options
}

/// Keeps the base limits (8192 textures, GL downlevel) and only changes the memory hints.
fn with_memory_usage(desc: wgpu::DeviceDescriptor<'static>) -> wgpu::DeviceDescriptor<'static> {
    wgpu::DeviceDescriptor { memory_hints: wgpu::MemoryHints::MemoryUsage, ..desc }
}

static DEVICE: OnceLock<wgpu::Device> = OnceLock::new();
/// When it was taken, and (allocated, capacity) bytes when the backend reports them.
type Sample = (Instant, Option<(u64, u64)>);
static SAMPLE: Mutex<Option<Sample>> = Mutex::new(None);

/// Keeps the wgpu device so the F12 drawer can read its allocator report.
pub fn bind(cc: &eframe::CreationContext<'_>) {
    if let Some(state) = &cc.wgpu_render_state {
        let _ = DEVICE.set(state.device.clone());
    }
}

/// F12 drawer rows: wgpu allocator allocated / capacity, sampled at most once a second.
pub fn allocator_ui(ui: &mut egui::Ui) {
    let Some(device) = DEVICE.get() else {
        ui.label("GPU allocator: no wgpu device");
        return;
    };
    let mut sample = SAMPLE.lock().unwrap_or_else(|e| e.into_inner());
    if sample.is_none_or(|(at, _)| at.elapsed() >= Duration::from_secs(1)) {
        let report = device.generate_allocator_report().map(|r| (r.total_allocated_bytes, r.total_reserved_bytes));
        *sample = Some((Instant::now(), report));
    }
    match sample.and_then(|(_, report)| report) {
        Some((allocated, capacity)) => ui.label(format!(
            "GPU allocator: {} allocated, {} capacity",
            crate::bounce::format_megabytes(allocated as f64),
            crate::bounce::format_megabytes(capacity as f64)
        )),
        None => ui.label("GPU allocator: this backend gives no report"),
    };
    ui.ctx().request_repaint_after(Duration::from_secs(1));
}

/// Tells the user the window could not start; a GPU failure names the GL backend as the way out.
pub fn report_start_failure(err: &eframe::Error) {
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("dawsu! could not start")
        .set_description(match err {
            eframe::Error::Wgpu(_) => format!("The GPU could not start: {err}\n\nTry starting dawsu! with the environment variable WGPU_BACKEND=gl."),
            _ => format!("dawsu! could not open its window: {err}"),
        })
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wgpu_options_keep_low_latency_env_override_and_memory_usage() {
        let base = eframe::NativeOptions::default().wgpu_options;
        let options = wgpu_options();
        assert_eq!(options.surface.present_mode, base.surface.present_mode);
        assert_eq!(options.surface.desired_maximum_frame_latency, base.surface.desired_maximum_frame_latency);
        let WgpuSetup::CreateNew(create) = &options.wgpu_setup else { panic!("expected CreateNew") };
        let backends = create.instance_descriptor.backends;
        assert_eq!(backends, wgpu::Backends::from_env().unwrap_or(BACKENDS));
        if std::env::var_os("WGPU_BACKEND").is_none() {
            assert!(backends.contains(wgpu::Backends::VULKAN));
            assert_eq!(backends.contains(wgpu::Backends::GL), cfg!(target_os = "linux"), "GL is off by default, except on Linux");
        }
        let desc = with_memory_usage(wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits { max_texture_dimension_2d: 8192, ..wgpu::Limits::default() },
            ..Default::default()
        });
        assert!(matches!(desc.memory_hints, wgpu::MemoryHints::MemoryUsage));
        assert_eq!(desc.required_limits.max_texture_dimension_2d, 8192, "base limits are kept");
    }
}
