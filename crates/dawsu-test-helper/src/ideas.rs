//! Idea folders (`ideas\<idea_id>\`, plan 3.7 and 3.8). Ids come in messages and on the CLI;
//! they are checked against one allowlist and then resolved under the helper's own `ideas\`
//! folder with a containment check, so no message can point at another file.

pub mod store;

use dawsu_foundation::safe_write;
use std::fmt;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// The file whose creation claims an idea's queue request (plan 3.8).
pub const QUEUE_CLAIM_FILE: &str = "queue.claim";

/// An idea id: a UTC time stamp with milliseconds, `20261211T045700123Z`.
pub fn is_valid_idea_id(value: &str) -> bool {
    let b = value.as_bytes();
    b.len() == 19 && b[8] == b'T' && b[18] == b'Z' && b[..8].iter().chain(&b[9..18]).all(u8::is_ascii_digit)
}

/// Why an idea folder could not be used.
#[derive(Debug)]
pub enum IdeaError {
    /// The id is not in the allowed form (for example a path).
    BadId(String),
    /// No such idea folder (it is never created here).
    Missing(PathBuf),
    /// The folder resolves outside `ideas\` (a link).
    Outside(PathBuf),
    Io(String),
    /// An idea needs some text (S6).
    Empty,
    /// The status `from` does not take `event` (for example a second queue request, S6).
    Refused {
        from: &'static str,
        event: &'static str,
    },
    /// A picture could not be read (S6 thumbnails).
    Image(String),
}

impl fmt::Display for IdeaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IdeaError::BadId(id) => write!(f, "not an idea id: {id:?}"),
            IdeaError::Missing(p) => write!(f, "no idea folder {}", dawsu_foundation::display_path(p)),
            IdeaError::Outside(p) => write!(f, "{} is outside the ideas folder", dawsu_foundation::display_path(p)),
            IdeaError::Io(e) => f.write_str(e),
            IdeaError::Empty => f.write_str("write the idea first"),
            IdeaError::Refused { from, event } => write!(f, "an idea that is \"{from}\" takes no {event}"),
            IdeaError::Image(e) => write!(f, "the picture could not be read: {e}"),
        }
    }
}

impl std::error::Error for IdeaError {}

/// The existing folder of `idea_id` under `ideas_root`, canonical and inside `ideas_root`.
pub fn resolve_idea_dir(ideas_root: &Path, idea_id: &str) -> Result<PathBuf, IdeaError> {
    if !is_valid_idea_id(idea_id) {
        return Err(IdeaError::BadId(idea_id.chars().take(80).collect()));
    }
    let candidate = ideas_root.join(idea_id);
    let root = ideas_root.canonicalize().map_err(|e| IdeaError::Io(format!("ideas folder: {e}")))?;
    let dir = match candidate.canonicalize() {
        Ok(dir) => dir,
        Err(e) if e.kind() == ErrorKind::NotFound => return Err(IdeaError::Missing(candidate)),
        Err(e) => return Err(IdeaError::Io(e.to_string())),
    };
    if !dir.starts_with(&root) || dir.parent() != Some(root.as_path()) || !dir.is_dir() {
        return Err(IdeaError::Outside(dir));
    }
    Ok(dir)
}

/// The result of [`queue_claim`].
#[derive(Debug, PartialEq, Eq)]
pub enum QueueClaim {
    /// This call created the claim file: act on the queue request.
    Claimed(PathBuf),
    /// The request was claimed before: do nothing.
    AlreadyClaimed,
}

/// Claims an idea's queue request by creating `queue.claim` (never replaced), so a repeated
/// `queue_request` never runs `ravenseat add` twice.
pub fn queue_claim(ideas_root: &Path, idea_id: &str, now_ms: u64) -> Result<QueueClaim, IdeaError> {
    let dir = resolve_idea_dir(ideas_root, idea_id)?;
    let claim = dir.join(QUEUE_CLAIM_FILE);
    match safe_write::create(&claim, format!("claimed {now_ms}\n").as_bytes()) {
        Ok(()) => Ok(QueueClaim::Claimed(claim)),
        Err(dawsu_foundation::Error::Io { source, .. }) if source.kind() == ErrorKind::AlreadyExists => Ok(QueueClaim::AlreadyClaimed),
        Err(e) => Err(IdeaError::Io(e.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    const ID: &str = "20261211T045700123Z";

    #[test]
    fn idea_ids_follow_one_allowlist() {
        assert!(is_valid_idea_id(ID));
        for bad in ["", "20261211T045700123", "20261211t045700123Z", "2026121xT045700123Z", r"..\..\Windows", "../20261211T045700123Z", "20261211T045700123Z/"]
        {
            assert!(!is_valid_idea_id(bad), "{bad:?}");
        }
    }

    #[test]
    fn resolve_rejects_paths_and_missing_folders_and_creates_nothing() {
        let scratch = Scratch::new("helper-ideas");
        let ideas = scratch.path("ideas");
        std::fs::create_dir_all(&ideas).unwrap();
        assert!(matches!(resolve_idea_dir(&ideas, r"..\..\Windows"), Err(IdeaError::BadId(_))));
        assert!(matches!(resolve_idea_dir(&ideas, "../outside"), Err(IdeaError::BadId(_))));
        assert!(matches!(resolve_idea_dir(&ideas, ID), Err(IdeaError::Missing(_))));
        assert!(!ideas.join(ID).exists(), "a missing idea folder is never created");
        std::fs::create_dir(ideas.join(ID)).unwrap();
        let dir = resolve_idea_dir(&ideas, ID).unwrap();
        assert!(dir.ends_with(ID));
    }

    #[test]
    fn queue_claim_twice_fails_the_second_time() {
        let scratch = Scratch::new("helper-queue-claim");
        let ideas = scratch.path("ideas");
        std::fs::create_dir_all(ideas.join(ID)).unwrap();
        assert!(matches!(queue_claim(&ideas, ID, 1).unwrap(), QueueClaim::Claimed(p) if p.ends_with(QUEUE_CLAIM_FILE)));
        assert_eq!(queue_claim(&ideas, ID, 2).unwrap(), QueueClaim::AlreadyClaimed);
        assert_eq!(std::fs::read_to_string(ideas.join(ID).join(QUEUE_CLAIM_FILE)).unwrap(), "claimed 1\n");
        assert!(matches!(queue_claim(&ideas, "../x", 3), Err(IdeaError::BadId(_))));
        assert!(matches!(queue_claim(&ideas, "20261211T045700124Z", 3), Err(IdeaError::Missing(_))));
    }
}
