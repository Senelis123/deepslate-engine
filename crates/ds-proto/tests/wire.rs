//! Wire-format vectors. Varints are pinned against the published encoding; positions are pinned
//! against the bit layout; framing is pinned against partial reads.

use ds_proto::{
    FrameReader, MAX_FRAME_LEN, ProtoError, frame, pack_position, read_string, read_varint,
    read_varlong, unpack_position, varint_len, write_string, write_varint, write_varlong,
};

fn encode(value: i32) -> Vec<u8> {
    let mut out = Vec::new();
    write_varint(value, &mut out);
    out
}

#[test]
fn varint_matches_the_published_vectors() {
    assert_eq!(encode(0), vec![0x00]);
    assert_eq!(encode(1), vec![0x01]);
    assert_eq!(encode(127), vec![0x7f]);
    assert_eq!(encode(128), vec![0x80, 0x01]);
    assert_eq!(encode(255), vec![0xff, 0x01]);
    assert_eq!(encode(2_097_151), vec![0xff, 0xff, 0x7f]);
    assert_eq!(encode(2_147_483_647), vec![0xff, 0xff, 0xff, 0xff, 0x07]);
    assert_eq!(encode(-1), vec![0xff, 0xff, 0xff, 0xff, 0x0f]);
    assert_eq!(encode(i32::MIN), vec![0x80, 0x80, 0x80, 0x80, 0x08]);
}

#[test]
fn varint_round_trips_over_a_wide_range() {
    let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut cases: Vec<i32> = vec![0, 1, -1, i32::MAX, i32::MIN, 127, 128, -128, -129];
    for _ in 0..5000 {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        cases.push(state as i32);
    }
    for value in cases {
        let bytes = encode(value);
        assert_eq!(
            bytes.len(),
            varint_len(value),
            "length disagrees for {value}"
        );
        let mut pos = 0;
        assert_eq!(read_varint(&bytes, &mut pos).expect("decoding"), value);
        assert_eq!(pos, bytes.len());
    }
}

#[test]
fn varlong_round_trips_including_the_extremes() {
    for value in [0i64, 1, -1, i64::MAX, i64::MIN, 34_359_738_368] {
        let mut bytes = Vec::new();
        write_varlong(value, &mut bytes);
        let mut pos = 0;
        assert_eq!(read_varlong(&bytes, &mut pos).expect("decoding"), value);
        assert_eq!(pos, bytes.len());
    }
}

#[test]
fn an_overlong_varint_is_an_error() {
    let bytes = [0x80, 0x80, 0x80, 0x80, 0x80, 0x01];
    let mut pos = 0;
    assert_eq!(
        read_varint(&bytes, &mut pos),
        Err(ProtoError::VarIntTooLong)
    );
}

#[test]
fn strings_round_trip_and_reject_bad_input() {
    for value in ["", "hello", "ąčęėįšųū", "a".repeat(1000).as_str()] {
        let mut bytes = Vec::new();
        write_string(value, &mut bytes).expect("encoding");
        let mut pos = 0;
        assert_eq!(read_string(&bytes, &mut pos).expect("decoding"), value);
        assert_eq!(pos, bytes.len());
    }
    let mut pos = 0;
    assert_eq!(
        read_string(&[0x02, 0xff, 0xff], &mut pos),
        Err(ProtoError::InvalidUtf8)
    );
    let mut pos = 0;
    assert_eq!(
        read_string(&[0x05, b'a'], &mut pos),
        Err(ProtoError::UnexpectedEof)
    );
}

#[test]
fn position_packing_matches_the_bit_layout() {
    for (x, y, z) in [
        (0, 0, 0),
        (1, 2, 3),
        (-1, -1, -1),
        (33_554_431, 2_047, -33_554_432),
        (-33_554_432, -2_048, 33_554_431),
    ] {
        let packed = pack_position(x, y, z);
        assert_eq!(
            unpack_position(packed),
            (x, y, z),
            "position {x},{y},{z} did not round trip"
        );
    }
    // y occupies the low 12 bits
    assert_eq!(pack_position(0, 1, 0), 1);
    // x occupies the top 26 bits
    assert_eq!(pack_position(1, 0, 0), 1i64 << 38);
}

#[test]
fn framing_round_trips_and_waits_for_the_whole_packet() {
    let mut stream = Vec::new();
    frame(b"first", &mut stream).expect("framing");
    frame(b"", &mut stream).expect("framing");
    frame(b"third", &mut stream).expect("framing");

    let mut reader = FrameReader::new();
    // feed one byte at a time: nothing may be returned early
    let mut seen = Vec::new();
    for byte in &stream {
        reader.extend(&[*byte]);
        while let Some(packet) = reader.next_frame().expect("no protocol error") {
            seen.push(packet);
        }
    }
    assert_eq!(seen, vec![b"first".to_vec(), Vec::new(), b"third".to_vec()]);
    assert_eq!(reader.buffered(), 0);
}

#[test]
fn an_oversized_frame_is_refused_before_it_is_buffered() {
    let mut out = Vec::new();
    let payload = vec![0u8; 16];
    frame(&payload, &mut out).expect("framing");
    let mut reader = FrameReader::new();
    // a length prefix one byte past the limit
    let mut header = Vec::new();
    write_varint((MAX_FRAME_LEN + 1) as i32, &mut header);
    reader.extend(&header);
    assert_eq!(
        reader.next_frame(),
        Err(ProtoError::FrameTooLong(MAX_FRAME_LEN + 1))
    );
}

#[test]
fn framing_refuses_to_write_a_packet_past_the_limit() {
    let mut out = Vec::new();
    assert_eq!(
        frame(&vec![0u8; MAX_FRAME_LEN + 1], &mut out),
        Err(ProtoError::FrameTooLong(MAX_FRAME_LEN + 1))
    );
}
