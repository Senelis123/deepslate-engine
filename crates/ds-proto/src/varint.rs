//! Base-128 varints. The protocol encodes signed values as their two's-complement bit pattern, so
//! `-1` is five bytes, not one: the format is unsigned LEB128 over the raw bits.

use crate::frame::ProtoError;

/// Encode `value` as a varint, at most five bytes.
pub fn write_varint(value: i32, out: &mut Vec<u8>) {
    let mut v = value as u32;
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

/// Encode `value` as a varlong, at most ten bytes.
pub fn write_varlong(value: i64, out: &mut Vec<u8>) {
    let mut v = value as u64;
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

/// Decode a varint.
pub fn read_varint(buf: &[u8], pos: &mut usize) -> Result<i32, ProtoError> {
    let mut result: u32 = 0;
    for shift in 0..5 {
        let byte = *buf.get(*pos).ok_or(ProtoError::UnexpectedEof)?;
        *pos += 1;
        result |= u32::from(byte & 0x7f) << (shift * 7);
        if byte & 0x80 == 0 {
            return Ok(result as i32);
        }
    }
    Err(ProtoError::VarIntTooLong)
}

/// Decode a varlong.
pub fn read_varlong(buf: &[u8], pos: &mut usize) -> Result<i64, ProtoError> {
    let mut result: u64 = 0;
    for shift in 0..10 {
        let byte = *buf.get(*pos).ok_or(ProtoError::UnexpectedEof)?;
        *pos += 1;
        result |= u64::from(byte & 0x7f) << (shift * 7);
        if byte & 0x80 == 0 {
            return Ok(result as i64);
        }
    }
    Err(ProtoError::VarIntTooLong)
}

/// How many bytes [`write_varint`] would emit for `value`.
#[must_use]
pub fn varint_len(value: i32) -> usize {
    let mut v = value as u32;
    let mut len = 1;
    while v >= 0x80 {
        v >>= 7;
        len += 1;
    }
    len
}
