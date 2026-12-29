//! Decode a vanilla chunk into block states.
//!
//! The NBT layer says a chunk is a tree; this says what the tree means: sections of 16x16x16 blocks,
//! each with a palette of block states and a packed array of palette indices. It is the piece that turns
//! "we can read the file" into "we can read the world", and it is tested against chunks the official
//! server wrote rather than against chunks we made ourselves.
//!
//! Two details of the format matter and are easy to get wrong:
//!
//! - the palette index width is at least four bits, even when the palette holds two entries;
//! - the packed values do not straddle a `long`: each `i64` holds `64 / bits` entries and the unused high
//!   bits of every long are padding, not the start of the next value.

use std::collections::BTreeMap;

use ds_nbt::Tag;

/// One block state: a block name and its properties.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockState {
    pub name: String,
    pub properties: BTreeMap<String, String>,
}

/// A 16x16x16 section of blocks, decoded into palette indices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// Section index in the vertical direction, as the file stores it.
    pub y: i8,
    /// The palette the indices refer to.
    pub palette: Vec<BlockState>,
    /// 4096 palette indices, in `y * 256 + z * 16 + x` order.
    pub blocks: Vec<u16>,
    /// Whether the section stored no data because it is one repeated block.
    pub uniform: bool,
}

impl Section {
    /// The block state at a local position.
    #[must_use]
    pub fn state_at(&self, x: i32, y: i32, z: i32) -> &BlockState {
        let index = self.blocks[(y * 256 + z * 16 + x) as usize];
        &self.palette[index as usize]
    }

    /// The block name at a local position.
    #[must_use]
    pub fn name_at(&self, x: i32, y: i32, z: i32) -> &str {
        &self.state_at(x, y, z).name
    }

    /// Whether every block in the section is the same.
    #[must_use]
    pub fn is_uniform(&self) -> bool {
        self.palette.len() == 1
    }
}

/// Everything that can be wrong with a chunk's sections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChunkError {
    /// The chunk has no `sections` list.
    NoSections,
    /// A section has no `block_states`.
    NoBlockStates { section: usize },
    /// A section has no palette.
    NoPalette { section: usize },
    /// A palette index points past the end of its palette.
    IndexOutOfRange {
        section: usize,
        index: u16,
        palette: usize,
    },
    /// A packed array is shorter than the indices it has to hold.
    ShortData {
        section: usize,
        have: usize,
        need: usize,
    },
    /// A palette entry is none of the shapes a block state is written in.
    BadPaletteEntry { section: usize },
}

impl std::fmt::Display for ChunkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ChunkError::NoSections => write!(f, "the chunk has no sections"),
            ChunkError::NoBlockStates { section } => {
                write!(f, "section {section} has no block_states")
            }
            ChunkError::NoPalette { section } => write!(f, "section {section} has no palette"),
            ChunkError::IndexOutOfRange {
                section,
                index,
                palette,
            } => {
                write!(
                    f,
                    "section {section} index {index} is outside a palette of {palette}"
                )
            }
            ChunkError::ShortData {
                section,
                have,
                need,
            } => {
                write!(f, "section {section} has {have} longs, needs {need}")
            }
            ChunkError::BadPaletteEntry { section } => {
                write!(
                    f,
                    "section {section} has a palette entry that is not a block state"
                )
            }
        }
    }
}

impl std::error::Error for ChunkError {}

/// Bits per palette index: at least four, and enough for the palette size.
#[must_use]
pub fn bits_for_palette(palette_len: usize) -> u32 {
    let needed = match palette_len {
        0 | 1 => 0,
        n => usize::BITS
            .checked_sub((n - 1).leading_zeros())
            .unwrap_or(4)
            .max(4),
    };
    needed.max(4)
}

/// How many palette indices fit in one `i64` at this width.
#[must_use]
pub fn entries_per_long(bits: u32) -> usize {
    (64 / bits) as usize
}

/// Read one palette entry.
///
/// 26.4.1 writes three shapes into the same palette, sometimes in the same section:
///
/// - a bare string: the block name, with its default state implied (`"minecraft:stone"`);
/// - a compound whose only key is empty: the same thing, spelled as a map (`{"": "minecraft:air"}`);
/// - a compound with `id` and `properties`: a block whose state is not the default.
///
/// Older versions used `Name` and `Properties` instead, and those are accepted too, so the decoder covers
/// the versions a matrix would compare rather than only the one it was written against.
fn read_entry(entry: &Tag) -> Option<BlockState> {
    if let Tag::String(name) = entry {
        return Some(BlockState {
            name: name.clone(),
            properties: BTreeMap::new(),
        });
    }
    let name = ["id", "Name", ""]
        .into_iter()
        .find_map(|key| match entry.get(key) {
            Some(Tag::String(name)) => Some(name.clone()),
            _ => None,
        })?;
    let mut properties = BTreeMap::new();
    let properties_tag = entry.get("properties").or_else(|| entry.get("Properties"));
    if let Some(Tag::Compound(map)) = properties_tag {
        for (key, value) in map {
            if let Tag::String(value) = value {
                properties.insert(key.clone(), value.clone());
            }
        }
    }
    Some(BlockState { name, properties })
}

fn read_palette(tag: &Tag, section: usize) -> Result<Vec<BlockState>, ChunkError> {
    let Tag::List(list) = tag else {
        return Err(ChunkError::NoPalette { section });
    };
    let mut palette = Vec::with_capacity(list.len());
    for entry in list {
        palette.push(read_entry(entry).ok_or(ChunkError::BadPaletteEntry { section })?);
    }
    Ok(palette)
}

/// Decode every section of a chunk.
pub fn decode_chunk(root: &Tag) -> Result<Vec<Section>, ChunkError> {
    let Some(Tag::List(list)) = root.get("sections") else {
        return Err(ChunkError::NoSections);
    };
    let mut sections = Vec::with_capacity(list.len());
    for (index, entry) in list.iter().enumerate() {
        let y = match entry.get("Y") {
            Some(Tag::Byte(y)) => *y,
            _ => 0,
        };
        let block_states = entry
            .get("block_states")
            .ok_or(ChunkError::NoBlockStates { section: index })?;
        let palette_tag = block_states
            .get("palette")
            .ok_or(ChunkError::NoPalette { section: index })?;
        let palette = read_palette(palette_tag, index)?;
        let data: &[i64] = match block_states.get("data") {
            Some(Tag::LongArray(values)) => values,
            _ => &[],
        };

        let mut blocks = vec![0_u16; 4096];
        if palette.len() > 1 {
            let bits = bits_for_palette(palette.len());
            let per_long = entries_per_long(bits);
            let need = 4096_usize.div_ceil(per_long);
            if data.len() < need {
                return Err(ChunkError::ShortData {
                    section: index,
                    have: data.len(),
                    need,
                });
            }
            let mask = (1_u64 << bits) - 1;
            for (position, slot) in blocks.iter_mut().enumerate() {
                let long_index = position / per_long;
                let offset = (position % per_long) as u32 * bits;
                let value = ((data[long_index] as u64) >> offset) & mask;
                let value = value as u16;
                if usize::from(value) >= palette.len() {
                    return Err(ChunkError::IndexOutOfRange {
                        section: index,
                        index: value,
                        palette: palette.len(),
                    });
                }
                *slot = value;
            }
        }

        sections.push(Section {
            y,
            palette,
            blocks,
            uniform: data.is_empty(),
        });
    }
    Ok(sections)
}

/// The world-surface heightmap of a chunk: 256 entries, `z * 16 + x`, in world coordinates.
#[must_use]
pub fn world_surface_heightmap(root: &Tag) -> Option<Vec<i16>> {
    let heights = root
        .get("Heightmaps")
        .or_else(|| root.get("heightmaps"))?
        .get("WORLD_SURFACE")?;
    let Tag::LongArray(values) = heights else {
        return None;
    };
    let floor = i32::from(lowest_section_y(root)?) * 16;
    // Nine bits per entry, packed without straddling a long: seven entries per long.
    let per_long = 7_usize;
    let mut out = Vec::with_capacity(256);
    for position in 0..256_usize {
        let long_index = position / per_long;
        let offset = (position % per_long) as u32 * 9;
        let value = ((*values.get(long_index)? as u64) >> offset) & 0x1ff;
        // The stored value is relative to the bottom of the world, not an absolute y: a value of 160 in a
        // world that starts at -64 is the block at y = 96. Reading it as absolute puts the surface 64
        // blocks too high, which is exactly the kind of quiet wrongness a heightmap cross-check catches.
        out.push((value as i32 + floor) as i16);
    }
    Some(out)
}

/// The lowest section index a chunk stores, which is where its world floor sits.
#[must_use]
pub fn lowest_section_y(root: &Tag) -> Option<i8> {
    let mut lowest: Option<i8> = None;
    if let Some(Tag::List(sections)) = root.get("sections") {
        for entry in sections {
            if let Some(Tag::Byte(y)) = entry.get("Y") {
                lowest = Some(lowest.map_or(*y, |current| current.min(*y)));
            }
        }
    }
    lowest
}

/// A section by its Y index.
#[must_use]
pub fn section_at(sections: &[Section], y: i8) -> Option<&Section> {
    sections.iter().find(|section| section.y == y)
}
