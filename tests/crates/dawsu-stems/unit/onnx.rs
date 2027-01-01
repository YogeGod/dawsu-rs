use super::*;
use dawsu_test_support::Scratch;

#[test]
fn a_failed_start_of_the_separation_runtime_can_be_tried_again() {
    let slot: Mutex<Option<u32>> = Mutex::new(None);
    let mut calls = 0usize;

    let err = get_or_try_init_env(&slot, || {
        calls += 1;
        Err("transient load failure".into())
    })
    .unwrap_err();
    assert_eq!(err, "transient load failure");
    assert_eq!(calls, 1);

    let first = get_or_try_init_env(&slot, || {
        calls += 1;
        Ok(42)
    })
    .unwrap();
    assert_eq!(first, 42);
    assert_eq!(calls, 2);

    let cached = get_or_try_init_env(&slot, || {
        calls += 1;
        Ok(99)
    })
    .unwrap();
    assert_eq!(cached, 42);
    assert_eq!(calls, 2);

    let scratch = Scratch::new("stem-ort-missing");
    let missing = scratch.path("missing-onnxruntime.dll");

    let first = ort_environment(&missing).unwrap_err();
    let second = ort_environment(&missing).unwrap_err();
    assert!(first.contains("Could not load ONNX Runtime"), "{first}");
    assert!(second.contains("Could not load ONNX Runtime"), "{second}");
    assert!(ORT_ENV.lock().unwrap_or_else(|e| e.into_inner()).is_none());
}
