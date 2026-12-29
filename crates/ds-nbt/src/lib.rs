//! NBT: the named binary tag format used for chunk data, `level.dat` and network payloads.
//!
//! The codec is deliberately boring: one reader, one writer, and an error for every way a
//! truncated or hostile file can lie. Depth is bounded, every length is validated against the
//! bytes that are actually left, and lists are homogeneous as the format requires.

mod read;
mod write;

pub use read::{MAX_DEPTH, NbtError, Reader, read_named_root, read_tag};
pub use write::{write_named_root, write_tag};

use std::collections::BTreeMap;

/// A single NBT tag. Compound keys are ordered so encoding is deterministic: the same value must
/// produce the same bytes every time, otherwise a differential harness cannot compare files.
#[derive(Debug, Clone, PartialEq)]
pub enum Tag {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<u8>),
    String(String),
    List(Vec<Tag>),
    Compound(BTreeMap<String, Tag>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

/// The end marker. Not a value, only a terminator.
pub const TAG_END: u8 = 0;

impl Tag {
    /// The numeric id written before the payload.
    #[must_use]
    pub fn id(&self) -> u8 {
        match self {
            Tag::Byte(_) => 1,
            Tag::Short(_) => 2,
            Tag::Int(_) => 3,
            Tag::Long(_) => 4,
            Tag::Float(_) => 5,
            Tag::Double(_) => 6,
            Tag::ByteArray(_) => 7,
            Tag::String(_) => 8,
            Tag::List(_) => 9,
            Tag::Compound(_) => 10,
            Tag::IntArray(_) => 11,
            Tag::LongArray(_) => 12,
        }
    }

    /// Build a compound from string keys, which keeps fixture code readable.
    #[must_use]
    pub fn compound<const N: usize>(entries: [(&str, Tag); N]) -> Tag {
        let mut map = BTreeMap::new();
        for (key, tag) in entries {
            map.insert(key.to_owned(), tag);
        }
        Tag::Compound(map)
    }

    /// Look up a key in a compound. Any other tag yields `None`.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Tag> {
        match self {
            Tag::Compound(map) => map.get(key),
            _ => None,
        }
    }

    /// The element type of a list, or [`TAG_END`] for an empty one. The format stores one type
    /// for the whole list, so a heterogeneous list cannot be encoded.
    fn list_element_id(items: &[Tag]) -> u8 {
        items.first().map_or(TAG_END, Tag::id)
    }
}
