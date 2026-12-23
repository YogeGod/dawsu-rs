//! Kit pieces: drum rows whose sounds (rimshot, medium hit, ghost note) share one Drums lane that
//! unfolds. Rows with the same [`DrumRow::piece`] name are one piece, and the first of them in the
//! map is its main sound: the one a hit drawn on the folded lane gets.

use crate::drums::{DrumFamily, DrumMap, DrumRow, drum_family, is_valid_drum_name};
use std::{borrow::Cow, fmt};

/// Why rows could not be grouped or taken out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PieceError {
    NoRow,
    TooFew,
    NotInPiece,
}

impl fmt::Display for PieceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            PieceError::NoRow => "That drum row does not exist.",
            PieceError::TooFew => "Select at least two drum lanes first.",
            PieceError::NotInPiece => "That drum row is not part of an unfolding lane.",
        })
    }
}

/// The name a kit piece is stored under: trimmed, by the rules of a row name; `None` when unusable.
pub fn clean_piece_name(raw: &str) -> Option<String> {
    let name = raw.trim();
    (is_valid_drum_name(name) && !name.chars().any(char::is_control)).then(|| name.to_owned())
}

/// Whether two piece names are one piece (in any case).
pub fn same_piece(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

impl DrumRow {
    /// The name that says which drum this is: a "Ghost note" of the Snare is a snare, not percussion.
    pub fn drum_name(&self) -> Cow<'_, str> {
        match &self.piece {
            Some(piece) if drum_family(&self.name) == DrumFamily::Other => Cow::Owned(format!("{piece} {}", self.name)),
            _ => Cow::Borrowed(&self.name),
        }
    }

    fn in_piece(&self, piece: &str) -> bool {
        self.piece.as_deref().is_some_and(|p| same_piece(p, piece))
    }
}

impl DrumMap {
    /// The rows of `piece` in map order; the first is the main sound.
    pub fn piece_rows(&self, piece: &str) -> Vec<usize> {
        (0..self.rows.len()).filter(|&i| self.rows[i].in_piece(piece)).collect()
    }

    /// Puts the rows at `indices` in one piece, together where the first of them stands, and
    /// returns its name. Rows that are in a piece bring its other rows along, and its name.
    pub fn group_rows(&mut self, indices: &[usize]) -> Result<String, PieceError> {
        self.group_rows_as(indices, None)
    }

    /// [`Self::group_rows`], where a new piece is called `wanted`.
    pub fn group_rows_as(&mut self, indices: &[usize], wanted: Option<&str>) -> Result<String, PieceError> {
        if indices.iter().any(|&i| i >= self.rows.len()) {
            return Err(PieceError::NoRow);
        }
        let known: Vec<String> = indices.iter().filter_map(|&i| self.rows[i].piece.clone()).collect();
        let picked: Vec<usize> = (0..self.rows.len()).filter(|i| indices.contains(i) || known.iter().any(|p| self.rows[*i].in_piece(p))).collect();
        let [first, _, ..] = picked[..] else { return Err(PieceError::TooFew) };
        let name = known.into_iter().next().unwrap_or_else(|| self.free_piece_name(&picked, wanted));
        for &i in &picked {
            self.rows[i].piece = Some(name.clone());
        }
        self.gather(&picked, first);
        Ok(name)
    }

    /// Takes the row at `index` out of its piece, to just below it. A piece needs two rows, so the
    /// last one left is an ordinary row again.
    pub fn ungroup_row(&mut self, index: usize) -> Result<(), PieceError> {
        let piece = self.rows.get(index).ok_or(PieceError::NoRow)?.piece.clone().ok_or(PieceError::NotInPiece)?;
        let last = *self.piece_rows(&piece).last().ok_or(PieceError::NotInPiece)?;
        let mut row = self.rows.remove(index);
        row.piece = None;
        self.rows.insert(last, row);
        if let [only] = self.piece_rows(&piece)[..] {
            self.rows[only].piece = None;
        }
        Ok(())
    }

    /// Makes the row at `index` its piece's main sound: the first of the piece's rows.
    pub fn make_main_row(&mut self, index: usize) -> Result<(), PieceError> {
        let piece = self.rows.get(index).ok_or(PieceError::NoRow)?.piece.clone().ok_or(PieceError::NotInPiece)?;
        let first = *self.piece_rows(&piece).first().ok_or(PieceError::NotInPiece)?;
        let row = self.rows.remove(index);
        self.rows.insert(first, row);
        Ok(())
    }

    /// Moves the rows at `picked` (ascending) together, the first to `at`.
    fn gather(&mut self, picked: &[usize], at: usize) {
        for (offset, &i) in picked.iter().enumerate() {
            let row = self.rows.remove(i);
            self.rows.insert(at + offset, row);
        }
    }

    /// The words the rows' names start with ("Hats" for "Hats Open 1" and "Hats Tight Tip"), else
    /// the first row's name, with a number when another piece has it.
    fn free_piece_name(&self, rows: &[usize], wanted: Option<&str>) -> String {
        let first: Vec<&str> = self.rows[rows[0]].name.split_whitespace().collect();
        let shared = rows
            .iter()
            .fold(first.len(), |n, &i| first.iter().zip(self.rows[i].name.split_whitespace()).take(n).take_while(|(a, b)| a.eq_ignore_ascii_case(b)).count());
        let words = if shared == 0 { &first[..] } else { &first[..shared] };
        let base = wanted.and_then(clean_piece_name).or_else(|| clean_piece_name(&words.join(" "))).unwrap_or_else(|| "Drum".to_owned());
        // Room for the number inside the 128 characters of a name.
        let short: String = base.chars().take(60).collect();
        std::iter::once(base)
            .chain((2..).map(|n| format!("{} {n}", short.trim_end())))
            .find(|name| !self.rows.iter().any(|r| r.in_piece(name)))
            .expect("numbers never run out")
    }
}
