use super::*;

fn contrast(a: egui::Color32, b: egui::Color32) -> f32 {
    let lum = |c: egui::Color32| {
        let lin = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
    };
    let (la, lb) = (lum(a), lum(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// The 11 px group label on the active row reads at 4.5:1 in every scheme (was 3.70:1 on #084266).
#[test]
fn the_active_row_group_label_is_readable_in_every_scheme() {
    for (scheme, _, _) in crate::schemes::SCHEMES {
        let p = crate::schemes::native_palette(&crate::schemes::ColorConfig { scheme: scheme.into(), ..Default::default() });
        let fill = active_row_fill(&p);
        let ink = crate::schemes::readable_ink(fill, &[p.muted, p.secondary, p.text]);
        assert!(contrast(ink, fill) >= 4.5, "{scheme}: group {ink:?} on active row {fill:?}");
        assert!(contrast(p.text, fill) >= 4.5, "{scheme}: label {:?} on active row {fill:?}", p.text);
    }
}

/// `filterAndRank` with recent commands and `recordRecent`, recorded with Node.
#[test]
fn recent_commands_rank_as_the_js_does() {
    let c: serde_json::Value = serde_json::from_str(include_str!("cases/palette-recent.json")).unwrap();
    let entries: Vec<Entry> = c["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| Entry {
            id: e["id"].as_str().unwrap().into(),
            label: e["label"].as_str().unwrap().into(),
            group: e["group"].as_str().unwrap().into(),
            keys: e["shortcuts"].as_array().unwrap().iter().map(|k| k.as_str().unwrap().into()).collect(),
        })
        .collect();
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
    // A search puts the best match first.
    {
        let entries: Vec<Entry> = ENTRIES
            .iter()
            .map(|(label, group, keys)| Entry {
                id: label.to_string(),
                label: label.to_string(),
                group: group.to_string(),
                keys: keys.iter().map(|k| k.to_string()).collect(),
            })
            .collect();
        let ranked: Vec<&str> = rank(&entries, "save", &[]).iter().map(|e| e.label.as_str()).collect();
        assert_eq!(ranked.first(), Some(&"Save"));
        assert_eq!(rank(&entries, "", &[]).len(), entries.len(), "an empty query lists everything");
        assert!(rank(&entries, "xyz", &[]).is_empty());
    }
}

const ENTRIES: [(&str, &str, &[&str]); 12] = [
    ("Open map…", "File", &["Ctrl+O"]),
    ("Save", "File", &["Ctrl+S"]),
    ("Undo", "Edit", &["Ctrl+Z"]),
    ("Select all", "Edit", &["Ctrl+A"]),
    ("Delete", "Edit", &["Delete"]),
    ("Play or pause", "Playback", &["Space"]),
    ("Go to start", "Playback", &["Home"]),
    ("Add bookmark", "Map", &["Ctrl+B"]),
    ("Drum hit detection…", "Map", &[]),
    ("Zoom in", "View", &["Ctrl+="]),
    ("Show/hide object lines", "View", &[]),
    ("Snap · 1/4", "Tool", &["Alt+4"]),
];
