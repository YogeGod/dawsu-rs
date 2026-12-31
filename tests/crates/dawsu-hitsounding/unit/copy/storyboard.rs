use super::*;

#[test]
fn numbers_print_like_dotnet_s_three_decimals() {
    assert_eq!((number(1500.0), number(12.25), number(0.0004), number(80.0)), ("1500".into(), "12.25".into(), "0".into(), "80".into()));
}
