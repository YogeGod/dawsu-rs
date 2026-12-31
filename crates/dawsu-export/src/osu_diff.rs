//! Bounded, section-scoped `.osu` line diffing for export review.

use std::collections::HashMap;

/// Maximum number of individual changed lines returned per `.osu` file diff so huge diffs stay fast.
pub const DEFAULT_DIFF_MAX_LINES: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OsuDiffKind {
    Added,
    Removed,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OsuDiffLine {
    /// Active `.osu` section header (e.g. `[TimingPoints]`, `[HitObjects]`), if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    /// 1-based line number (in the existing file for `Removed`, in the proposed file for `Added`).
    pub line: usize,
    pub kind: OsuDiffKind,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OsuDiffSectionCount {
    pub section: String,
    pub added: usize,
    pub removed: usize,
    pub truncated: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OsuDiffSummary {
    pub byte_identical: bool,
    pub added: usize,
    pub removed: usize,
    pub truncated: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<OsuDiffSectionCount>,
    pub entries: Vec<OsuDiffLine>,
}

impl OsuDiffSummary {
    pub fn is_empty(&self) -> bool {
        self.added == 0 && self.removed == 0
    }
}

fn split_osu_lines(bytes: &[u8]) -> Vec<String> {
    if bytes.is_empty() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(bytes);
    text.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line).to_owned()).collect()
}

fn section_header_name(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    if trimmed.len() > 2 && trimmed.starts_with('[') && trimmed.ends_with(']') { Some(trimmed) } else { None }
}

struct SectionBlock<'a> {
    header: Option<&'a str>,
    start_idx: usize,
    lines: &'a [String],
}

fn split_section_blocks(lines: &[String]) -> Vec<SectionBlock<'_>> {
    if lines.is_empty() {
        return Vec::new();
    }
    let mut blocks = Vec::new();
    let mut start = 0usize;
    let mut current_header = section_header_name(&lines[0]);
    for (idx, line) in lines.iter().enumerate().skip(1) {
        if let Some(header) = section_header_name(line) {
            blocks.push(SectionBlock { header: current_header, start_idx: start, lines: &lines[start..idx] });
            start = idx;
            current_header = Some(header);
        }
    }
    blocks.push(SectionBlock { header: current_header, start_idx: start, lines: &lines[start..] });
    blocks
}

#[derive(Clone, Copy)]
enum RawEdit {
    Removed(usize),
    Added(usize),
}

enum BlockOp {
    OldOnly(usize),
    NewOnly(usize),
    Both(usize, usize),
}

fn align_section_blocks(old_blocks: &[SectionBlock<'_>], new_blocks: &[SectionBlock<'_>]) -> Vec<BlockOp> {
    let n = old_blocks.len();
    let m = new_blocks.len();
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if old_blocks[i].header == new_blocks[j].header { dp[i + 1][j + 1] + 1 } else { dp[i + 1][j].max(dp[i][j + 1]) };
        }
    }
    let mut ops = Vec::with_capacity(n + m);
    let (mut i, mut j) = (0usize, 0usize);
    while i < n && j < m {
        if old_blocks[i].header == new_blocks[j].header {
            ops.push(BlockOp::Both(i, j));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            ops.push(BlockOp::OldOnly(i));
            i += 1;
        } else {
            ops.push(BlockOp::NewOnly(j));
            j += 1;
        }
    }
    while i < n {
        ops.push(BlockOp::OldOnly(i));
        i += 1;
    }
    while j < m {
        ops.push(BlockOp::NewOnly(j));
        j += 1;
    }
    ops
}

/// Bounded Myers O((N+M)D) shortest edit script. Returns `None` if edit distance exceeds `max_d`.
fn myers_diff(a: &[String], b: &[String], max_d: usize) -> Option<Vec<RawEdit>> {
    let n = a.len();
    let m = b.len();
    let max = (n + m).min(max_d);
    let offset = max as isize;
    let mut v = vec![0u32; 2 * max + 1];
    let mut trace: Vec<Vec<u32>> = Vec::new();
    let mut found_d = None;

    for d in 0..=max {
        let d_i = d as isize;
        for k in (-d_i..=d_i).step_by(2) {
            let idx = (k + offset) as usize;
            let mut x = if d == 0 {
                0usize
            } else if k == -d_i || (k != d_i && v[idx - 1] < v[idx + 1]) {
                v[idx + 1] as usize
            } else {
                v[idx - 1] as usize + 1
            };
            let mut y = (x as isize - k) as usize;
            while x < n && y < m && a[x] == b[y] {
                x += 1;
                y += 1;
            }
            v[idx] = x as u32;
            if x >= n && y >= m {
                trace.push(v.clone());
                found_d = Some(d);
                break;
            }
        }
        if found_d.is_some() {
            break;
        }
        trace.push(v.clone());
    }

    let found_d = found_d?;
    let mut edits = Vec::new();
    let mut x = n;
    let mut y = m;

    for d in (1..=found_d).rev() {
        let prev_v = &trace[d - 1];
        let k = x as isize - y as isize;
        let d_i = d as isize;
        let prev_k = if k == -d_i || (k != d_i && prev_v[(k - 1 + offset) as usize] < prev_v[(k + 1 + offset) as usize]) { k + 1 } else { k - 1 };
        let prev_x = prev_v[(prev_k + offset) as usize] as usize;
        let prev_y = (prev_x as isize - prev_k) as usize;

        while x > prev_x && y > prev_y {
            x -= 1;
            y -= 1;
        }
        if x == prev_x {
            edits.push(RawEdit::Added(prev_y));
        } else {
            edits.push(RawEdit::Removed(prev_x));
        }
        x = prev_x;
        y = prev_y;
    }

    edits.reverse();
    Some(edits)
}

/// Linear-time fallback when a gap still exceeds `MAX_MYERS_D` edits.
fn fallback_diff(a: &[String], b: &[String]) -> Vec<RawEdit> {
    let mut edits = Vec::new();
    let shared = a.len().min(b.len());
    for i in 0..shared {
        if a[i] != b[i] {
            edits.push(RawEdit::Removed(i));
            edits.push(RawEdit::Added(i));
        }
    }
    for i in shared..a.len() {
        edits.push(RawEdit::Removed(i));
    }
    for j in shared..b.len() {
        edits.push(RawEdit::Added(j));
    }
    edits
}

/// Extracts `x,y,time,type` identity prefix of a `.osu` hit-object line (`x,y,time,type,...`).
fn hitobject_identity_prefix(line: &str) -> &str {
    let mut commas = 0usize;
    for (idx, b) in line.bytes().enumerate() {
        if b == b',' {
            commas += 1;
            if commas == 4 && idx > 0 {
                return &line[..idx];
            }
        }
    }
    line
}

/// Longest Increasing Subsequence over unique `(a_idx, b_idx)` pairs sharing `key(line)`.
fn patience_anchors<'a, F>(a: &'a [String], b: &'a [String], key: F) -> Vec<(usize, usize)>
where
    F: Fn(&'a str) -> &'a str,
{
    let mut counts_a: HashMap<&'a str, (usize, usize)> = HashMap::with_capacity(a.len());
    for (i, line) in a.iter().enumerate() {
        let entry = counts_a.entry(key(line.as_str())).or_insert((0, i));
        entry.0 += 1;
    }
    let mut counts_b: HashMap<&'a str, (usize, usize)> = HashMap::with_capacity(b.len());
    for (j, line) in b.iter().enumerate() {
        let entry = counts_b.entry(key(line.as_str())).or_insert((0, j));
        entry.0 += 1;
    }
    let mut candidates: Vec<(usize, usize)> = Vec::new();
    for (i, line) in a.iter().enumerate() {
        let k = key(line.as_str());
        if let (Some(&(1, _)), Some(&(1, j))) = (counts_a.get(k), counts_b.get(k)) {
            candidates.push((i, j));
        }
    }
    if candidates.is_empty() {
        return Vec::new();
    }
    // Patience LIS on `j` (since candidates are already sorted by `i`).
    let mut tails: Vec<usize> = Vec::with_capacity(candidates.len());
    let mut tail_indices: Vec<usize> = Vec::with_capacity(candidates.len());
    let mut prev: Vec<Option<usize>> = vec![None; candidates.len()];
    for (idx, &(_, j)) in candidates.iter().enumerate() {
        let pos = tails.partition_point(|&tj| tj < j);
        if pos == tails.len() {
            tails.push(j);
            tail_indices.push(idx);
        } else {
            tails[pos] = j;
            tail_indices[pos] = idx;
        }
        if pos > 0 {
            prev[idx] = Some(tail_indices[pos - 1]);
        }
    }
    let mut lis = Vec::with_capacity(tail_indices.len());
    let mut cur = tail_indices.last().copied();
    while let Some(idx) = cur {
        lis.push(candidates[idx]);
        cur = prev[idx];
    }
    lis.reverse();
    lis
}

fn push_myers_or_fallback(a: &[String], b: &[String], offset_a: usize, offset_b: usize, out: &mut Vec<RawEdit>) {
    const MAX_MYERS_D: usize = 512;
    let edits = myers_diff(a, b, MAX_MYERS_D).unwrap_or_else(|| fallback_diff(a, b));
    for edit in edits {
        match edit {
            RawEdit::Removed(i) => out.push(RawEdit::Removed(offset_a + i)),
            RawEdit::Added(j) => out.push(RawEdit::Added(offset_b + j)),
        }
    }
}

/// Skips equal lines at both ends, splits the rest at lines whose key occurs once on each side,
/// and diffs the gaps between them the same way. Deeper than `MAX_ANCHOR_DEPTH` a gap is compared directly.
fn diff_with_patience<'a, F>(a: &'a [String], b: &'a [String], offset_a: usize, offset_b: usize, depth: u8, key: F, out: &mut Vec<RawEdit>)
where
    F: Copy + Fn(&'a str) -> &'a str,
{
    let mut p = 0usize;
    let min_len = a.len().min(b.len());
    while p < min_len && a[p] == b[p] {
        p += 1;
    }
    let mut s = 0usize;
    while s < (a.len() - p) && s < (b.len() - p) && a[a.len() - 1 - s] == b[b.len() - 1 - s] {
        s += 1;
    }
    let ra = &a[p..a.len() - s];
    let rb = &b[p..b.len() - s];
    let oa = offset_a + p;
    let ob = offset_b + p;
    if ra.is_empty() {
        out.extend((0..rb.len()).map(|j| RawEdit::Added(ob + j)));
        return;
    }
    if rb.is_empty() {
        out.extend((0..ra.len()).map(|i| RawEdit::Removed(oa + i)));
        return;
    }
    const MAX_ANCHOR_DEPTH: u8 = 2;
    let anchors = if depth <= MAX_ANCHOR_DEPTH { patience_anchors(ra, rb, key) } else { Vec::new() };
    if anchors.is_empty() {
        push_myers_or_fallback(ra, rb, oa, ob, out);
        return;
    }
    let (mut prev_a, mut prev_b) = (0usize, 0usize);
    for (ai, bj) in anchors {
        diff_with_patience(&ra[prev_a..ai], &rb[prev_b..bj], oa + prev_a, ob + prev_b, depth + 1, key, out);
        if ra[ai] != rb[bj] {
            out.push(RawEdit::Removed(oa + ai));
            out.push(RawEdit::Added(ob + bj));
        }
        prev_a = ai + 1;
        prev_b = bj + 1;
    }
    diff_with_patience(&ra[prev_a..], &rb[prev_b..], oa + prev_a, ob + prev_b, depth + 1, key, out);
}

struct SectionBucket {
    label: String,
    section: Option<String>,
    edits: Vec<RawEdit>,
}

/// Computes a bounded, section-scoped changed-lines diff between existing and proposed `.osu` bytes.
pub fn compute_osu_line_diff(old_bytes: &[u8], new_bytes: &[u8], max_entries: usize) -> OsuDiffSummary {
    if old_bytes == new_bytes {
        return OsuDiffSummary { byte_identical: true, ..Default::default() };
    }
    let old_lines = split_osu_lines(old_bytes);
    let new_lines = split_osu_lines(new_bytes);
    if old_lines == new_lines {
        return OsuDiffSummary::default();
    }

    let old_blocks = split_section_blocks(&old_lines);
    let new_blocks = split_section_blocks(&new_lines);
    let ops = align_section_blocks(&old_blocks, &new_blocks);

    let mut buckets: Vec<SectionBucket> = Vec::new();
    for op in ops {
        let (section, edits) = match op {
            BlockOp::OldOnly(bi) => {
                let block = &old_blocks[bi];
                let edits = (0..block.lines.len()).map(|rel| RawEdit::Removed(block.start_idx + rel)).collect();
                (block.header.map(str::to_owned), edits)
            }
            BlockOp::NewOnly(bj) => {
                let block = &new_blocks[bj];
                let edits = (0..block.lines.len()).map(|rel| RawEdit::Added(block.start_idx + rel)).collect();
                (block.header.map(str::to_owned), edits)
            }
            BlockOp::Both(bi, bj) => {
                let ob = &old_blocks[bi];
                let nb = &new_blocks[bj];
                if ob.lines == nb.lines {
                    continue;
                }
                let mut edits = Vec::new();
                if ob.header == Some("[HitObjects]") {
                    if ob.lines.len() == nb.lines.len()
                        && ob.lines.iter().zip(nb.lines).all(|(a, b)| a == b || hitobject_identity_prefix(a) == hitobject_identity_prefix(b))
                    {
                        for (rel, (a_line, b_line)) in ob.lines.iter().zip(nb.lines).enumerate() {
                            if a_line != b_line {
                                edits.push(RawEdit::Removed(ob.start_idx + rel));
                                edits.push(RawEdit::Added(nb.start_idx + rel));
                            }
                        }
                    } else {
                        diff_with_patience(ob.lines, nb.lines, ob.start_idx, nb.start_idx, 0, hitobject_identity_prefix, &mut edits);
                    }
                } else {
                    diff_with_patience(ob.lines, nb.lines, ob.start_idx, nb.start_idx, 0, |line| line, &mut edits);
                }
                (nb.header.map(str::to_owned), edits)
            }
        };
        if edits.is_empty() {
            continue;
        }
        let label = section.clone().unwrap_or_else(|| "Header".to_owned());
        if let Some(existing) = buckets.iter_mut().find(|bucket| bucket.section == section) {
            existing.edits.extend(edits);
        } else {
            buckets.push(SectionBucket { label, section, edits });
        }
    }

    let mut summary = OsuDiffSummary::default();
    let mut sections = Vec::with_capacity(buckets.len());
    for bucket in &buckets {
        let mut added = 0usize;
        let mut removed = 0usize;
        for edit in &bucket.edits {
            match edit {
                RawEdit::Added(_) => added += 1,
                RawEdit::Removed(_) => removed += 1,
            }
        }
        summary.added += added;
        summary.removed += removed;
        sections.push(OsuDiffSectionCount { section: bucket.label.clone(), added, removed, truncated: 0 });
    }
    summary.sections = sections;

    let total_edits = summary.added + summary.removed;
    if max_entries == 0 {
        for section in &mut summary.sections {
            section.truncated = section.added + section.removed;
        }
        summary.truncated = total_edits;
        return summary;
    }

    let quotas: Vec<usize> = if total_edits <= max_entries || max_entries < 16 {
        let mut rem = max_entries;
        buckets
            .iter()
            .map(|bucket| {
                let take = bucket.edits.len().min(rem);
                rem -= take;
                take
            })
            .collect()
    } else {
        // Fair water-filling budget across changed sections so huge `[TimingPoints]` / `[HitObjects]`
        // blocks never crowd out edits in other sections.
        let mut quotas = vec![0usize; buckets.len()];
        let mut remaining = max_entries;
        loop {
            let needy = quotas.iter().enumerate().filter(|&(idx, &q)| q < buckets[idx].edits.len()).count();
            if needy == 0 || remaining == 0 {
                break;
            }
            let share = (remaining / needy).max(1);
            let mut distributed = 0usize;
            for idx in 0..buckets.len() {
                if remaining == 0 {
                    break;
                }
                let cap = buckets[idx].edits.len() - quotas[idx];
                if cap > 0 {
                    let give = cap.min(share).min(remaining);
                    quotas[idx] += give;
                    remaining -= give;
                    distributed += give;
                }
            }
            if distributed == 0 {
                break;
            }
        }
        quotas
    };

    for (idx, &quota) in quotas.iter().enumerate() {
        summary.sections[idx].truncated = buckets[idx].edits.len().saturating_sub(quota);
    }

    for (bucket, &quota) in buckets.iter().zip(&quotas) {
        for &edit in bucket.edits.iter().take(quota) {
            match edit {
                RawEdit::Removed(idx) => summary.entries.push(OsuDiffLine {
                    section: bucket.section.clone(),
                    line: idx + 1,
                    kind: OsuDiffKind::Removed,
                    text: old_lines[idx].clone(),
                }),
                RawEdit::Added(idx) => {
                    summary.entries.push(OsuDiffLine { section: bucket.section.clone(), line: idx + 1, kind: OsuDiffKind::Added, text: new_lines[idx].clone() })
                }
            }
        }
    }
    summary.truncated = total_edits.saturating_sub(summary.entries.len());
    summary
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-export/unit/osu_diff.rs"]
mod tests;
