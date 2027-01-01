use super::*;

#[test]
fn numbers_out_of_range_or_of_the_wrong_kind_are_refused() {
    assert_eq!(parse_int("2"), Ok(2));
    assert_eq!(parse_int(" -3 "), Ok(-3));
    assert!(parse_int("2.5").is_err());
    assert!(parse_int("1.0").is_err());
    assert!(parse_int("").is_err());
    assert!(parse_int("-2147483648").is_err(), "below -int.MaxValue");
    assert!(parse_int("2147483648").is_err());

    assert_eq!(parse_double("333.33", MAX_PARSE_VALUE, false), Ok(333.33));
    assert!(parse_double("NaN", MAX_PARSE_VALUE, false).is_err());
    assert!(parse_double("NaN", MAX_PARSE_VALUE, true).unwrap().is_nan());
    assert!(parse_double("inf", MAX_PARSE_VALUE, true).is_err());
    assert!(parse_double("200000", MAX_COORDINATE_VALUE, false).is_err());
    assert_eq!(parse_float("256.7", MAX_COORDINATE_VALUE), Ok(256.7));

    assert_eq!(try_parse_int("8"), 8);
    assert_eq!(try_parse_int("2.5"), 0);
    assert_eq!(try_parse_int(""), 0);
}
