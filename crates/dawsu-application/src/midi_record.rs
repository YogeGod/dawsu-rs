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
    pub(crate) midi: VecDeque<RecordedMidiNote>,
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

    /// Disarms MIDI recording after draining queued events against the exact current playback clock
    /// (an optional audio-callback DLL [`ClockSnapshot`]), while keeping `listener` open.
    pub fn disarm_with_snapshot(&mut self, snapshot: Option<ClockSnapshot>, position_ms: f64, playing: bool, speed: f64) -> Vec<RecordedMidiNote> {
        self.unheard = self.poll_with_snapshot(snapshot, position_ms, playing, speed, Instant::now());
        if playing {
            self.close_held_notes(position_ms);
        }
        self.armed = false;
        self.last_clock = None;
        std::mem::take(&mut self.recorded)
    }

    /// Drains live MIDI input events using the audio callback's DLL [`ClockSnapshot`] when
    /// available (linear timing without one), updating both the continuous [`RetrospectiveRing`] and armed buffer.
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
#[path = "../../../tests/crates/dawsu-application/unit/midi_record.rs"]
mod tests;
