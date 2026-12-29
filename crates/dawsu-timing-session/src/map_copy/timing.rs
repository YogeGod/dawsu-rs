//! Merge the new grid with original records in file order. A red resets SV, so
//! keep the inherited multiplier at that instant unless an existing green does it.
use super::{INVALID, Line, OsuFile};
use dawsu_osu_format::{LineEnding, TimingPoint};
use dawsu_timing::sheet::Sheet;

pub(super) fn offset(file: &OsuFile) -> f64 {
    if file.format_version().is_some_and(|v| v < 5) { 24. } else { 0. }
}

pub(super) fn grid(file: &OsuFile, lines: &[Line], shift: f64) -> Result<(Vec<Line>, bool), String> {
    if lines.is_empty() {
        return Err("Set a beat before saving.".into());
    }
    Sheet::new(lines.to_vec()).validate()?;
    let offset = offset(file);
    let old = file.timing_points();
    let mut result = Vec::with_capacity(lines.len());
    for line in lines {
        let raw = line.time_ms - shift - offset;
        // Don't round a fractional offset that came straight from the original.
        let index = old.partition_point(|p| p.time() < raw - 1e-8);
        let time_ms = old.get(index).filter(|p| p.uninherited() && (p.time() - raw).abs() < 1e-8).map_or(raw.round(), TimingPoint::time);
        if !time_ms.is_finite() || time_ms.abs() > i32::MAX as f64 || result.last().is_some_and(|p: &Line| p.time_ms >= time_ms) {
            return Err("The shifted timing points must fit in osu! and stay in order.".into());
        }
        result.push(Line { time_ms, ..*line });
    }
    // A removed first red can leave a green behind. Extend the first bar
    // backwards only for a newly exposed point or note.
    let first = &mut result[0];
    let start = old.iter().find(|p| p.uninherited()).map_or(f64::NEG_INFINITY, TimingPoint::time);
    let default = State::defaults(file)?;
    let transitions = changes(&old, default);
    let earliest = old
        .iter()
        .filter(|p| !p.uninherited())
        .map(TimingPoint::time)
        .chain(transitions.iter().skip(1).map(|(time, _)| *time))
        .chain(file.hit_objects_shared().iter().map(|o| o.time()))
        .filter(|&t| t >= start)
        .min_by(f64::total_cmp);
    let extension = earliest.filter(|&t| t < first.time_ms);
    if let Some(t) = extension {
        let bar = first.beat_ms * f64::from(first.meter);
        // Extend from the exact anchor. Rounding up must never leave the
        // earliest fractional transition before the new leader.
        let anchor = lines[0].time_ms - shift - offset;
        let exact = anchor - ((anchor - t) / bar).ceil() * bar;
        first.time_ms = exact.round().min(t.floor());
        if first.time_ms.abs() > i32::MAX as f64 {
            return Err("The extended first bar is outside the osu! time range.".into());
        }
    }
    Ok((result, extension.is_some()))
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct State {
    bank: i32,
    index: i32,
    volume: i32,
    effects: i32,
    // None represents an inherited NaN (slider ticks disabled).
    speed: Option<f64>,
}

impl State {
    fn defaults(file: &OsuFile) -> Result<Self, String> {
        let bank = match file.general("SampleSet").as_deref() {
            None | Some("None" | "Normal" | "0") => 1,
            Some("Soft") => 2,
            Some("Drum") => 3,
            Some(n) => n.parse().map_err(|_| INVALID)?,
        };
        let volume = file.general("SampleVolume").map(|v| v.parse()).transpose().map_err(|_| INVALID)?.unwrap_or(100);
        Ok(Self { bank, index: 0, volume, effects: 0, speed: Some(-100.) })
    }

    fn at(self, p: &TimingPoint) -> Self {
        Self {
            bank: p.sample_set().unwrap_or(self.bank),
            index: p.sample_index().unwrap_or(0),
            volume: p.volume().unwrap_or(self.volume),
            effects: p.effects().unwrap_or(0) & !8,
            speed: if p.uninherited() { Some(-100.) } else { (!p.beat_length().is_nan()).then_some(p.beat_length()) },
        }
    }

    fn red(self, line: &Line) -> String {
        let effects = self.effects | if line.omit_first_bar { 8 } else { 0 };
        format!("{},{},{},{},{},{},1,{effects}", line.time_ms, line.beat_ms, line.meter, self.bank, self.index, self.volume)
    }

    fn green(self, time: f64) -> String {
        format!("{time},{},4,{},{},{},0,{}", self.speed.unwrap_or(f64::NAN), self.bank, self.index, self.volume, self.effects)
    }
}

fn initial(default: State, points: &[TimingPoint]) -> State {
    // The first sample applies backwards. Kiai and SV start at the actual point.
    let Some(first) = points.first() else {
        // With no control points lazer uses Normal at full volume. General
        // supplies omitted fields only when an actual timing row exists.
        return State { bank: 1, index: 0, volume: 100, ..default };
    };
    let first = points.get(1).filter(|next| next.time() == first.time()).unwrap_or(first);
    State { effects: 0, speed: Some(-100.), ..default.at(first) }
}

fn matches_red(p: &TimingPoint, line: &Line) -> bool {
    p.uninherited()
        && p.time() == line.time_ms
        && p.beat_length() == line.beat_ms
        && p.meter().unwrap_or(4) == i32::from(line.meter)
        && (p.effects().unwrap_or(0) & 8 != 0) == line.omit_first_bar
}

fn ending(e: LineEnding) -> &'static [u8] {
    match e {
        LineEnding::CrLf => b"\r\n",
        LineEnding::Cr => b"\r",
        LineEnding::Lf => b"\n",
        LineEnding::None => b"",
    }
}

fn add(out: &mut Vec<u8>, line: &Line, state: State, eol: &[u8], restore: bool) {
    out.extend(state.red(line).as_bytes());
    if restore && state.speed != Some(-100.) {
        out.extend(eol);
        out.extend(state.green(line.time_ms).as_bytes());
    }
}

pub(super) fn rewrite(file: &OsuFile, lines: &[Line]) -> Result<Vec<u8>, String> {
    let default = State::defaults(file)?;
    if file.timing_points().is_empty() {
        let mut seeded = file.clone();
        seeded.insert_green_line(&initial(default, &[]).red(&lines[0]));
        return rewrite_nonempty(&seeded, lines, default);
    }
    rewrite_nonempty(file, lines, default)
}

fn rewrite_nonempty(file: &OsuFile, lines: &[Line], default: State) -> Result<Vec<u8>, String> {
    let points = file.timing_points();
    if points.is_empty()
        || points.iter().any(|p| p.beat_length().is_infinite() || (p.uninherited() && p.beat_length().is_nan()))
        || points.windows(2).any(|w| w[0].time() > w[1].time() || (w[0].time() == w[1].time() && (!w[0].uninherited() || w[1].uninherited())))
    {
        return Err("Cannot safely copy unsupported, overlapping or out-of-order timing points.".into());
    }
    let mut state = initial(default, &points);
    let mut pending = lines.iter().peekable();
    let mut out = Vec::new();
    if file.has_bom() {
        out.extend(b"\xef\xbb\xbf");
    }
    let mut i = 0;
    for row in file.lines() {
        let end = ending(row.ending());
        let Some(p) = points.get(i).filter(|p| p.line() == row.id()) else {
            out.extend(row.content());
            out.extend(end);
            continue;
        };
        let eol = if end.is_empty() { b"\r\n".as_slice() } else { end };
        while let Some(line) = pending.next_if(|l| l.time_ms < p.time()) {
            add(&mut out, line, state, eol, true);
            out.extend(eol);
        }
        let current = default.at(p);
        let same = pending.next_if(|l| l.time_ms == p.time());
        if !p.uninherited() {
            if let Some(line) = same {
                add(&mut out, line, current, eol, false);
                out.extend(eol);
            }
            out.extend(row.content());
        } else if same.is_some_and(|line| matches_red(p, line)) {
            out.extend(row.content());
        } else {
            let text = std::str::from_utf8(row.content()).map_err(|_| INVALID)?;
            let body = text.split_once("//").map_or(text, |(s, _)| s).trim_end();
            if let Some(line) = same {
                add(&mut out, line, current, eol, false);
                if p.field_count() > 8 {
                    let (start, _) = body.match_indices(',').nth(7).ok_or(INVALID)?;
                    out.extend(body.get(start..).ok_or(INVALID)?.as_bytes());
                }
            } else if p.field_count() > 8 {
                return Err(format!("The red line at {} ms has extra fields. Keep it at the same time to preserve them.", p.time()));
            } else if points.get(i + 1).is_none_or(|next| next.time() != p.time()) && current != state {
                out.extend(current.green(p.time()).as_bytes());
            }
            // Keep the original separator, inline comment and ending even
            // when the timing point itself is now redundant.
            out.extend(&row.content()[body.len()..]);
        }
        state = current;
        i += 1;
        if i == points.len() {
            for line in pending.by_ref() {
                out.extend(eol);
                add(&mut out, line, state, eol, true);
            }
        }
        out.extend(end);
    }
    Ok(OsuFile::from_bytes(out).bytes_to_write())
}

fn changes(points: &[TimingPoint], default: State) -> Vec<(f64, State)> {
    let mut state = initial(default, points);
    let mut changes = vec![(f64::NEG_INFINITY, state)];
    for (i, p) in points.iter().enumerate() {
        if points.get(i + 1).is_some_and(|next| next.time() == p.time()) {
            continue;
        }
        let current = default.at(p);
        if current != state {
            changes.push((p.time(), current));
            state = current;
        }
    }
    changes
}

pub(super) fn verify(original: &OsuFile, copy: &OsuFile, expected: &[Line]) -> Result<(), String> {
    let points = copy.timing_points();
    let mut reds = points.iter().filter(|p| p.uninherited());
    if !expected.iter().all(|l| reds.next().is_some_and(|p| matches_red(p, l)))
        || reds.next().is_some()
        || changes(&original.timing_points(), State::defaults(original)?) != changes(&points, State::defaults(copy)?)
    {
        return Err("The copied timing or inherited settings changed on readback. Nothing was saved.".into());
    }
    Ok(())
}
