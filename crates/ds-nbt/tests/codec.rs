//! Golden vectors and round trips. The exact-bytes test is the one that matters: it pins the
//! format so a refactor cannot quietly change what we write to disk.

use ds_nbt::{NbtError, Tag, read_named_root, read_tag, write_named_root, write_tag};

fn sample() -> Tag {
    Tag::compound([
        ("byte", Tag::Byte(-7)),
        ("short", Tag::Short(-300)),
        ("int", Tag::Int(70_000)),
        ("long", Tag::Long(-9_000_000_000)),
        ("float", Tag::Float(0.5)),
        ("double", Tag::Double(-2.25)),
        ("string", Tag::String("deepslate".to_owned())),
        ("bytes", Tag::ByteArray(vec![1, 2, 255])),
        ("ints", Tag::IntArray(vec![1, -2, 3])),
        ("longs", Tag::LongArray(vec![1, -2])),
        ("list", Tag::List(vec![Tag::Int(1), Tag::Int(2)])),
        (
            "nested",
            Tag::compound([("inner", Tag::String("x".to_owned())), ("n", Tag::Byte(1))]),
        ),
        ("empty_list", Tag::List(Vec::new())),
    ])
}

#[test]
fn round_trip_preserves_every_tag_type() {
    let tag = sample();
    let mut bytes = Vec::new();
    write_named_root(&mut bytes, "root", &tag).expect("encoding a valid tag");
    let (name, decoded) = read_named_root(&bytes).expect("decoding what we just encoded");
    assert_eq!(name, "root");
    assert_eq!(decoded, tag);
}

#[test]
fn exact_bytes_for_a_minimal_compound() {
    let tag = Tag::compound([("a", Tag::Int(1))]);
    let mut bytes = Vec::new();
    write_named_root(&mut bytes, "", &tag).expect("encoding");
    assert_eq!(
        bytes,
        vec![
            0x0a, 0x00, 0x00, // compound, name length 0
            0x03, 0x00, 0x01, b'a', 0x00, 0x00, 0x00, 0x01, // int "a" = 1
            0x00, // end
        ]
    );
}

#[test]
fn encoding_is_deterministic_regardless_of_insertion_order() {
    let a = Tag::compound([("z", Tag::Int(1)), ("a", Tag::Int(2))]);
    let b = Tag::compound([("a", Tag::Int(2)), ("z", Tag::Int(1))]);
    let (mut x, mut y) = (Vec::new(), Vec::new());
    write_named_root(&mut x, "r", &a).expect("encoding");
    write_named_root(&mut y, "r", &b).expect("encoding");
    assert_eq!(x, y);
}

#[test]
fn floats_survive_as_bits_not_as_decimal() {
    for v in [0.1_f32, -0.0, f32::MIN, f32::MAX, f32::from_bits(1)] {
        let tag = Tag::Float(v);
        let mut bytes = Vec::new();
        write_tag(&mut bytes, &tag).expect("encoding");
        assert_eq!(
            read_tag(5, &bytes).expect("decoding"),
            tag,
            "float {v} changed"
        );
    }
}

#[test]
fn truncated_input_is_an_error_not_a_panic() {
    let mut bytes = Vec::new();
    write_named_root(&mut bytes, "root", &sample()).expect("encoding");
    for cut in 1..bytes.len() {
        assert!(
            read_named_root(&bytes[..cut]).is_err(),
            "prefix of {cut} bytes should not decode"
        );
    }
}

#[test]
fn trailing_bytes_are_rejected() {
    let mut bytes = Vec::new();
    write_named_root(&mut bytes, "", &Tag::Int(1)).expect("encoding");
    bytes.push(0xff);
    assert_eq!(read_named_root(&bytes), Err(NbtError::TrailingBytes));
}

#[test]
fn unknown_tag_id_is_rejected() {
    assert_eq!(read_tag(13, &[]), Err(NbtError::UnknownTag(13)));
    assert_eq!(read_named_root(&[0x00]), Err(NbtError::UnknownTag(0)));
}

#[test]
fn deep_nesting_is_refused_before_the_stack_gives_out() {
    let mut bytes = Vec::new();
    for _ in 0..600 {
        bytes.push(0x0a);
        bytes.extend_from_slice(&[0x00, 0x00]);
    }
    assert_eq!(read_tag(10, &bytes), Err(NbtError::TooDeep));
}

#[test]
fn heterogeneous_list_cannot_be_encoded() {
    let tag = Tag::List(vec![Tag::Int(1), Tag::String("x".to_owned())]);
    let mut bytes = Vec::new();
    assert_eq!(
        write_tag(&mut bytes, &tag),
        Err(NbtError::HeterogeneousList)
    );
}

#[test]
fn an_empty_list_keeps_its_empty_type() {
    let tag = Tag::compound([("l", Tag::List(Vec::new()))]);
    let mut bytes = Vec::new();
    write_named_root(&mut bytes, "", &tag).expect("encoding");
    let (_, decoded) = read_named_root(&bytes).expect("decoding");
    assert_eq!(decoded, tag);
}

#[test]
fn a_list_of_compounds_round_trips() {
    let tag = Tag::List(vec![
        Tag::compound([("id", Tag::String("stone".to_owned()))]),
        Tag::compound([("id", Tag::String("dirt".to_owned()))]),
    ]);
    let mut bytes = Vec::new();
    write_tag(&mut bytes, &tag).expect("encoding");
    assert_eq!(read_tag(9, &bytes), Ok(tag));
}

#[test]
fn a_length_field_cannot_reserve_more_than_the_input_holds() {
    // a list of ints claiming 2^31-1 elements in a six-byte input: must fail, and must fail fast
    let bytes = [0x09, 0x03, 0x7f, 0xff, 0xff, 0xff];
    assert_eq!(read_tag(9, &bytes), Err(NbtError::UnexpectedEof));
}
