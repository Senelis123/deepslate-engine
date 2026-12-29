//! Reading what the vanilla server actually wrote.
//!
//! Parity claims should start from real files rather than from our idea of the format, so this crate
//! parses the Anvil region container, decompresses each chunk and hands the bytes to the NBT codec. The
//! fixtures it produces are committed, which means the tests run without a game installation.

use std::io::Read;

use ds_nbt::{NbtError, Tag, read_named_root};

/// The header of a region file: 4 KiB of chunk locations, then 4 KiB of timestamps.
pub const SECTOR: usize = 4096;
/// Region files address at most 1024 chunks.
pub const CHUNKS_PER_REGION_FILE: usize = 1024;

/// How a chunk's payload is compressed inside the region file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compression {
    /// Deflate with a gzip header (type 1).
    Gzip,
    /// Deflate with a zlib header (type 2).
    Zlib,
    /// No compression (type 3).
    None,
    /// A type this build does not know, kept so the caller can report it instead of guessing.
    Unknown(u8),
}

impl Compression {
    fn from_id(id: u8) -> Self {
        match id {
            1 => Compression::Gzip,
            2 => Compression::Zlib,
            3 => Compression::None,
            other => Compression::Unknown(other),
        }
    }
}

/// Everything that can be wrong with a region file.
#[derive(Debug)]
pub enum TraceError {
    /// The file is too short to hold a region header.
    TruncatedHeader,
    /// A chunk location points outside the file.
    BadOffset { chunk: usize, offset: usize },
    /// A chunk claims a length that does not fit.
    BadLength { chunk: usize, length: u32 },
    /// Decompression failed.
    Inflate { chunk: usize },
    /// The decompressed bytes are not NBT.
    Nbt { chunk: usize, source: NbtError },
    /// A compression type this build does not implement.
    UnsupportedCompression { chunk: usize, id: u8 },
    /// Filesystem trouble, with the path for a useful message.
    Io {
        path: String,
        source: std::io::Error,
    },
}

impl std::fmt::Display for TraceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TraceError::TruncatedHeader => write!(f, "region file shorter than its 8 KiB header"),
            TraceError::BadOffset { chunk, offset } => {
                write!(
                    f,
                    "chunk {chunk} points at byte {offset}, past the end of the file"
                )
            }
            TraceError::BadLength { chunk, length } => {
                write!(f, "chunk {chunk} claims {length} bytes, which does not fit")
            }
            TraceError::Inflate { chunk } => write!(f, "chunk {chunk} did not decompress"),
            TraceError::Nbt { chunk, source } => {
                write!(f, "chunk {chunk} is not valid NBT: {source}")
            }
            TraceError::UnsupportedCompression { chunk, id } => {
                write!(
                    f,
                    "chunk {chunk} uses compression type {id}, which is not implemented here"
                )
            }
            TraceError::Io { path, source } => write!(f, "{path}: {source}"),
        }
    }
}

impl std::error::Error for TraceError {}

/// One chunk as it sits in the region file.
#[derive(Debug, Clone)]
pub struct RawChunk {
    /// Region-local chunk index, `x + z * 32`.
    pub index: usize,
    /// How the payload was compressed.
    pub compression: Compression,
    /// Decompressed NBT bytes.
    pub nbt: Vec<u8>,
}

/// A location table entry: sector offset and sector count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Location {
    pub offset: usize,
    pub sectors: usize,
}

impl Location {
    /// Whether this slot holds a chunk. Vanilla leaves unused slots zeroed.
    #[must_use]
    pub fn is_present(&self) -> bool {
        self.offset != 0 && self.sectors != 0
    }
}

/// Parse the 4 KiB location table.
#[must_use]
pub fn read_locations(bytes: &[u8]) -> Vec<Location> {
    let mut out = Vec::with_capacity(CHUNKS_PER_REGION_FILE);
    for index in 0..CHUNKS_PER_REGION_FILE {
        let base = index * 4;
        let entry = u32::from_be_bytes([
            bytes[base],
            bytes[base + 1],
            bytes[base + 2],
            bytes[base + 3],
        ]);
        out.push(Location {
            offset: (entry >> 8) as usize,
            sectors: (entry & 0xff) as usize,
        });
    }
    out
}

/// Read every chunk in a region file.
pub fn read_region(bytes: &[u8]) -> Result<Vec<RawChunk>, TraceError> {
    if bytes.len() < 2 * SECTOR {
        return Err(TraceError::TruncatedHeader);
    }
    let mut chunks = Vec::new();
    for (index, location) in read_locations(bytes).iter().enumerate() {
        if !location.is_present() {
            continue;
        }
        let start = location.offset * SECTOR;
        if start + 5 > bytes.len() {
            return Err(TraceError::BadOffset {
                chunk: index,
                offset: start,
            });
        }
        let length = u32::from_be_bytes([
            bytes[start],
            bytes[start + 1],
            bytes[start + 2],
            bytes[start + 3],
        ]) as usize;
        if length < 1 || start + 4 + length > bytes.len() {
            return Err(TraceError::BadLength {
                chunk: index,
                length: length as u32,
            });
        }
        let compression = Compression::from_id(bytes[start + 4]);
        let payload = &bytes[start + 5..start + 4 + length];
        let nbt = match compression {
            Compression::Gzip => {
                let mut out = Vec::new();
                flate2::read::GzDecoder::new(payload)
                    .read_to_end(&mut out)
                    .map_err(|_| TraceError::Inflate { chunk: index })?;
                out
            }
            Compression::Zlib => {
                let mut out = Vec::new();
                flate2::read::ZlibDecoder::new(payload)
                    .read_to_end(&mut out)
                    .map_err(|_| TraceError::Inflate { chunk: index })?;
                out
            }
            Compression::None => payload.to_vec(),
            Compression::Unknown(id) => {
                return Err(TraceError::UnsupportedCompression { chunk: index, id });
            }
        };
        chunks.push(RawChunk {
            index,
            compression,
            nbt,
        });
    }
    Ok(chunks)
}

/// Decode a chunk's NBT.
pub fn decode_chunk(chunk: &RawChunk) -> Result<(String, Tag), TraceError> {
    read_named_root(&chunk.nbt).map_err(|source| TraceError::Nbt {
        chunk: chunk.index,
        source,
    })
}

/// Read a region file from disk.
pub fn read_region_file(path: &std::path::Path) -> Result<Vec<RawChunk>, TraceError> {
    let bytes = std::fs::read(path).map_err(|source| TraceError::Io {
        path: path.display().to_string(),
        source,
    })?;
    read_region(&bytes)
}

/// The observations a chunk contributes to the differential harness: one `path = value` pair per fact
/// worth comparing, in a stable order so two runs produce identical fixtures.
#[must_use]
pub fn observations(chunk_x: i32, chunk_z: i32, root: &Tag) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    {
        let mut push = |key: &str, value: String| {
            out.push((format!("chunk/{chunk_x}/{chunk_z}/{key}"), value));
        };
        if let Some(Tag::Int(version)) = root.get("DataVersion") {
            push("data_version", version.to_string());
        }
        if let Some(Tag::Int(x)) = root.get("xPos") {
            push("x_pos", x.to_string());
        }
        if let Some(Tag::Int(z)) = root.get("zPos") {
            push("z_pos", z.to_string());
        }
        if let Some(Tag::Long(inhabited)) = root.get("InhabitedTime") {
            push("inhabited_time", inhabited.to_string());
        }
        if let Some(Tag::String(status)) = root.get("Status") {
            push("status", status.clone());
        }
        if let Some(Tag::List(sections)) = root.get("sections") {
            push("sections", sections.len().to_string());
            for (index, section) in sections.iter().enumerate() {
                if let Some(Tag::Byte(y)) = section.get("Y") {
                    push(&format!("section/{index}/y"), y.to_string());
                }
                if section.get("block_states").is_some() {
                    push(
                        &format!("section/{index}/has_block_states"),
                        "true".to_owned(),
                    );
                }
                if let Some(Tag::List(states)) =
                    section.get("biomes").and_then(|b| b.get("palette"))
                {
                    push(
                        &format!("section/{index}/biome_palette"),
                        states.len().to_string(),
                    );
                }
            }
        }
    }
    out
}
