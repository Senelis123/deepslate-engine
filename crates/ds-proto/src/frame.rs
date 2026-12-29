//! Strings, the outer frame, and the frame reader the connection loop uses.

use crate::varint::{read_varint, write_varint};

/// The largest packet we accept. A frame larger than this is a protocol violation, and refusing
/// it is what keeps a client from asking us to allocate gigabytes.
pub const MAX_FRAME_LEN: usize = 2 * 1024 * 1024;

/// The largest string the protocol allows, in UTF-16 code units.
const MAX_STRING_CHARS: usize = 32_767;

/// Protocol-level failures that are not NBT's business.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtoError {
    /// The buffer ended before the value did.
    UnexpectedEof,
    /// A varint or varlong ran past its maximum length.
    VarIntTooLong,
    /// A frame was longer than [`MAX_FRAME_LEN`].
    FrameTooLong(usize),
    /// A string was longer than the protocol allows.
    StringTooLong,
    /// A string was not valid UTF-8.
    InvalidUtf8,
}

impl std::fmt::Display for ProtoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProtoError::UnexpectedEof => write!(f, "unexpected end of input"),
            ProtoError::VarIntTooLong => write!(f, "varint longer than its maximum"),
            ProtoError::FrameTooLong(n) => write!(f, "frame of {n} bytes exceeds the limit"),
            ProtoError::StringTooLong => {
                write!(f, "string longer than {MAX_STRING_CHARS} characters")
            }
            ProtoError::InvalidUtf8 => write!(f, "string is not valid UTF-8"),
        }
    }
}

impl std::error::Error for ProtoError {}

/// Write a length-prefixed string.
pub fn write_string(value: &str, out: &mut Vec<u8>) -> Result<(), ProtoError> {
    if value.chars().count() > MAX_STRING_CHARS {
        return Err(ProtoError::StringTooLong);
    }
    write_varint(value.len() as i32, out);
    out.extend_from_slice(value.as_bytes());
    Ok(())
}

/// Read a length-prefixed string.
pub fn read_string(buf: &[u8], pos: &mut usize) -> Result<String, ProtoError> {
    let len = read_varint(buf, pos)?;
    let len = usize::try_from(len).map_err(|_| ProtoError::StringTooLong)?;
    if len > MAX_STRING_CHARS * 4 {
        return Err(ProtoError::StringTooLong);
    }
    let end = pos.checked_add(len).ok_or(ProtoError::UnexpectedEof)?;
    let slice = buf.get(*pos..end).ok_or(ProtoError::UnexpectedEof)?;
    *pos = end;
    std::str::from_utf8(slice)
        .map(str::to_owned)
        .map_err(|_| ProtoError::InvalidUtf8)
}

/// Append one framed packet: varint length, then payload.
pub fn frame(payload: &[u8], out: &mut Vec<u8>) -> Result<(), ProtoError> {
    if payload.len() > MAX_FRAME_LEN {
        return Err(ProtoError::FrameTooLong(payload.len()));
    }
    write_varint(payload.len() as i32, out);
    out.extend_from_slice(payload);
    Ok(())
}

/// Splits a byte stream into frames. The reader keeps its own buffer, so a connection can read
/// from a socket into it and pull whole packets without copying the remainder.
#[derive(Debug, Default)]
pub struct FrameReader {
    buf: Vec<u8>,
    pos: usize,
}

impl FrameReader {
    /// An empty reader.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Append bytes just read from the socket.
    pub fn extend(&mut self, bytes: &[u8]) {
        if self.pos > 0 && self.pos == self.buf.len() {
            self.buf.clear();
            self.pos = 0;
        }
        self.buf.extend_from_slice(bytes);
    }

    /// Bytes buffered but not yet consumed.
    #[must_use]
    pub fn buffered(&self) -> usize {
        self.buf.len() - self.pos
    }

    /// The next whole frame, if one has arrived.
    pub fn next_frame(&mut self) -> Result<Option<Vec<u8>>, ProtoError> {
        let mut probe = self.pos;
        let len = match read_varint(&self.buf[self.pos..], &mut probe) {
            Ok(len) => len,
            // An incomplete length prefix is not an error: wait for more bytes.
            Err(ProtoError::UnexpectedEof) => return Ok(None),
            Err(other) => return Err(other),
        };
        let len = usize::try_from(len).map_err(|_| ProtoError::FrameTooLong(0))?;
        if len > MAX_FRAME_LEN {
            return Err(ProtoError::FrameTooLong(len));
        }
        let header = probe - self.pos;
        if self.buf.len() - self.pos - header < len {
            return Ok(None);
        }
        let start = self.pos + header;
        let payload = self.buf[start..start + len].to_vec();
        self.pos = start + len;
        Ok(Some(payload))
    }
}
