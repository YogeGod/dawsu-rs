use super::*;

#[test]
fn simple_two_strip_merge_compensates_dry_path_to_512_samples() {
    let master = 3;
    let plan = compute_pdc(&[
        PdcNode { id: 0, own_latency: 0, outputs: vec![master] },
        PdcNode { id: 16, own_latency: 512, outputs: vec![master] },
        PdcNode { id: master, own_latency: 0, outputs: vec![] },
    ])
    .unwrap();

    assert_eq!(plan.total_latency, 512);
    assert_eq!(plan.delay_for_edge(0, master), 512);
    assert_eq!(plan.delay_for_edge(16, master), 0);
}

#[test]
fn diamond_send_bus_dag_aligns_every_path_to_total_latency() {
    let nodes = vec![
        PdcNode { id: 16, own_latency: 100, outputs: vec![2, 20] },
        PdcNode { id: 17, own_latency: 400, outputs: vec![2] },
        PdcNode { id: 20, own_latency: 250, outputs: vec![2] },
        PdcNode { id: 2, own_latency: 64, outputs: vec![3] },
        PdcNode { id: 1, own_latency: 128, outputs: vec![3] },
        PdcNode { id: 3, own_latency: 32, outputs: vec![] },
    ];
    let plan = compute_pdc(&nodes).unwrap();
    // Longest path into node 2: 17 (400) -> 2 (400 + 64 = 464).
    // Parallel send 16 -> 20 -> 2: 100 + 250 = 350 -> edge 20->2 needs +50.
    // Direct 16 -> 2: 100 -> edge 16->2 needs +300.
    // Edge 1 -> 3: node 1 takes 128, node 2 finishes at 464 -> edge 1->3 needs +336.
    assert_eq!(plan.delay_for_edge(16, 20), 0);
    assert_eq!(plan.delay_for_edge(16, 2), 300);
    assert_eq!(plan.delay_for_edge(20, 2), 50);
    assert_eq!(plan.delay_for_edge(17, 2), 0);
    assert_eq!(plan.delay_for_edge(1, 3), 336);
    assert_eq!(plan.delay_for_edge(2, 3), 0);
    assert_eq!(plan.total_latency, 496);
}

#[test]
fn cycle_returns_err() {
    let res = compute_pdc(&[PdcNode { id: 1, own_latency: 10, outputs: vec![2] }, PdcNode { id: 2, own_latency: 10, outputs: vec![1] }]);
    assert!(res.is_err());
}

#[test]
fn delay_line_aligns_impulse_at_512_and_crossfades_to_256_smoothly() {
    let mut dl = DelayLine::new(1024, 48_000);
    dl.set_delay_immediate(512);
    let mut left = vec![0.0_f32; 1024];
    let mut right = vec![0.0_f32; 1024];
    left[0] = 1.0;
    right[0] = -0.5;
    dl.process_block(&mut left, &mut right);

    let peak_pos = left.iter().position(|&s| (s - 1.0).abs() < 1e-6).expect("impulse at sample 512");
    assert_eq!(peak_pos, 512);
    assert!((right[512] + 0.5).abs() < 1e-6);

    // Crossfade cleanly to 256 samples over ~10 ms (480 samples at 48 kHz) then verify exact 256 offset.
    dl.set_delay_crossfade(256);
    let mut xf_l = vec![0.25_f32; 512];
    let mut xf_r = vec![0.25_f32; 512];
    dl.process_block(&mut xf_l, &mut xf_r);
    assert!(xf_l.iter().all(|s| s.is_finite()));

    let mut test_l = vec![0.0_f32; 512];
    let mut test_r = vec![0.0_f32; 512];
    test_l[0] = 0.75;
    dl.process_block(&mut test_l, &mut test_r);
    assert!((test_l[256] - 0.75).abs() < 1e-6);
}
