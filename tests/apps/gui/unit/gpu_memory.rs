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
