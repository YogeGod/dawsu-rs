use super::{DATE_MAX, DATE_MIN, DAY_MS, add_months, add_ms, days_in_month};
use std::cmp::Ordering;

// Criteria (FilterCriteria.cs)

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    Equal,
    NotEqual,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
}

/// `FilterCriteria.OptionalRange<T>`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Range<T> {
    pub min: Option<T>,
    pub max: Option<T>,
    pub lower_inclusive: bool,
    pub upper_inclusive: bool,
    pub invert: bool,
}

impl<T: PartialOrd + Copy> Range<T> {
    pub fn has_filter(&self) -> bool {
        self.min.is_some() || self.max.is_some()
    }

    pub fn is_in_range(&self, value: T) -> bool {
        let lower = self.min.is_none_or(|min| match value.partial_cmp(&min) {
            Some(Ordering::Greater) => true,
            Some(Ordering::Equal) => self.lower_inclusive,
            _ => false,
        });
        let upper = self.max.is_none_or(|max| match value.partial_cmp(&max) {
            Some(Ordering::Less) => true,
            Some(Ordering::Equal) => self.upper_inclusive,
            _ => false,
        });
        (lower && upper) != self.invert
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MatchMode {
    #[default]
    Substring,
    IsolatedPhrase,
    FullPhrase,
}

/// `FilterCriteria.OptionalTextFilter`; the term is kept lowercased and matched against
/// lowercased fields, which stands in for .NET's ordinal ignore-case compare.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextFilter {
    pub term: String,
    pub mode: MatchMode,
    pub exclude: bool,
}

impl TextFilter {
    /// The `SearchTerm` setter: `"x"` is an isolated phrase, `"x"!` a full phrase.
    pub fn new(raw: &str) -> Self {
        let (term, mode) = if raw.starts_with('"') {
            if raw.ends_with("\"!") && raw.len() >= 3 {
                (raw.trim_end_matches('!').trim_matches('"'), MatchMode::FullPhrase)
            } else {
                (raw.trim_matches('"'), MatchMode::IsolatedPhrase)
            }
        } else {
            (raw, MatchMode::Substring)
        };
        Self { term: term.to_lowercase(), mode, exclude: false }
    }

    pub fn has_filter(&self) -> bool {
        !self.term.is_empty()
    }

    /// `Matches(value)`, with `value` already lowercased.
    pub fn matches(&self, value: &str) -> bool {
        if !self.has_filter() {
            return true;
        }
        if value.is_empty() {
            return self.exclude;
        }
        let found = match self.mode {
            MatchMode::Substring => value.contains(self.term.as_str()),
            MatchMode::IsolatedPhrase => isolated_phrase(value, &self.term),
            MatchMode::FullPhrase => value == self.term,
        };
        found != self.exclude
    }
}

/// .NET `\w` for the characters that show up in osu! metadata.
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// `(^|\b)term($|\b)`: an occurrence of `term` with a word boundary (or the text's edge) on
/// each side.
fn isolated_phrase(value: &str, term: &str) -> bool {
    let (Some(first), Some(last)) = (term.chars().next(), term.chars().next_back()) else {
        return false;
    };
    let mut from = 0;
    while let Some(pos) = value[from..].find(term) {
        let start = from + pos;
        let end = start + term.len();
        let before = value[..start].chars().next_back();
        let after = value[end..].chars().next();
        let start_ok = before.is_none_or(|b| is_word(b) != is_word(first));
        let end_ok = after.is_none_or(|a| is_word(last) != is_word(a));
        if start_ok && end_ok {
            return true;
        }
        from = start + first.len_utf8();
    }
    false
}

/// osu!lazer's `BeatmapOnlineStatus` values, -4 LocallyModified .. 4 Loved.
const STATUS_VALUES: [i8; 9] = [-4, -3, -2, -1, 0, 1, 2, 3, 4];
/// `Enum.GetNames` order: .NET sorts by the unsigned value, so 0..4 come before -4..-1.
const STATUS_NAMES: [(&str, i8); 9] =
    [("pending", 0), ("ranked", 1), ("approved", 2), ("qualified", 3), ("loved", 4), ("locallymodified", -4), ("none", -3), ("graveyard", -2), ("wip", -1)];

/// `FilterCriteria.OptionalSet<BeatmapOnlineStatus>` as a bit per status (bit = value + 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusSet(u16);

impl StatusSet {
    const ALL: StatusSet = StatusSet(0x1ff);

    pub fn contains(self, status: i8) -> bool {
        (-4..=4).contains(&status) && self.0 & (1 << (status + 4)) != 0
    }

    pub(super) fn of(values: impl IntoIterator<Item = i8>) -> Self {
        StatusSet(values.into_iter().fold(0, |acc, v| acc | (1 << (v + 4))))
    }
}

/// Everything the search box and the controls ask for.
#[derive(Debug, Clone, PartialEq)]
pub struct Criteria {
    pub stars: Range<f64>,
    pub ar: Range<f32>,
    pub hp: Range<f32>,
    pub cs: Range<f32>,
    pub od: Range<f32>,
    pub length: Range<f64>,
    pub bpm: Range<f64>,
    pub status: StatusSet,
    /// Unix ms; never-played difficulties compare as [`DATE_MIN`].
    pub last_played: Range<i64>,
    pub creator: TextFilter,
    pub artist: TextFilter,
    pub title: TextFilter,
    pub diff: TextFilter,
    pub source: TextFilter,
    pub tags: Vec<TextFilter>,
    pub terms: Vec<TextFilter>,
    pub search_number: Option<i32>,
    /// Keywords osu!stable data cannot back, in the order typed.
    pub skipped: Vec<String>,
}

impl Default for Criteria {
    fn default() -> Self {
        Self {
            stars: Range::default(),
            ar: Range::default(),
            hp: Range::default(),
            cs: Range::default(),
            od: Range::default(),
            length: Range::default(),
            bpm: Range::default(),
            status: StatusSet::ALL,
            last_played: Range::default(),
            creator: TextFilter::default(),
            artist: TextFilter::default(),
            title: TextFilter::default(),
            diff: TextFilter::default(),
            source: TextFilter::default(),
            tags: Vec::new(),
            terms: Vec::new(),
            search_number: None,
            skipped: Vec::new(),
        }
    }
}

/// `FilterQueryParser.ApplyQueries` plus the `SearchText` setter, against "now" = `now_ms`.
pub fn parse_query(query: &str, now_ms: i64) -> Criteria {
    let mut c = Criteria::default();
    let mut remaining = query.to_string();
    for m in keyword_matches(query) {
        let key = m.key.to_lowercase();
        if try_keyword(&mut c, &key, &m.value, m.op, now_ms) {
            remaining = remaining.replace(m.text, "");
        }
    }
    apply_search_text(&mut c, &remaining);
    c
}

struct KeywordMatch<'a> {
    text: &'a str,
    key: &'a str,
    op: Operator,
    value: String,
}

/// Every match of `\b(?<key>\w+)(?<op>(!?(:|=)|(>|<)(:|=)?))(?<value>("".*?""[!]?)|(\S*))`.
/// The key starts a run of word characters and must be the whole run (the operator characters
/// are not word characters, so a shorter key can never be followed by one).
fn keyword_matches(query: &str) -> Vec<KeywordMatch<'_>> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < query.len() {
        let rest = &query[pos..];
        let Some(c) = rest.chars().next() else { break };
        let prev_word = query[..pos].chars().next_back().is_some_and(is_word);
        if !is_word(c) || prev_word {
            pos += c.len_utf8();
            continue;
        }
        let key_len: usize = rest.char_indices().find(|(_, ch)| !is_word(*ch)).map_or(rest.len(), |(i, _)| i);
        let after_key = &rest[key_len..];
        let Some((op, op_len)) = parse_operator(after_key) else {
            pos += key_len;
            continue;
        };
        let value_start = key_len + op_len;
        let value_text = &rest[value_start..];
        let value_len =
            quoted_value_len(value_text).unwrap_or_else(|| value_text.char_indices().find(|(_, ch)| ch.is_whitespace()).map_or(value_text.len(), |(i, _)| i));
        let end = value_start + value_len;
        out.push(KeywordMatch { text: &rest[..end], key: &rest[..key_len], op, value: rest[value_start..end].to_string() });
        pos += end.max(1);
    }
    out
}

fn parse_operator(s: &str) -> Option<(Operator, usize)> {
    let b = s.as_bytes();
    let eq = |i: usize| b.get(i).is_some_and(|&c| c == b':' || c == b'=');
    match b.first()? {
        b'!' if eq(1) => Some((Operator::NotEqual, 2)),
        b':' | b'=' => Some((Operator::Equal, 1)),
        b'<' if eq(1) => Some((Operator::LessOrEqual, 2)),
        b'<' => Some((Operator::Less, 1)),
        b'>' if eq(1) => Some((Operator::GreaterOrEqual, 2)),
        b'>' => Some((Operator::Greater, 1)),
        _ => None,
    }
}

/// `".*?"[!]?`: a quote, the shortest run to the next quote on the line, and an optional `!`.
fn quoted_value_len(s: &str) -> Option<usize> {
    let body = s.strip_prefix('"')?;
    let close = body.find(['"', '\n'])?;
    if body[close..].starts_with('\n') {
        return None;
    }
    let len = 1 + close + 1;
    Some(if s[len..].starts_with('!') { len + 1 } else { len })
}

fn try_keyword(c: &mut Criteria, key: &str, value: &str, op: Operator, now: i64) -> bool {
    match key {
        "star" | "stars" | "sr" => range_f64(&mut c.stars, op, value, 0.0),
        "ar" => range_f32(&mut c.ar, op, value, 0.05),
        "dr" | "hp" => range_f32(&mut c.hp, op, value, 0.05),
        "cs" => range_f32(&mut c.cs, op, value, 0.05),
        "od" => range_f32(&mut c.od, op, value, 0.05),
        "bpm" => range_f64(&mut c.bpm, op, value, 0.5),
        "length" => length_range(&mut c.length, op, value),
        "lastplayed" => date_ago_range(&mut c.last_played, op, value, now),
        "ranked" | "created" | "submitted" | "divisor" => {
            let valid = if key == "divisor" { parse_digits_i32(value).is_some() } else { valid_date_filter(op, value) };
            if valid {
                c.skipped.push(key.to_string());
            }
            valid
        }
        "played" => {
            let Some(mut played) = parse_bool(value) else {
                return false;
            };
            if op == Operator::NotEqual {
                played = !played;
            }
            let r = &mut c.last_played;
            if played {
                r.min = Some(DATE_MIN);
                r.max = Some(DATE_MAX);
                r.lower_inclusive = false;
            } else {
                r.min = Some(DATE_MIN);
                r.max = Some(DATE_MIN);
                r.lower_inclusive = true;
                r.upper_inclusive = true;
            }
            true
        }
        "status" => status_set(&mut c.status, op, value),
        "creator" | "author" | "mapper" => text(&mut c.creator, op, value),
        "artist" => text(&mut c.artist, op, value),
        "title" => text(&mut c.title, op, value),
        "diff" => text(&mut c.diff, op, value),
        "source" => text(&mut c.source, op, value),
        "tag" => {
            // lazer adds the tag filter and consumes the keyword whatever the operator.
            let mut f = TextFilter::default();
            text(&mut f, op, value);
            c.tags.push(f);
            true
        }
        _ => false,
    }
}

fn text(f: &mut TextFilter, op: Operator, value: &str) -> bool {
    match op {
        Operator::Equal | Operator::NotEqual => {
            let exclude = f.exclude || op == Operator::NotEqual;
            *f = TextFilter::new(value);
            f.exclude = exclude;
            true
        }
        _ => false,
    }
}

/// `float.TryParse(value, NumberStyles.AllowDecimalPoint, InvariantCulture)`.
fn parse_decimal(value: &str) -> Option<f64> {
    let digits = value.bytes().filter(u8::is_ascii_digit).count();
    let dots = value.bytes().filter(|&b| b == b'.').count();
    (digits > 0 && dots <= 1 && digits + dots == value.len()).then(|| value.parse::<f64>().ok()).flatten()
}

/// `int.TryParse(value, NumberStyles.None)`.
fn parse_digits_i32(value: &str) -> Option<i32> {
    (!value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())).then(|| value.parse().ok()).flatten()
}

fn parse_bool(value: &str) -> Option<bool> {
    match value {
        "1" | "yes" => Some(true),
        "0" | "no" => Some(false),
        v if v.trim().eq_ignore_ascii_case("true") => Some(true),
        v if v.trim().eq_ignore_ascii_case("false") => Some(false),
        _ => None,
    }
}

fn range_f32(r: &mut Range<f32>, op: Operator, value: &str, tolerance: f32) -> bool {
    let Some(v) = parse_decimal(value).map(|v| v as f32) else {
        return false;
    };
    r.invert = false;
    match op {
        Operator::NotEqual | Operator::Equal => {
            r.invert = op == Operator::NotEqual;
            r.min = Some(v - tolerance);
            r.max = Some(v + tolerance);
            if tolerance == 0.0 {
                r.lower_inclusive = true;
                r.upper_inclusive = true;
            }
        }
        Operator::Greater => r.min = Some(v + tolerance),
        Operator::GreaterOrEqual => r.min = Some(v - tolerance),
        Operator::Less => r.max = Some(v - tolerance),
        Operator::LessOrEqual => r.max = Some(v + tolerance),
    }
    true
}

fn range_f64(r: &mut Range<f64>, op: Operator, value: &str, tolerance: f64) -> bool {
    parse_decimal(value).is_some_and(|v| set_range_f64(r, op, v, tolerance))
}

fn set_range_f64(r: &mut Range<f64>, op: Operator, v: f64, tolerance: f64) -> bool {
    r.invert = false;
    match op {
        Operator::NotEqual | Operator::Equal => {
            r.invert = op == Operator::NotEqual;
            r.min = Some(v - tolerance);
            r.max = Some(v + tolerance);
            if tolerance == 0.0 {
                r.lower_inclusive = true;
                r.upper_inclusive = true;
            }
        }
        Operator::Greater => r.min = Some(v + tolerance),
        Operator::GreaterOrEqual => {
            r.min = Some(v - tolerance);
            if tolerance == 0.0 {
                r.lower_inclusive = true;
            }
        }
        Operator::Less => r.max = Some(v - tolerance),
        Operator::LessOrEqual => {
            r.max = Some(v + tolerance);
            if tolerance == 0.0 {
                r.upper_inclusive = true;
            }
        }
    }
    true
}

/// The generic `tryUpdateCriteriaRange<T>` (used for dates): no tolerance, keeps `invert`.
fn set_range_exact<T: Copy>(r: &mut Range<T>, op: Operator, v: T) {
    match op {
        Operator::NotEqual | Operator::Equal => {
            if op == Operator::NotEqual {
                r.invert = true;
            }
            r.lower_inclusive = true;
            r.upper_inclusive = true;
            r.min = Some(v);
            r.max = Some(v);
        }
        Operator::Greater => {
            r.lower_inclusive = false;
            r.min = Some(v);
        }
        Operator::GreaterOrEqual => {
            r.lower_inclusive = true;
            r.min = Some(v);
        }
        Operator::Less => {
            r.upper_inclusive = false;
            r.max = Some(v);
        }
        Operator::LessOrEqual => {
            r.upper_inclusive = true;
            r.max = Some(v);
        }
    }
}

/// Splits `s` into `<number><unit>` parts in the order `units` allows, each at most once;
/// `int_units` take whole numbers only. `None` when anything is left over.
fn unit_parts<'a>(s: &'a str, units: &[char], int_units: &[char]) -> Option<Vec<(char, &'a str)>> {
    let mut parts = Vec::new();
    let mut rest = s;
    let mut next_unit = 0;
    while !rest.is_empty() {
        let int_len = rest.bytes().take_while(u8::is_ascii_digit).count();
        if int_len == 0 {
            return None;
        }
        let mut len = int_len;
        if rest[len..].starts_with('.') {
            let frac = rest[len + 1..].bytes().take_while(u8::is_ascii_digit).count();
            if frac > 0 {
                len += 1 + frac;
            }
        }
        let unit = rest[len..].chars().next()?;
        let idx = units[next_unit..].iter().position(|&u| u == unit)? + next_unit;
        if len != int_len && int_units.contains(&unit) {
            return None;
        }
        parts.push((unit, &rest[..len]));
        rest = &rest[len + unit.len_utf8()..];
        next_unit = idx + 1;
    }
    Some(parts)
}

fn is_number(s: &str, allow_fraction: bool) -> bool {
    let mut it = s.splitn(2, '.');
    let int = it.next().unwrap_or("");
    let frac = it.next();
    !int.is_empty() && int.bytes().all(|b| b.is_ascii_digit()) && frac.is_none_or(|f| allow_fraction && !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()))
}

/// `tryUpdateLengthRange`: `h:m:s` / `m:s`, `1h2m3s` style, or bare seconds.
fn length_range(r: &mut Range<f64>, op: Operator, value: &str) -> bool {
    // (value, unit) from the smallest unit up, as lazer lists them.
    let parts: Vec<(&str, char)> = if let Some(colon) = colon_parts(value) {
        colon
    } else if let Some(units) = unit_parts(value, &['h', 'm', 's'], &[]) {
        units.into_iter().rev().map(|(u, v)| (v, u)).collect()
    } else if is_number(value, true) {
        vec![(value, 's')]
    } else {
        return false;
    };
    let mut total = 0.0;
    let mut min_scale = 3_600_000.0f64;
    for (i, (num, unit)) in parts.iter().enumerate() {
        let Some(len) = parse_decimal(num) else {
            return false;
        };
        if i != parts.len() - 1 && len >= 60.0 {
            return false;
        }
        if i != 0 && num.contains('.') {
            return false;
        }
        let scale = match unit {
            's' => 1000.0,
            'm' => 60_000.0,
            _ => 3_600_000.0,
        };
        total += len * scale;
        min_scale = min_scale.min(scale);
    }
    set_range_f64(r, op, total, min_scale / 2.0)
}

/// `^((?<hours>\d+):)?(?<minutes>\d+):(?<seconds>\d+)$`, smallest unit first.
fn colon_parts(value: &str) -> Option<Vec<(&str, char)>> {
    let pieces: Vec<&str> = value.split(':').collect();
    if !(2..=3).contains(&pieces.len()) || !pieces.iter().all(|p| is_number(p, false)) {
        return None;
    }
    let units = ['s', 'm', 'h'];
    Some(pieces.iter().rev().zip(units).map(|(p, u)| (*p, u)).collect())
}

/// `tryUpdateDateAgoRange`: `5d`, `1y6M`, `48h120s`, bare days; `=`/`!=` are refused and the
/// operator flips (`>5d` = before five days ago).
fn date_ago_range(r: &mut Range<i64>, op: Operator, value: &str, now: i64) -> bool {
    let op = match op {
        Operator::Equal | Operator::NotEqual => return false,
        Operator::Less => Operator::Greater,
        Operator::LessOrEqual => Operator::GreaterOrEqual,
        Operator::Greater => Operator::Less,
        Operator::GreaterOrEqual => Operator::LessOrEqual,
    };
    let parts = match unit_parts(value, &['y', 'M', 'd', 'h', 'm', 's'], &['y', 'M']) {
        Some(p) if !p.is_empty() => p,
        Some(_) => return false,
        None if is_number(value, true) => vec![('d', value)],
        None => return false,
    };
    let mut at = now;
    // lazer applies seconds first, then minutes, hours, days, months, years.
    for unit in ['s', 'm', 'h', 'd', 'M', 'y'] {
        let Some((_, num)) = parts.iter().find(|(u, _)| *u == unit) else {
            continue;
        };
        let Some(len) = parse_decimal(num) else {
            return false;
        };
        let next = match unit {
            's' => add_ms(at, -len * 1000.0),
            'm' => add_ms(at, -len * 60_000.0),
            'h' => add_ms(at, -len * 3_600_000.0),
            'd' => add_ms(at, -len * DAY_MS as f64),
            'M' => add_months(at, -(len as i64)),
            _ => add_months(at, -(len as i64).saturating_mul(12)),
        };
        match next {
            Some(v) => at = v,
            None => {
                at = DATE_MIN + 1;
                break;
            }
        }
    }
    set_range_exact(r, op, at);
    true
}

/// `tryUpdateRankedDateRange`'s checks: `yyyy`, `yyyy-mm`, `yyyy-mm-dd` (`-`, `/` or `.`), a
/// real date, and no step past year 9999.
fn valid_date_filter(op: Operator, value: &str) -> bool {
    let pieces: Vec<&str> = value.split(['-', '/', '.']).collect();
    if pieces.len() > 3 || !pieces.iter().all(|p| is_number(p, false)) {
        return false;
    }
    let num = |i: usize| pieces.get(i).map(|p| p.parse::<i64>().unwrap_or(i64::MAX));
    let (year, month, day) = (num(0).unwrap_or(0), num(1), num(2));
    if !(1..=9999).contains(&year) {
        return false;
    }
    let m = month.unwrap_or(1);
    if !(1..=12).contains(&m) {
        return false;
    }
    let d = day.unwrap_or(1);
    if d < 1 || d > i64::from(days_in_month(year, m as u32)) {
        return false;
    }
    // `<=`, `>`, `=` and `!=` step one year / month / day past the given date.
    let steps = !matches!(op, Operator::Less | Operator::GreaterOrEqual);
    let last_day = year == 9999 && (month.is_none() || (m == 12 && (day.is_none() || d == 31)));
    !(steps && last_day)
}

/// `TryUpdateCriteriaSet<BeatmapOnlineStatus>`.
fn status_set(set: &mut StatusSet, op: Operator, value: &str) -> bool {
    let matching = if value.contains(',') {
        let mut parsed = Vec::new();
        for piece in value.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let Some(v) = parse_status(piece) else {
                return false;
            };
            parsed.push(v);
        }
        match op {
            Operator::Equal => StatusSet::of(parsed.into_iter().filter(|v| (-4..=4).contains(v)).map(|v| v as i8)),
            Operator::NotEqual => StatusSet::of(STATUS_VALUES.into_iter().filter(|v| !parsed.contains(&i32::from(*v)))),
            _ => return false,
        }
    } else {
        let Some(pivot) = parse_status(value) else {
            return false;
        };
        StatusSet::of(STATUS_VALUES.into_iter().filter(|&v| {
            let v = i32::from(v);
            match op {
                Operator::Less => v < pivot,
                Operator::LessOrEqual => v <= pivot,
                Operator::Equal => v == pivot,
                Operator::GreaterOrEqual => v >= pivot,
                Operator::Greater => v > pivot,
                Operator::NotEqual => v != pivot,
            }
        }))
    };
    set.0 &= matching.0;
    true
}

/// `tryParseEnum`: exact name or number (`Enum.TryParse`), else the first name it prefixes.
fn parse_status(value: &str) -> Option<i32> {
    let lower = value.trim().to_lowercase();
    if let Some((_, v)) = STATUS_NAMES.iter().find(|(n, _)| *n == lower) {
        return Some(i32::from(*v));
    }
    if let Ok(n) = value.trim().parse::<i32>() {
        return Some(n);
    }
    let lower = value.to_lowercase();
    STATUS_NAMES.iter().find(|(n, _)| n.starts_with(lower.as_str())).map(|(_, v)| i32::from(*v))
}

/// The `SearchText` setter: `[diff name]`, quoted phrases, then words split on spaces.
fn apply_search_text(c: &mut Criteria, value: &str) {
    let mut remaining = value.to_string();
    // `(^|\s)\[(.*)(\]\s|$)`: `.*` is greedy, so the match runs from the bracket to the end.
    let bracket = value.char_indices().find(|&(i, ch)| ch == '[' && (i == 0 || value[..i].chars().next_back().is_some_and(char::is_whitespace)));
    if let Some((i, _)) = bracket {
        let start = if i == 0 { 0 } else { i - value[..i].chars().next_back().map_or(0, char::len_utf8) };
        let line_end = value[i..].find('\n').map_or(value.len(), |n| i + n);
        c.diff = TextFilter::new(value[i + 1..line_end].trim_matches(']'));
        remaining = remaining.replace(&value[start..line_end], "");
    }
    // `("[^"]+"[!]?)` over the whole text.
    let mut pos = 0;
    while let Some(open) = value[pos..].find('"').map(|o| pos + o) {
        let Some(close) = value[open + 1..].find('"').map(|c| open + 1 + c) else {
            break;
        };
        if close == open + 1 {
            pos = open + 1;
            continue;
        }
        let end = if value[close + 1..].starts_with('!') { close + 2 } else { close + 1 };
        let segment = &value[open..end];
        c.terms.push(TextFilter::new(segment));
        remaining = remaining.replace(segment, "");
        pos = end;
    }
    c.terms.extend(remaining.split(' ').filter(|w| !w.is_empty()).map(TextFilter::new));
    c.search_number = match c.terms.as_slice() {
        [only] => only.term.trim().parse().ok(),
        _ => None,
    };
}

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-songs/unit/songs_filter/parser.rs"]
mod tests;
