use super::*;

#[test]
fn a_choice_belongs_to_one_difficulty_and_can_be_taken_back() {
    let (easy, hard) = (Path::new("easy.osu"), Path::new("hard.osu"));
    let mut choices = OwnChoices::default();
    choose(&mut choices, easy, Ask::Drop((1000, 0, 0)));
    choose(&mut choices, easy, Ask::Drop((2000, 0, 1)));
    choose(&mut choices, hard, Ask::DropAll(true));
    assert_eq!(Chosen::of(&choices, easy), Chosen { dropped: 2, ..Chosen::default() });
    assert_eq!(Chosen::of(&choices, hard), Chosen { drop_all: true, ..Chosen::default() });
    choose(&mut choices, easy, Ask::KeepDropped);
    choose(&mut choices, hard, Ask::DropAll(false));
    assert_eq!(choices, OwnChoices::default());
    choose(&mut choices, easy, Ask::KeepAll(true));
    choose(&mut choices, easy, Ask::Drop((1000, 0, 0)));
    choose(&mut choices, easy, Ask::KeepAll(false));
    assert_eq!(choices, OwnChoices::default(), "all of it follows the export");
}
