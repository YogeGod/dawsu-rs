use super::*;
use crate::session::tests::folder;

#[test]
fn no_consent_or_cancel_never_creates_a_folder() {
    let root = folder();
    let clip = AudioClip { samples: vec![0.; 100], channels: 1, sample_rate: 44100 };
    let stop = AtomicBool::new(false);
    assert!(separate(&root, None, &clip, false, &stop, &|_| {}).unwrap().is_none());
    stop.store(true, Ordering::Relaxed);
    assert!(separate(&root, None, &clip, true, &stop, &|_| {}).is_err());
    assert!(!root.exists());
}

#[test]
fn only_direct_files_of_the_pinned_size_and_digest_qualify() {
    let root = folder();
    let dir = stems::models_dir(&root);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("fixture");
    std::fs::write(&file, b"abc").unwrap();
    let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    assert!(verified(&file, hash, 3));
    assert!(!verified(&file, hash, 2));
    assert!(!verified(&file, stems::DEFAULT_MODEL_SHA256, 3));
    assert!(checked_runtime(&root, &file, hash, 3).is_err());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn resampled_stereo_keeps_zero_and_late_impulses_on_the_same_clock() {
    let mut clip = AudioClip { samples: vec![0.; 48000 * 2], channels: 2, sample_rate: 48000 };
    clip.samples[0] = 0.5;
    clip.samples[47840 * 2 + 1] = -0.75;
    let stop = AtomicBool::new(false);
    let (left, right) = planar(&clip, 0..44100, &stop).unwrap();
    assert_eq!((left.len(), right.len()), (44100, 44100));
    assert_eq!((left[0], right[0]), (0.5, 0.));
    assert_eq!((left[43953], right[43953]), (0., -0.75));
    let out = MODEL.run(&clip, &stop, &|_| {}, |_, l, r, _| Ok((l.to_vec(), r.to_vec()))).unwrap();
    assert_eq!((out.channels, out.sample_rate, out.samples.len()), (2, 44100, 88200));
    assert_eq!(&out.samples[43953 * 2..43953 * 2 + 2], &[0., -0.75]);
}

#[test]
fn mono_is_duplicated_and_bad_output_is_silenced_or_rejected() {
    let clip = AudioClip { samples: vec![0.25, -0.5], channels: 1, sample_rate: 44100 };
    let stop = AtomicBool::new(false);
    let (l, r) = planar(&clip, 0..2, &stop).unwrap();
    assert_eq!(l, clip.samples);
    assert_eq!(l, r);
    assert!(MODEL.run(&clip, &stop, &|_| {}, |_, _, _, _| Ok((vec![0.; 3], vec![0.; 3]))).is_err());
    let out = MODEL.run(&clip, &stop, &|_| {}, |_, _, _, _| Ok((vec![f32::NAN, 0.25], vec![0.5, f32::INFINITY]))).unwrap();
    assert_eq!(out.samples, [0., 0.5, 0.25, 0.]);
    assert!(check_budget(44100 * 1800, 44100).is_ok());
    assert!(check_budget(usize::MAX, 8000).is_err());
    assert!(check_budget(100, 0).is_err());
    stop.store(true, Ordering::Relaxed);
    assert!(planar(&clip, 0..2, &stop).is_err());
}

#[test]
fn batches_match_whole_song_at_fractional_positions_and_irregular_tail() {
    let stop = AtomicBool::new(false);
    let grid = Grid { window: 40, hop: 30, limit: 4 };
    for frames in [1, 40, 130, 131, 132, 159, 160, 191, 251, 435] {
        let n = (frames * 48000 + 22050) / 44100;
        let mut clip = AudioClip { samples: vec![0.; n * 2], channels: 2, sample_rate: 48000 };
        for i in (0..n).step_by(7) {
            clip.samples[2 * i] = 0.75;
            clip.samples[2 * i + 1] = -0.5;
        }
        let transform = |l: &[f32], r: &[f32], index: usize| {
            let gain = index as f32 * 0.125;
            Ok((l.iter().map(|x| x + gain).collect(), r.iter().map(|x| x - gain).collect()))
        };
        let (l, r) = stems::interleaved_to_stereo_44100(&clip.samples, 2, 48000);
        assert_eq!(l.len(), frames);
        let expected = stems::separate_stereo_chunks(&l, &r, 40, 30, &stop, |l, r, i, _| transform(l, r, i)).unwrap();
        let progress = std::cell::Cell::new(0.);
        let out = grid
            .run(
                &clip,
                &stop,
                &|p| {
                    assert!(p >= progress.get() && p <= 1.);
                    progress.set(p)
                },
                |base, l, r, report| {
                    assert!(l.len() <= 130);
                    stems::separate_stereo_chunks(l, r, 40, 30, &stop, |l, r, i, _| {
                        report(i);
                        transform(l, r, base + i)
                    })
                },
            )
            .unwrap();
        assert_eq!(progress.get(), 1.);
        assert_eq!(out.samples.len(), frames * 2);
        for (i, pair) in out.samples.as_chunks::<2>().0.iter().enumerate() {
            assert_eq!(*pair, [expected.0[i], expected.1[i]], "frame {i} of {frames}");
        }
    }
}

#[test]
fn foreign_runtime_error_explains_how_to_retry() {
    let message = checked_runtime(&folder(), Path::new("other"), "", 0).unwrap_err();
    assert!(message.contains("ORT_DYLIB_PATH"));
}
