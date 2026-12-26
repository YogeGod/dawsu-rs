//! Live MIDI input recording into hitsound lanes and keysound tracks.

use dawsu_audio::ClockSnapshot;
use dawsu_audio_instruments::midi_in::{MidiInputEvent, MidiInputRouter, TimestampedMidiEvent, list_midi_input_ports};
use dawsu_editor::tempo::{Snap, SnapSpacing};
use dawsu_editor::tools::ToolTarget;
use dawsu_editor_composer::{BatchHit, BatchOptions, Composer, Policy};
use dawsu_foundation::{SampleIdentity, SongTime};
use dawsu_hitsounding::drums::{DrumMap, render_notes};
use dawsu_hitsounding::model::DrumStrike;
use dawsu_keysounding::{KeysoundNote, KeysoundProject};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{self, TryRecvError};
use std::time::Instant;

const RETROSPECTIVE_RING_CAPACITY: usize = 512;

/// One captured MIDI Note-On event timestamped against the editor playback clock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RecordedMidiNote {
    pub time_ms: f64,
    pub pitch: u8,
    pub velocity: u8,
    pub channel: u8,
    pub duration_ms: Option<f64>,
}

/// One live keyboard lane tap captured against the editor playback clock.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordedTap {
    pub time_ms: f64,
    pub lane: SampleIdentity,
    pub volume: i32,
    pub strike: Option<DrumStrike>,
}

/// Summary returned after capturing buffered retrospective MIDI notes / taps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RetrospectiveCaptureStatus {
    pub committed_hits: usize,
    pub committed_keysounds: usize,
}

/// Persistent MIDI input listener that keeps the chosen port open across arm/disarm cycles
/// and recovers cleanly if a hardware MIDI device disconnects.
#[derive(Default)]
pub struct MidiListener {
    pub port_index: Option<usize>,
    pub port_name: Option<String>,
    pub last_error: Option<String>,
    pub(crate) wake: Option<dawsu_live_sync::WakeCallback>,
    router: Option<MidiInputRouter>,
    rx: Option<mpsc::Receiver<TimestampedMidiEvent>>,
}

impl MidiListener {
    pub fn new() -> Self {
        Self::default()
    }

    fn input_callback(&self, tx: mpsc::Sender<TimestampedMidiEvent>) -> impl Fn(TimestampedMidiEvent) + Send + use<> {
        let wake = self.wake.clone();
        move |event| {
            if tx.send(event).is_ok()
                && let Some(wake) = &wake
            {
                wake();
            }
        }
    }

    pub fn is_connected(&self) -> bool {
        self.rx.is_some()
    }

    pub fn disconnect(&mut self) {
        self.router = None;
        self.rx = None;
        self.port_index = None;
        self.port_name = None;
    }

    /// Opens `port_index` (or port `0` when `None` and hardware ports exist) persistently.
    pub fn select_port(&mut self, port_index: Option<usize>) -> Result<Option<String>, String> {
        let ports = list_midi_input_ports();
        let chosen_idx = port_index.or(if ports.is_empty() { None } else { Some(0) });
        if let Some(idx) = chosen_idx
            && let Some(name) = ports.get(idx).cloned()
        {
            if self.rx.is_some() && self.port_index == Some(idx) && self.port_name.as_deref() == Some(&name) {
                return Ok(Some(name));
            }
            let mut router = MidiInputRouter::new();
            let (tx, rx) = mpsc::channel();
            router.connect_port_timestamped(&name, self.input_callback(tx))?;
            self.router = Some(router);
            self.rx = Some(rx);
            self.port_index = Some(idx);
            self.port_name = Some(name.clone());
            self.last_error = None;
            return Ok(Some(name));
        }
        self.disconnect();
        Ok(None)
    }

    #[cfg(test)]
    pub(crate) fn attach_test_receiver(&mut self, rx: mpsc::Receiver<TimestampedMidiEvent>) {
        self.router = None;
        self.rx = Some(rx);
        self.last_error = None;
    }

    /// Drains all queued timestamped events, recovering cleanly on hot-unplug disconnects.
    pub fn drain(&mut self) -> Vec<TimestampedMidiEvent> {
        let Some(rx) = self.rx.as_ref() else {
            return Vec::new();
        };
        let mut events = Vec::new();
        let mut disconnected = false;
        loop {
            match rx.try_recv() {
                Ok(ev) => events.push(ev),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
        if disconnected {
            let lost = self.port_name.clone();
            self.router = None;
            self.rx = None;
            self.last_error = Some(match lost {
                Some(name) => format!("MIDI input \"{name}\" disconnected."),
                None => "MIDI input disconnected.".into(),
            });
        }
        events
    }
}

/// Bounded circular buffer preserving recent unarmed MIDI notes and keyboard taps.
#[derive(Debug, Default)]
pub struct RetrospectiveRing {
    midi: VecDeque<RecordedMidiNote>,
    pub(crate) lanes: VecDeque<Option<SampleIdentity>>,
    taps: VecDeque<RecordedTap>,
}

impl RetrospectiveRing {
    pub fn push_midi_note_on(&mut self, note: RecordedMidiNote) {
        if self.midi.len() >= RETROSPECTIVE_RING_CAPACITY {
            self.midi.pop_front();
            self.lanes.pop_front();
        }
        self.midi.push_back(note);
    }

    pub fn close_midi_note(&mut self, channel: u8, pitch: u8, end_ms: f64) {
        if let Some(open) = self.midi.iter_mut().rev().find(|n| n.channel == channel && n.pitch == pitch && n.duration_ms.is_none()) {
            open.duration_ms = Some((end_ms - open.time_ms).max(1.0));
        }
    }

    pub fn push_tap(&mut self, tap: RecordedTap) {
        if self.taps.len() >= RETROSPECTIVE_RING_CAPACITY {
            self.taps.pop_front();
        }
        self.taps.push_back(tap);
    }

    pub fn midi_len(&self) -> usize {
        self.midi.len()
    }

    pub fn is_empty(&self) -> bool {
        self.midi.is_empty() && self.taps.is_empty()
    }

    pub fn clear(&mut self) {
        self.midi.clear();
        self.lanes.clear();
        self.taps.clear();
    }

    pub fn take_all(&mut self) -> (Vec<RecordedMidiNote>, Vec<RecordedTap>) {
        self.lanes.clear();
        (self.midi.drain(..).collect(), self.taps.drain(..).collect())
    }
}

/// Summary returned when toggling live keyboard tap-recording on the timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TapRecordStatus {
    pub armed: bool,
    pub buffered_taps: usize,
    pub committed_taps: usize,
}

/// The title of the message that a take had nothing in it.
pub const NOTHING_RECORDED: &str = "Nothing recorded";

/// Summary returned to the UI when toggling or querying MIDI recording.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MidiRecordStatus {
    pub armed: bool,
    pub port_name: Option<String>,
    pub buffered_notes: usize,
    pub committed_notes: usize,
    /// Recorded in Keysounds: the count is notes in the track, not hits on lanes.
    pub keysounds: bool,
}

/// Manages live MIDI input capture (plus continuous unarmed retrospective capture).
pub struct MidiRecorder {
    pub armed: bool,
    pub port_index: Option<usize>,
    pub port_name: Option<String>,
    pub listener: MidiListener,
    pub retrospective: RetrospectiveRing,
    recorded: Vec<RecordedMidiNote>,
    pub(crate) lanes: Vec<Option<SampleIdentity>>,
    /// So many of the first notes were played over the lanes, which could not take them yet.
    for_lanes: usize,
    last_clock: Option<(Instant, f64, bool, f64)>,
    /// Events that came in as recording stopped. The next poll hands them on to the live sound.
    unheard: Vec<MidiInputEvent>,
}

impl Default for MidiRecorder {
    fn default() -> Self {
        Self::new()
    }
}

impl MidiRecorder {
    pub fn new() -> Self {
        Self {
            armed: false,
            port_index: None,
            port_name: None,
            listener: MidiListener::new(),
            retrospective: RetrospectiveRing::default(),
            recorded: Vec::new(),
            lanes: Vec::new(),
            for_lanes: 0,
            last_clock: None,
            unheard: Vec::new(),
        }
    }

    // Pin only resolved drum rows. An ambiguous input remains selectable on retry.
    pub(crate) fn pin_rows(&mut self, routes: Option<&routing::Routes>, selected: Option<&SampleIdentity>) {
        let resolve = |note: &RecordedMidiNote| {
            let routes = routes.filter(|r| r.has_input(note.pitch))?;
            routes.resolve(note, selected).ok().flatten().map(|(lane, _)| lane)
        };
        let ring = &mut self.retrospective;
        ring.lanes.extend(ring.midi.iter().skip(ring.lanes.len()).map(resolve));
        self.lanes.extend(self.recorded.iter().skip(self.lanes.len()).map(resolve));
    }

    pub(crate) fn retry(&mut self, notes: Vec<RecordedMidiNote>) {
        self.recorded = notes;
        self.armed = true;
    }

    /// The notes recorded so far, with the rows they are pinned to. Recording goes on. When they are
    /// for the keysound track, the ones that wait for a lane stay. A held note ends here.
    pub(crate) fn take_so_far(&mut self, for_track: bool) -> (Vec<RecordedMidiNote>, Vec<Option<SampleIdentity>>) {
        if let Some((polled_at, position_ms, true, speed)) = self.last_clock {
            self.close_held_notes(position_ms + polled_at.elapsed().as_secs_f64() * 1000.0 * speed);
        }
        self.for_lanes = if for_track { self.for_lanes.min(self.recorded.len()) } else { 0 };
        let lanes = self.lanes.split_off(self.for_lanes.min(self.lanes.len()));
        (self.recorded.split_off(self.for_lanes), lanes)
    }

    pub(crate) fn has_notes(&self) -> bool {
        !self.recorded.is_empty()
    }

    /// The lanes could not take the notes recorded so far: they wait until the lanes show again.
    pub(crate) fn wait_for_lanes(&mut self) {
        self.for_lanes = self.recorded.len();
    }

    /// Selects a persistent hardware MIDI port without arming recording.
    pub fn select_port(&mut self, port_index: Option<usize>) -> Result<Option<String>, String> {
        let name = self.listener.select_port(port_index)?;
        self.port_index = self.listener.port_index;
        self.port_name = self.listener.port_name.clone();
        Ok(name)
    }

    /// Arms MIDI recording, keeping or opening the persistent MIDI input listener cleanly.
    pub fn arm(&mut self, port_index: Option<usize>) -> Result<Option<String>, String> {
        self.recorded.clear();
        self.lanes.clear();
        self.for_lanes = 0;
        self.last_clock = None;
        let name = if port_index.is_some() || !self.listener.is_connected() { self.listener.select_port(port_index)? } else { self.listener.port_name.clone() };
        self.port_index = self.listener.port_index;
        self.port_name = self.listener.port_name.clone();
        self.armed = true;
        Ok(name)
    }

    /// Disarms MIDI recording after draining queued events while keeping `listener` open.
    pub fn disarm(&mut self) -> Vec<RecordedMidiNote> {
        if let Some((last_now, last_pos, last_playing, last_speed)) = self.last_clock {
            let now = Instant::now();
            let elapsed_ms = if last_playing { now.saturating_duration_since(last_now).as_secs_f64() * 1000.0 * last_speed } else { 0.0 };
            let _ = self.poll_with_clock(last_pos + elapsed_ms, last_playing, last_speed, now);
        }
        self.armed = false;
        self.last_clock = None;
        std::mem::take(&mut self.recorded)
    }

    /// Disarms MIDI recording after draining queued events against the exact current playback clock.
    pub fn disarm_with_clock(&mut self, position_ms: f64, playing: bool, speed: f64) -> Vec<RecordedMidiNote> {
        self.disarm_with_snapshot(None, position_ms, playing, speed)
    }

    /// Disarms MIDI recording using an optional audio-callback DLL [`ClockSnapshot`].
    pub fn disarm_with_snapshot(&mut self, snapshot: Option<ClockSnapshot>, position_ms: f64, playing: bool, speed: f64) -> Vec<RecordedMidiNote> {
        self.unheard = self.poll_with_snapshot(snapshot, position_ms, playing, speed, Instant::now());
        if playing {
            self.close_held_notes(position_ms);
        }
        self.armed = false;
        self.last_clock = None;
        std::mem::take(&mut self.recorded)
    }

    /// Drains live MIDI input events at `1.0Ã—` playback speed.
    pub fn poll(&mut self, position_ms: f64, playing: bool) -> Vec<MidiInputEvent> {
        self.poll_with_clock(position_ms, playing, 1.0, Instant::now())
    }

    /// Drains live MIDI input events using linear fallback timing (`poll_with_snapshot(None, ...)`).
    pub fn poll_with_clock(&mut self, position_ms: f64, playing: bool, speed: f64, now: Instant) -> Vec<MidiInputEvent> {
        self.poll_with_snapshot(None, position_ms, playing, speed, now)
    }

    /// Drains live MIDI input events using the audio callback's DLL [`ClockSnapshot`] when
    /// available, updating both the continuous [`RetrospectiveRing`] and armed buffer.
    pub fn poll_with_snapshot(&mut self, snapshot: Option<ClockSnapshot>, position_ms: f64, playing: bool, speed: f64, now: Instant) -> Vec<MidiInputEvent> {
        let eff_speed = if speed.is_finite() && speed > 0.0 { speed } else { 1.0 };
        let prev_clock = self.last_clock;
        self.last_clock = Some((now, position_ms.max(0.0), playing, eff_speed));
        // Playback stopped or jumped back. A Stop can also jump to the start.
        if let Some((_, prev_pos, true, _)) = prev_clock
            && (!playing || position_ms < prev_pos)
        {
            self.close_held_notes(prev_pos.max(position_ms));
        }

        let stamped_events = self.listener.drain();
        self.port_index = self.listener.port_index;
        self.port_name = self.listener.port_name.clone();

        let mut events = std::mem::take(&mut self.unheard);
        for stamped in stamped_events {
            events.push(stamped.event);
            let mut event_ms = if let Some(snap) = snapshot.filter(|s| s.playing) {
                snap.instant_to_song_ms(stamped.received_at)
            } else if playing {
                let age_ms = now.saturating_duration_since(stamped.received_at).as_secs_f64() * 1000.0 * eff_speed;
                (position_ms - age_ms).max(0.0)
            } else {
                position_ms.max(0.0)
            };
            if playing
                && let Some((prev_instant, prev_pos, prev_playing, _)) = prev_clock
                && !prev_playing
                && stamped.received_at >= prev_instant
            {
                event_ms = event_ms.max(prev_pos);
            }

            match stamped.event {
                MidiInputEvent::NoteOn { channel, pitch, velocity } if velocity > 0 => {
                    let note = RecordedMidiNote { time_ms: event_ms, pitch, velocity, channel, duration_ms: None };
                    self.retrospective.push_midi_note_on(note);
                    if self.armed && playing {
                        self.recorded.push(note);
                    }
                }
                MidiInputEvent::NoteOn { channel, pitch, velocity: 0 } | MidiInputEvent::NoteOff { channel, pitch } => {
                    self.retrospective.close_midi_note(channel, pitch, event_ms);
                    if self.armed && playing {
                        Self::close_open_note(&mut self.recorded, channel, pitch, event_ms);
                    }
                }
                _ => {}
            }
        }
        events
    }

    /// Ends every note whose key is still down, also those kept for Capture.
    fn close_held_notes(&mut self, end_ms: f64) {
        for note in self.recorded.iter_mut().chain(&mut self.retrospective.midi).filter(|n| n.duration_ms.is_none()) {
            note.duration_ms = Some((end_ms - note.time_ms).max(1.0));
        }
    }

    fn close_open_note(notes: &mut [RecordedMidiNote], channel: u8, pitch: u8, end_ms: f64) {
        if let Some(open) = notes.iter_mut().rev().find(|n| n.channel == channel && n.pitch == pitch && n.duration_ms.is_none()) {
            open.duration_ms = Some((end_ms - open.time_ms).max(1.0));
        }
    }

    /// Records a simulated or virtual MIDI event at `time_ms` into retrospective (always)
    /// and armed capture (when armed).
    pub fn record_event(&mut self, time_ms: f64, event: MidiInputEvent) {
        self.record_retrospective_event(time_ms, event);
        if !self.armed {
            return;
        }
        let clamped_ms = time_ms.max(0.0);
        match event {
            MidiInputEvent::NoteOn { channel, pitch, velocity } if velocity > 0 => {
                self.recorded.push(RecordedMidiNote { time_ms: clamped_ms, pitch, velocity, channel, duration_ms: None });
            }
            MidiInputEvent::NoteOn { channel, pitch, velocity: 0 } | MidiInputEvent::NoteOff { channel, pitch } => {
                Self::close_open_note(&mut self.recorded, channel, pitch, clamped_ms);
            }
            _ => {}
        }
    }

    /// Records an unarmed virtual MIDI event directly into [`RetrospectiveRing`].
    pub fn record_retrospective_event(&mut self, time_ms: f64, event: MidiInputEvent) {
        let clamped_ms = time_ms.max(0.0);
        match event {
            MidiInputEvent::NoteOn { channel, pitch, velocity } if velocity > 0 => {
                self.retrospective.push_midi_note_on(RecordedMidiNote { time_ms: clamped_ms, pitch, velocity, channel, duration_ms: None });
            }
            MidiInputEvent::NoteOn { channel, pitch, velocity: 0 } | MidiInputEvent::NoteOff { channel, pitch } => {
                self.retrospective.close_midi_note(channel, pitch, clamped_ms);
            }
            _ => {}
        }
    }

    /// Records a live unarmed keyboard tap into [`RetrospectiveRing`].
    pub fn record_retrospective_tap(&mut self, tap: RecordedTap) {
        self.retrospective.push_tap(tap);
    }

    /// Drains all buffered retrospective MIDI notes and keyboard taps.
    pub fn take_retrospective(&mut self) -> (Vec<RecordedMidiNote>, Vec<RecordedTap>) {
        self.retrospective.take_all()
    }
}

pub(crate) fn build_pitch_to_lane_map(composer: &Composer, drum_map: Option<&DrumMap>) -> HashMap<u8, SampleIdentity> {
    let real_lanes = composer.hitsounds().lanes();
    let mut note_to_lane: HashMap<u8, SampleIdentity> =
        render_notes(drum_map, real_lanes).into_iter().map(|(identity, midi_note)| (midi_note, identity)).collect();
    // Map remaining visible lanes sequentially from middle C (60) upward (tdd-application.md Resp 35).
    let mut next_note: u8 = 60;
    for lane in &composer.lanes {
        if note_to_lane.values().any(|existing| existing == lane) {
            continue;
        }
        while next_note < 127 && note_to_lane.contains_key(&next_note) {
            next_note += 1;
        }
        if let std::collections::hash_map::Entry::Vacant(e) = note_to_lane.entry(next_note) {
            e.insert(lane.clone());
            next_note = next_note.saturating_add(1);
        }
    }
    note_to_lane
}

/// `time_ms` quantized to `snap_divisor` in the composer's snap mode: Snap mode Objects lands on
/// the closest object time, the grid modes on the closest `1/divisor` line.
fn quantize_ms(composer: &Composer, time_ms: f64, snap_divisor: Option<u32>) -> f64 {
    let Some(divisor) = snap_divisor.filter(|d| *d > 0) else {
        return time_ms;
    };
    let Ok(spacing) = SnapSpacing::fraction(divisor) else {
        return time_ms;
    };
    Snap { on: true, mode: composer.snap_mode, spacing }.time(&composer.tempo, composer.object_times(), SongTime::from_ms(time_ms)).ms().max(0.0)
}

fn map_pitch_to_lane(pitch: u8, note_to_lane: &HashMap<u8, SampleIdentity>) -> Option<SampleIdentity> {
    note_to_lane.get(&pitch).cloned()
}

pub(crate) mod routing;

/// Commits recorded MIDI notes into `composer` as a single `"Record MIDI"` undo step.
pub fn commit_to_composer(notes: &[RecordedMidiNote], composer: &mut Composer, drum_map: Option<&DrumMap>, snap_divisor: Option<u32>) -> Result<usize, String> {
    record_notes(notes, composer, drum_map, snap_divisor, None)
}

pub(crate) fn record_notes(
    notes: &[RecordedMidiNote],
    composer: &mut Composer,
    drum_map: Option<&DrumMap>,
    snap_divisor: Option<u32>,
    selected: Option<usize>,
) -> Result<usize, String> {
    if notes.is_empty() {
        return Ok(0);
    }
    let routes = routing::Routes::new(composer, drum_map);
    record_notes_routed(notes, composer, &routes, snap_divisor, selected, &[])
}

pub(crate) fn record_notes_routed(
    notes: &[RecordedMidiNote],
    composer: &mut Composer,
    routes: &routing::Routes,
    snap_divisor: Option<u32>,
    selected: Option<usize>,
    lanes: &[Option<SampleIdentity>],
) -> Result<usize, String> {
    let selected = selected.and_then(|i| composer.lanes.get(i));
    let mut strikes = Vec::new();
    let mut volumes = Vec::new();

    let mut hits = Vec::with_capacity(notes.len());
    for (i, note) in notes.iter().enumerate() {
        let selected = lanes.get(i).and_then(Option::as_ref).or(selected);
        let Some((lane, strike)) = routes.resolve(note, selected)? else { continue };
        strikes.push(strike);
        volumes.push(Some(routing::volume(note)));
        let divisor = snap_divisor.map(|d| routes.grids.get(&lane).copied().unwrap_or(d));
        let time_ms = quantize_ms(composer, note.time_ms, divisor);
        let strength = (f64::from(note.velocity) / 127.0).clamp(0.05, 1.0);
        let grid = divisor.filter(|d| *d > 0).map(|d| composer.grid_line(time_ms, d).0);
        hits.push(BatchHit { time: time_ms, lane, strength, grid });
    }
    if hits.is_empty() {
        return Ok(0);
    }
    let options =
        BatchOptions { object_ms: 0.0, dedupe_ms: 2.0, shift_ms: 0.0, range: None, policy: Policy::Classic { filter_grid: false, include_unmatched: true } };
    let report =
        composer.add_batch_with_strikes("Record MIDI", &hits, &options, &volumes, &strikes).map_err(|refusal| format!("Record MIDI failed: {refusal:?}"))?;
    Ok(report.counts.added)
}

type PlannedHit = (f64, SampleIdentity, i32, Option<DrumStrike>);

fn push_dedup_planned(planned: &mut Vec<PlannedHit>, composer: &Composer, time_ms: f64, lane: &SampleIdentity, volume: i32, strike: Option<DrumStrike>) {
    if composer.hitsounds().lane(lane).is_none() {
        return;
    }
    let duplicate = planned.iter().any(|(t, l, ..)| l == lane && (*t - time_ms).abs() <= 2.0)
        || composer.hitsounds().moments().iter().any(|m| (m.time().ms() - time_ms).abs() <= 0.5 && m.has_hit(lane));
    if !duplicate {
        planned.push((time_ms, lane.clone(), volume, strike));
    }
}

fn insert_planned_hits(action_label: &'static str, composer: &mut Composer, planned: &[PlannedHit]) -> Result<usize, String> {
    if planned.is_empty() {
        return Ok(0);
    }
    if composer.history.is_transaction_open() {
        return Err("Finish the current edit before committing taps.".into());
    }
    let mut added_keys = Vec::with_capacity(planned.len());
    let _ = composer.history.apply(action_label, true, |h| {
        for (time_ms, lane, vol, strike) in planned {
            let existing = h
                .moments()
                .iter()
                .enumerate()
                .filter(|(_, m)| (m.time().ms() - *time_ms).abs() <= 0.5)
                .min_by(|(_, a), (_, b)| (a.time().ms() - *time_ms).abs().total_cmp(&(b.time().ms() - *time_ms).abs()))
                .map(|(i, _)| dawsu_hitsounding::MomentId(i));
            let id = match existing {
                Some(id) => id,
                None => h.add_moment(SongTime::from_ms(*time_ms), *vol),
            };
            if !h.moment(id).has_hit(lane) {
                h.add_hit_with_volume(id, lane.clone(), *vol);
                if let Some(strike) = strike {
                    h.set_strike(id, lane, strike.clone());
                }
                added_keys.push(dawsu_editor_composer::HitKey { moment: id.0, lane: lane.clone() });
            }
        }
        Ok::<_, std::convert::Infallible>(())
    });
    if !added_keys.is_empty() {
        composer.selected.replace(added_keys.clone());
    }
    Ok(added_keys.len())
}

/// Commits live keyboard lane taps into `composer` as a single `"Record taps"` undo step,
/// respecting the composer's active snap mode (Grid, Grid relative, Objects, or Snap off)
/// and preserving each tap's recorded volume.
pub fn commit_taps_to_composer(taps: &[RecordedTap], composer: &mut Composer) -> Result<usize, String> {
    record_taps(taps, composer, None)
}

pub(crate) fn record_taps(taps: &[RecordedTap], composer: &mut Composer, routes: Option<&routing::Routes>) -> Result<usize, String> {
    if taps.is_empty() {
        return Ok(0);
    }
    let mut planned = Vec::with_capacity(taps.len());
    for tap in taps {
        let raw_time = tap.time_ms.max(0.0);
        let time_ms = capture_time(composer, raw_time, None, routes, &tap.lane);
        push_dedup_planned(&mut planned, composer, time_ms, &tap.lane, tap.volume.clamp(1, 100), tap.strike.clone());
    }
    insert_planned_hits("Record taps", composer, &planned)
}

fn capture_time(composer: &Composer, raw: f64, grid: Option<u32>, routes: Option<&routing::Routes>, lane: &SampleIdentity) -> f64 {
    if grid.is_none() && !composer.snap_enabled {
        return raw;
    }
    match routes.and_then(|r| r.grids.get(lane)).copied().or(grid) {
        Some(d) => quantize_ms(composer, raw, Some(d)),
        None => composer.snap(SongTime::from_ms(raw)).ms().max(0.0),
    }
}

/// Commits buffered retrospective MIDI notes and keyboard taps together into `composer` as
/// a single `"Capture retrospective"` Undo step.
pub fn commit_retrospective_to_composer(
    notes: &[RecordedMidiNote],
    taps: &[RecordedTap],
    composer: &mut Composer,
    drum_map: Option<&DrumMap>,
    snap_divisor: Option<u32>,
) -> Result<usize, String> {
    record_retrospective(notes, taps, composer, drum_map, snap_divisor, None)
}

pub(crate) fn record_retrospective(
    notes: &[RecordedMidiNote],
    taps: &[RecordedTap],
    composer: &mut Composer,
    drum_map: Option<&DrumMap>,
    snap_divisor: Option<u32>,
    selected: Option<usize>,
) -> Result<usize, String> {
    if notes.is_empty() && taps.is_empty() {
        return Ok(0);
    }
    let routes = routing::Routes::new(composer, drum_map);
    record_retrospective_routed(notes, taps, composer, &routes, snap_divisor, selected, &[])
}

pub(crate) fn record_retrospective_routed(
    notes: &[RecordedMidiNote],
    taps: &[RecordedTap],
    composer: &mut Composer,
    routes: &routing::Routes,
    snap_divisor: Option<u32>,
    selected: Option<usize>,
    lanes: &[Option<SampleIdentity>],
) -> Result<usize, String> {
    let selected = selected.and_then(|i| composer.lanes.get(i));
    let mut planned = Vec::with_capacity(notes.len() + taps.len());
    for (i, note) in notes.iter().enumerate() {
        let selected = lanes.get(i).and_then(Option::as_ref).or(selected);
        let Some((lane, strike)) = routes.resolve(note, selected)? else {
            continue;
        };
        let raw_ms = note.time_ms.max(0.0);
        let time_ms = capture_time(composer, raw_ms, snap_divisor, Some(routes), &lane);
        push_dedup_planned(&mut planned, composer, time_ms, &lane, routing::volume(note), Some(strike));
    }
    for tap in taps {
        let raw_ms = tap.time_ms.max(0.0);
        let time_ms = capture_time(composer, raw_ms, snap_divisor, Some(routes), &tap.lane);
        push_dedup_planned(&mut planned, composer, time_ms, &tap.lane, tap.volume.clamp(1, 100), tap.strike.clone());
    }
    insert_planned_hits("Capture retrospective", composer, &planned)
}

/// Commits recorded pitched MIDI notes into a [`KeysoundProject`] track.
pub fn commit_to_keysounds(notes: &[RecordedMidiNote], project: &mut KeysoundProject, track_id: u64, default_duration_ms: f64) -> usize {
    let Some(track) = project.document.tracks.iter_mut().find(|t| t.id == track_id) else {
        return 0;
    };
    let mut added = 0usize;
    for note in notes {
        let dur = note.duration_ms.unwrap_or(default_duration_ms).max(20.0);
        track.notes.push(KeysoundNote::new(note.time_ms, note.time_ms + dur, note.pitch, note.velocity.clamp(1, 127)));
        added += 1;
    }
    track.sort_notes();
    added
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_editor::tempo::TempoMap;
    use dawsu_hitsounding::{Decompiled, decompile};
    use dawsu_osu_format::OsuFile;

    #[test]
    fn simulated_midi_recording_quantizes_commits_one_undo_step_and_captures_keysounds() {
        let map = "osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
        let osu = OsuFile::read(map.as_bytes().to_vec()).file;
        let hitsounds = match decompile(&osu, &[], &|| false, &mut |_, _| {}) {
            Decompiled::Done(hs) => hs,
            _ => panic!("minimal osu file must decompile"),
        };
        let mut composer = Composer::new(hitsounds);
        composer.tempo = TempoMap::new(vec![dawsu_editor::tempo::TimingSection { start: SongTime::from_ms(0.0), beat_length_ms: 500.0, beats_per_bar: 4 }]);

        let mut rec = MidiRecorder::new();
        rec.arm(None).unwrap();
        assert!(rec.armed);
        // 120 BPM = 500 ms/beat; 1/4 snap = 125 ms. 1120 ms snaps to 1125 ms.
        rec.record_event(1120.0, MidiInputEvent::NoteOn { channel: 9, pitch: 36, velocity: 100 });
        rec.record_event(1490.0, MidiInputEvent::NoteOn { channel: 9, pitch: 38, velocity: 80 });
        // Velocity 0 NoteOn is ignored as NoteOff.
        rec.record_event(1600.0, MidiInputEvent::NoteOn { channel: 9, pitch: 36, velocity: 0 });

        let captured = rec.disarm();
        assert!(!rec.armed);
        assert_eq!(captured.len(), 2);

        let before = composer.hitsounds().moments().len();
        let added = commit_to_composer(&captured, &mut composer, None, Some(4)).unwrap();
        assert_eq!(added, 2);
        assert_eq!(composer.hitsounds().moments().len(), before + 2);
        let times: Vec<f64> = composer.hitsounds().moments().iter().map(|m| m.time().ms()).collect();
        assert!(times.iter().any(|t| (*t - 1125.0).abs() < 1e-6));
        assert!(times.iter().any(|t| (*t - 1500.0).abs() < 1e-6));

        composer.undo();
        assert_eq!(composer.hitsounds().moments().len(), before);

        // Also commits pitched notes to a KeysoundProject track.
        let mut ks = KeysoundProject::new("audio.mp3", "Keysounds");
        let tid = ks.document.add_track("Piano", 0, false);
        assert_eq!(commit_to_keysounds(&captured, &mut ks, tid, 200.0), 2);
        assert_eq!(ks.document.tracks[0].notes.len(), 2);
    }

    #[test]
    fn hardware_input_queues_before_waking_the_editor_without_waiting_for_a_poll() {
        let mut app = crate::Application::headless();
        let (tx, rx) = mpsc::channel();
        let (wake, ready) = mpsc::channel();
        app.set_live_sync_wake(std::sync::Arc::new(move || {
            wake.send(()).unwrap();
        }));
        let callback = app.keysound.midi_recorder.listener.input_callback(tx);
        for event in [MidiInputEvent::NoteOn { channel: 9, pitch: 36, velocity: 68 }, MidiInputEvent::NoteOff { channel: 9, pitch: 36 }] {
            let received_at = Instant::now();
            callback(TimestampedMidiEvent { received_at, event });
            assert_eq!(ready.try_recv(), Ok(()), "the next frame should be requested immediately");
            let queued = rx.try_recv().unwrap();
            assert_eq!(queued.received_at, received_at);
            assert_eq!(queued.event, event);
        }
        drop(rx);
        callback(TimestampedMidiEvent { received_at: Instant::now(), event: MidiInputEvent::NoteOff { channel: 9, pitch: 36 } });
        assert!(ready.try_recv().is_err());
    }

    #[test]
    fn poll_preserves_distinct_capture_timestamps_and_disarm_drains_tail() {
        use std::time::Duration;

        let (tx, rx) = mpsc::channel();
        let mut rec = MidiRecorder::new();
        rec.armed = true;
        rec.listener.attach_test_receiver(rx);

        let poll_now = Instant::now();
        // Two hits arrived 80 ms and 20 ms BEFORE this poll at song time 1000 ms (1.0x speed).
        tx.send(TimestampedMidiEvent {
            received_at: poll_now - Duration::from_millis(80),
            event: MidiInputEvent::NoteOn { channel: 0, pitch: 60, velocity: 100 },
        })
        .unwrap();
        tx.send(TimestampedMidiEvent {
            received_at: poll_now - Duration::from_millis(20),
            event: MidiInputEvent::NoteOn { channel: 0, pitch: 64, velocity: 95 },
        })
        .unwrap();

        let drained = rec.poll_with_clock(1000.0, true, 1.0, poll_now);
        assert_eq!(drained.len(), 2);

        // A final hit arrives right before disarming with no intermediate poll.
        tx.send(TimestampedMidiEvent { received_at: Instant::now(), event: MidiInputEvent::NoteOn { channel: 0, pitch: 67, velocity: 110 } }).unwrap();

        let notes = rec.disarm_with_clock(1050.0, true, 1.0);
        assert_eq!(notes.len(), 3, "final queued hit must be drained before closing port");
        assert!((notes[0].time_ms - 920.0).abs() < 2.0, "got {}", notes[0].time_ms);
        assert!((notes[1].time_ms - 980.0).abs() < 2.0, "got {}", notes[1].time_ms);
        assert!((notes[2].time_ms - 1050.0).abs() < 25.0, "got {}", notes[2].time_ms);
        assert!(notes[1].time_ms - notes[0].time_ms > 50.0, "burst timestamps must stay distinct");
    }

    #[test]
    fn keyboard_taps_snap_deduplicate_and_commit_in_one_undo_step() {
        let map = "osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
        let osu = OsuFile::read(map.as_bytes().to_vec()).file;
        let hitsounds = match decompile(&osu, &[], &|| false, &mut |_, _| {}) {
            Decompiled::Done(hs) => hs,
            _ => panic!("minimal osu file must decompile"),
        };
        let mut composer = Composer::new(hitsounds);
        composer.tempo = TempoMap::new(vec![dawsu_editor::tempo::TimingSection { start: SongTime::from_ms(0.0), beat_length_ms: 500.0, beats_per_bar: 4 }]);
        composer.snap_enabled = true;
        composer.spacing = SnapSpacing::fraction(4).unwrap();

        let lane_a = composer.lanes[0].clone();
        let lane_b = composer.lanes[1].clone();
        let before = composer.hitsounds().moments().len();
        let taps = vec![
            RecordedTap { strike: None, time_ms: 1122.0, lane: lane_a.clone(), volume: 80 },
            // Duplicate within 2 ms of the snapped 1125 ms tap on the same lane -> deduplicated.
            RecordedTap { strike: None, time_ms: 1126.0, lane: lane_a.clone(), volume: 80 },
            RecordedTap { strike: None, time_ms: 1495.0, lane: lane_b.clone(), volume: 65 },
        ];
        let added = commit_taps_to_composer(&taps, &mut composer).unwrap();
        assert_eq!(added, 2);
        assert_eq!(composer.hitsounds().moments().len(), before + 2);
        let moments = composer.hitsounds().moments();
        let m1 = moments.iter().find(|m| (m.time().ms() - 1125.0).abs() < 1e-6).unwrap();
        assert!(m1.has_hit(&lane_a));
        assert_eq!(m1.hit_volume(&lane_a), 80);
        let m2 = moments.iter().find(|m| (m.time().ms() - 1500.0).abs() < 1e-6).unwrap();
        assert!(m2.has_hit(&lane_b));
        assert_eq!(m2.hit_volume(&lane_b), 65);

        // One Undo step removes every tapped hit together.
        composer.undo();
        assert_eq!(composer.hitsounds().moments().len(), before);
    }

    #[test]
    fn unarmed_persistent_listener_feeds_retrospective_note_durations_and_recovers_on_unplug() {
        use dawsu_audio::{AudioClockDll, monotonic_rel_ns};
        use std::time::Duration;

        let (tx, rx) = mpsc::channel();
        let mut rec = MidiRecorder::new();
        rec.listener.attach_test_receiver(rx);
        rec.arm(None).unwrap();
        rec.disarm();
        assert!(!rec.armed);
        assert!(rec.listener.is_connected());

        let mut dll = AudioClockDll::new(0.1);
        let base_now = Instant::now();
        let snap = dll.update(monotonic_rel_ns(base_now), 512, 48_000, 1000.0, 1.0, true);

        tx.send(TimestampedMidiEvent {
            received_at: base_now + Duration::from_millis(20),
            event: MidiInputEvent::NoteOn { channel: 0, pitch: 36, velocity: 110 },
        })
        .unwrap();
        tx.send(TimestampedMidiEvent { received_at: base_now + Duration::from_millis(160), event: MidiInputEvent::NoteOff { channel: 0, pitch: 36 } }).unwrap();

        let drained = rec.poll_with_snapshot(Some(snap), 1000.0, true, 1.0, base_now + Duration::from_millis(180));
        assert_eq!(drained.len(), 2);
        assert_eq!(rec.retrospective.midi_len(), 1);

        // Hot-unplug recovers cleanly without panicking.
        drop(tx);
        assert!(rec.poll_with_snapshot(Some(snap), 1200.0, true, 1.0, Instant::now()).is_empty());
        assert!(!rec.listener.is_connected());
        assert!(rec.listener.last_error.is_some());

        let (notes, taps) = rec.take_retrospective();
        assert_eq!(notes.len(), 1);
        assert!(taps.is_empty());
        assert!((notes[0].time_ms - 1020.0).abs() < 1.0);
        let dur = notes[0].duration_ms.expect("NoteOff duration recorded");
        assert!((dur - 140.0).abs() < 1.0, "got dur={dur}");

        // Commits into KeysoundProject preserving captured NoteOff duration.
        let mut ks = KeysoundProject::new("audio.mp3", "Keysounds");
        let tid = ks.document.add_track("Lead", 0, false);
        assert_eq!(commit_to_keysounds(&notes, &mut ks, tid, 200.0), 1);
        assert!((ks.document.tracks[0].notes[0].duration_ms() - 140.0).abs() < 1.0);
    }

    #[test]
    fn commit_retrospective_merges_midi_and_keyboard_taps_in_one_undo_step() {
        let map = "osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
        let osu = OsuFile::read(map.as_bytes().to_vec()).file;
        let hitsounds = match decompile(&osu, &[], &|| false, &mut |_, _| {}) {
            Decompiled::Done(hs) => hs,
            _ => panic!("minimal osu file must decompile"),
        };
        let mut composer = Composer::new(hitsounds);
        composer.tempo = TempoMap::new(vec![dawsu_editor::tempo::TimingSection { start: SongTime::from_ms(0.0), beat_length_ms: 500.0, beats_per_bar: 4 }]);
        composer.snap_enabled = true;
        composer.spacing = SnapSpacing::fraction(4).unwrap();

        let before = composer.hitsounds().moments().len();
        let notes = vec![RecordedMidiNote { time_ms: 1122.0, pitch: 36, velocity: 100, channel: 9, duration_ms: Some(150.0) }];
        let taps = vec![RecordedTap { strike: None, time_ms: 1498.0, lane: composer.lanes[1].clone(), volume: 75 }];
        let committed = commit_retrospective_to_composer(&notes, &taps, &mut composer, None, None).unwrap();
        assert_eq!(committed, 2);
        assert_eq!(composer.hitsounds().moments().len(), before + 2);

        composer.undo();
        assert_eq!(composer.hitsounds().moments().len(), before);
    }

    #[test]
    fn recording_in_snap_mode_objects_lands_on_the_closest_object() {
        // Snap mode Objects: recorded MIDI notes and taps land on a hit object, never on a grid line.
        let map =
            "osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,1270,1,0,0:0:0:0:\n";
        let osu = OsuFile::read(map.as_bytes().to_vec()).file;
        let Decompiled::Done(hitsounds) = decompile(&osu, &[], &|| false, &mut |_, _| {}) else {
            panic!("minimal osu file must decompile");
        };
        let fresh = || {
            let mut composer = Composer::new(hitsounds.clone());
            composer.tempo = TempoMap::new(vec![dawsu_editor::tempo::TimingSection { start: SongTime::from_ms(0.0), beat_length_ms: 500.0, beats_per_bar: 4 }]);
            composer.snap_enabled = true;
            composer.spacing = SnapSpacing::fraction(4).unwrap();
            composer.snap_mode = dawsu_editor::tempo::SnapMode::Objects;
            composer
        };
        let times = |composer: &Composer| -> Vec<f64> { composer.hitsounds().moments().iter().map(|m| m.time().ms()).collect() };
        // 1180 ms: the closest grid line is 1125 ms, the closest object 1270 ms.
        let note = vec![RecordedMidiNote { time_ms: 1180.0, pitch: 36, velocity: 100, channel: 9, duration_ms: None }];

        let mut composer = fresh();
        assert_eq!(commit_to_composer(&note, &mut composer, None, Some(4)).unwrap(), 1);
        assert_eq!(times(&composer), [1000.0, 1270.0], "Record MIDI lands on the closest object, no new moment");

        let mut composer = fresh();
        let tap = vec![RecordedTap { strike: None, time_ms: 1180.0, lane: composer.lanes[1].clone(), volume: 75 }];
        assert_eq!(commit_retrospective_to_composer(&note, &tap, &mut composer, None, Some(4)).unwrap(), 2);
        assert_eq!(times(&composer), [1000.0, 1270.0], "a captured note and tap land on the closest object, no new moment");
    }

    /// A recorder in a running recording with a key held since 1000 ms, and the moment it was pressed.
    fn held_key() -> (MidiRecorder, mpsc::Sender<TimestampedMidiEvent>, Instant) {
        let (tx, rx) = mpsc::channel();
        let mut rec = MidiRecorder::new();
        rec.armed = true;
        rec.listener.attach_test_receiver(rx);
        let pressed = Instant::now();
        tx.send(TimestampedMidiEvent { received_at: pressed, event: MidiInputEvent::NoteOn { channel: 0, pitch: 60, velocity: 100 } }).unwrap();
        rec.poll_with_clock(1000.0, true, 1.0, pressed);
        (rec, tx, pressed)
    }

    type Spans = Vec<(f64, f64)>;

    /// Start and end of the notes once they are in a track.
    fn in_track(notes: &[RecordedMidiNote]) -> Spans {
        let mut project = KeysoundProject::new("audio.mp3", "Keysounds");
        let track = project.document.add_track("Lead", 0, false);
        commit_to_keysounds(notes, &mut project, track, 200.0);
        project.document.tracks[0].notes.iter().map(|n| (n.start_ms, n.end_ms)).collect()
    }

    /// The key is held, playback stops and then stands at `stopped_at_ms`, the key comes up, the recording ends.
    /// The recorded notes and the ones kept for Capture.
    fn stop_before_the_key_comes_up(stopped_at_ms: f64) -> (Spans, Spans) {
        use std::time::Duration;

        let (mut rec, tx, pressed) = held_key();
        rec.poll_with_clock(2990.0, true, 1.0, pressed + Duration::from_millis(1990));
        rec.poll_with_clock(stopped_at_ms, false, 1.0, pressed + Duration::from_millis(2000));
        let released = pressed + Duration::from_millis(2500);
        tx.send(TimestampedMidiEvent { received_at: released, event: MidiInputEvent::NoteOff { channel: 0, pitch: 60 } }).unwrap();
        rec.poll_with_clock(stopped_at_ms, false, 1.0, released);
        let recorded = rec.disarm_with_clock(stopped_at_ms, false, 1.0);
        (in_track(&recorded), in_track(&rec.take_retrospective().0))
    }

    #[test]
    fn a_held_note_lasts_until_playback_stops() {
        assert_eq!(stop_before_the_key_comes_up(3000.0), (vec![(1000.0, 3000.0)], vec![(1000.0, 3000.0)]));
    }

    #[test]
    fn a_held_note_lasts_until_a_stop_that_jumps_to_the_start() {
        assert_eq!(stop_before_the_key_comes_up(0.0), (vec![(1000.0, 2990.0)], vec![(1000.0, 2990.0)]));
    }

    #[test]
    fn a_note_held_while_the_recording_ends_lasts_until_then() {
        let (mut rec, _tx, _) = held_key();
        assert_eq!(in_track(&rec.disarm_with_clock(2500.0, true, 1.0)), [(1000.0, 2500.0)]);
    }

    #[test]
    fn a_held_note_lasts_until_the_loop_jumps_back() {
        use std::time::Duration;

        let (mut rec, tx, pressed) = held_key();
        rec.poll_with_clock(2990.0, true, 1.0, pressed + Duration::from_millis(1990));
        rec.poll_with_clock(1010.0, true, 1.0, pressed + Duration::from_millis(2010));
        let released = pressed + Duration::from_millis(2200);
        tx.send(TimestampedMidiEvent { received_at: released, event: MidiInputEvent::NoteOff { channel: 0, pitch: 60 } }).unwrap();
        rec.poll_with_clock(1200.0, true, 1.0, released);
        assert_eq!(in_track(&rec.disarm_with_clock(1300.0, true, 1.0)), [(1000.0, 2990.0)]);
        assert_eq!(in_track(&rec.take_retrospective().0), [(1000.0, 2990.0)]);
    }

    #[test]
    fn a_held_note_lasts_until_the_view_changes() {
        use std::time::Duration;

        let (mut rec, tx, pressed) = held_key();
        // Polled ahead of the real time, so that no time passes until the view changes.
        let changed = pressed + Duration::from_secs(60);
        rec.poll_with_clock(2500.0, true, 1.0, changed);
        assert_eq!(in_track(&rec.take_so_far(true).0), [(1000.0, 2500.0)]);

        let released = changed + Duration::from_millis(200);
        tx.send(TimestampedMidiEvent { received_at: released, event: MidiInputEvent::NoteOff { channel: 0, pitch: 60 } }).unwrap();
        rec.poll_with_clock(2700.0, true, 1.0, released);
        assert!(rec.disarm_with_clock(2800.0, true, 1.0).is_empty(), "the release changes nothing");
        assert_eq!(in_track(&rec.take_retrospective().0), [(1000.0, 2500.0)]);
    }
}
