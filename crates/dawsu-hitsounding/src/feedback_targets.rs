pub fn combo_info_for_file(file: &dawsu_osu_format::OsuFile) -> (Vec<(u32, usize, usize)>, Vec<String>) {
    let objects = file.hit_objects_shared();
    let map_colours: Vec<String> = file
        .section_values("Colours")
        .into_iter()
        .filter(|(key, _)| key.strip_prefix("Combo").and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=8).contains(&n)))
        .filter_map(|(_, value)| {
            let parts: Vec<_> = value.split(',').map(str::trim).collect();
            if !(3..=4).contains(&parts.len()) {
                return None;
            }
            // Combo colours take no alpha; only the first three parts count.
            let rgb: Vec<u8> = parts[..3].iter().map(|part| part.parse::<u8>()).collect::<Result<_, _>>().ok()?;
            Some(format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]))
        })
        .collect();
    let spinner = |index: usize| objects[index].spinner_end().is_some();
    let mut starts = Vec::with_capacity(objects.len());
    for (index, object) in objects.iter().enumerate() {
        let bit = object.type_bits() & 4 != 0;
        let offset = if bit && !spinner(index) { (object.type_bits() >> 4) & 7 } else { 0 };
        starts.push((bit, offset));
    }
    let mut order: Vec<usize> = (0..objects.len()).collect();
    order.sort_by(|&a, &b| objects[a].time().total_cmp(&objects[b].time()));
    let mut combos = vec![(0u32, 0usize, 0usize); objects.len()];
    let (mut combo, mut with_offsets, mut number) = (0usize, 0usize, 0u32);
    let mut last: Option<usize> = None;
    for &index in &order {
        let (new_combo, offset) = starts[index];
        if !spinner(index) && (new_combo || last.is_none_or(spinner)) {
            number = 0;
            combo += 1;
            with_offsets += offset as usize + 1;
        }
        number += 1;
        combos[index] = (number, combo, with_offsets);
        last = Some(index);
    }
    (combos, map_colours)
}

use crate::{Hitsounds, Place};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    pub ms: u32,
    pub start: u64,
    pub x: u32,
    pub y: u32,
    pub kind: i32,
    pub node: Option<usize>,
    pub combo: u32,
}

pub fn anchors(file: &dawsu_osu_format::OsuFile, model: &Hitsounds) -> Vec<(usize, Anchor)> {
    let (numbers, _) = combo_info_for_file(file);
    let objects = file.hit_objects_shared();
    let by_line: HashMap<_, _> = objects.iter().zip(numbers).map(|(o, c)| (o.line(), (o, c.0))).collect();
    model
        .moments()
        .iter()
        .enumerate()
        .filter_map(|(i, m)| {
            let (object, node) = match m.place() {
                Place::Circle(o) | Place::SpinnerEnd(o) => (o, None),
                Place::SliderNode { object, node } => (object, Some(node)),
                Place::NoObject => return None,
            };
            let &(object, combo) = by_line.get(&object.line())?;
            Some((
                i,
                Anchor {
                    ms: m.time().ms().floor() as u32,
                    start: object.time().to_bits(),
                    x: object.x().to_bits(),
                    y: object.y().to_bits(),
                    kind: object.type_bits() & 139,
                    node,
                    combo,
                },
            ))
        })
        .collect()
}
