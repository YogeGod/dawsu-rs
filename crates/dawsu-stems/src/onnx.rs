//! Retryable ONNX Runtime initialization and HT-Demucs CPU inference.

use crate::audio::separate_stereo_chunks;
use crate::{CHUNK_SAMPLES, HOP_SAMPLES};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

static ORT_ENV: Mutex<Option<ort::environment::Environment>> = Mutex::new(None);

fn get_or_try_init_env<T: Clone>(
    slot: &Mutex<Option<T>>,
    init: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let mut guard = slot.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = guard.as_ref() {
        return Ok(existing.clone());
    }
    let created = init()?;
    *guard = Some(created.clone());
    Ok(created)
}

fn ort_environment(runtime_lib: &Path) -> Result<ort::environment::Environment, String> {
    get_or_try_init_env(&ORT_ENV, || {
        ort::init_from(runtime_lib)
            .map_err(|e| format!("Could not load ONNX Runtime ({}): {e}", runtime_lib.display()))?
            .with_name("dawsu-stem-separation")
            .build()
            .map_err(|e| format!("Could not initialize ONNX Runtime: {e}"))
    })
}

/// Runs HT-Demucs ONNX on CPU over planar 44.1 kHz stereo audio and returns the drums stem (index 0).
pub fn run_htdemucs_onnx(
    runtime_lib: &Path,
    model_path: &Path,
    left: &[f32],
    right: &[f32],
    cancel: &AtomicBool,
    mut on_chunk: impl FnMut(usize, usize),
) -> Result<(Vec<f32>, Vec<f32>), String> {
    let env = ort_environment(runtime_lib)?;
    let num_threads = std::thread::available_parallelism()
        .map(|n| n.get().clamp(1, 8))
        .unwrap_or(4);

    let mut session = ort::session::Session::builder(&env)
        .map_err(|e| format!("Could not create ONNX session builder: {e}"))?
        .with_intra_threads(num_threads)
        .map_err(|e| format!("Could not configure ONNX CPU threads: {e}"))?
        .commit_from_file(model_path)
        .map_err(|e| format!("Could not load HT-Demucs ONNX model: {e}"))?;

    let input_name = session
        .inputs()
        .first()
        .map(|i| i.name().to_string())
        .ok_or_else(|| "ONNX model has no inputs.".to_string())?;
    let output_name = session
        .outputs()
        .first()
        .map(|o| o.name().to_string())
        .ok_or_else(|| "ONNX model has no outputs.".to_string())?;

    separate_stereo_chunks(
        left,
        right,
        CHUNK_SAMPLES,
        HOP_SAMPLES,
        cancel,
        |chunk_l, chunk_r, chunk_num, total_chunks| {
            on_chunk(chunk_num, total_chunks);
            let mut input_buf = Vec::with_capacity(2 * CHUNK_SAMPLES);
            input_buf.extend_from_slice(chunk_l);
            input_buf.extend_from_slice(chunk_r);

            let input_tensor =
                ort::value::Tensor::<f32>::from_array(([1usize, 2usize, CHUNK_SAMPLES], input_buf))
                    .map_err(|e| format!("Could not build ONNX input tensor: {e}"))?;

            let outputs = session
                .run(vec![(input_name.as_str(), input_tensor)])
                .map_err(|e| format!("ONNX inference failed on chunk {chunk_num}: {e}"))?;

            let out_value = outputs
                .get(output_name.as_str())
                .ok_or_else(|| "ONNX model returned no output tensor.".to_string())?;

            let (shape, data) = out_value
                .try_extract_tensor::<f32>()
                .map_err(|e| format!("Could not read ONNX output tensor: {e}"))?;

            // Expected HT-Demucs output: [1, 4, 2, 343980] (or [4, 2, 343980]), stem 0 = drums.
            let needed = 2 * CHUNK_SAMPLES;
            if data.len() < needed {
                return Err(format!(
                    "Unexpected ONNX output tensor shape {shape:?} (len {} < {needed}).",
                    data.len()
                ));
            }
            let drums_l = data[0..CHUNK_SAMPLES].to_vec();
            let drums_r = data[CHUNK_SAMPLES..2 * CHUNK_SAMPLES].to_vec();
            Ok((drums_l, drums_r))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    #[test]
    fn failed_env_init_is_retryable_and_success_is_cached() {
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
    }

    #[test]
    fn ort_environment_missing_library_fails_without_caching_error() {
        let scratch = Scratch::new("stem-ort-missing");
        let missing = scratch.path("missing-onnxruntime.dll");

        let first = ort_environment(&missing).unwrap_err();
        let second = ort_environment(&missing).unwrap_err();
        assert!(first.contains("Could not load ONNX Runtime"), "{first}");
        assert!(second.contains("Could not load ONNX Runtime"), "{second}");
        assert!(ORT_ENV.lock().unwrap_or_else(|e| e.into_inner()).is_none());
    }
}
