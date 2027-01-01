use super::*;

struct Fake {
    tool: ToolKind,
    dragging: bool,
    picker: usize,
    calls: Vec<ToolKind>,
}

impl Host for Fake {
    fn tool(&self) -> ToolKind {
        self.tool
    }
    fn set_tool(&mut self, tool: ToolKind) {
        self.tool = tool;
        self.calls.push(tool);
    }
    fn dragging(&self) -> bool {
        self.dragging
    }
    fn open_more_tools(&mut self) {
        self.picker += 1;
    }
}

fn fake(tool: ToolKind) -> Fake {
    Fake { tool, dragging: false, picker: 0, calls: Vec::new() }
}

fn daw() -> Vec<(char, ToolKind)> {
    let s = |id, k: &str| (id, "", vec![k.to_string()]);
    let erase = ("toolErase", "", vec!["3".to_string(), "4".to_string()]);
    build_tool_key_map(&[s("toolSelect", "1"), s("toolDraw", "2"), erase, s("toolMute", "5"), s("toolRamp", "6")])
}

#[test]
fn tapping_4_opens_more_tools_and_holding_it_erases() {
    let (mut h, mut q, map) = (fake(ToolKind::Draw), Quasimode::default(), daw());
    let mut now = 1000.0;
    assert!(q.key_down(&mut h, &map, '4', false, false, false, false, now));
    assert_eq!(h.tool, ToolKind::Draw);
    now += 60.0;
    assert!(q.key_up(&mut h, '4', now));
    assert_eq!((h.picker, h.tool), (1, ToolKind::Draw));

    assert!(q.key_down(&mut h, &map, '4', false, false, false, false, now));
    now += QUASIMODE_HOLD_MS;
    q.tick(&mut h, now);
    assert_eq!(h.tool, ToolKind::Erase);
    assert!(q.key_up(&mut h, '4', now));
    assert_eq!((h.picker, h.tool), (1, ToolKind::Draw));
    assert_eq!(h.calls, [ToolKind::Erase, ToolKind::Draw]);
    // A stroke with 4 down erases until the stroke ends.
    {
        let (mut h, mut q, map) = (fake(ToolKind::Select), Quasimode::default(), daw());
        assert!(q.key_down(&mut h, &map, '4', false, false, false, false, 0.0));
        h.dragging = true;
        assert!(q.stroke_start(&mut h));
        assert_eq!(h.tool, ToolKind::Erase);
        assert!(q.key_up(&mut h, '4', 30.0));
        assert_eq!((h.tool, h.picker), (ToolKind::Erase, 0));
        h.dragging = false;
        assert!(q.stroke_end(&mut h));
        assert_eq!(h.tool, ToolKind::Select);
    }
}

#[test]
fn a_tap_keeps_the_tool_and_a_hold_gives_it_back() {
    let (mut h, mut q, map) = (fake(ToolKind::Select), Quasimode::default(), daw());
    let mut now = 0.0;
    assert!(q.key_down(&mut h, &map, '2', false, false, false, false, now));
    assert_eq!(h.tool, ToolKind::Draw);
    now += 50.0;
    assert!(q.key_up(&mut h, '2', now));
    assert_eq!(h.tool, ToolKind::Draw);

    assert!(q.key_down(&mut h, &map, '1', false, false, false, false, now));
    assert_eq!(h.tool, ToolKind::Select);
    now += 200.0;
    assert!(q.key_up(&mut h, '1', now));
    assert_eq!(h.tool, ToolKind::Draw);

    let mut guarded = Quasimode::default();
    h.dragging = true;
    assert!(!guarded.key_down(&mut h, &map, '1', false, false, false, false, now));
    assert_eq!(h.tool, ToolKind::Draw);
    h.dragging = false;
    assert!(guarded.key_down(&mut h, &map, '3', false, false, false, false, now));
    assert_eq!(h.tool, ToolKind::Erase);
    guarded.stroke_start(&mut h);
    assert!(guarded.cancel(&mut h, true));
    assert_eq!(h.tool, ToolKind::Draw);
    // The keys are the user's own shortcuts.
    {
        use ToolKind::*;
        assert_eq!(daw(), [('1', Select), ('2', Draw), ('3', Erase), ('4', Erase), ('5', Mute), ('6', Ramp)]);
        let s = |id, k: &str| (id, "", vec![k.to_string()]);
        let custom = build_tool_key_map(&[s("toolSelect", "Q"), s("toolDraw", "W"), s("toolErase", "E"), s("toolRange", "R"), s("toolRamp", "Ctrl+R")]);
        assert_eq!(custom, [('q', Select), ('w', Draw), ('e', Erase), ('r', Range)]);
    }
}
