//! The parser against the grammar, including the parts that are easy to get subtly wrong.

use ds_json::{JsonErrorKind, MAX_DEPTH, Value, parse};

#[test]
fn scalars_parse() {
    assert_eq!(parse("null").unwrap(), Value::Null);
    assert_eq!(parse("true").unwrap(), Value::Bool(true));
    assert_eq!(parse("false").unwrap(), Value::Bool(false));
    assert_eq!(parse("0").unwrap(), Value::Number(0.0));
    assert_eq!(parse("-12").unwrap(), Value::Number(-12.0));
    assert_eq!(parse("1.5").unwrap(), Value::Number(1.5));
    assert_eq!(parse("-0.25e2").unwrap(), Value::Number(-25.0));
    assert_eq!(parse("1E+3").unwrap(), Value::Number(1000.0));
    assert_eq!(parse("\"text\"").unwrap(), Value::String("text".to_owned()));
}

#[test]
fn integers_are_integers() {
    assert_eq!(parse("128").unwrap().as_i64(), Some(128));
    assert_eq!(parse("-3").unwrap().as_i64(), Some(-3));
    assert_eq!(
        parse("1.5").unwrap().as_i64(),
        None,
        "a fraction is not an integer"
    );
    assert_eq!(
        parse("1e300").unwrap().as_i64(),
        None,
        "a number too large to be exact is not one"
    );
}

#[test]
fn whitespace_is_insignificant_but_only_whitespace_is_ignored() {
    let value = parse(" { \"a\" : [ 1 , 2 ] , \"b\" : { } } ").unwrap();
    assert_eq!(
        value.get("a").and_then(Value::as_array).map(<[Value]>::len),
        Some(2)
    );
    assert_eq!(
        value
            .get("b")
            .and_then(Value::as_object)
            .map(std::collections::BTreeMap::len),
        Some(0)
    );
}

#[test]
fn escapes_decode() {
    let value =
        parse(r#""quote\" backslash\\ slash\/ bell\b form\f newline\n return\r tab\t""#).unwrap();
    assert_eq!(
        value.as_str().unwrap(),
        "quote\" backslash\\ slash/ bell\u{8} form\u{c} newline\n return\r tab\t"
    );
}

#[test]
fn unicode_escapes_decode_including_a_surrogate_pair() {
    assert_eq!(parse(r#""\u0041""#).unwrap().as_str().unwrap(), "A");
    assert_eq!(parse(r#""\u00e9""#).unwrap().as_str().unwrap(), "é");
    assert_eq!(parse(r#""\ud83d\ude00""#).unwrap().as_str().unwrap(), "😀");
    assert_eq!(parse("\"žemė\"").unwrap().as_str().unwrap(), "žemė");
}

#[test]
fn a_lone_surrogate_is_an_error() {
    assert_eq!(
        parse(r#""\ud83d""#).unwrap_err().kind,
        JsonErrorKind::LoneSurrogate
    );
    assert_eq!(
        parse(r#""\ude00""#).unwrap_err().kind,
        JsonErrorKind::LoneSurrogate
    );
    assert_eq!(
        parse(r#""\ud83d\u0041""#).unwrap_err().kind,
        JsonErrorKind::LoneSurrogate
    );
}

#[test]
fn the_grammar_is_enforced_rather_than_approximated() {
    assert_eq!(
        parse("[1,]").unwrap_err().kind,
        JsonErrorKind::UnexpectedByte(b']'),
        "no trailing comma"
    );
    assert_eq!(
        parse("{\"a\":1,}").unwrap_err().kind,
        JsonErrorKind::ExpectedKey
    );
    assert_eq!(
        parse("{'a':1}").unwrap_err().kind,
        JsonErrorKind::ExpectedKey
    );
    assert_eq!(
        parse("01").unwrap_err().kind,
        JsonErrorKind::TrailingGarbage
    );
    assert_eq!(
        parse("+1").unwrap_err().kind,
        JsonErrorKind::UnexpectedByte(b'+')
    );
    assert_eq!(
        parse(".5").unwrap_err().kind,
        JsonErrorKind::UnexpectedByte(b'.')
    );
    assert_eq!(parse("1.").unwrap_err().kind, JsonErrorKind::BadNumber);
    assert_eq!(
        parse("NaN").unwrap_err().kind,
        JsonErrorKind::UnexpectedByte(b'N')
    );
    assert_eq!(
        parse("1 2").unwrap_err().kind,
        JsonErrorKind::TrailingGarbage
    );
    assert_eq!(parse("").unwrap_err().kind, JsonErrorKind::UnexpectedEnd);
    assert_eq!(parse("[1").unwrap_err().kind, JsonErrorKind::UnexpectedEnd);
    assert_eq!(
        parse("\"abc").unwrap_err().kind,
        JsonErrorKind::UnexpectedEnd
    );
    assert_eq!(
        parse("\"a\\q\"").unwrap_err().kind,
        JsonErrorKind::BadEscape
    );
    assert_eq!(
        parse("\"\\u12\"").unwrap_err().kind,
        JsonErrorKind::BadUnicodeEscape
    );
    assert_eq!(
        parse("\"a\u{1}b\"").unwrap_err().kind,
        JsonErrorKind::ControlInString
    );
}

#[test]
fn depth_is_bounded() {
    let deep = "[".repeat(MAX_DEPTH + 2) + &"]".repeat(MAX_DEPTH + 2);
    assert_eq!(parse(&deep).unwrap_err().kind, JsonErrorKind::TooDeep);
    let fine = "[".repeat(MAX_DEPTH - 1) + &"]".repeat(MAX_DEPTH - 1);
    assert!(
        parse(&fine).is_ok(),
        "a document inside the limit must parse"
    );
}

#[test]
fn an_error_names_the_byte_where_it_happened() {
    let error = parse("{\"a\": tru}").unwrap_err();
    assert_eq!(error.kind, JsonErrorKind::UnexpectedByte(b'}'));
    assert_eq!(error.offset, 9);
    assert!(error.to_string().contains("at byte 9"));
}

#[test]
fn a_density_function_document_parses_into_the_shape_the_loader_expects() {
    // The shape the game's worldgen files use: a type name, arguments that are themselves density
    // functions, and numbers. This is what the vanilla generator has to read before it can implement any
    // of it.
    let document = r#"
    {
      "type": "minecraft:min",
      "argument1": { "type": "minecraft:add",
        "argument1": { "type": "minecraft:y_clamped_gradient",
          "from_y": -64, "to_y": 320, "from_value": 1.0, "to_value": -1.0 },
        "argument2": 0.25 },
      "argument2": { "type": "minecraft:noise",
        "noise": "minecraft:offset", "xz_scale": 1.0, "y_scale": 1.0 }
    }
    "#;
    let value = parse(document).unwrap();
    assert_eq!(
        value.get("type").and_then(Value::as_str),
        Some("minecraft:min")
    );
    let argument = value.get("argument1").expect("argument1");
    assert_eq!(
        argument.get("argument2").and_then(Value::as_f64),
        Some(0.25)
    );
    let gradient = argument.get("argument1").expect("nested gradient");
    assert_eq!(gradient.get("from_y").and_then(Value::as_i64), Some(-64));
    assert_eq!(gradient.get("to_y").and_then(Value::as_i64), Some(320));
}
