use super::*;

pub struct Document {
    pub source: Arc<Source>,
    pub waveform: WaveLevels,
    pub analysis: Analysis,
    pub sheet: Sheet,
    pub track: MeterTrack,
    pub click_setup: ClickSetup,
    pub count: MeterPlan,
    pub beats: Vec<Beat>,
    pub checks: Vec<Check>,
    pub duration_ms: f64,
    pub revision: u64,
    pub is_demo: bool,
    pub(super) monitor: Option<drums::Monitor>,
}

impl Document {
    pub(super) fn build(
        source: Source,
        waveform: WaveLevels,
        sheet: Sheet,
        track: MeterTrack,
        click_setup: ClickSetup,
        analysis: Analysis,
        is_demo: bool,
    ) -> Self {
        let duration_ms = source.clip.duration_ms();
        let mut d = Self {
            source: Arc::new(source),
            waveform,
            sheet,
            track,
            click_setup,
            count: Default::default(),
            analysis,
            beats: vec![],
            checks: vec![],
            duration_ms,
            revision: 0,
            is_demo,
            monitor: None,
        };
        d.rebuild();
        d
    }
    pub(super) fn rebuild(&mut self) {
        self.beats = self.sheet.beats(self.duration_ms);
        self.checks = self.sheet.checks(&self.analysis, self.duration_ms);
        self.recount();
    }

    pub(super) fn recount(&mut self) {
        self.count = MeterPlan::project(&self.track, &self.sheet.lines, &self.beats, self.duration_ms);
    }

    pub fn beat_at(&self, ms: f64) -> Option<Beat> {
        self.beats.get(self.beats.partition_point(|b| b.time_ms <= ms).saturating_sub(1)).copied()
    }
    pub fn bar_range(&self, ms: f64) -> Option<(f64, f64)> {
        if let Some(bar) = self.count.bar_at(ms) {
            return Some((bar.start_ms, bar.end_ms));
        }
        self.map_bar_range(ms)
    }
    pub(super) fn map_bar_range(&self, ms: f64) -> Option<(f64, f64)> {
        let i = self.beats.partition_point(|b| b.time_ms <= ms).saturating_sub(1);
        let b = self.beats.get(i)?;
        let start = self.beats[..=i].iter().rev().find(|x| x.index == 0).map_or(b.time_ms - f64::from(b.index) * b.beat_ms, |x| x.time_ms);
        let end = self.beats[i + 1..].iter().find(|x| x.index == 0).map_or(b.time_ms + f64::from(b.meter - b.index) * b.beat_ms, |x| x.time_ms);
        Some((start, end))
    }
    pub fn snap(&self, ms: f64) -> Option<f64> {
        nearest_attack(&self.analysis.attacks, ms)
    }

    pub(super) fn demo() -> Self {
        let lines = vec![Line::new(500., 500., 4), Line::new(8500., 400., 4)];
        let sheet = Sheet::new(lines.clone());
        let mut samples = vec![0f32; 16 * 8000];
        let mut attacks = Vec::new();
        let mut attack_colors = Vec::new();
        for b in sheet.beats(16000.).into_iter().filter(|b| (500.0..16000.).contains(&b.time_ms)) {
            let start = (b.time_ms * 8.) as usize;
            let strength = if b.index == 0 { 0.85 } else { 0.5 };
            attacks.push(Attack { time_ms: b.time_ms, strength });
            let step = if b.index == 0 { 0.10 } else { 0.28 };
            let hz = step * 8000. / std::f32::consts::TAU;
            let band = if hz < 270. { AttackBand::Low } else { AttackBand::Mid };
            attack_colors.push(AttackColor { band, intensity: strength as f32 });
            for (i, s) in samples[start..].iter_mut().take(480).enumerate() {
                let t = i as f32;
                *s = strength as f32 * (t * step).sin() * (1. - t / 480.).powi(4);
            }
        }
        let waveform = WaveLevels::from_samples(&samples, 1, 8000);
        let clip = Arc::new(dawsu_audio::AudioClip { samples, channels: 1, sample_rate: 8000 });
        let source = Source {
            audio_path: PathBuf::new(),
            map_path: None,
            artist: String::new(),
            difficulty: String::new(),
            title: "Practice • 120 to 150 BPM".into(),
            difficulties: 0,
            different: 0,
            map_lines: vec![],
            clip,
            audio_hash: String::new(),
            map_hash: String::new(),
            map_key: String::new(),
        };
        Self::build(
            source,
            waveform,
            sheet,
            MeterTrack::default(),
            ClickSetup::default(),
            Analysis { pulse: lines.clone(), lines, attacks, attack_colors, margins: vec![] },
            true,
        )
    }
}
