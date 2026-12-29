//! Compare decoded chunks block by block, and decode a whole region to measure what it costs.
//!
//! Parity needs a number, not an impression. "Our terrain looks like vanilla" is not a claim a test can
//! fail; "of the 1024 chunks in this region, 0 match block for block, and the first difference is at
//! y = 95 where vanilla has grass and we have stone" is. This crate is the thing that produces the second
//! kind of sentence: a fingerprint per chunk for counting matches, and a first-difference locator for
//! explaining a miss.

use ds_chunk::{BlockState, Section, decode_chunk};
use ds_nbt::Tag;
use ds_trace::RawChunk;

/// Where two chunks first disagree, and what each side has there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub left: BlockState,
    pub right: BlockState,
}

/// The result of comparing two chunks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comparison {
    /// How many block positions hold different states.
    pub differing: usize,
    /// The first difference in `y`, then `z`, then `x` order, so the report is stable between runs.
    pub first: Option<Difference>,
}

impl Comparison {
    /// Whether the two chunks are identical block for block.
    #[must_use]
    pub fn matches(&self) -> bool {
        self.differing == 0
    }
}

const AIR: &str = "minecraft:air";

fn air() -> BlockState {
    BlockState {
        name: AIR.to_string(),
        properties: std::collections::BTreeMap::new(),
    }
}

fn state_at(sections: &[Section], x: i32, y: i32, z: i32) -> BlockState {
    let section_y = y.div_euclid(16);
    let local_y = y.rem_euclid(16);
    ds_chunk::section_at(sections, section_y as i8)
        .map_or_else(air, |section| section.state_at(x, local_y, z).clone())
}

/// Compare two chunks of sections position by position.
#[must_use]
pub fn compare(left: &[Section], right: &[Section]) -> Comparison {
    let mut differing = 0_usize;
    let mut first: Option<Difference> = None;
    for section in left {
        for y in 0..16 {
            for z in 0..16 {
                for x in 0..16 {
                    let world_y = i32::from(section.y) * 16 + y;
                    let a = section.state_at(x, y, z);
                    let b = state_at(right, x, world_y, z);
                    if *a != b {
                        differing += 1;
                        if first.is_none() {
                            first = Some(Difference {
                                x,
                                y: world_y,
                                z,
                                left: a.clone(),
                                right: b,
                            });
                        }
                    }
                }
            }
        }
    }
    // Sections the right side has that the left side does not are still differences: a taller chunk is
    // not equal to a shorter one just because every position the left side stores happens to agree.
    for section in right {
        if left.iter().any(|ours| ours.y == section.y) {
            continue;
        }
        for y in 0..16 {
            for z in 0..16 {
                for x in 0..16 {
                    let state = section.state_at(x, y, z);
                    if state.name == AIR {
                        continue;
                    }
                    differing += 1;
                    if first.is_none() {
                        first = Some(Difference {
                            x,
                            y: i32::from(section.y) * 16 + y,
                            z,
                            left: air(),
                            right: state.clone(),
                        });
                    }
                }
            }
        }
    }
    Comparison { differing, first }
}

/// A 64-bit FNV-1a fingerprint of a chunk's blocks.
///
/// Names and properties are hashed in place order, so two chunks with the same blocks in the same places
/// produce the same fingerprint and a one-block change produces a different one. This is a comparison
/// aid, not a cryptographic hash: it is chosen for being cheap enough to run over a whole region.
#[must_use]
pub fn fingerprint(sections: &[Section]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for section in sections {
        hash ^= u64::from(section.y as u8);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        for index in &section.blocks {
            let state = &section.palette[usize::from(*index)];
            for byte in state.name.as_bytes() {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            }
            for (key, value) in &state.properties {
                for byte in key.as_bytes().iter().chain(value.as_bytes()) {
                    hash ^= u64::from(*byte);
                    hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
                }
            }
        }
    }
    hash
}

/// A chunk decoded out of a region file, with the world coordinates it belongs to.
#[derive(Debug, Clone)]
pub struct DecodedChunk {
    pub x: i32,
    pub z: i32,
    pub sections: Vec<Section>,
}

/// Everything that can go wrong turning region bytes into sections.
#[derive(Debug)]
pub enum Error {
    /// The region file itself could not be read.
    Region(ds_trace::TraceError),
    /// The chunk's NBT was readable but its sections were not.
    Sections(ds_chunk::ChunkError),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Region(error) => write!(f, "region: {error}"),
            Error::Sections(error) => write!(f, "sections: {error}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<ds_trace::TraceError> for Error {
    fn from(source: ds_trace::TraceError) -> Self {
        Error::Region(source)
    }
}

impl From<ds_chunk::ChunkError> for Error {
    fn from(source: ds_chunk::ChunkError) -> Self {
        Error::Sections(source)
    }
}

fn coordinates(root: &Tag) -> (i32, i32) {
    let read = |key: &str| match root.get(key) {
        Some(ds_nbt::Tag::Int(value)) => *value,
        _ => 0,
    };
    (read("xPos"), read("zPos"))
}

/// Decode every chunk in a region.
pub fn decode_region(chunks: &[RawChunk]) -> Result<Vec<DecodedChunk>, Error> {
    let mut out = Vec::with_capacity(chunks.len());
    for chunk in chunks {
        let (_, root) = ds_trace::decode_chunk(chunk)?;
        let (x, z) = coordinates(&root);
        out.push(DecodedChunk {
            x,
            z,
            sections: decode_chunk(&root)?,
        });
    }
    Ok(out)
}
