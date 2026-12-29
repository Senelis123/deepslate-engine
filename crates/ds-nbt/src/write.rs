//! Encoder. Deterministic by construction: compound keys come from an ordered map, so the same
//! value always encodes to the same bytes.

use crate::{NbtError, TAG_END, Tag};

fn put_i16(out: &mut Vec<u8>, v: i16) {
    out.extend_from_slice(&v.to_be_bytes());
}

fn put_i32(out: &mut Vec<u8>, v: i32) {
    out.extend_from_slice(&v.to_be_bytes());
}

fn put_i64(out: &mut Vec<u8>, v: i64) {
    out.extend_from_slice(&v.to_be_bytes());
}

fn put_string(out: &mut Vec<u8>, s: &str) -> Result<(), NbtError> {
    let len = u16::try_from(s.len()).map_err(|_| NbtError::StringTooLong)?;
    put_i16(out, len as i16);
    out.extend_from_slice(s.as_bytes());
    Ok(())
}

/// Encode one tag payload.
pub fn write_tag(out: &mut Vec<u8>, tag: &Tag) -> Result<(), NbtError> {
    match tag {
        Tag::Byte(v) => out.push(*v as u8),
        Tag::Short(v) => put_i16(out, *v),
        Tag::Int(v) => put_i32(out, *v),
        Tag::Long(v) => put_i64(out, *v),
        Tag::Float(v) => put_i32(out, v.to_bits() as i32),
        Tag::Double(v) => put_i64(out, v.to_bits() as i64),
        Tag::ByteArray(items) => {
            put_i32(
                out,
                i32::try_from(items.len()).map_err(|_| NbtError::ArrayTooLong)?,
            );
            out.extend_from_slice(items);
        }
        Tag::String(s) => put_string(out, s)?,
        Tag::List(items) => {
            let element_id = Tag::list_element_id(items);
            out.push(element_id);
            put_i32(
                out,
                i32::try_from(items.len()).map_err(|_| NbtError::ArrayTooLong)?,
            );
            for item in items {
                if item.id() != element_id {
                    return Err(NbtError::HeterogeneousList);
                }
                write_tag(out, item)?;
            }
        }
        Tag::Compound(map) => {
            for (name, value) in map {
                out.push(value.id());
                put_string(out, name)?;
                write_tag(out, value)?;
            }
            out.push(TAG_END);
        }
        Tag::IntArray(items) => {
            put_i32(
                out,
                i32::try_from(items.len()).map_err(|_| NbtError::ArrayTooLong)?,
            );
            for v in items {
                put_i32(out, *v);
            }
        }
        Tag::LongArray(items) => {
            put_i32(
                out,
                i32::try_from(items.len()).map_err(|_| NbtError::ArrayTooLong)?,
            );
            for v in items {
                put_i64(out, *v);
            }
        }
    }
    Ok(())
}

/// Encode a named root tag: id, name, payload.
pub fn write_named_root(out: &mut Vec<u8>, name: &str, tag: &Tag) -> Result<(), NbtError> {
    out.push(tag.id());
    put_string(out, name)?;
    write_tag(out, tag)
}
