//! Protocol primitives shared by every version we speak.
//!
//! Version-specific packets live elsewhere; what lives here is the wire vocabulary that does not
//! change: varints, length-prefixed strings, packed positions and the outer frame. Everything is
//! written to and read from explicit buffers so the hot path can reuse one allocation per player.

mod frame;
mod varint;

pub use frame::{FrameReader, MAX_FRAME_LEN, ProtoError, frame, read_string, write_string};
pub use varint::{read_varint, read_varlong, varint_len, write_varint, write_varlong};

/// A block position packed into 64 bits the way the protocol defines it: 26 bits of x, 26 of z,
/// 12 of y.
#[must_use]
pub fn pack_position(x: i32, y: i32, z: i32) -> i64 {
    let x = i64::from(x & 0x3ff_ffff);
    let y = i64::from(y & 0xfff);
    let z = i64::from(z & 0x3ff_ffff);
    (x << 38) | (z << 12) | y
}

/// The inverse of [`pack_position`], with sign extension on all three axes.
#[must_use]
pub fn unpack_position(packed: i64) -> (i32, i32, i32) {
    let x = (packed >> 38) as i32;
    let y = ((packed << 52) >> 52) as i32;
    let z = ((packed << 26) >> 38) as i32;
    (x, y, z)
}
