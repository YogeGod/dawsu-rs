use super::*;

#[test]
fn a_sound_drops_the_pieces_name_only_when_something_is_left() {
    for (name, want) in [("Hats Tight Tip", "Tight Tip"), ("HATS Open", "Open"), ("Hats", "Hats"), ("Hatstand", "Hatstand"), ("Hät", "Hät"), ("Ghost", "Ghost")]
    {
        assert_eq!(name_in_piece(name, "Hats"), want);
    }
}
