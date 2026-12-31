use super::*;

#[test]
fn matching_bucket_does_not_merge_clips_with_different_unsampled_audio() {
    let clip = |sample| {
        let mut samples = vec![0.25; 128];
        samples[9] = sample;
        Arc::new(AudioClip { samples, channels: 1, sample_rate: 48000 })
    };
    let a = clip(0.5);
    let b = clip(0.75);
    assert_eq!(clip_signature(&a), clip_signature(&b));
    assert!(!clips_exact_eq(&a, &b));
    assert!(clips_exact_eq(&a, &clip(0.5)));
}
