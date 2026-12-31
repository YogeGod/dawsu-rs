use super::*;
#[test]
fn clips_are_short_audible_and_have_headroom() {
    for (line, range) in [(Line::Greeting, 0.2..0.9), (Line::BugSaved, 1.5..4.0)] {
        let pcm = line.stereo();
        assert!(range.contains(&(pcm.len() as f32 / (2 * Line::RATE) as f32)));
        assert!(pcm.as_chunks::<2>().0.iter().all(|s| s[0] == s[1]));
        let peak = pcm.iter().map(|x| x.abs()).fold(0., f32::max);
        assert!((0.05..0.9).contains(&peak));
    }
}
