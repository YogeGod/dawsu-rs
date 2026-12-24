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
    /// The SHA-256 it had when the project was made. `None` when the project went to another folder
    /// since: its own hits there would count as the mapper's.
    pub(super) imported: Option<&'a String>,
}

/// The hits of osu!'s difficulty that are the mapper's own there. `None` when dawsu! cannot tell.
/// `names` are the files of both folders.
pub(super) fn changes(request: &Request<'_>, both: &Both<'_>, names: &[String], cancel: Cancel<'_>) -> Option<OwnChanges> {
    let known = |sha256: &str| links::known(request.roots.data, &request.origin.project_id, sha256);
    let is = sha256_hex(&both.theirs.to_bytes());
    let before = both.last.map(|last| &last.sha256).or(both.imported);
    if before == Some(&is) {
        // dawsu! wrote this file. Without a version, the last Export was one of an older dawsu!, which
        // kept no hits. A damaged one cannot say whose hits it has.
        return known(&is).ok().map(|version| version.map(|(_, own)| own).unwrap_or_default());
    }
    let version = before.and_then(|before| match known(before) {
        Ok(Some(version)) => Some(version),
        _ => (sha256_hex(both.ours) == *before).then(|| (OsuFile::read(both.ours.to_vec()).file, OwnChanges::default())),
    });
    let Some((version, carried)) = version else {
        // It can still be a file of an earlier Export, or the one the project was made from. This comes
        // last: a mapper who takes a hit back in osu! can get such a file, too.
        return match known(&is).ok()? {
            Some((_, own)) => Some(own),
            None => (both.imported == Some(&is)).then(OwnChanges::default),
        };
    };
    match OwnChanges::since_in_one_map(&version, &carried, both.theirs, names, cancel) {
        Since::Changes(own) => Some(own),
        Since::OtherObjects | Since::NotRead => None,
    }
}
