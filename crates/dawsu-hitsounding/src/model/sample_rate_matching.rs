use super::Hitsounds;
use dawsu_osu_format::OsuFile;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct SampleRateMatching {
    original: bool,
    enabled: bool,
}

impl SampleRateMatching {
    pub(crate) fn read(file: &OsuFile) -> Self {
        let enabled = file.general("SamplesMatchPlaybackRate").as_deref() == Some("1");
        Self { original: enabled, enabled }
    }
}

impl Hitsounds {
    /// Whether this difficulty's samples follow the song's playback rate.
    pub fn samples_match_playback_rate(&self) -> bool {
        self.sample_rate_matching.enabled
    }

    pub fn set_samples_match_playback_rate(&mut self, enabled: bool) {
        self.sample_rate_matching.enabled = enabled;
    }

    /// Adopt a new disk baseline while retaining the value chosen by Live Sync.
    pub fn rebase_sample_rate(&mut self, baseline: bool, value: bool) {
        self.sample_rate_matching = SampleRateMatching { original: baseline, enabled: value };
    }

    /// The edit relative to decompilation, even if a later Save changed the file on disk.
    pub fn sample_rate_override(&self) -> Option<bool> {
        let setting = self.sample_rate_matching;
        (setting.enabled != setting.original).then_some(setting.enabled)
    }
}
