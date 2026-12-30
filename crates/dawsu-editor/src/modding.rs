/// A time typed into the readout, in ms (`parseTime` in transport.js): `01:54.385` (the readout),
/// `01:54:385 (1,2) -` (osu!'s timestamp, read up to the first space), `1:54`, or plain seconds
/// (`114.5`). `None` when unreadable. Kept as the JS reads it: the part after `.` or `:` is padded
/// to three digits either way (`2:20:7` is 2:20.700), and more than 59 seconds is refused.
pub fn parse_time(text: &str) -> Option<f64> {
    let head = text.trim().split(char::is_whitespace).next().unwrap_or("");
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if let Some((minutes, rest)) = head.split_once(':') {
        let (seconds, millis) = match rest.find(['.', ':']) {
            Some(at) => (&rest[..at], Some(&rest[at + 1..])),
            None => (rest, None),
        };
        let ok_millis = millis.is_none_or(|m| digits(m) && m.len() <= 3);
        if !digits(minutes) || !digits(seconds) || seconds.len() > 2 || !ok_millis {
            return None;
        }
        let seconds: f64 = seconds.parse().ok()?;
        if seconds > 59.0 {
            return None;
        }
        let millis = millis.map_or(0.0, |m| format!("{m:0<3}").parse().unwrap_or(0.0));
        return Some(minutes.parse::<f64>().ok()? * 60000.0 + seconds * 1000.0 + millis);
    }
    let (whole, fraction) = head.split_once('.').map_or((head, None), |(w, f)| (w, Some(f)));
    if !digits(whole) || fraction.is_some_and(|f| !digits(f)) {
        return None;
    }
    // JS `Math.round` rounds halves up; the value is never negative here, where Rust's `round` agrees.
    Some((head.parse::<f64>().ok()? * 1000.0).round())
}

pub struct Group {
    pub text: String,
    pub stamps: Vec<(u32, Vec<u32>)>,
}

/// Bare clocks and unmarked integers can be chat times or counts. Keep these
/// for manual linking unless the author used the editor's separator.
pub fn parse(input: &str) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for line in input.split_inclusive('\n') {
        let mut stamps = Vec::new();
        let mut words = line.split_whitespace().peekable();
        let mut first = true;
        while let Some(word) = words.next() {
            let token = word.trim_matches([',', ';', '!', '?', '(', ')']);
            let explicit = token.matches(':').count() == 2 || token.contains('.') && (first || token.contains(':'));
            let separator = words.peek().is_some_and(|s| *s == "-" || s.starts_with('('));
            if (explicit || separator)
                && !word.starts_with(['[', '('])
                && let Some(ms) = parse_time(token).filter(|n| *n <= u32::MAX as f64)
            {
                let combos = words
                    .peek()
                    .and_then(|s| s.strip_prefix('(')?.strip_suffix(')')?.split(',').map(str::parse::<u32>).collect::<Result<Vec<_>, _>>().ok())
                    .unwrap_or_default();
                stamps.push((ms as u32, combos));
            }
            first = false;
        }
        let head = line.split_whitespace().next().unwrap_or("");
        let new_comment = head.contains(':') || head.starts_with(['[', '>']);
        if stamps.is_empty()
            && !new_comment
            && let Some(last) = groups.last_mut()
        {
            last.text.push_str(line);
        } else {
            groups.push(Group { text: line.to_owned(), stamps });
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conversation_keeps_continuations_replies_and_duplicate_stamps() {
        let raw = "[12:34] Mira: 00:01:000 (1,2) - clap\r\n  less here\r\nLee: yes\n00:02.30 and 00:02.30\n00:77:xyz";
        let groups = parse(raw);
        assert_eq!(groups.iter().map(|g| g.text.as_str()).collect::<String>(), raw);
        assert_eq!(groups.len(), 4);
        assert_eq!(groups[0].stamps, [(1000, vec![1, 2])]);
        assert!(groups[1].stamps.is_empty());
        assert_eq!(groups[2].stamps.len(), 2);
        assert!(groups[3].stamps.is_empty());
        assert!(parse("12:31 chat")[0].stamps.is_empty());
        assert_eq!(parse("114.5 - cymbal")[0].stamps[0].0, 114500);
    }
}
