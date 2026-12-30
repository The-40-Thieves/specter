//! Conformance and edge-case tests for RFC 8785 JCS canonicalization.

use crate::jcs_number::{EXACT_EXPANSIONS, format_number};
use crate::jcs_rfc8785::{
    Bounded, MAX_DEPTH, Refusal, Value, canonicalize, check_plain, parse, parse_bounded,
    parse_plain,
};

#[test]
fn exact_expansion_is_rare() {
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut tested = 0;
    for _ in 0..20_000 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let x = f64::from_bits(state);
        if format_number(x).is_some() {
            tested += 1;
        }
    }
    let expansions = EXACT_EXPANSIONS.with(std::cell::Cell::get);
    assert!(tested > 19_000);
    assert!(
        expansions < 20,
        "{expansions} of {tested} numbers took the exact path"
    );
}

#[test]
fn numbers() {
    for (x, s) in [
        (0.0, "0"),
        (-0.0, "0"),
        (1e21, "1e+21"),
        (1e20, "100000000000000000000"),
        (1e-7, "1e-7"),
        (1e-6, "0.000001"),
        (f64::from_bits(0x4314_3ff3_c1cb_0959), "1424953923781206.2"),
        (5e-324, "5e-324"),
        (123.456, "123.456"),
        (-1.5, "-1.5"),
    ] {
        assert_eq!(format_number(x).as_deref(), Some(s), "{x}");
    }
    assert_eq!(format_number(f64::NAN), None);
}

#[test]
fn a_bounded_parse_counts_canonical_bytes() {
    for text in [
        "null",
        " [ ] ",
        r#" { "b" : [ 1 , 2.50 , -0 , 1e21 , 1.5e-9, 9007199254740991 ] , "a" : { } } "#,
        r#"["\u0061\/\"\\\b\f\n\r\t\u0001\u001f\u007f", "é中😀", "\ud83d\ude00\uffff"]"#,
        r#"[true,false,null,[[[]]],{"":""}]"#,
        "[0.1,123456789.125,-1,100,5e-324,1e300]",
    ] {
        let value = parse(text.as_bytes()).unwrap();
        let len = canonicalize(&value).unwrap().len();
        assert_eq!(parse_bounded(text.as_bytes(), len), Ok(value), "{text}");
        let short = parse_bounded(text.as_bytes(), len - 1);
        let want = if text.contains("1e21") || text.contains("1e300") {
            Bounded::NotPlain(Refusal::IntegerOutOfRange)
        } else {
            Bounded::TooLarge
        };
        assert_eq!(short, Err(want), "{text}");
    }
}

#[test]
fn a_bounded_parse_reports_a_fault_before_the_limit_and_stops_at_it() {
    let filler = "1,".repeat(1_000);
    for (text, want) in [
        (r#"{"a":1,"a":[1"#.to_owned(), Refusal::DuplicateName),
        (format!(r#"["\ud800",{filler}"#), Refusal::LoneSurrogate),
        (format!("[1e300,{filler}1]"), Refusal::IntegerOutOfRange),
        (format!("[01,{filler}1]"), Refusal::Syntax),
    ] {
        assert_eq!(
            parse_bounded(text.as_bytes(), 100),
            Err(Bounded::NotPlain(want)),
            "{text}"
        );
    }
    for tail in ["]", "", r#"{"a":1,"a":1}]"#, "\u{1}"] {
        let text = format!("[{filler}{tail}");
        assert_eq!(
            parse_bounded(text.as_bytes(), 100),
            Err(Bounded::TooLarge),
            "{tail}"
        );
    }
}

#[test]
fn noncharacters_are_valid_strings() {
    let text = r#"{"\ufdd0":"\ufffe\uffff\ud83f\udfff"}"#;
    let v = parse_plain(text.as_bytes()).unwrap();
    assert_eq!(
        canonicalize(&v).unwrap(),
        "{\"\u{fdd0}\":\"\u{fffe}\u{ffff}\u{1ffff}\"}"
    );
}

#[test]
fn constructed_values() {
    let dup = Value::Object(vec![("a".into(), Value::Null), ("a".into(), Value::Null)]);
    assert_eq!(check_plain(&dup), Err(Refusal::DuplicateName));
    assert_eq!(canonicalize(&dup), Err(Refusal::DuplicateName));
    assert_eq!(
        canonicalize(&Value::Number(f64::INFINITY)),
        Err(Refusal::NotFinite)
    );
    let mut deep = Value::Array(vec![]);
    for _ in 0..MAX_DEPTH {
        deep = Value::Array(vec![deep]);
    }
    assert_eq!(check_plain(&deep), Err(Refusal::TooDeep));
}
