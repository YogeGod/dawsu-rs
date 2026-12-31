#[test]
fn host_cpp_sets_process_data_mode_for_offline_rendering() {
    let host_cpp = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../native/vst3-host/host.cpp");
    let source = std::fs::read_to_string(&host_cpp).expect("read native/vst3-host/host.cpp");
    let count = source.matches("data.processMode = offline ? kOffline : kRealtime;").count();
    assert!(count >= 2, "native/vst3-host/host.cpp must set data.processMode = offline ? kOffline : kRealtime in Block() and Block::Process(); found {count}");
}

#[test]
fn host_cpp_says_when_a_block_was_not_rendered_because_of_a_restart() {
    let host_cpp = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../native/vst3-host/host.cpp");
    let source = std::fs::read_to_string(&host_cpp).expect("read native/vst3-host/host.cpp");
    assert!(source.contains(&format!("constexpr uint32_t StatusRestarting = {STATUS_RESTARTING};")));
    assert!(source.contains("shm->status.store(StatusRestarting, std::memory_order_release);"));
}

#[test]
fn host_cpp_does_not_attach_cross_process_owner_via_gwlp_hwndparent() {
    let host_cpp = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../native/vst3-host/host.cpp");
    let source = std::fs::read_to_string(&host_cpp).expect("read native/vst3-host/host.cpp");
    assert!(
        !source.contains("GWLP_HWNDPARENT"),
        "native/vst3-host/host.cpp must not set cross-process GWLP_HWNDPARENT (attaches Win32 input queues and deadlocks synchronous UI commands)"
    );
}
