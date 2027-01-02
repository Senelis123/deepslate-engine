//! Structures: the game's jigsaw assembly, read from its own data and classes.
//!
//! A structure is not a feature. A feature draws positions and writes blocks where it lands; a structure is
//! decided per grid cell before the chunk exists, assembled out of template pieces joined at jigsaw blocks,
//! and then placed piece by piece into the chunk's own writable area. Trial chambers are the overworld's
//! largest structure and the one this crate builds first.
//!
//! Every number here is the game's: the placement grid, the draw order, the transforms and the processors are
//! read from the shipped jar (`structure/structures/JigsawStructure`, `structure/pools/JigsawPlacement`,
//! `structure/templatesystem/StructureTemplate`) and the template and pool data comes from the same jar's
//! data pack.

pub mod generate;
mod jigsaw;
pub mod mineshaft;
mod place;
mod pool;
pub mod stronghold;
mod template;

pub use jigsaw::{Piece, Start};
pub use place::Beard;
pub use pool::{Element, Processor};
pub use template::{Jigsaw, Joint, Template};

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ds_json::Value;
use ds_noise::legacy::LegacyRandom;

use crate::feature_stage::World;

/// An inclusive block box, the shape every bounding box in the game's structure code takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BBox {
    /// Lowest x, inclusive.
    pub min_x: i32,
    /// Lowest y, inclusive.
    pub min_y: i32,
    /// Lowest z, inclusive.
    pub min_z: i32,
    /// Highest x, inclusive.
    pub max_x: i32,
    /// Highest y, inclusive.
    pub max_y: i32,
    /// Highest z, inclusive.
    pub max_z: i32,
}

impl BBox {
    /// The box between two corners, in either order.
    #[must_use]
    pub fn from_corners(a: [i32; 3], b: [i32; 3]) -> Self {
        Self {
            min_x: a[0].min(b[0]),
            min_y: a[1].min(b[1]),
            min_z: a[2].min(b[2]),
            max_x: a[0].max(b[0]),
            max_y: a[1].max(b[1]),
            max_z: a[2].max(b[2]),
        }
    }

    /// Whether a block position is inside, edges included.
    #[must_use]
    pub fn contains(&self, p: [i32; 3]) -> bool {
        p[0] >= self.min_x
            && p[0] <= self.max_x
            && p[1] >= self.min_y
            && p[1] <= self.max_y
            && p[2] >= self.min_z
            && p[2] <= self.max_z
    }

    /// Whether two boxes share any block.
    #[must_use]
    pub fn intersects(&self, other: &Self) -> bool {
        self.min_x <= other.max_x
            && self.max_x >= other.min_x
            && self.min_y <= other.max_y
            && self.max_y >= other.min_y
            && self.min_z <= other.max_z
            && self.max_z >= other.min_z
    }

    /// The same box shifted.
    #[must_use]
    pub fn moved(&self, d: [i32; 3]) -> Self {
        Self {
            min_x: self.min_x + d[0],
            min_y: self.min_y + d[1],
            min_z: self.min_z + d[2],
            max_x: self.max_x + d[0],
            max_y: self.max_y + d[1],
            max_z: self.max_z + d[2],
        }
    }

    /// The box grown by `r` in every direction.
    #[must_use]
    pub fn inflated(&self, r: i32) -> Self {
        Self {
            min_x: self.min_x - r,
            min_y: self.min_y - r,
            min_z: self.min_z - r,
            max_x: self.max_x + r,
            max_y: self.max_y + r,
            max_z: self.max_z + r,
        }
    }

    /// Grow this box to hold another one.
    pub fn encapsulate(&mut self, other: &Self) {
        self.min_x = self.min_x.min(other.min_x);
        self.min_y = self.min_y.min(other.min_y);
        self.min_z = self.min_z.min(other.min_z);
        self.max_x = self.max_x.max(other.max_x);
        self.max_y = self.max_y.max(other.max_y);
        self.max_z = self.max_z.max(other.max_z);
    }

    /// The block the game calls the box's centre, which is `min + (span + 1) / 2` per axis.
    #[must_use]
    pub fn center(&self) -> [i32; 3] {
        [
            self.min_x + (self.max_x - self.min_x + 1) / 2,
            self.min_y + (self.max_y - self.min_y + 1) / 2,
            self.min_z + (self.max_z - self.min_z + 1) / 2,
        ]
    }

    /// How tall the box is, in blocks.
    #[must_use]
    pub fn y_span(&self) -> i32 {
        self.max_y - self.min_y + 1
    }
}

/// The game's four quarter turns about the y axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rotation {
    /// No turn.
    None,
    /// A quarter turn clockwise seen from above.
    Clockwise90,
    /// A half turn.
    Clockwise180,
    /// A quarter turn anticlockwise seen from above.
    CounterClockwise90,
}

/// The four rotations in the order `Rotation.values()` gives them, which is the order every shuffle and draw
/// indexes into.
pub const ROTATIONS: [Rotation; 4] = [
    Rotation::None,
    Rotation::Clockwise90,
    Rotation::Clockwise180,
    Rotation::CounterClockwise90,
];

impl Rotation {
    /// The rotation at an index in `Rotation.values()`.
    #[must_use]
    pub fn from_index(index: u32) -> Self {
        ROTATIONS[(index % 4) as usize]
    }

    /// The index in `Rotation.values()`.
    #[must_use]
    pub fn index(self) -> usize {
        match self {
            Self::None => 0,
            Self::Clockwise90 => 1,
            Self::Clockwise180 => 2,
            Self::CounterClockwise90 => 3,
        }
    }

    /// The rotation the game names this one by in saved data and in templates.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Clockwise90 => "clockwise_90",
            Self::Clockwise180 => "180",
            Self::CounterClockwise90 => "counterclockwise_90",
        }
    }

    /// A template position under this rotation, with the pivot at the origin.
    #[must_use]
    pub fn transform(self, p: [i32; 3]) -> [i32; 3] {
        match self {
            Self::None => p,
            Self::Clockwise90 => [-p[2], p[1], p[0]],
            Self::Clockwise180 => [-p[0], p[1], -p[2]],
            Self::CounterClockwise90 => [p[2], p[1], -p[0]],
        }
    }

    /// A direction under this rotation.
    #[must_use]
    pub fn direction(self, d: Direction) -> Direction {
        match self {
            Self::None => d,
            Self::Clockwise90 => d.clockwise(),
            Self::Clockwise180 => d.clockwise().clockwise(),
            Self::CounterClockwise90 => d.clockwise().clockwise().clockwise(),
        }
    }
}

/// The six directions, named the way block states name them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Down.
    Down,
    /// Up.
    Up,
    /// North, towards negative z.
    North,
    /// South, towards positive z.
    South,
    /// West, towards negative x.
    West,
    /// East, towards positive x.
    East,
}

impl Direction {
    /// The direction a block state names, when it names one.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "down" => Self::Down,
            "up" => Self::Up,
            "north" => Self::North,
            "south" => Self::South,
            "west" => Self::West,
            "east" => Self::East,
            _ => return None,
        })
    }

    /// The name a block state uses for it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Down => "down",
            Self::Up => "up",
            Self::North => "north",
            Self::South => "south",
            Self::West => "west",
            Self::East => "east",
        }
    }

    /// The step this direction moves, as a block offset.
    #[must_use]
    pub fn step(self) -> [i32; 3] {
        match self {
            Self::Down => [0, -1, 0],
            Self::Up => [0, 1, 0],
            Self::North => [0, 0, -1],
            Self::South => [0, 0, 1],
            Self::West => [-1, 0, 0],
            Self::East => [1, 0, 0],
        }
    }

    /// The step along y only, which is what a jigsaw's front adds to a piece's height.
    #[must_use]
    pub fn step_y(self) -> i32 {
        self.step()[1]
    }

    /// The opposite direction.
    #[must_use]
    pub fn opposite(self) -> Self {
        match self {
            Self::Down => Self::Up,
            Self::Up => Self::Down,
            Self::North => Self::South,
            Self::South => Self::North,
            Self::West => Self::East,
            Self::East => Self::West,
        }
    }

    /// A quarter turn clockwise seen from above.
    #[must_use]
    pub fn clockwise(self) -> Self {
        match self {
            Self::North => Self::East,
            Self::East => Self::South,
            Self::South => Self::West,
            Self::West => Self::North,
            other => other,
        }
    }

    /// Whether the direction lies in the horizontal plane.
    #[must_use]
    pub fn horizontal(self) -> bool {
        !matches!(self, Self::Up | Self::Down)
    }

    /// The axis this direction runs along, as a block state names it.
    #[must_use]
    pub fn axis(self) -> &'static str {
        match self {
            Self::Up | Self::Down => "y",
            Self::East | Self::West => "x",
            Self::North | Self::South => "z",
        }
    }
}

/// `Mth.getSeed`: the seed a position gives, which is what a position-seeded draw starts from.
#[must_use]
pub fn mth_seed(p: [i32; 3]) -> i64 {
    let x = i64::from(p[0].wrapping_mul(3_129_871));
    let z = i64::from(p[2]).wrapping_mul(116_129_781);
    let i = x ^ z ^ i64::from(p[1]);
    i.wrapping_mul(i)
        .wrapping_mul(42_317_861)
        .wrapping_add(i.wrapping_mul(11))
        >> 16
}

/// The draws the structure code makes on top of the plain legacy source.
pub trait StructureRandom {
    /// `setLargeFeatureWithSalt`: the seed a grid cell's structure draws from.
    fn set_large_feature_with_salt(&mut self, seed: i64, x: i32, z: i32, salt: i32);
    /// A draw in `[origin, origin + bound)`.
    fn next_int_bound(&mut self, bound: i32) -> i32;
    /// The index of a weighted pick, the way `WeightedList.getRandomOrThrow` draws it.
    fn next_weighted(&mut self, total_weight: i32) -> i32;
}

impl StructureRandom for LegacyRandom {
    fn set_large_feature_with_salt(&mut self, seed: i64, x: i32, z: i32, salt: i32) {
        let result = i64::from(x)
            .wrapping_mul(341_873_128_712)
            .wrapping_add(i64::from(z).wrapping_mul(132_897_987_541))
            .wrapping_add(seed)
            .wrapping_add(i64::from(salt));
        self.set_seed(result);
    }

    fn next_int_bound(&mut self, bound: i32) -> i32 {
        self.next_int_bounded(bound)
    }

    fn next_weighted(&mut self, total_weight: i32) -> i32 {
        self.next_int_bounded(total_weight)
    }
}

/// Shuffle a list the way `Util.shuffle` does, which is `Collections.shuffle` over the same source.
pub fn shuffle<T>(list: &mut [T], random: &mut LegacyRandom) {
    let mut i = list.len();
    while i > 1 {
        let j = random.next_int_bound(i as i32) as usize;
        list.swap(i - 1, j);
        i -= 1;
    }
}

/// A shuffled copy of a list.
#[must_use]
pub fn shuffled_copy<T: Clone>(list: &[T], random: &mut LegacyRandom) -> Vec<T> {
    let mut copy = list.to_vec();
    shuffle(&mut copy, random);
    copy
}

/// What reading the structure data can go wrong with.
#[derive(Debug)]
pub enum Error {
    /// A file could not be read.
    Io(std::io::Error),
    /// A file was not the json it should be.
    Json(ds_json::JsonError),
    /// A template was not the nbt it should be.
    Nbt(ds_nbt::NbtError),
    /// A field the format requires is missing.
    Missing(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "reading a structure file: {error}"),
            Self::Json(error) => write!(f, "reading structure json: {error}"),
            Self::Nbt(error) => write!(f, "reading a template: {error}"),
            Self::Missing(what) => write!(f, "the structure data is missing {what}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<ds_json::JsonError> for Error {
    fn from(error: ds_json::JsonError) -> Self {
        Self::Json(error)
    }
}

impl From<ds_nbt::NbtError> for Error {
    fn from(error: ds_nbt::NbtError) -> Self {
        Self::Nbt(error)
    }
}

fn number(value: &Value, key: &str) -> Result<i64, Error> {
    match value.get(key) {
        Some(Value::Number(n)) => Ok(*n as i64),
        _ => Err(Error::Missing(key.to_owned())),
    }
}

fn text(value: &Value, key: &str) -> Result<String, Error> {
    match value.get(key) {
        Some(Value::String(s)) => Ok(s.clone()),
        _ => Err(Error::Missing(key.to_owned())),
    }
}

/// One structure set's grid: how far apart the cells are, how much of each cell is kept clear, and its salt.
#[derive(Debug, Clone, Copy)]
pub struct Grid {
    /// The cell size in chunks.
    pub spacing: i32,
    /// How many chunks at each edge of a cell a structure may not reach.
    pub separation: i32,
    /// The salt mixed into the cell's seed.
    pub salt: i32,
}

impl Grid {
    /// The chunk a grid cell puts its structure in.
    #[must_use]
    pub fn potential_chunk(&self, seed: i64, chunk_x: i32, chunk_z: i32) -> [i32; 2] {
        let cell_x = chunk_x.div_euclid(self.spacing);
        let cell_z = chunk_z.div_euclid(self.spacing);
        let mut random = LegacyRandom::new(0);
        random.set_large_feature_with_salt(seed, cell_x, cell_z, self.salt);
        let spread = self.spacing - self.separation;
        // `RandomSpreadType.LINEAR`: one draw per axis.
        let x = random.next_int_bound(spread);
        let z = random.next_int_bound(spread);
        [cell_x * self.spacing + x, cell_z * self.spacing + z]
    }

    /// Whether this chunk is the one its grid cell picked.
    #[must_use]
    pub fn is_structure_chunk(&self, seed: i64, chunk_x: i32, chunk_z: i32) -> bool {
        self.potential_chunk(seed, chunk_x, chunk_z) == [chunk_x, chunk_z]
    }
}

/// One structure's configuration, as its own json file gives it.
#[derive(Debug, Clone)]
pub struct StructureConfig {
    /// The pool the first piece is drawn from.
    pub start_pool: String,
    /// How deep the jigsaw may recurse.
    pub max_depth: i32,
    /// The lowest y the start height may take.
    pub min_height: i32,
    /// The highest y the start height may take.
    pub max_height: i32,
    /// How far from the centre a piece may be placed, horizontally.
    pub max_distance_horizontal: i32,
    /// How far from the centre a piece may be placed, vertically.
    pub max_distance_vertical: i32,
    /// How much of the world's height the structure must keep clear, at the bottom.
    pub padding_bottom: i32,
    /// How much of the world's height the structure must keep clear, at the top.
    pub padding_top: i32,
    /// Whether a piece's waterlogging is written.
    pub apply_waterlogging: bool,
    /// The pool aliases, which choose a variant per structure.
    pub aliases: Vec<pool::AliasBinding>,
}

impl StructureConfig {
    /// Read a structure's own json.
    pub fn load(path: &Path) -> Result<Self, Error> {
        let value = ds_json::parse(&std::fs::read_to_string(path)?)?;
        let start_height = value
            .get("start_height")
            .ok_or_else(|| Error::Missing("start_height".to_owned()))?;
        let min_height = height_bound(start_height, "min_inclusive")?;
        let max_height = height_bound(start_height, "max_inclusive")?;
        let max_distance = match value.get("max_distance_from_center") {
            Some(Value::Number(n)) => (*n as i32, *n as i32),
            Some(other) => (
                number(other, "horizontal")? as i32,
                other.get("vertical").map_or(Ok(128), |v| match v {
                    Value::Number(n) => Ok(*n as i32),
                    _ => Err(Error::Missing("vertical".to_owned())),
                })?,
            ),
            None => (80, 80),
        };
        let (padding_bottom, padding_top) = match value.get("dimension_padding") {
            Some(Value::Number(n)) => (*n as i32, *n as i32),
            Some(other) => (
                number(other, "bottom")? as i32,
                number(other, "top")? as i32,
            ),
            None => (0, 0),
        };
        let apply_waterlogging = !matches!(
            value.get("liquid_settings"),
            Some(Value::String(s)) if s == "ignore_waterlogging"
        );
        let aliases = match value.get("pool_aliases") {
            Some(Value::Array(list)) => list
                .iter()
                .map(pool::AliasBinding::load)
                .collect::<Result<Vec<_>, _>>()?,
            _ => Vec::new(),
        };
        Ok(Self {
            start_pool: text(&value, "start_pool")?,
            max_depth: number(&value, "size")? as i32,
            min_height,
            max_height,
            max_distance_horizontal: max_distance.0,
            max_distance_vertical: max_distance.1,
            padding_bottom,
            padding_top,
            apply_waterlogging,
            aliases,
        })
    }
}

fn height_bound(height: &Value, key: &str) -> Result<i32, Error> {
    let bound = height
        .get(key)
        .ok_or_else(|| Error::Missing(key.to_owned()))?;
    number(bound, "absolute").map(|value| value as i32)
}

/// Every piece of the trial-chambers structure, and the data the game assembles it from.
#[derive(Debug)]
pub struct Structures {
    /// The placement grid of the structure set that holds the structure.
    pub grid: Grid,
    /// The structure's own configuration.
    pub config: StructureConfig,
    /// The pools, by id.
    pub pools: BTreeMap<String, pool::Pool>,
    /// The templates, by id.
    pub templates: BTreeMap<String, Template>,
    /// The block tags a processor asks about.
    pub tags: BTreeMap<String, Vec<String>>,
    /// The world seed.
    pub seed: i64,
    /// The lowest block of the world.
    pub min_y: i32,
    /// The highest block of the world.
    pub max_y: i32,
    root: PathBuf,
}

impl Structures {
    /// Read the trial-chambers structure, its pools, its processors and its templates from a data pack.
    pub fn load(pack: &Path, seed: i64, min_y: i32, max_y: i32) -> Result<Self, Error> {
        let data = pack
            .parent()
            .map_or_else(|| pack.to_path_buf(), Path::to_path_buf);
        let structure = StructureConfig::load(&pack.join("structure/trial_chambers.json"))?;
        let set = ds_json::parse(&std::fs::read_to_string(
            pack.join("structure_set/trial_chambers.json"),
        )?)?;
        let placement = set
            .get("placement")
            .ok_or_else(|| Error::Missing("placement".to_owned()))?;
        let grid = Grid {
            spacing: number(placement, "spacing")? as i32,
            separation: number(placement, "separation")? as i32,
            salt: number(placement, "salt")? as i32,
        };
        let pools = pool::load_pools(&pack.join("template_pool"))?;
        let tags = pool::load_tags(&data.join("tags/block"))?;
        let templates = template::load_all(&data.join("structure"), &pools)?;
        Ok(Self {
            grid,
            config: structure,
            pools,
            templates,
            tags,
            seed,
            min_y,
            max_y,
            root: data,
        })
    }

    /// The templates' directory, for a caller that wants to read one itself.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }
}

/// The assembled starts, by the chunk that holds them: `None` is a cell whose start was asked for and refused.
type StartCache = std::cell::RefCell<BTreeMap<(i32, i32), Option<std::rc::Rc<Start>>>>;

/// The structure stage as a chunk pipeline wants it: the starts of the grid cells around a chunk, kept, so a
/// run over many chunks assembles each structure once instead of once per chunk that touches it.
#[derive(Debug)]
pub struct StructureStage {
    /// The structure's data.
    pub structures: Structures,
    /// The biome a structure's own position has to be in for it to exist.
    pub valid_biomes: Vec<String>,
    cache: StartCache,
}

impl StructureStage {
    /// Load the stage, with the biomes the structure accepts.
    pub fn load(
        pack: &Path,
        seed: i64,
        min_y: i32,
        max_y: i32,
        valid_biomes: Vec<String>,
    ) -> Result<Self, Error> {
        Ok(Self {
            structures: Structures::load(pack, seed, min_y, max_y)?,
            valid_biomes,
            cache: std::cell::RefCell::new(BTreeMap::new()),
        })
    }

    /// The start a chunk holds, assembled once and kept.
    fn start_at(
        &self,
        chunk_x: i32,
        chunk_z: i32,
        biome_at: &dyn Fn(i32, i32, i32) -> String,
    ) -> Option<std::rc::Rc<Start>> {
        if let Some(cached) = self.cache.borrow().get(&(chunk_x, chunk_z)) {
            return cached.clone();
        }
        let valid = |name: &str| self.valid_biomes.iter().any(|known| known == name);
        let start = self
            .structures
            .start_for(chunk_x, chunk_z, biome_at, &valid, &|_, _| 0)
            .map(std::rc::Rc::new);
        self.cache
            .borrow_mut()
            .insert((chunk_x, chunk_z), start.clone());
        start
    }

    /// Every start whose pieces reach a chunk, which is what the beard and the piece placement both need. The
    /// grid is what makes this cheap: only one chunk in each cell can hold a start, so the nine cells around the
    /// chunk are the whole search.
    #[must_use]
    pub fn starts_near(
        &self,
        chunk: [i32; 2],
        biome_at: &dyn Fn(i32, i32, i32) -> String,
    ) -> Vec<std::rc::Rc<Start>> {
        let spacing = self.structures.grid.spacing;
        let cell_x = chunk[0].div_euclid(spacing);
        let cell_z = chunk[1].div_euclid(spacing);
        let mut out = Vec::new();
        for dx in -1..=1 {
            for dz in -1..=1 {
                for offset_x in 0..spacing {
                    for offset_z in 0..spacing {
                        let candidate = [
                            (cell_x + dx) * spacing + offset_x,
                            (cell_z + dz) * spacing + offset_z,
                        ];
                        if !self.structures.grid.is_structure_chunk(
                            self.structures.seed,
                            candidate[0],
                            candidate[1],
                        ) {
                            continue;
                        }
                        if let Some(start) = self.start_at(candidate[0], candidate[1], biome_at)
                            && start.bbox.inflated(12).intersects(&BBox {
                                min_x: chunk[0] * 16,
                                min_y: start.bbox.min_y,
                                min_z: chunk[1] * 16,
                                max_x: chunk[0] * 16 + 15,
                                max_y: start.bbox.max_y,
                                max_z: chunk[1] * 16 + 15,
                            })
                        {
                            out.push(start);
                        }
                    }
                }
            }
        }
        out
    }

    /// The beard a chunk's terrain needs, from the starts that reach it.
    #[must_use]
    pub fn beard(&self, starts: &[std::rc::Rc<Start>], chunk: [i32; 2]) -> Option<Beard> {
        let refs: Vec<&Start> = starts.iter().map(std::rc::Rc::as_ref).collect();
        Beard::for_chunk(&refs, chunk)
    }

    /// Write the pieces of every start that reaches a chunk, in the order the game writes them.
    pub fn place(
        &self,
        world: &mut impl World,
        starts: &[std::rc::Rc<Start>],
        chunk_bbox: &BBox,
        random: &mut ds_noise::legacy::LegacyRandom,
    ) {
        for start in starts {
            self.structures
                .place_start(world, start, chunk_bbox, random);
        }
    }
}
