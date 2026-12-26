use super::*;

/// Original moment IDs are append order, including loose hits. Only the earliest
/// ID at a given time can win a tie, just like the linear scan.
#[derive(Clone)]
pub(super) struct DragIndex(Vec<(f64, MomentId)>);

impl DragIndex {
    pub(super) fn new(h: &Hitsounds) -> Self {
        let mut entries: Vec<_> = h.moments().iter().enumerate().map(|(i, m)| (m.time().ms(), MomentId(i))).collect();
        entries.sort_by(|a, b| a.0.total_cmp(&b.0));
        entries.dedup_by(|a, b| a.0 == b.0);
        Self(entries)
    }

    pub(super) fn destination(&mut self, h: &mut Hitsounds, time: f64, volume: i32) -> MomentId {
        let pos = self.0.partition_point(|(ms, _)| *ms < time);
        let candidates = &self.0[pos.saturating_sub(1)..(pos + 1).min(self.0.len())];
        if let Some((_, id)) = candidates
            .iter()
            .filter(|(ms, _)| (*ms - time).abs() <= 5.)
            .min_by(|(a, i), (b, j)| (a - time).abs().total_cmp(&(b - time).abs()).then(i.0.cmp(&j.0)))
        {
            return *id;
        }
        let id = h.add_moment(SongTime::from_ms(time), volume);
        self.0.insert(pos, (time, id));
        id
    }
}

impl Composer {
    /// Shared lane/time move implementation supporting raw or explicit visual lane order.
    /// A hit whose lane is not in `visible_rows` keeps its lane and moves in time only, unless it is
    /// in a folded layer: that one starts from the row that shows it.
    pub fn move_by_in_view(&mut self, items: &[HitKey], delta: f64, rows: i32, visible_rows: Option<&[usize]>) {
        let lanes = self.lanes.clone();
        let folded = self.folded.clone();
        if items.is_empty() || lanes.is_empty() {
            return;
        }
        let valid_vis: Option<Vec<usize>> = visible_rows.map(|vis| {
            let mut seen = HashSet::new();
            vis.iter().copied().filter(|&r| r < lanes.len() && seen.insert(r)).collect()
        });
        let primary = self.selected.primary().cloned();
        if self.move_stroke.is_none() {
            let base_hits = self.hitsounds().clone();
            let mut values: Vec<_> = items
                .iter()
                .filter_map(|k| {
                    let moment = base_hits.moments().get(k.moment)?;
                    if !moment.has_hit(&k.lane) {
                        return None;
                    }
                    Some((k.clone(), moment.time().ms(), moment.hit_volume(&k.lane), moment.hit_color(&k.lane).map(str::to_owned)))
                })
                .collect();
            if values.is_empty() {
                return;
            }
            values.sort_unstable_by(|(a, _, _, _), (b, _, _, _)| {
                (Some(a) != primary.as_ref(), a.moment, &a.lane).cmp(&(Some(b) != primary.as_ref(), b.moment, &b.lane))
            });
            self.move_stroke = Some((DragIndex::new(&base_hits), base_hits, values, 0.0, 0));
        }
        let Some((base_index, base_hits, values, total_delta, total_rows)) = self.move_stroke.as_mut() else {
            return;
        };
        *total_delta += delta;
        *total_rows += rows;
        let base_snapshot = base_hits.clone();
        let mut index = base_index.clone();
        let applied_delta = *total_delta;
        let applied_rows = *total_rows;
        let default_mode = self.default_hitsound_mode;
        let mut new = Vec::new();
        let _ = self.history.edit(true, |h| {
            *h = base_snapshot;
            for (k, _, _, _) in values.iter() {
                h.remove_hit(MomentId(k.moment), &k.lane);
            }
            let mut items = Vec::with_capacity(values.len());
            for (k, t, v, color) in values.iter() {
                let lane = if let Some(vis) = valid_vis.as_deref() {
                    let shown = folded.get(&k.lane).unwrap_or(&k.lane);
                    let old_vis = vis.iter().position(|&r| lanes[r] == *shown);
                    let new_vis = old_vis.map(|old| (old as i32 + applied_rows).clamp(0, vis.len() as i32 - 1) as usize);
                    new_vis.filter(|_| new_vis != old_vis).map_or_else(|| k.lane.clone(), |new| lanes[vis[new]].clone())
                } else {
                    let old = lanes.iter().position(|l| *l == k.lane).unwrap_or(0) as i32;
                    let mut row = (old + applied_rows).clamp(0, lanes.len() as i32 - 1);
                    while applied_rows != 0 && h.is_lane_hidden(&lanes[row as usize]) {
                        let next = row + applied_rows.signum();
                        if !(0..lanes.len() as i32).contains(&next) {
                            row = old;
                            break;
                        }
                        row = next;
                    }
                    lanes[row as usize].clone()
                };
                items.push((index.destination(h, (t + applied_delta).max(0.0), *v), lane, *v, color.clone()));
            }
            let strikes = values.iter().zip(&items).map(|((key, ..), (_, lane, ..))| {
                let mut strike = base_hits.moments()[key.moment].strike(&key.lane)?.clone();
                if lane != &key.lane {
                    strike.row_id = None;
                }
                Some(strike)
            });
            let placed = default_mode::put_back_recorded(h, &items, default_mode, strikes);
            new.extend(items.iter().zip(placed).filter_map(|((moment, ..), lane)| Some(HitKey { moment: moment.0, lane: lane? })));
            Ok::<_, Infallible>(())
        });
        if rows != 0 {
            let mut seen = HashSet::new();
            for k in &new {
                if seen.insert(k.lane.clone()) {
                    self.audition_requests.push(k.lane.clone());
                }
            }
        }
        self.selected.replace(new);
        if default_mode {
            self.prune_selection();
        }
    }
}
