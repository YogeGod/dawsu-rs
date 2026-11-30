//! The command palette (MAP.md W2-3), opened with Ctrl+K as in the Tauri app: every command of the
//! editor's catalogue, found by label, menu or shortcut, ranked by `scoreMatch` ported from
//! `ui/src/lib/commandPalette.js`.

use dawsu_application::Application;
use eframe::egui;

fn is_word_boundary(text: &[char], index: usize) -> bool {
    index == 0 || matches!(text[index - 1], ' ' | '/' | '-' | '·' | '+' | '…')
}

fn find(text: &[char], token: &[char]) -> Option<usize> {
    if token.is_empty() {
        return Some(0);
    }
    text.windows(token.len()).position(|w| w == token)
}

fn fuzzy_subsequence_score(text: &[char], token: &[char]) -> i64 {
    let (mut ti, mut score, mut consecutive, mut first) = (0, 0i64, 0i64, None);
    for (i, &c) in text.iter().enumerate() {
        if ti >= token.len() {
            break;
        }
        if c == token[ti] {
            first.get_or_insert(i);
            consecutive += 1;
            score += 10 + consecutive * 6 + if is_word_boundary(text, i) { 14 } else { 0 };
            ti += 1;
        } else {
            consecutive = 0;
        }
    }
    if ti < token.len() {
        return 0;
    }
    (score - first.unwrap_or(0) as i64 * 2).clamp(40, 280)
}

fn score_token(label: &[char], group: &[char], shortcuts: &str, token: &str) -> i64 {
    let tok: Vec<char> = token.chars().collect();
    if label == tok.as_slice() {
        return 1000;
    }
    if label.starts_with(&tok) {
        return 860 - (label.len() as i64).min(40);
    }
    if let Some(at) = find(label, &tok) {
        return if is_word_boundary(label, at) { 720 - at as i64 } else { 560 - (at as i64).min(60) };
    }
    let compact_shortcut: String = shortcuts.chars().filter(|c| !c.is_whitespace() && *c != '+').collect();
    let compact_token: String = token.chars().filter(|c| !c.is_whitespace() && *c != '+').collect();
    if !shortcuts.is_empty() && (shortcuts.contains(token) || (compact_token.chars().count() >= 2 && compact_shortcut.contains(&compact_token))) {
        return if shortcuts.starts_with(token) { 460 } else { 410 };
    }
    if group == tok.as_slice() {
        return 380;
    }
    if group.starts_with(&tok) {
        return 340;
    }
    if find(group, &tok).is_some() {
        return 300;
    }
    let sub = fuzzy_subsequence_score(label, &tok);
    if sub > 0 {
        return sub;
    }
    let combined: Vec<char> = group.iter().copied().chain([' ']).chain(label.iter().copied()).collect();
    let combined_sub = fuzzy_subsequence_score(&combined, &tok);
    if combined_sub > 0 {
        return (combined_sub as f64 * 0.75).round() as i64;
    }
    0
}

/// `scoreMatch`: how well `query` finds the command `label` in menu `group` with shortcuts `keys`;
/// 0 when it does not. An empty query matches everything (1).
pub fn score_match(label: &str, group: &str, keys: &[&str], query: &str) -> i64 {
    // JS `toLowerCase` and `\s` both cover Unicode; the palette's text is BMP-only, so one JS index
    // is one char here.
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return 1;
    }
    let label_lower = label.to_lowercase();
    let bonus = if label_lower == query {
        400
    } else if label_lower.starts_with(&query) {
        220
    } else if label_lower.contains(&query) {
        100
    } else {
        0
    };
    let label: Vec<char> = label_lower.chars().collect();
    let group: Vec<char> = group.to_lowercase().chars().collect();
    let shortcuts = keys.join(" ").to_lowercase();
    let tokens: Vec<&str> = query.split_whitespace().collect();
    let mut total = 0;
    for token in &tokens {
        let score = score_token(&label, &group, &shortcuts, token);
        if score <= 0 {
            return 0;
        }
        total += score;
    }
    // JS `Math.round` on a positive value.
    (total as f64 / tokens.len() as f64).round() as i64 + bonus
}

/// One command the palette offers.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub label: String,
    pub group: String,
    pub keys: Vec<String>,
}

/// The catalogue's commands, each in the first menu that holds it (else "Commands").
pub fn entries(app: &Application) -> Vec<Entry> {
    app.shortcuts()
        .into_iter()
        .map(|(id, label, keys)| {
            let group = crate::menus_data::MENUS
                .iter()
                .find(|(_, rows)| rows.iter().any(|row| matches!(row, crate::menus_data::Row::Item { command: Some(c), .. } if *c == id)))
                .map_or("Commands", |(title, _)| title);
            Entry { id: id.to_string(), label: label.to_string(), group: group.to_string(), keys }
        })
        .collect()
}

/// `MAX_RECENT`: the palette remembers this many commands.
pub const MAX_RECENT: usize = 8;

/// `filterAndRank`: with no query, the recent commands first (most recent first), then the rest
/// in catalogue order; with one, the matches best first, a recent one before an equal match.
/// (Every native entry can run, so Tauri's enabled-first tie-break never applies.)
pub fn rank<'a>(entries: &'a [Entry], query: &str, recent: &[String]) -> Vec<&'a Entry> {
    let query = query.trim();
    let recent_pos = |id: &str| recent.iter().position(|r| r == id).unwrap_or(usize::MAX);
    let mut scored: Vec<(i64, usize, usize, &Entry)> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let score = if query.is_empty() { 1 } else { score_match(&e.label, &e.group, &e.keys.iter().map(String::as_str).collect::<Vec<_>>(), query) };
            (score, recent_pos(&e.id), i, e)
        })
        .filter(|(score, ..)| *score > 0)
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    scored.into_iter().map(|(.., e)| e).collect()
}

/// `recordRecent`: the run command first, without repeats, at most `MAX_RECENT`.
pub fn record_recent(recent: &[String], id: &str) -> Vec<String> {
    if id.is_empty() {
        return recent.to_vec();
    }
    std::iter::once(id.to_string()).chain(recent.iter().filter(|r| *r != id).cloned()).take(MAX_RECENT).collect()
}

/// Where the recent commands are kept (Tauri keeps them in its localStorage).
fn recent_file() -> std::path::PathBuf {
    dawsu_application::data_folder().join("palette-recent.json")
}

/// `readRecent`: the kept list, or none when it is missing or unreadable.
fn read_recent() -> Vec<String> {
    std::fs::read_to_string(recent_file())
        .ok()
        .and_then(|text| serde_json::from_str::<Vec<String>>(&text).ok())
        .map(|list| list.into_iter().filter(|id| !id.is_empty()).take(MAX_RECENT).collect())
        .unwrap_or_default()
}

#[derive(Default)]
pub struct Palette {
    open: bool,
    query: String,
    selected: usize,
    recent: Vec<String>,
}

impl Palette {
    pub fn is_open(&self) -> bool {
        self.open
    }
    pub fn open(&mut self) {
        *self = Palette { open: true, recent: read_recent(), ..Palette::default() };
    }
}

/// Draws the palette while it is open; Enter runs the chosen command, Esc closes it.
pub fn show(ctx: &egui::Context, app: &mut Application, palette: &mut Palette) {
    if !palette.open {
        return;
    }
    let all = entries(app);
    let ranked = rank(&all, &palette.query, &palette.recent);
    let (enter, escape, down, up) = ctx.input(|i| {
        (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::ArrowDown), i.key_pressed(egui::Key::ArrowUp))
    });
    if down {
        palette.selected = (palette.selected + 1).min(ranked.len().saturating_sub(1));
    }
    if up {
        palette.selected = palette.selected.saturating_sub(1);
    }
    let mut run = None;
    egui::Window::new("Command palette")
        .title_bar(false)
        .anchor(egui::Align2::CENTER_TOP, [0.0, 80.0])
        .fixed_size([560.0, 420.0])
        .show(ctx, |ui| {
            let edit = ui.add(egui::TextEdit::singleline(&mut palette.query).hint_text("Type a command…").desired_width(f32::INFINITY));
            edit.request_focus();
            if edit.changed() {
                palette.selected = 0;
            }
            ui.separator();
            egui::ScrollArea::vertical().show(ui, |ui| {
                for (i, entry) in ranked.iter().take(40).enumerate() {
                    let recent = if palette.recent.contains(&entry.id) { "  · Recent" } else { "" };
                    let text = format!("{}{recent}    {}", entry.label, entry.keys.first().map(String::as_str).unwrap_or(""));
                    let row = ui.selectable_label(i == palette.selected, text).on_hover_text(&entry.group);
                    if row.clicked() {
                        run = Some(entry.id.clone());
                    }
                }
            });
        });
    if enter {
        run = run.or_else(|| ranked.get(palette.selected).map(|e| e.id.clone()));
    }
    if let Some(id) = run {
        palette.open = false;
        palette.recent = record_recent(&palette.recent, &id);
        if let Ok(text) = serde_json::to_string(&palette.recent) {
            let _ = std::fs::write(recent_file(), text);
        }
        app.command(&id);
    } else if escape {
        palette.open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `filterAndRank` with recent commands and `recordRecent`, recorded with Node.
    #[test]
    fn recent_commands_rank_as_the_js_does() {
        let c: serde_json::Value = serde_json::from_str(include_str!("cases/palette-recent.json")).unwrap();
        let entries: Vec<Entry> = c["entries"].as_array().unwrap().iter().map(|e| Entry {
            id: e["id"].as_str().unwrap().into(),
            label: e["label"].as_str().unwrap().into(),
            group: e["group"].as_str().unwrap().into(),
            keys: e["shortcuts"].as_array().unwrap().iter().map(|k| k.as_str().unwrap().into()).collect(),
        }).collect();
        for x in c["cases"].as_array().unwrap() {
            let recent: Vec<String> = x[0].as_array().unwrap().iter().map(|r| r.as_str().unwrap().into()).collect();
            let got: Vec<&str> = rank(&entries, x[1].as_str().unwrap(), &recent).iter().map(|e| e.id.as_str()).collect();
            let want: Vec<&str> = x[2].as_array().unwrap().iter().map(|r| r.as_str().unwrap()).collect();
            assert_eq!(got, want, "{x}");
        }
        let mut list = Vec::new();
        for id in ["a", "b", "a", "c", "d", "e", "f", "g", "h", "i", "b"] {
            list = record_recent(&list, id);
        }
        let want: Vec<String> = c["record"].as_array().unwrap().iter().map(|r| r.as_str().unwrap().into()).collect();
        assert_eq!(list, want);
    }

    /// Recorded from the original: `scoreMatch` in ui/src/lib/commandPalette.js, run with Node on
    /// these entries for every query (2026-11-30): (entry index, query, score).
    #[test]
    fn score_match_matches_the_js() {
        for (index, query, want) in CASES {
            let (label, group, keys) = ENTRIES[index];
            assert_eq!(score_match(label, group, keys, query), want, "{label:?} for {query:?}");
        }
    }

    #[test]
    fn ranking_puts_the_best_match_first() {
        let entries: Vec<Entry> = ENTRIES.iter().map(|(label, group, keys)| Entry {
            id: label.to_string(),
            label: label.to_string(),
            group: group.to_string(),
            keys: keys.iter().map(|k| k.to_string()).collect(),
        }).collect();
        let ranked: Vec<&str> = rank(&entries, "save", &[]).iter().map(|e| e.label.as_str()).collect();
        assert_eq!(ranked.first(), Some(&"Save"));
        assert_eq!(rank(&entries, "", &[]).len(), entries.len(), "an empty query lists everything");
        assert!(rank(&entries, "xyz", &[]).is_empty());
    }

    type Case = (usize, &'static str, i64);
    const ENTRIES: [(&str, &str, &[&str]); 12] = [("Open map…", "File", &["Ctrl+O"]), ("Save", "File", &["Ctrl+S"]), ("Undo", "Edit", &["Ctrl+Z"]), ("Select all", "Edit", &["Ctrl+A"]), ("Delete", "Edit", &["Delete"]), ("Play or pause", "Playback", &["Space"]), ("Go to start", "Playback", &["Home"]), ("Add bookmark", "Map", &["Ctrl+B"]), ("Drum hit detection…", "Map", &[]), ("Zoom in", "View", &["Ctrl+="]), ("Show/hide object lines", "View", &[]), ("Snap · 1/4", "Tool", &["Alt+4"])];
    const CASES: [Case; 360] = [(0, "", 1), (0, "save", 0), (0, "Save", 0), (0, "sa", 0), (0, "undo", 0), (0, "un", 0), (0, "ctrl+z", 0), (0, "ctrlz", 0), (0, "z", 0), (0, "play", 0), (0, "p p", 559), (0, "bookmark", 0), (0, "add book", 0), (0, "drum", 0), (0, "hit det", 0), (0, "zoom", 0), (0, "zm", 0), (0, "obj", 0), (0, "lines", 0), (0, "edit", 0), (0, "view", 0), (0, "file", 380), (0, "1/4", 0), (0, "snap 1", 0), (0, "xyz", 0), (0, "space", 0), (0, "go st", 0), (0, "all", 0), (0, "·", 0), (0, "…", 652), (1, "", 1), (1, "save", 1400), (1, "Save", 1400), (1, "sa", 1076), (1, "undo", 0), (1, "un", 0), (1, "ctrl+z", 0), (1, "ctrlz", 0), (1, "z", 0), (1, "play", 0), (1, "p p", 0), (1, "bookmark", 0), (1, "add book", 0), (1, "drum", 0), (1, "hit det", 0), (1, "zoom", 0), (1, "zm", 0), (1, "obj", 0), (1, "lines", 0), (1, "edit", 0), (1, "view", 0), (1, "file", 380), (1, "1/4", 0), (1, "snap 1", 0), (1, "xyz", 0), (1, "space", 0), (1, "go st", 0), (1, "all", 0), (1, "·", 0), (1, "…", 0), (2, "", 1), (2, "save", 0), (2, "Save", 0), (2, "sa", 0), (2, "undo", 1400), (2, "un", 1076), (2, "ctrl+z", 460), (2, "ctrlz", 410), (2, "z", 410), (2, "play", 0), (2, "p p", 0), (2, "bookmark", 0), (2, "add book", 0), (2, "drum", 0), (2, "hit det", 0), (2, "zoom", 0), (2, "zm", 0), (2, "obj", 0), (2, "lines", 0), (2, "edit", 380), (2, "view", 0), (2, "file", 0), (2, "1/4", 0), (2, "snap 1", 0), (2, "xyz", 0), (2, "space", 0), (2, "go st", 0), (2, "all", 0), (2, "·", 0), (2, "…", 0), (3, "", 1), (3, "save", 0), (3, "Save", 0), (3, "sa", 60), (3, "undo", 0), (3, "un", 0), (3, "ctrl+z", 0), (3, "ctrlz", 0), (3, "z", 0), (3, "play", 0), (3, "p p", 0), (3, "bookmark", 0), (3, "add book", 0), (3, "drum", 0), (3, "hit det", 0), (3, "zoom", 0), (3, "zm", 0), (3, "obj", 0), (3, "lines", 0), (3, "edit", 380), (3, "view", 0), (3, "file", 0), (3, "1/4", 0), (3, "snap 1", 0), (3, "xyz", 0), (3, "space", 0), (3, "go st", 0), (3, "all", 813), (3, "·", 0), (3, "…", 0), (4, "", 1), (4, "save", 0), (4, "Save", 0), (4, "sa", 0), (4, "undo", 0), (4, "un", 0), (4, "ctrl+z", 0), (4, "ctrlz", 0), (4, "z", 0), (4, "play", 0), (4, "p p", 0), (4, "bookmark", 0), (4, "add book", 0), (4, "drum", 0), (4, "hit det", 0), (4, "zoom", 0), (4, "zm", 0), (4, "obj", 0), (4, "lines", 0), (4, "edit", 380), (4, "view", 0), (4, "file", 0), (4, "1/4", 0), (4, "snap 1", 0), (4, "xyz", 0), (4, "space", 0), (4, "go st", 0), (4, "all", 0), (4, "·", 0), (4, "…", 0), (5, "", 1), (5, "save", 0), (5, "Save", 0), (5, "sa", 0), (5, "undo", 0), (5, "un", 0), (5, "ctrl+z", 0), (5, "ctrlz", 0), (5, "z", 0), (5, "play", 1067), (5, "p p", 847), (5, "bookmark", 0), (5, "add book", 0), (5, "drum", 0), (5, "hit det", 0), (5, "zoom", 0), (5, "zm", 0), (5, "obj", 0), (5, "lines", 0), (5, "edit", 0), (5, "view", 0), (5, "file", 0), (5, "1/4", 0), (5, "snap 1", 0), (5, "xyz", 0), (5, "space", 460), (5, "go st", 0), (5, "all", 0), (5, "·", 0), (5, "…", 0), (6, "", 1), (6, "save", 0), (6, "Save", 0), (6, "sa", 40), (6, "undo", 0), (6, "un", 0), (6, "ctrl+z", 0), (6, "ctrlz", 0), (6, "z", 0), (6, "play", 340), (6, "p p", 340), (6, "bookmark", 0), (6, "add book", 0), (6, "drum", 0), (6, "hit det", 0), (6, "zoom", 0), (6, "zm", 0), (6, "obj", 0), (6, "lines", 0), (6, "edit", 0), (6, "view", 0), (6, "file", 0), (6, "1/4", 0), (6, "snap 1", 0), (6, "xyz", 0), (6, "space", 0), (6, "go st", 782), (6, "all", 0), (6, "·", 0), (6, "…", 0), (7, "", 1), (7, "save", 0), (7, "Save", 0), (7, "sa", 0), (7, "undo", 0), (7, "un", 0), (7, "ctrl+z", 0), (7, "ctrlz", 0), (7, "z", 0), (7, "play", 0), (7, "p p", 300), (7, "bookmark", 816), (7, "add book", 1002), (7, "drum", 0), (7, "hit det", 0), (7, "zoom", 0), (7, "zm", 0), (7, "obj", 0), (7, "lines", 0), (7, "edit", 0), (7, "view", 0), (7, "file", 0), (7, "1/4", 0), (7, "snap 1", 0), (7, "xyz", 0), (7, "space", 0), (7, "go st", 0), (7, "all", 0), (7, "·", 0), (7, "…", 0), (8, "", 1), (8, "save", 0), (8, "Save", 0), (8, "sa", 0), (8, "undo", 0), (8, "un", 40), (8, "ctrl+z", 0), (8, "ctrlz", 0), (8, "z", 0), (8, "play", 0), (8, "p p", 300), (8, "bookmark", 0), (8, "add book", 0), (8, "drum", 1061), (8, "hit det", 813), (8, "zoom", 0), (8, "zm", 0), (8, "obj", 0), (8, "lines", 0), (8, "edit", 0), (8, "view", 0), (8, "file", 0), (8, "1/4", 0), (8, "snap 1", 0), (8, "xyz", 0), (8, "space", 0), (8, "go st", 0), (8, "all", 0), (8, "·", 0), (8, "…", 642), (9, "", 1), (9, "save", 0), (9, "Save", 0), (9, "sa", 0), (9, "undo", 0), (9, "un", 0), (9, "ctrl+z", 0), (9, "ctrlz", 0), (9, "z", 1073), (9, "play", 0), (9, "p p", 0), (9, "bookmark", 0), (9, "add book", 0), (9, "drum", 0), (9, "hit det", 0), (9, "zoom", 1073), (9, "zm", 46), (9, "obj", 0), (9, "lines", 0), (9, "edit", 0), (9, "view", 380), (9, "file", 0), (9, "1/4", 0), (9, "snap 1", 0), (9, "xyz", 0), (9, "space", 0), (9, "go st", 0), (9, "all", 0), (9, "·", 0), (9, "…", 0), (10, "", 1), (10, "save", 0), (10, "Save", 0), (10, "sa", 0), (10, "undo", 0), (10, "un", 0), (10, "ctrl+z", 0), (10, "ctrlz", 0), (10, "z", 0), (10, "play", 0), (10, "p p", 0), (10, "bookmark", 0), (10, "add book", 0), (10, "drum", 0), (10, "hit det", 43), (10, "zoom", 0), (10, "zm", 0), (10, "obj", 810), (10, "lines", 803), (10, "edit", 0), (10, "view", 380), (10, "file", 0), (10, "1/4", 0), (10, "snap 1", 0), (10, "xyz", 0), (10, "space", 0), (10, "go st", 0), (10, "all", 0), (10, "·", 0), (10, "…", 0), (11, "", 1), (11, "save", 0), (11, "Save", 0), (11, "sa", 46), (11, "undo", 0), (11, "un", 0), (11, "ctrl+z", 0), (11, "ctrlz", 0), (11, "z", 0), (11, "play", 0), (11, "p p", 557), (11, "bookmark", 0), (11, "add book", 0), (11, "drum", 0), (11, "hit det", 0), (11, "zoom", 0), (11, "zm", 0), (11, "obj", 0), (11, "lines", 0), (11, "edit", 0), (11, "view", 0), (11, "file", 0), (11, "1/4", 813), (11, "snap 1", 782), (11, "xyz", 0), (11, "space", 0), (11, "go st", 0), (11, "all", 0), (11, "·", 815), (11, "…", 0)];
}
