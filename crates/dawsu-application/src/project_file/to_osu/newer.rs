//! Which hitsounds of a difficulty changed in osu! since the last Export into it.

use super::{Cancel, Request};
use crate::project_file::links::{self, ExportedDifficulty};
use dawsu_foundation::digest::sha256_hex;
use dawsu_hitsounding::copy::own_changes::{OwnChanges, Since};
use dawsu_osu_format::OsuFile;

/// One difficulty, in the project and in osu!.
pub(super) struct Both<'a> {
    /// The bytes of the project's.
    pub(super) ours: &'a [u8],
    pub(super) theirs: &'a OsuFile,
    /// What the last Export into this folder wrote.
    pub(super) last: Option<&'a ExportedDifficulty>,
    /// The SHA-256 it had when the project was made.
    pub(super) imported: Option<&'a String>,
}

/// The hits of osu!'s difficulty that are the mapper's own there. `None` when dawsu! cannot tell.
/// `names` are the files of both folders.
pub(super) fn changes(request: &Request<'_>, both: &Both<'_>, names: &[String], cancel: Cancel<'_>) -> Option<OwnChanges> {
    let known = |sha256: &str| links::known(request.roots.data, &request.origin.project_id, sha256);
    let is = sha256_hex(&both.theirs.to_bytes());
    // dawsu! wrote this file. A damaged version cannot say whose hits it has.
    if let Some((_, own)) = known(&is).ok()? {
        return Some(own);
    }
    if both.last.is_some_and(|last| last.sha256 == is) || both.imported == Some(&is) {
        // The last Export was one of an older dawsu!, which kept no hits.
        return Some(OwnChanges::default());
    }
    let before = both.last.map(|last| &last.sha256).or(both.imported)?;
    let (version, carried) = match known(before) {
        Ok(Some(version)) => version,
        _ if sha256_hex(both.ours) == *before => (OsuFile::read(both.ours.to_vec()).file, OwnChanges::default()),
        _ => return None,
    };
    match OwnChanges::since(&version, &carried, both.theirs, names, cancel) {
        Since::Changes(own) => Some(own),
        Since::OtherObjects | Since::NotRead => None,
    }
}
