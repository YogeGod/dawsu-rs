use super::*;
use dawsu_test_support::Scratch;

const ID: &str = "20261211T045700123Z";

#[test]
fn idea_ids_follow_one_allowlist() {
    assert!(is_valid_idea_id(ID));
    for bad in ["", "20261211T045700123", "20261211t045700123Z", "2026121xT045700123Z", r"..\..\Windows", "../20261211T045700123Z", "20261211T045700123Z/"] {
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
