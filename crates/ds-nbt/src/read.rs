//! Decoder. Every read is bounds-checked; nothing here trusts a length in the input.

use std::collections::BTreeMap;

use crate::{TAG_END, Tag};

/// The maximum nesting depth accepted. Vanilla data stays far below this; the limit exists so a
/// malicious file cannot drive the decoder into a stack overflow.
pub const MAX_DEPTH: usize = 512;

/// Everything that can be wrong with a byte stream claiming to be NBT.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NbtError {
    /// The stream ended in the middle of a value.
    UnexpectedEof,
    /// A tag id outside `1..=12` appeared where a value was expected.
    UnknownTag(u8),
    /// A string was not valid UTF-8.
    InvalidUtf8,
    /// Nesting deeper than [`MAX_DEPTH`].
    TooDeep,
    /// A list held elements of more than one type.
    HeterogeneousList,
    /// Bytes were left over after the root tag.
    TrailingBytes,
    /// A name or string longer than the `u16` length field can describe.
    StringTooLong,
    /// A list or array with more elements than an `i32` length field can describe.
    ArrayTooLong,
}

impl std::fmt::Display for NbtError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NbtError::UnexpectedEof => write!(f, "unexpected end of input"),
            NbtError::UnknownTag(id) => write!(f, "unknown tag id {id}"),
            NbtError::InvalidUtf8 => write!(f, "string is not valid UTF-8"),
            NbtError::TooDeep => write!(f, "nesting deeper than {MAX_DEPTH}"),
            NbtError::HeterogeneousList => write!(f, "list holds more than one element type"),
            NbtError::TrailingBytes => write!(f, "trailing bytes after the root tag"),
            NbtError::StringTooLong => write!(f, "string longer than 65535 bytes"),
            NbtError::ArrayTooLong => write!(f, "array longer than i32::MAX elements"),
        }
    }
}

impl std::error::Error for NbtError {}

/// A cursor over a byte slice.
#[derive(Debug)]
pub struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
    depth: usize,
}

impl<'a> Reader<'a> {
    /// Start at the beginning of `buf`.
    #[must_use]
    pub fn new(buf: &'a [u8]) -> Self {
        Self {
            buf,
            pos: 0,
            depth: 0,
        }
    }

    /// Bytes consumed so far.
    #[must_use]
    pub fn position(&self) -> usize {
        self.pos
    }

    /// Whether the whole input has been consumed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pos == self.buf.len()
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], NbtError> {
        let end = self.pos.checked_add(n).ok_or(NbtError::UnexpectedEof)?;
        if end > self.buf.len() {
            return Err(NbtError::UnexpectedEof);
        }
        let slice = &self.buf[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, NbtError> {
        Ok(self.take(1)?[0])
    }

    fn i16(&mut self) -> Result<i16, NbtError> {
        let b = self.take(2)?;
        Ok(i16::from_be_bytes([b[0], b[1]]))
    }

    fn u16(&mut self) -> Result<u16, NbtError> {
        Ok(self.i16()? as u16)
    }

    fn i32(&mut self) -> Result<i32, NbtError> {
        let b = self.take(4)?;
        Ok(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn i64(&mut self) -> Result<i64, NbtError> {
        let b = self.take(8)?;
        Ok(i64::from_be_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    /// A length-prefixed UTF-8 string, `u16` length in bytes.
    fn string(&mut self) -> Result<String, NbtError> {
        let len = usize::from(self.u16()?);
        let bytes = self.take(len)?;
        std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|_| NbtError::InvalidUtf8)
    }

    /// Read one tag payload of the given id.
    pub fn tag(&mut self, id: u8) -> Result<Tag, NbtError> {
        match id {
            1 => Ok(Tag::Byte(self.u8()? as i8)),
            2 => Ok(Tag::Short(self.i16()?)),
            3 => Ok(Tag::Int(self.i32()?)),
            4 => Ok(Tag::Long(self.i64()?)),
            5 => Ok(Tag::Float(f32::from_bits(self.i32()? as u32))),
            6 => Ok(Tag::Double(f64::from_bits(self.i64()? as u64))),
            7 => {
                let len = self.length()?;
                Ok(Tag::ByteArray(self.take(len)?.to_vec()))
            }
            8 => Ok(Tag::String(self.string()?)),
            9 => {
                let element_id = self.u8()?;
                let len = self.length()?;
                if element_id == TAG_END {
                    return if len == 0 {
                        Ok(Tag::List(Vec::new()))
                    } else {
                        Err(NbtError::UnknownTag(TAG_END))
                    };
                }
                self.enter()?;
                let mut items = Vec::new();
                for _ in 0..len {
                    items.push(self.tag(element_id)?);
                }
                self.leave();
                Ok(Tag::List(items))
            }
            10 => {
                self.enter()?;
                let mut map = BTreeMap::new();
                loop {
                    let child_id = self.u8()?;
                    if child_id == TAG_END {
                        break;
                    }
                    let name = self.string()?;
                    let value = self.tag(child_id)?;
                    map.insert(name, value);
                }
                self.leave();
                Ok(Tag::Compound(map))
            }
            11 => {
                let len = self.length()?;
                let mut items = Vec::new();
                for _ in 0..len {
                    items.push(self.i32()?);
                }
                Ok(Tag::IntArray(items))
            }
            12 => {
                let len = self.length()?;
                let mut items = Vec::new();
                for _ in 0..len {
                    items.push(self.i64()?);
                }
                Ok(Tag::LongArray(items))
            }
            other => Err(NbtError::UnknownTag(other)),
        }
    }

    /// A length field, rejected when negative or when it cannot fit in what is left. Rejecting
    /// early is what stops a 4-byte length from reserving gigabytes.
    fn length(&mut self) -> Result<usize, NbtError> {
        let raw = self.i32()?;
        let len = usize::try_from(raw).map_err(|_| NbtError::UnexpectedEof)?;
        if len > self.buf.len() - self.pos {
            return Err(NbtError::UnexpectedEof);
        }
        Ok(len)
    }

    fn enter(&mut self) -> Result<(), NbtError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(NbtError::TooDeep);
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.depth -= 1;
    }
}

/// Read a tag whose id is already known, from a fresh cursor.
pub fn read_tag(id: u8, buf: &[u8]) -> Result<Tag, NbtError> {
    let mut reader = Reader::new(buf);
    let tag = reader.tag(id)?;
    if reader.is_empty() {
        Ok(tag)
    } else {
        Err(NbtError::TrailingBytes)
    }
}

/// Read a named root tag: id, name, payload. The shape a file or a network payload has.
pub fn read_named_root(buf: &[u8]) -> Result<(String, Tag), NbtError> {
    let mut reader = Reader::new(buf);
    let id = reader.u8()?;
    if id == TAG_END {
        return Err(NbtError::UnknownTag(TAG_END));
    }
    let name = reader.string()?;
    let tag = reader.tag(id)?;
    if reader.is_empty() {
        Ok((name, tag))
    } else {
        Err(NbtError::TrailingBytes)
    }
}
