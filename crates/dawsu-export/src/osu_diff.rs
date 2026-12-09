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
    const MAX_MYERS_D: usize = 512;
    let edits = myers_diff(ra, rb, MAX_MYERS_D).unwrap_or_else(|| fallback_diff(ra, rb));
    for edit in edits {
        match edit {
            RawEdit::Removed(i) => out.push(RawEdit::Removed(oa + i)),
            RawEdit::Added(j) => out.push(RawEdit::Added(ob + j)),
        }
    }
}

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
    let anchors = patience_anchors(ra, rb, key);
    if anchors.is_empty() {
        push_myers_or_fallback(ra, rb, oa, ob, out);
        return;
    }
    let (mut prev_a, mut prev_b) = (0usize, 0usize);
    for (ai, bj) in anchors {
        let gap_a = &ra[prev_a..ai];
        let gap_b = &rb[prev_b..bj];
        if !gap_a.is_empty() || !gap_b.is_empty() {
            if depth < 2 && !gap_a.is_empty() && !gap_b.is_empty() {
                diff_with_patience(gap_a, gap_b, oa + prev_a, ob + prev_b, depth + 1, key, out);
            } else {
                push_myers_or_fallback(gap_a, gap_b, oa + prev_a, ob + prev_b, out);
            }
        }
        if ra[ai] != rb[bj] {
            out.push(RawEdit::Removed(oa + ai));
            out.push(RawEdit::Added(ob + bj));
        }
        prev_a = ai + 1;
        prev_b = bj + 1;
    }
    let tail_a = &ra[prev_a..];
    let tail_b = &rb[prev_b..];
    if !tail_a.is_empty() || !tail_b.is_empty() {
        if depth < 2 && !tail_a.is_empty() && !tail_b.is_empty() {
            diff_with_patience(tail_a, tail_b, oa + prev_a, ob + prev_b, depth + 1, key, out);
        } else {
            push_myers_or_fallback(tail_a, tail_b, oa + prev_a, ob + prev_b, out);
        }
    }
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
mod tests {
    use super::*;

    #[test]
    fn osu_line_diff_identical_files_is_empty() {
        let content = b"[TimingPoints]\r\n1000,500,4,1,0,100,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n";
        let diff = compute_osu_line_diff(content, content, DEFAULT_DIFF_MAX_LINES);
        assert!(diff.is_empty());
        assert!(diff.byte_identical);
        assert_eq!(diff.added, 0);
        assert_eq!(diff.removed, 0);
        assert_eq!(diff.truncated, 0);
        assert!(diff.sections.is_empty());
        assert!(diff.entries.is_empty());
    }

    #[test]
    fn osu_line_diff_reports_inserted_greenline_and_edited_hitobject_with_line_numbers() {
        let old =
            concat!("[TimingPoints]\n", "1000,500,4,1,0,100,1,0\n", "\n", "[HitObjects]\n", "256,192,1000,1,0,0:0:0:0:\n", "256,192,2000,1,0,0:0:0:0:\n",);
        let new = concat!(
            "[TimingPoints]\n",
            "1000,500,4,1,0,100,1,0\n",
            "1500,-100,4,2,1,80,0,0\n",
            "\n",
            "[HitObjects]\n",
            "256,192,1000,1,4,0:0:0:80:\n",
            "256,192,2000,1,0,0:0:0:0:\n",
        );
        let diff = compute_osu_line_diff(old.as_bytes(), new.as_bytes(), DEFAULT_DIFF_MAX_LINES);
        assert_eq!(diff.added, 2);
        assert_eq!(diff.removed, 1);
        assert_eq!(diff.truncated, 0);
        assert_eq!(
            diff.entries,
            vec![
                OsuDiffLine { section: Some("[TimingPoints]".into()), line: 3, kind: OsuDiffKind::Added, text: "1500,-100,4,2,1,80,0,0".into() },
                OsuDiffLine { section: Some("[HitObjects]".into()), line: 5, kind: OsuDiffKind::Removed, text: "256,192,1000,1,0,0:0:0:0:".into() },
                OsuDiffLine { section: Some("[HitObjects]".into()), line: 6, kind: OsuDiffKind::Added, text: "256,192,1000,1,4,0:0:0:80:".into() },
            ]
        );
    }

    #[test]
    fn osu_line_diff_truncates_cleanly_at_cap() {
        let mut old = String::from("[HitObjects]\n");
        let mut new = String::from("[HitObjects]\n");
        for i in 0..10 {
            old.push_str(&format!("256,192,{},1,0,0:0:0:0:\n", i * 100));
            new.push_str(&format!("256,192,{},1,8,0:0:0:70:\n", i * 100));
        }
        let diff = compute_osu_line_diff(old.as_bytes(), new.as_bytes(), 5);
        assert_eq!(diff.added, 10);
        assert_eq!(diff.removed, 10);
        assert_eq!(diff.entries.len(), 5);
        assert_eq!(diff.truncated, 15);
    }

    #[test]
    fn osu_line_diff_handles_brand_new_file() {
        let new = "[Metadata]\nVersion:Hitsounds\n[HitObjects]\n256,192,1000,1,2,0:0:0:0:";
        let diff = compute_osu_line_diff(&[], new.as_bytes(), 2);
        assert!(!diff.byte_identical);
        assert_eq!(diff.added, 4);
        assert_eq!(diff.removed, 0);
        assert_eq!(diff.entries.len(), 2);
        assert_eq!(diff.truncated, 2);
        assert_eq!(diff.entries[0].line, 1);
        assert_eq!(diff.entries[0].kind, OsuDiffKind::Added);
        assert_eq!(diff.entries[1].section.as_deref(), Some("[Metadata]"));
    }

    #[test]
    fn osu_line_diff_marathon_500_objects_with_inserted_greenlines_has_no_line_shift() {
        let mut old = String::from("[TimingPoints]\n0,500,4,1,0,100,1,0\n");
        let mut new = String::from("[TimingPoints]\n0,500,4,1,0,100,1,0\n");
        for i in 0..20 {
            new.push_str(&format!("{},-100,4,2,1,{},0,0\n", i * 500 + 250, 70 + (i % 20)));
        }
        old.push_str("\n[HitObjects]\n");
        new.push_str("\n[HitObjects]\n");
        for i in 0..500 {
            let t = i * 250 + 1000;
            old.push_str(&format!("256,192,{t},1,0,0:0:0:0:\n"));
            if i % 2 == 0 {
                new.push_str(&format!("256,192,{t},1,8,0:0:0:80:\n"));
            } else {
                new.push_str(&format!("256,192,{t},1,0,0:0:0:0:\n"));
            }
        }
        let diff = compute_osu_line_diff(old.as_bytes(), new.as_bytes(), DEFAULT_DIFF_MAX_LINES);
        assert!(!diff.byte_identical);
        assert_eq!(diff.added, 20 + 250);
        assert_eq!(diff.removed, 250);
        assert_eq!(diff.entries.len(), DEFAULT_DIFF_MAX_LINES);
        assert_eq!(diff.truncated, (20 + 500) - DEFAULT_DIFF_MAX_LINES);
        // Every TimingPoints line stays scoped to [TimingPoints] and every HitObjects line to [HitObjects].
        let tp_entries: Vec<_> = diff.entries.iter().filter(|e| e.section.as_deref() == Some("[TimingPoints]")).collect();
        let ho_entries: Vec<_> = diff.entries.iter().filter(|e| e.section.as_deref() == Some("[HitObjects]")).collect();
        assert_eq!(tp_entries.len(), 20);
        assert_eq!(ho_entries.len(), DEFAULT_DIFF_MAX_LINES - 20);
        assert!(tp_entries.iter().all(|e| e.text.contains("-100")));
        assert!(ho_entries.iter().all(|e| e.text.starts_with("256,192,")));
    }

    #[test]
    fn osu_line_diff_orders_sections_and_allocates_fair_budget() {
        let mut old = String::from("[TimingPoints]\n0,500,4,1,0,100,1,0\n");
        let mut new = String::from("[TimingPoints]\n0,500,4,1,0,100,1,0\n");
        for i in 1..=250 {
            new.push_str(&format!("{},-100,4,2,1,80,0,0\n", i * 100));
        }
        old.push_str("\n[HitObjects]\n");
        new.push_str("\n[HitObjects]\n");
        for i in 0..50 {
            let t = i * 300 + 50000;
            old.push_str(&format!("128,128,{t},1,0,0:0:0:0:\n"));
            new.push_str(&format!("128,128,{t},1,4,0:0:0:90:\n"));
        }
        let diff = compute_osu_line_diff(old.as_bytes(), new.as_bytes(), DEFAULT_DIFF_MAX_LINES);
        assert_eq!(
            diff.sections,
            vec![
                OsuDiffSectionCount { section: "[TimingPoints]".into(), added: 250, removed: 0, truncated: 150 },
                OsuDiffSectionCount { section: "[HitObjects]".into(), added: 50, removed: 50, truncated: 0 },
            ]
        );
        let tp_shown = diff.entries.iter().filter(|e| e.section.as_deref() == Some("[TimingPoints]")).count();
        let ho_shown = diff.entries.iter().filter(|e| e.section.as_deref() == Some("[HitObjects]")).count();
        assert_eq!(ho_shown, 100);
        assert_eq!(tp_shown, 100);
        assert_eq!(diff.entries.len(), 200);
        assert_eq!(diff.truncated, 150);
    }

    #[test]
    fn osu_line_diff_handles_300_stacked_duplicate_prefix_hit_objects() {
        let mut old = String::from("[HitObjects]\n");
        let mut new = String::from("[HitObjects]\n");
        // All 300 circles share identical (x, y, time, type) prefix; >256 edits would overflow Myers without the O(N) path.
        for _ in 0..300 {
            old.push_str("256,192,1000,1,0,0:0:0:0:\n");
            new.push_str("256,192,1000,1,8,0:0:0:80:\n");
        }
        let diff = compute_osu_line_diff(old.as_bytes(), new.as_bytes(), DEFAULT_DIFF_MAX_LINES);
        assert_eq!(diff.added, 300);
        assert_eq!(diff.removed, 300);
        assert_eq!(diff.entries.len(), DEFAULT_DIFF_MAX_LINES);
        assert_eq!(diff.truncated, 400);
        assert_eq!(diff.sections, vec![OsuDiffSectionCount { section: "[HitObjects]".into(), added: 300, removed: 300, truncated: 400 }]);
    }

    #[test]
    fn osu_line_diff_crlf_vs_lf_only_sets_byte_identical_false_with_empty_entries() {
        let old = b"osu file format v14\r\n[General]\r\nMode:0\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n";
        let new = b"osu file format v14\n[General]\nMode:0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
        let diff = compute_osu_line_diff(old, new, DEFAULT_DIFF_MAX_LINES);
        assert!(!diff.byte_identical);
        assert!(diff.is_empty());
        assert_eq!(diff.added, 0);
        assert_eq!(diff.removed, 0);
        assert!(diff.sections.is_empty());
        assert!(diff.entries.is_empty());
    }
}
