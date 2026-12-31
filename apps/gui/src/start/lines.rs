//! Where every line of the song list sits. Pure: a list of 20,000 songs is a handful of blocks, so
//! finding the rows on screen never walks the songs.

use std::ops::Range;

/// A closed song.
pub(super) const ROW_H: f32 = 44.0;
/// "Recent", "Songs folder" and the group titles.
pub(super) const HEADING_H: f32 = crate::map_scene::layout::HEADING_ABOVE_LIST;
/// The space under the open song.
pub(super) const OPEN_GAP: f32 = 9.0;

/// Which songs a block lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Section {
    Recent,
    /// The Songs folder, as the search found it.
    Found,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Block {
    /// A title over a section.
    Heading(Section),
    /// The title of group `n`.
    Group(usize),
    Songs {
        section: Section,
        count: usize,
    },
    Message(Message),
}

/// What the list says in place of songs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Message {
    /// Nothing to list yet: no recent map and no Songs folder.
    Welcome,
    NoFolder,
    FolderError,
    Reading,
    /// No song passes the search and the filters.
    Nothing,
    RecoveryError,
}

impl Message {
    fn height(self) -> f32 {
        match self {
            Self::Welcome => 260.0,
            Self::NoFolder | Self::FolderError | Self::Nothing => 92.0,
            Self::Reading | Self::RecoveryError => 48.0,
        }
    }
}

/// The blocks from top to bottom, each with its top, and the open song.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Lines {
    blocks: Vec<(f32, Block)>,
    pub(super) height: f32,
    /// The open song: its section, its place there, and how much taller than a row it is now.
    open: Option<(Section, usize, f32)>,
}

impl Lines {
    pub(super) fn new(blocks: impl IntoIterator<Item = Block>, open: Option<(Section, usize, f32)>) -> Self {
        let mut out = Self { open, ..Self::default() };
        for block in blocks {
            let h = match &block {
                Block::Heading(_) | Block::Group(_) => HEADING_H,
                Block::Songs { section, count } => *count as f32 * ROW_H + open.filter(|(s, i, _)| s == section && i < count).map_or(0.0, |(.., extra)| extra),
                Block::Message(message) => message.height(),
            };
            out.blocks.push((out.height, block));
            out.height += h;
        }
        out
    }

    /// The height of the block with its top at `top`.
    pub(super) fn block_height(&self, top: f32) -> f32 {
        self.blocks.iter().map(|(top, _)| *top).find(|next| *next > top).unwrap_or(self.height) - top
    }

    /// The top and the height of song `at` of a section.
    pub(super) fn song(&self, section: Section, at: usize) -> Option<(f32, f32)> {
        let (top, _) = self.blocks.iter().find(|(_, b)| matches!(b, Block::Songs { section: s, count } if *s == section && at < *count))?;
        let extra = |i: usize| self.open.filter(|(s, open, _)| *s == section && *open == i).map_or(0.0, |(.., extra)| extra);
        let above = self.open.filter(|(s, open, _)| *s == section && *open < at).map_or(0.0, |(.., extra)| extra);
        Some((top + at as f32 * ROW_H + above, ROW_H + extra(at)))
    }

    /// The blocks that show between `from` and `to`, each with its top; a block of songs with the
    /// rows of it that show.
    pub(super) fn visible(&self, from: f32, to: f32) -> impl Iterator<Item = (f32, &Block, Range<usize>)> {
        self.blocks.iter().enumerate().filter_map(move |(i, (top, block))| {
            let bottom = self.blocks.get(i + 1).map_or(self.height, |next| next.0);
            if bottom <= from || *top >= to {
                return None;
            }
            let rows = match block {
                Block::Songs { section, count } => self.rows(*section, *count, from - top, to - top),
                _ => 0..0,
            };
            Some((*top, block, rows))
        })
    }

    /// The rows of a block of `count` songs that show between `from` and `to` (from its top).
    fn rows(&self, section: Section, count: usize, from: f32, to: f32) -> Range<usize> {
        let open = self.open.filter(|(s, i, _)| *s == section && *i < count);
        // The row at `y`, past the open song counted without what it is taller.
        let row = |y: f32| {
            let y = match open {
                Some((_, at, extra)) if y > (at + 1) as f32 * ROW_H => (y - extra).max(at as f32 * ROW_H + 1.0),
                _ => y,
            };
            (y / ROW_H).max(0.0)
        };
        (row(from).floor() as usize).min(count)..(row(to).ceil() as usize).min(count)
    }
}

#[cfg(test)]
#[path = "../../../../tests/apps/gui/unit/start/lines.rs"]
mod tests;
