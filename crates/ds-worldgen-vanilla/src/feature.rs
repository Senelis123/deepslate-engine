//! The pack's features: what an ore is, where a placed feature asks for it, and which steps a biome runs.
//!
//! This module reads the pack and nothing else - a configured ore, a placed feature, a block tag and a biome's
//! feature steps. Running them is [`crate::feature_stage`], kept apart so that the reading can be tested against
//! the pack without a world.
//!
//! The shapes are the game's own, read from `OreFeature`, `FeaturePlacer` and the placement classes; the names here
//! follow the pack's json so that a file and a value can be held side by side.

use std::collections::BTreeMap;
use std::path::Path;

use crate::provider::FloatProvider;
pub use crate::provider::VerticalAnchor;

/// A block tag: the blocks a predicate matches, by id.
#[derive(Debug, Default, Clone)]
pub struct Tags {
    tags: BTreeMap<String, Vec<String>>,
}

impl Tags {
    /// Read every `tags/block/*.json` under a directory.
    ///
    /// # Errors
    ///
    /// Returns the file that would not read or parse.
    pub fn load(directory: &Path) -> Result<Self, String> {
        let mut tags = BTreeMap::new();
        // A directory that is not there is a mistake in the caller's paths, not an empty tag set: reading it as
        // empty would make every tag predicate fail and place nothing, which looks like a worldgen bug.
        let entries = std::fs::read_dir(directory)
            .map_err(|error| format!("{}: {error}", directory.display()))?;
        for entry in entries {
            let path = entry.map_err(|error| error.to_string())?.path();
            if path.extension().and_then(std::ffi::OsStr::to_str) != Some("json") {
                continue;
            }
            let name = path
                .file_stem()
                .and_then(std::ffi::OsStr::to_str)
                .unwrap_or_default();
            let text = std::fs::read_to_string(&path).map_err(|error| error.to_string())?;
            let value = ds_json::parse(&text).map_err(|error| format!("{error:?}"))?;
            let values = value
                .get("values")
                .and_then(ds_json::Value::as_array)
                .ok_or_else(|| format!("{name} has no values"))?;
            let mut blocks = Vec::new();
            for item in values {
                // An entry is either an id or an object naming one; a tag that names another tag keeps the
                // reference and is expanded once every tag has been read.
                let id = item.as_str().map(str::to_owned).or_else(|| {
                    item.get("id")
                        .and_then(ds_json::Value::as_str)
                        .map(str::to_owned)
                });
                if let Some(id) = id {
                    blocks.push(id);
                }
            }
            tags.insert(format!("minecraft:{name}"), blocks);
        }
        // A tag may name another tag, and the ore predicates use tags that do. Expanding them after the read keeps
        // a predicate from failing on a block that the outer tag covers through an inner one.
        let names: Vec<String> = tags.keys().cloned().collect();
        let mut resolved = BTreeMap::new();
        for name in names {
            let mut blocks = Vec::new();
            Self::expand(&tags, &name, &mut blocks, 0);
            resolved.insert(name, blocks);
        }
        Ok(Self { tags: resolved })
    }

    /// Collect the ids a tag covers, following a tag that names another tag.
    fn expand(
        tags: &BTreeMap<String, Vec<String>>,
        name: &str,
        into: &mut Vec<String>,
        depth: usize,
    ) {
        // A pack could name tags in a circle; a depth cap ends it without trusting the pack.
        if depth > 8 {
            return;
        }
        let Some(values) = tags.get(name) else {
            return;
        };
        for value in values {
            match value.strip_prefix('#') {
                Some(inner) => Self::expand(tags, inner, into, depth + 1),
                None => into.push(value.clone()),
            }
        }
    }

    /// Whether a block is in a tag.
    #[must_use]
    pub fn contains(&self, tag: &str, block: &str) -> bool {
        self.tags
            .get(tag)
            .is_some_and(|blocks| blocks.iter().any(|id| id == block))
    }
}

/// A block-state predicate from a target: the pack writes `tag_match` and `all_of` around it.
#[derive(Debug, Clone)]
pub enum Predicate {
    /// The block is in this tag.
    Tag(String),
    /// The block is exactly this one.
    Block(String),
    /// Every one of these holds.
    AllOf(Vec<Predicate>),
    /// One of these holds.
    AnyOf(Vec<Predicate>),
    /// The position's height is inside this range, which is how the pack keeps an ore to a depth.
    HeightMatch {
        /// The lowest height that passes.
        min: i32,
        /// The highest.
        max: i32,
    },
}

impl Predicate {
    /// Whether the block satisfies the predicate.
    #[must_use]
    pub fn test(&self, tags: &Tags, block: &str, y: i32) -> bool {
        match self {
            Predicate::Tag(tag) => tags.contains(tag, block),
            Predicate::Block(id) => id == block,
            Predicate::AllOf(items) => items.iter().all(|item| item.test(tags, block, y)),
            Predicate::AnyOf(items) => items.iter().any(|item| item.test(tags, block, y)),
            Predicate::HeightMatch { min, max } => y >= *min && y <= *max,
        }
    }

    /// Read a predicate from the pack's json.
    ///
    /// # Errors
    ///
    /// Returns the predicate type this code cannot read yet.
    pub fn parse(value: &ds_json::Value) -> Result<Self, String> {
        let kind = value
            .get("predicate_type")
            .and_then(ds_json::Value::as_str)
            .unwrap_or_default();
        match kind {
            "minecraft:tag_match" => Ok(Predicate::Tag(
                value
                    .get("tag")
                    .and_then(ds_json::Value::as_str)
                    .ok_or_else(|| "a tag match has no tag".to_owned())?
                    .to_owned(),
            )),
            "minecraft:height_match" => Ok(Predicate::HeightMatch {
                min: value
                    .get("min_inclusive")
                    .and_then(ds_json::Value::as_i64)
                    .unwrap_or(i64::from(i32::MIN)) as i32,
                max: value
                    .get("max_inclusive")
                    .and_then(ds_json::Value::as_i64)
                    .unwrap_or(i64::from(i32::MAX)) as i32,
            }),
            "minecraft:block_match" => Ok(Predicate::Block(
                value
                    .get("block")
                    .and_then(ds_json::Value::as_str)
                    .ok_or_else(|| "a block match has no block".to_owned())?
                    .to_owned(),
            )),
            "minecraft:any_of" => {
                let rules = value
                    .get("rules")
                    .and_then(ds_json::Value::as_array)
                    .ok_or_else(|| "an any_of has no rules".to_owned())?;
                Ok(Predicate::AnyOf(
                    rules
                        .iter()
                        .map(Self::parse)
                        .collect::<Result<Vec<_>, _>>()?,
                ))
            }
            "minecraft:all_of" => {
                let rules = value
                    .get("rules")
                    .and_then(ds_json::Value::as_array)
                    .ok_or_else(|| "an all_of has no rules".to_owned())?;
                let items = rules
                    .iter()
                    .map(Self::parse)
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(Predicate::AllOf(items))
            }
            other => Err(format!("{other} is not a block predicate this reads yet")),
        }
    }
}

/// One target of an ore: which blocks it may replace, and what it writes.
#[derive(Debug, Clone)]
pub struct OreTarget {
    /// The state written where the predicate holds.
    pub state: String,
    /// The blocks it may replace.
    pub predicate: Predicate,
}

/// A configured ore: a size, a discard chance and its targets.
#[derive(Debug, Clone)]
pub struct Ore {
    /// How many steps the vein takes.
    pub size: i32,
    /// The chance a block next to air is skipped, from `discard_chance_on_air_exposure`.
    pub discard_on_air: f32,
    /// What it writes, and where.
    pub targets: Vec<OreTarget>,
}

impl Ore {
    /// Read an ore from the pack's json.
    ///
    /// # Errors
    ///
    /// Returns the field that would not read.
    pub fn parse(value: &ds_json::Value) -> Result<Self, String> {
        let size = value
            .get("size")
            .and_then(ds_json::Value::as_i64)
            .ok_or_else(|| "an ore has no size".to_owned())? as i32;
        let discard = value
            .get("discard_chance_on_air_exposure")
            .and_then(ds_json::Value::as_f64)
            .unwrap_or(0.0) as f32;
        let targets = value
            .get("targets")
            .and_then(ds_json::Value::as_array)
            .ok_or_else(|| "an ore has no targets".to_owned())?;
        let mut out = Vec::with_capacity(targets.len());
        for target in targets {
            let state = target
                .get("state")
                .and_then(ds_json::Value::as_str)
                .ok_or_else(|| "an ore target has no state".to_owned())?
                .to_owned();
            let predicate = Predicate::parse(
                target
                    .get("target")
                    .ok_or_else(|| "an ore target has no predicate".to_owned())?,
            )?;
            out.push(OreTarget { state, predicate });
        }
        Ok(Self {
            size,
            discard_on_air: discard,
            targets: out,
        })
    }
}

/// Where a height provider draws from.
#[derive(Debug, Clone)]
pub enum HeightProvider {
    /// Evenly between two heights.
    Uniform {
        /// The lowest height.
        min: VerticalAnchor,
        /// The highest.
        max: VerticalAnchor,
    },
    /// Evenly, but with a flat top: the plateau is the width of the most likely band.
    Trapezoid {
        /// The lowest height.
        min: VerticalAnchor,
        /// The highest.
        max: VerticalAnchor,
        /// How wide the flat band is.
        plateau: i32,
    },
}

impl HeightProvider {
    /// Read a height provider from the pack's json.
    ///
    /// # Errors
    ///
    /// Returns the provider this code cannot read yet.
    pub fn parse(value: &ds_json::Value) -> Result<Self, String> {
        let kind = value
            .get("type")
            .and_then(ds_json::Value::as_str)
            .unwrap_or_default();
        let anchor = |key: &str| -> Result<VerticalAnchor, String> {
            crate::surface::parse_anchor(
                value
                    .get(key)
                    .ok_or_else(|| format!("a height provider has no {key}"))?,
            )
        };
        match kind {
            "minecraft:uniform" => Ok(HeightProvider::Uniform {
                min: anchor("min_inclusive")?,
                max: anchor("max_inclusive")?,
            }),
            "minecraft:trapezoid" => Ok(HeightProvider::Trapezoid {
                min: anchor("min_inclusive")?,
                max: anchor("max_inclusive")?,
                plateau: value
                    .get("plateau")
                    .and_then(ds_json::Value::as_i64)
                    .unwrap_or(0) as i32,
            }),
            other => Err(format!("{other} is not a height provider this reads yet")),
        }
    }
}

/// How many times a count modifier repeats a position.
#[derive(Debug, Clone)]
pub enum Count {
    /// Always this many.
    Constant(i32),
    /// Evenly between two numbers.
    Uniform {
        /// The fewest.
        min: i32,
        /// The most.
        max: i32,
    },
    /// One of these values, drawn by weight: `minecraft:weighted_list`, which is how the taiga counts its trees.
    Weighted(Vec<(i32, i32)>),
}

impl Count {
    /// Read a count from the pack's json, which writes either a number or a provider.
    ///
    /// # Errors
    ///
    /// Returns the provider this code cannot read yet.
    pub fn parse(value: &ds_json::Value) -> Result<Self, String> {
        if let Some(count) = value.as_i64() {
            return Ok(Count::Constant(count as i32));
        }
        let kind = value
            .get("type")
            .and_then(ds_json::Value::as_str)
            .unwrap_or_default();
        let field = |key: &str| -> Result<i32, String> {
            value
                .get(key)
                .and_then(ds_json::Value::as_i64)
                .map(|number| number as i32)
                .ok_or_else(|| format!("a count provider has no {key}"))
        };
        match kind {
            "minecraft:constant" => Ok(Count::Constant(field("value")?)),
            "minecraft:uniform" => Ok(Count::Uniform {
                min: field("min_inclusive")?,
                max: field("max_inclusive")?,
            }),
            "minecraft:weighted_list" => {
                let entries = value
                    .get("distribution")
                    .and_then(ds_json::Value::as_array)
                    .ok_or_else(|| "a weighted count has no distribution".to_owned())?;
                let mut out = Vec::with_capacity(entries.len());
                for entry in entries {
                    let data = entry
                        .get("data")
                        .and_then(ds_json::Value::as_i64)
                        .ok_or_else(|| "a weighted count entry has no data".to_owned())?
                        as i32;
                    let weight = entry
                        .get("weight")
                        .and_then(ds_json::Value::as_i64)
                        .ok_or_else(|| "a weighted count entry has no weight".to_owned())?
                        as i32;
                    out.push((data, weight));
                }
                Ok(Count::Weighted(out))
            }
            other => Err(format!("{other} is not a count provider this reads yet")),
        }
    }
}

/// A number a placement modifier draws, which the pack writes three ways.
#[derive(Debug, Clone)]
pub enum IntProvider {
    /// One value, every time.
    Constant(i32),
    /// A value between two inclusive bounds.
    Uniform { min: i32, max: i32 },
    /// A normal draw, clamped to a range.
    ClampedNormal {
        mean: f32,
        deviation: f32,
        min: i32,
        max: i32,
    },
}

impl IntProvider {
    /// Read a provider, which the pack writes as a bare number or as a typed object.
    ///
    /// # Errors
    ///
    /// Returns the provider this code cannot read yet.
    pub fn parse(value: &ds_json::Value) -> Result<Self, String> {
        if let Some(number) = value.as_f64() {
            return Ok(IntProvider::Constant(number as i32));
        }
        let kind = value
            .get("type")
            .and_then(ds_json::Value::as_str)
            .unwrap_or_default();
        let int = |key: &str| -> Result<i32, String> {
            value
                .get(key)
                .and_then(ds_json::Value::as_f64)
                .map(|number| number as i32)
                .ok_or_else(|| format!("an int provider has no {key}"))
        };
        match kind {
            "minecraft:constant" => Ok(IntProvider::Constant(int("value")?)),
            "minecraft:uniform" => Ok(IntProvider::Uniform {
                min: int("min_inclusive")?,
                max: int("max_inclusive")?,
            }),
            "minecraft:clamped_normal" => {
                let float = |key: &str| -> Result<f32, String> {
                    value
                        .get(key)
                        .and_then(ds_json::Value::as_f64)
                        .map(|number| number as f32)
                        .ok_or_else(|| format!("a clamped normal has no {key}"))
                };
                Ok(IntProvider::ClampedNormal {
                    mean: float("mean")?,
                    deviation: float("deviation")?,
                    min: int("min_inclusive")?,
                    max: int("max_inclusive")?,
                })
            }
            other => Err(format!("{other} is not an int provider this reads yet")),
        }
    }

    /// Draw a value, which is one draw for a uniform range and none for a constant.
    pub fn sample<R: crate::feature_stage::Draw>(&self, random: &mut R) -> i32 {
        match *self {
            IntProvider::Constant(value) => value,
            IntProvider::Uniform { min, max } => {
                min + random.next_int((max - min + 1) as u32) as i32
            }
            IntProvider::ClampedNormal {
                mean,
                deviation,
                min,
                max,
            } => {
                // The game clamps first and truncates after, so a negative draw rounds towards zero.
                let drawn = mean + random.next_gaussian() as f32 * deviation;
                drawn.clamp(min as f32, max as f32) as i32
            }
        }
    }
}

/// One entry of a `minecraft:simple_random_selector`: a feature and the scan that finds where it goes.
///
/// The dripstone configs are the only users: each entry scans up or down for a solid block, then steps one cell
/// back into the open space beside it. A selector whose entries are not that shape is refused rather than guessed.
#[derive(Debug, Clone)]
pub struct SelectorEntry {
    /// What the entry places.
    pub feature: Box<Feature>,
    /// Which way the scan looks: `-1` down, `1` up.
    pub direction: i32,
    /// How far it looks.
    pub max_steps: i32,
    /// The step taken after the scan finds its target, in y.
    pub offset_y: i32,
}

/// A block predicate a placement modifier tests before the feature is placed.
#[derive(Debug, Clone)]
pub enum BlockPredicate {
    /// `minecraft:would_survive`: the given block must be able to stand where the position is.
    WouldSurvive {
        /// The block that has to survive there, such as a sapling.
        block: String,
    },
    /// `minecraft:matching_blocks`: the block at the position must be one of these, or carry one of these tags.
    MatchingBlocks(Vec<String>),
}

impl BlockPredicate {
    /// Read a predicate from the pack's json.
    ///
    /// # Errors
    ///
    /// Returns the predicate this code cannot test yet.
    pub fn parse(value: &ds_json::Value) -> Result<Self, String> {
        let kind = value
            .get("type")
            .and_then(ds_json::Value::as_str)
            .unwrap_or_default();
        match kind {
            "minecraft:would_survive" => {
                let state = value
                    .get("state")
                    .ok_or_else(|| "a would_survive predicate has no state".to_owned())?;
                // The pack writes the state either as a bare id or as an object naming it.
                let block = state
                    .as_str()
                    .map(str::to_owned)
                    .or_else(|| {
                        state
                            .get("Name")
                            .and_then(ds_json::Value::as_str)
                            .map(str::to_owned)
                    })
                    .ok_or_else(|| "a would_survive state names no block".to_owned())?;
                Ok(Self::WouldSurvive { block })
            }
            "minecraft:matching_blocks" => {
                let blocks = value
                    .get("blocks")
                    .and_then(ds_json::Value::as_array)
                    .ok_or_else(|| "a matching_blocks predicate has no blocks".to_owned())?;
                Ok(Self::MatchingBlocks(
                    blocks
                        .iter()
                        .filter_map(ds_json::Value::as_str)
                        .map(str::to_owned)
                        .collect(),
                ))
            }
            other => Err(format!("{other} is not a block predicate this reads yet")),
        }
    }
}

/// Which height a `heightmap` modifier moves a position to.
#[derive(Debug, Clone, Copy)]
pub enum HeightmapKind {
    /// The first air above the highest block that stops motion: the game's `OCEAN_FLOOR`.
    OceanFloor,
    /// The first air above the highest block that is not air at all: the game's `WORLD_SURFACE`.
    WorldSurface,
}

impl HeightmapKind {
    /// Read a heightmap kind from the pack's json.
    ///
    /// # Errors
    ///
    /// Returns the heightmap this code does not read yet.
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "OCEAN_FLOOR" => Ok(Self::OceanFloor),
            "WORLD_SURFACE" => Ok(Self::WorldSurface),
            other => Err(format!("{other} is not a heightmap this reads yet")),
        }
    }
}

/// One placement modifier a placed feature asks for.
#[derive(Debug, Clone)]
pub enum Modifier {
    /// Repeat each position this many times.
    Count(Count),
    /// Keep the position with a chance of one in this many.
    Rarity(f32),
    /// Move the position within its block of sixteen.
    InSquare,
    /// Choose the height.
    HeightRange(HeightProvider),
    /// Keep the position only where the biome allows the feature.
    Biome,
    /// Keep the position only where a block predicate holds: the trees' `would_survive` check.
    BlockPredicateFilter(BlockPredicate),
    /// Move the position to the top of its column.
    Heightmap(HeightmapKind),
    /// Keep the position only where the water over the column's floor is shallow enough.
    SurfaceWaterDepth {
        /// The deepest water the feature still runs in.
        max_water_depth: i32,
    },
    /// Move the position by a drawn amount.
    Offset {
        /// The x offset.
        x: IntProvider,
        /// The y offset.
        y: IntProvider,
        /// The z offset.
        z: IntProvider,
    },
}

impl Modifier {
    /// Read a modifier from the pack's json.
    ///
    /// # Errors
    ///
    /// Returns the modifier this code cannot read yet.
    pub fn parse(value: &ds_json::Value) -> Result<Self, String> {
        let kind = value
            .get("type")
            .and_then(ds_json::Value::as_str)
            .unwrap_or_default();
        match kind {
            "minecraft:count" => Ok(Modifier::Count(Count::parse(
                value
                    .get("count")
                    .ok_or_else(|| "a count has no count".to_owned())?,
            )?)),
            "minecraft:rarity_filter" => Ok(Modifier::Rarity(
                value
                    .get("chance")
                    .and_then(ds_json::Value::as_f64)
                    .ok_or_else(|| "a rarity filter has no chance".to_owned())?
                    as f32,
            )),
            "minecraft:in_square" => Ok(Modifier::InSquare),
            "minecraft:height_range" => Ok(Modifier::HeightRange(HeightProvider::parse(
                value
                    .get("height")
                    .ok_or_else(|| "a height range has no height".to_owned())?,
            )?)),
            "minecraft:biome" => Ok(Modifier::Biome),
            "minecraft:heightmap" => Ok(Modifier::Heightmap(HeightmapKind::parse(
                value
                    .get("heightmap")
                    .and_then(ds_json::Value::as_str)
                    .ok_or_else(|| "a heightmap modifier names no heightmap".to_owned())?,
            )?)),
            "minecraft:surface_water_depth_filter" => Ok(Modifier::SurfaceWaterDepth {
                max_water_depth: value
                    .get("max_water_depth")
                    .and_then(ds_json::Value::as_i64)
                    .ok_or_else(|| "a water depth filter has no depth".to_owned())?
                    as i32,
            }),
            "minecraft:block_predicate_filter" => {
                Ok(Modifier::BlockPredicateFilter(BlockPredicate::parse(
                    value
                        .get("predicate")
                        .ok_or_else(|| "a block predicate filter has no predicate".to_owned())?,
                )?))
            }
            "minecraft:offset" => Ok(Modifier::Offset {
                x: IntProvider::parse(
                    value
                        .get("x")
                        .ok_or_else(|| "an offset has no x".to_owned())?,
                )?,
                y: IntProvider::parse(
                    value
                        .get("y")
                        .ok_or_else(|| "an offset has no y".to_owned())?,
                )?,
                z: IntProvider::parse(
                    value
                        .get("z")
                        .ok_or_else(|| "an offset has no z".to_owned())?,
                )?,
            }),
            other => Err(format!(
                "{other} is not a placement modifier this reads yet"
            )),
        }
    }
}

/// A placed feature: what it places and how it is placed.
#[derive(Debug, Clone)]
pub struct PlacedFeature {
    /// The configured feature's id.
    pub feature: String,
    /// The modifiers, in the order they are applied.
    pub modifiers: Vec<Modifier>,
}

impl PlacedFeature {
    /// Read a placed feature from the pack's json.
    ///
    /// # Errors
    ///
    /// Returns the field or modifier that would not read.
    pub fn parse(value: &ds_json::Value) -> Result<Self, String> {
        let feature = value
            .get("feature")
            .and_then(ds_json::Value::as_str)
            .ok_or_else(|| "a placed feature names no feature".to_owned())?
            .to_owned();
        let placement = value
            .get("placement")
            .and_then(ds_json::Value::as_array)
            .ok_or_else(|| "a placed feature has no placement".to_owned())?;
        let modifiers = placement
            .iter()
            .map(Modifier::parse)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self { feature, modifiers })
    }
}

/// Whether a configured feature is one this stage can place: an ore, a speleothem, or a sequence of them.
#[must_use]
pub fn is_ore(value: &ds_json::Value) -> bool {
    match value
        .get("type")
        .and_then(ds_json::Value::as_str)
        .unwrap_or_default()
    {
        "minecraft:ore"
        | "minecraft:speleothem"
        | "minecraft:speleothem_cluster"
        | "minecraft:simple_random_selector"
        | "minecraft:monster_room"
        | "minecraft:spring_feature" => true,
        // `minecraft:tree` and `minecraft:random_selector` are read, tested and measured but not loaded. The tree
        // is complete and its position count is exact (ten delivered in chunk (8,4), which is what the count
        // draws), and no index from 30 to 45 puts it above the baseline, so what is wrong is not the count, the
        // index, the step, the modifiers, the biome or the draws. Diagnostics: DS_TREE_POS (positions, the count
        // and a per-chunk delivered tally), DS_TREE_COUNT, DS_TREE_INDEX, DS_TREE_STEP, DS_FEATURE_SEED with
        // DS_FEATURE_SEED_ID.
        "minecraft:sequence" => value
            .get("features")
            .and_then(ds_json::Value::as_array)
            .is_some_and(|items| {
                items
                    .iter()
                    .all(|item| is_ore(item.get("feature").unwrap_or(item)))
            }),
        _ => false,
    }
}

/// One entry of a `minecraft:random_selector`: a chance and the placed feature it names.
#[derive(Debug, Clone)]
pub struct RandomEntry {
    /// The chance this entry is taken, drawn in order.
    pub chance: f32,
    /// The placed feature this entry runs.
    pub feature: String,
}

/// A trunk placer: `minecraft:straight_trunk_placer`, which is the spruce's.
#[derive(Debug, Clone)]
pub struct StraightTrunk {
    /// The shortest trunk, before the two draws.
    pub base_height: i32,
    /// The first draw's bound.
    pub height_rand_a: i32,
    /// The second draw's bound.
    pub height_rand_b: i32,
}

/// A spruce's crown: `minecraft:spruce_foliage_placer`.
#[derive(Debug, Clone)]
pub struct SpruceFoliage {
    /// The widest the rows get.
    pub radius: IntProvider,
    /// The row the crown starts at, above the trunk's top.
    pub offset: IntProvider,
    /// How far the crown reaches down from the top.
    pub trunk_height: IntProvider,
}

/// A pine's crown: `minecraft:pine_foliage_placer`.
#[derive(Debug, Clone)]
pub struct PineFoliage {
    /// How many rows the crown has.
    pub height: IntProvider,
    /// The row the crown starts at.
    pub offset: IntProvider,
    /// How wide the rows get.
    pub radius: IntProvider,
}

/// A crown: the spruce's and the pine's, which are the two the taiga plants.
#[derive(Debug, Clone)]
pub enum Foliage {
    /// A spruce: rows that widen and narrow from the top down.
    Spruce(SpruceFoliage),
    /// A pine: rows that widen from nothing and lose one at the top.
    Pine(PineFoliage),
}

/// A tree, as `minecraft:tree` writes it. Only the shapes the taiga plants are read: a straight trunk, and a
/// spruce or pine crown.
#[derive(Debug, Clone)]
pub struct Tree {
    /// The log.
    pub trunk_block: String,
    /// The log's axis property, which the pack writes as `y`.
    pub trunk_axis: String,
    /// The leaves.
    pub foliage_block: String,
    /// How tall the trunk grows.
    pub trunk: StraightTrunk,
    /// How the crown is shaped.
    pub foliage: Foliage,
    /// The block placed under the trunk when the ground is not soil: `soil_beneath_tree` is dirt.
    pub below_trunk: Option<String>,
    /// The two-layer size check: the square the trunk needs below this height, and above it.
    pub limit: i32,
    /// The square below the limit.
    pub lower_size: i32,
    /// The square at and above the limit.
    pub upper_size: i32,
}

impl Tree {
    /// Read a tree from the pack's json.
    ///
    /// # Errors
    ///
    /// Returns the shape this code does not read yet, named rather than guessed.
    pub fn parse(value: &ds_json::Value) -> Result<Self, String> {
        let kind = |field: &str| -> Result<&ds_json::Value, String> {
            value
                .get(field)
                .ok_or_else(|| format!("a tree has no {field}"))
        };
        let trunk_placer = kind("trunk_placer")?;
        let placer_type = trunk_placer
            .get("type")
            .and_then(ds_json::Value::as_str)
            .unwrap_or_default();
        if placer_type != "minecraft:straight_trunk_placer" {
            return Err(format!(
                "{placer_type} is not a trunk placer this reads yet"
            ));
        }
        let number = |at: &ds_json::Value, field: &str| -> Result<i32, String> {
            at.get(field)
                .and_then(ds_json::Value::as_i64)
                .map(|drawn| drawn as i32)
                .ok_or_else(|| format!("a tree has no {field}"))
        };
        let trunk = StraightTrunk {
            base_height: number(trunk_placer, "base_height")?,
            height_rand_a: number(trunk_placer, "height_rand_a")?,
            height_rand_b: number(trunk_placer, "height_rand_b")?,
        };
        let foliage_placer = kind("foliage_placer")?;
        let foliage_type = foliage_placer
            .get("type")
            .and_then(ds_json::Value::as_str)
            .unwrap_or_default();
        let provider = |at: &ds_json::Value, field: &str| -> Result<IntProvider, String> {
            IntProvider::parse(
                at.get(field)
                    .ok_or_else(|| format!("a foliage placer has no {field}"))?,
            )
        };
        let foliage = match foliage_type {
            "minecraft:spruce_foliage_placer" => Foliage::Spruce(SpruceFoliage {
                radius: provider(foliage_placer, "radius")?,
                offset: provider(foliage_placer, "offset")?,
                trunk_height: provider(foliage_placer, "trunk_height")?,
            }),
            "minecraft:pine_foliage_placer" => Foliage::Pine(PineFoliage {
                height: provider(foliage_placer, "height")?,
                offset: provider(foliage_placer, "offset")?,
                radius: provider(foliage_placer, "radius")?,
            }),
            other => {
                return Err(format!("{other} is not a foliage placer this reads yet"));
            }
        };
        let block = |at: &ds_json::Value| -> String {
            at.get("id")
                .and_then(ds_json::Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let trunk_state = kind("trunk_provider")?;
        let trunk_axis = trunk_state
            .get("properties")
            .and_then(|properties| properties.get("axis"))
            .and_then(ds_json::Value::as_str)
            .unwrap_or("y")
            .to_owned();
        // The pack writes the soil as a provider id; `soil_beneath_tree` is plain dirt.
        let below_trunk = value
            .get("below_trunk_provider")
            .and_then(ds_json::Value::as_str)
            .map(|id| match id {
                "minecraft:soil_beneath_tree" => "minecraft:dirt".to_owned(),
                other => other.to_owned(),
            });
        let size = kind("minimum_size")?;
        let size_type = size
            .get("type")
            .and_then(ds_json::Value::as_str)
            .unwrap_or_default();
        if size_type != "minecraft:two_layers_feature_size" {
            return Err(format!("{size_type} is not a feature size this reads yet"));
        }
        Ok(Self {
            limit: number(size, "limit")?,
            lower_size: number(size, "lower_size").unwrap_or(1),
            upper_size: number(size, "upper_size")?,
            trunk_block: block(trunk_state),
            trunk_axis,
            foliage_block: block(kind("foliage_provider")?),
            trunk,
            foliage,
            below_trunk,
        })
    }
}

/// A configured feature this stage can place.
#[derive(Debug, Clone)]
pub enum Feature {
    /// An ore: a vein of one block through another.
    Ore(Ore),
    /// A speleothem: a pointed block grown from a base, which is what the dripstone features are.
    Speleothem(Speleothem),
    /// One of a list, chosen at random: `minecraft:simple_random_selector`.
    Selector(Vec<SelectorEntry>),
    /// A cluster of speleothems over a radius: `minecraft:speleothem_cluster`.
    SpeleothemCluster(SpeleothemCluster),
    /// A tree: `minecraft:tree` with a straight trunk and a spruce crown.
    Tree(Tree),
    /// A dungeon: a small cobblestone room with air inside and a spawner at its centre, `minecraft:monster_room`.
    MonsterRoom(MonsterRoom),
    /// A spring: `minecraft:spring_feature`, one fluid block placed where the rock around it fits the shape.
    Spring(Spring),
    /// A weighted choice among placed features: `minecraft:random_selector`, which is how the trees are chosen.
    /// The entries name *placed* features, so placing one re-enters the placement layer.
    RandomSelector {
        /// The entries, tried in order with one draw each.
        entries: Vec<RandomEntry>,
        /// The placed feature taken when no entry is, when the pack names one.
        default: Option<String>,
    },
}

/// A dungeon's configuration, which the pack writes as nothing at all: `minecraft:monster_room` takes no settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonsterRoom;

/// A spring: `minecraft:spring_feature`. One fluid block, placed only where the rock around the position has the
/// shape the pack asks for: the block above it is rock, and of the five neighbours (the four sides and below)
/// exactly `rock_count` are rock and `hole_count` are empty.
#[derive(Debug, Clone, PartialEq)]
pub struct Spring {
    /// The fluid block written, as the pack writes it.
    pub state: crate::block_state::BlockState,
    /// Whether the block below also has to be rock. The pack leaves this out and the game reads it as true.
    pub requires_block_below: bool,
    /// How many of the five neighbours must be rock.
    pub rock_count: i32,
    /// How many of the five neighbours must be empty.
    pub hole_count: i32,
    /// The blocks that count as rock.
    pub valid_blocks: Vec<String>,
}

impl Spring {
    /// Read a spring from the pack's json.
    ///
    /// # Errors
    ///
    /// Returns the field that would not read.
    pub fn parse(value: &ds_json::Value) -> Result<Self, String> {
        let state = value
            .get("state")
            .ok_or_else(|| "a spring has no state".to_owned())?;
        let id = state
            .get("id")
            .and_then(ds_json::Value::as_str)
            .ok_or_else(|| "a spring state has no id".to_owned())?;
        let mut block = crate::block_state::BlockState::new(id);
        if let Some(properties) = state.get("properties").and_then(ds_json::Value::as_object) {
            for (key, property) in properties {
                let text = property
                    .as_str()
                    .map(str::to_owned)
                    .or_else(|| property.as_i64().map(|number| number.to_string()))
                    .or_else(|| property.as_bool().map(|flag| flag.to_string()))
                    .unwrap_or_default();
                block = block.with(key.clone(), text);
            }
        }
        // The pack writes `valid_blocks` three ways: one id, a list of ids, or a tag written `#minecraft:...`.
        let valid_blocks = match value.get("valid_blocks") {
            Some(ds_json::Value::String(only)) => vec![only.clone()],
            Some(ds_json::Value::Array(entries)) => entries
                .iter()
                .filter_map(|entry| entry.as_str().map(str::to_owned))
                .collect(),
            _ => return Err("a spring has no valid_blocks".to_owned()),
        };
        Ok(Self {
            state: block,
            requires_block_below: value
                .get("requires_block_below")
                .and_then(ds_json::Value::as_bool)
                .unwrap_or(true),
            rock_count: value
                .get("rock_count")
                .and_then(ds_json::Value::as_i64)
                .unwrap_or(4) as i32,
            hole_count: value
                .get("hole_count")
                .and_then(ds_json::Value::as_i64)
                .unwrap_or(1) as i32,
            valid_blocks,
        })
    }
}

/// A speleothem's configured shape, which the pack writes for `minecraft:speleothem`.
#[derive(Debug, Clone)]
pub struct Speleothem {
    /// The block a speleothem grows out of, written under it.
    pub base_block: String,
    /// The pointed block itself.
    pub pointed_block: String,
    /// The tag of blocks it may replace.
    pub replaceable: String,
    /// How often a tip is two blocks rather than one.
    pub chance_of_taller_generation: f32,
    /// How often the base patch spreads to a neighbour.
    pub chance_of_directional_spread: f32,
    /// How often it spreads a second step.
    pub chance_of_spread_radius2: f32,
    /// How often it spreads a third step.
    pub chance_of_spread_radius3: f32,
}

impl Speleothem {
    /// Read a `minecraft:speleothem` configured feature.
    ///
    /// # Errors
    ///
    /// Returns the field that would not read.
    pub fn parse(value: &ds_json::Value) -> Result<Self, String> {
        let name = |key: &str| -> Result<String, String> {
            let state = value
                .get(key)
                .ok_or_else(|| format!("a speleothem has no {key}"))?;
            // A block is written either as a name or as `{Name: ...}`; both are the same block.
            match state {
                ds_json::Value::String(name) => Ok(name.clone()),
                other => other
                    .get("Name")
                    .and_then(ds_json::Value::as_str)
                    .map(str::to_owned)
                    .ok_or_else(|| format!("{key} is not a block name")),
            }
        };
        let chance = |key: &str, default: f32| -> f32 {
            value
                .get(key)
                .and_then(ds_json::Value::as_f64)
                .map_or(default, |value| value as f32)
        };
        // The pack writes a tag as `#minecraft:...` and the tag map is keyed without the hash.
        let replaceable = value
            .get("replaceable_blocks")
            .and_then(ds_json::Value::as_str)
            .ok_or_else(|| "a speleothem has no replaceable_blocks".to_owned())?
            .trim_start_matches('#')
            .to_owned();
        Ok(Self {
            base_block: name("base_block")?,
            pointed_block: name("pointed_block")?,
            replaceable,
            chance_of_taller_generation: chance("chance_of_taller_generation", 0.2),
            chance_of_directional_spread: chance("chance_of_directional_spread", 0.7),
            chance_of_spread_radius2: chance("chance_of_spread_radius2", 0.5),
            chance_of_spread_radius3: chance("chance_of_spread_radius3", 0.5),
        })
    }
}

/// Map a value from one range onto another, clamping outside it: the game's `Mth.clampedMap`.
#[must_use]
pub fn clamped_map(value: f32, from_min: f32, from_max: f32, to_min: f32, to_max: f32) -> f32 {
    if from_max <= from_min {
        return to_max;
    }
    let fraction = ((value - from_min) / (from_max - from_min)).clamp(0.0, 1.0);
    to_min + fraction * (to_max - to_min)
}

/// A cluster of speleothems: the game's `minecraft:speleothem_cluster`, which fills a dripstone cave's floor
/// and ceiling with pointed blocks over a radius rather than placing one column.
#[derive(Debug, Clone)]
pub struct SpeleothemCluster {
    /// The block written under and over each column.
    pub base_block: String,
    /// The pointed block itself.
    pub pointed_block: String,
    /// The tag of blocks the base may replace, empty when the config lists the blocks instead.
    pub replaceable: String,
    /// The blocks the base may replace, empty when the config names a tag instead.
    pub replaceable_blocks: Vec<String>,
    /// How far the cluster reaches from its centre, drawn once for x and once for z.
    pub radius: IntProvider,
    /// The height a column may reach, drawn once per cluster.
    pub height: IntProvider,
    /// How wide the height draw is around its mean.
    pub height_deviation: f32,
    /// How often a column grows at all, before the distance bias.
    pub density: FloatProvider,
    /// How often a column holds a pool, and how far its tips reach.
    pub wetness: FloatProvider,
    /// How far to look down for a floor and up for a ceiling.
    pub floor_to_ceiling_search_range: i32,
    /// The distance from the centre past which a column is at its tallest.
    pub max_distance_from_center_affecting_height_bias: i32,
    /// The distance from the edge inside which a column is likeliest.
    pub max_distance_from_edge_affecting_chance_of_speleothem: i32,
    /// The chance a column grows at the cluster's edge.
    pub chance_of_speleothem_at_max_distance_from_center: f32,
    /// How far a stalagmite may differ from the stalactite above it.
    pub max_stalagmite_stalactite_height_diff: i32,
    /// How thick the patch of base block under a column is.
    pub speleothem_block_layer_thickness: IntProvider,
}

impl SpeleothemCluster {
    /// Read a `minecraft:speleothem_cluster` configured feature.
    ///
    /// # Errors
    ///
    /// Returns the field that would not read.
    pub fn parse(value: &ds_json::Value) -> Result<Self, String> {
        let name = |key: &str| -> Result<String, String> {
            let state = value
                .get(key)
                .ok_or_else(|| format!("a cluster has no {key}"))?;
            match state {
                ds_json::Value::String(name) => Ok(name.clone()),
                other => other
                    .get("Name")
                    .and_then(ds_json::Value::as_str)
                    .map(str::to_owned)
                    .ok_or_else(|| format!("{key} is not a block name")),
            }
        };
        let field = |key: &str| -> Result<&ds_json::Value, String> {
            value
                .get(key)
                .ok_or_else(|| format!("a cluster has no {key}"))
        };
        let number = |key: &str| -> Result<f32, String> {
            field(key)?
                .as_f64()
                .map(|number| number as f32)
                .ok_or_else(|| format!("a cluster's {key} is not a number"))
        };
        Ok(Self {
            base_block: name("base_block")?,
            pointed_block: name("pointed_block")?,
            // The pack writes a tag as `#minecraft:...` and the tag map is keyed without the hash.
            // The field is either one tag or a list of blocks; an empty list is a cluster that replaces nothing.
            replaceable: field("replaceable_blocks")?
                .as_str()
                .map_or_else(String::new, |tag| tag.trim_start_matches('#').to_owned()),
            replaceable_blocks: field("replaceable_blocks")?.as_array().map_or_else(
                Vec::new,
                |blocks| {
                    blocks
                        .iter()
                        .filter_map(ds_json::Value::as_str)
                        .map(str::to_owned)
                        .collect()
                },
            ),
            radius: IntProvider::parse(field("radius")?)?,
            height: IntProvider::parse(field("height")?)?,
            height_deviation: number("height_deviation")?,
            density: FloatProvider::parse(field("density")?)?,
            wetness: FloatProvider::parse(field("wetness")?)?,
            floor_to_ceiling_search_range: number("floor_to_ceiling_search_range")? as i32,
            max_distance_from_center_affecting_height_bias: number(
                "max_distance_from_center_affecting_height_bias",
            )? as i32,
            max_distance_from_edge_affecting_chance_of_speleothem: number(
                "max_distance_from_edge_affecting_chance_of_speleothem",
            )? as i32,
            chance_of_speleothem_at_max_distance_from_center: number(
                "chance_of_speleothem_at_max_distance_from_center",
            )?,
            max_stalagmite_stalactite_height_diff: number("max_stalagmite_stalactite_height_diff")?
                as i32,
            speleothem_block_layer_thickness: IntProvider::parse(field(
                "speleothem_block_layer_thickness",
            )?)?,
        })
    }
}

impl SpeleothemCluster {
    /// Whether a patch of base block may be written over a block: the game's `placeBaseBlockIfPossible`, which
    /// asks only whether the block there is in `replaceable_blocks`. It does not count the cluster's own base
    /// block, so a patch stops at dripstone it has already laid rather than digging on through it.
    #[must_use]
    pub fn may_replace(&self, tags: &Tags, name: &str) -> bool {
        (!self.replaceable.is_empty() && tags.contains(&self.replaceable, name))
            || self.replaceable_blocks.iter().any(|block| block == name)
    }

    /// Whether a column may grow out of a block: the game's `isBase`, which does count the cluster's own base
    /// block. A patch stops at one and a column still grows from it, which is why the two tests are separate.
    #[must_use]
    pub fn is_base(&self, tags: &Tags, name: &str) -> bool {
        name == self.base_block || self.may_replace(tags, name)
    }

    /// How likely a column at an offset is to grow: the game's `getChanceOfStalagmiteOrStalactite`, likeliest at
    /// the centre and falling to the configured chance at the cluster's edge.
    #[must_use]
    pub fn chance_of_speleothem(&self, x_radius: i32, z_radius: i32, dx: i32, dz: i32) -> f64 {
        let distance_from_edge = (x_radius - dx.abs()).min(z_radius - dz.abs()) as f32;
        f64::from(clamped_map(
            distance_from_edge,
            0.0,
            self.max_distance_from_edge_affecting_chance_of_speleothem as f32,
            self.chance_of_speleothem_at_max_distance_from_center,
            1.0,
        ))
    }

    /// How tall a column reaches: the game's `getSpeleothemHeight`, which draws nothing at all when the density
    /// draw fails, and otherwise a clamped normal around a mean that falls away from the cluster's centre.
    pub fn height_of_column<R: crate::feature_stage::Draw>(
        &self,
        random: &mut R,
        dx: i32,
        dz: i32,
        density: f32,
        max_height: i32,
    ) -> i32 {
        if random.next_float() > density {
            return 0;
        }
        let distance_from_center = (dx.abs() + dz.abs()) as f32;
        let height_mean = clamped_map(
            distance_from_center,
            0.0,
            self.max_distance_from_center_affecting_height_bias as f32,
            max_height as f32 / 2.0,
            0.0,
        );
        // The game's `randomBetweenBiased` is its clamped normal, argument for argument.
        let drawn = height_mean + random.next_gaussian() as f32 * self.height_deviation;
        drawn.clamp(0.0, max_height as f32) as i32
    }
}

/// The direction and reach of the `minecraft:environment_scan` in a placement list.
///
/// The dripstone configs scan for a solid block through air or water and nothing else; a scan with a different
/// shape is refused, because placing at the wrong cell would look like a working feature.
fn scan_of(placement: &[ds_json::Value]) -> Result<(i32, i32), String> {
    for modifier in placement {
        if modifier
            .get("type")
            .and_then(ds_json::Value::as_str)
            .unwrap_or_default()
            != "minecraft:environment_scan"
        {
            continue;
        }
        let direction = match modifier
            .get("direction_of_search")
            .and_then(ds_json::Value::as_str)
            .unwrap_or_default()
        {
            "down" => -1,
            "up" => 1,
            other => return Err(format!("a scan looks {other}, which this does not read")),
        };
        let max_steps = modifier
            .get("max_steps")
            .and_then(ds_json::Value::as_f64)
            .ok_or_else(|| "a scan has no max_steps".to_owned())? as i32;
        let allowed = modifier
            .get("allowed_search_condition")
            .ok_or_else(|| "a scan has no allowed condition".to_owned())?;
        let any_of = allowed
            .get("predicates")
            .and_then(ds_json::Value::as_array)
            .ok_or_else(|| "a scan's allowed condition is not a list".to_owned())?;
        let air_or_water = any_of.iter().all(|predicate| {
            let kind = predicate
                .get("type")
                .and_then(ds_json::Value::as_str)
                .unwrap_or_default();
            let tag = predicate.get("tag").and_then(ds_json::Value::as_str);
            let blocks = predicate.get("blocks").and_then(ds_json::Value::as_str);
            (kind == "minecraft:matching_block_tag" && tag == Some("minecraft:air"))
                || (kind == "minecraft:matching_blocks" && blocks == Some("minecraft:water"))
        });
        if !air_or_water {
            return Err("a scan allows blocks this does not read".to_owned());
        }
        let target = modifier
            .get("target_condition")
            .and_then(|target| target.get("type"))
            .and_then(ds_json::Value::as_str)
            .unwrap_or_default();
        if target != "minecraft:solid" {
            return Err(format!("a scan targets {target}, which this does not read"));
        }
        return Ok((direction, max_steps));
    }
    Err("a selector entry has no scan".to_owned())
}

/// The y step a placement list takes after its scan.
fn offset_of(placement: &[ds_json::Value]) -> Result<i32, String> {
    for modifier in placement {
        if modifier
            .get("type")
            .and_then(ds_json::Value::as_str)
            .unwrap_or_default()
            == "minecraft:offset"
        {
            let step = modifier
                .get("y")
                .and_then(ds_json::Value::as_f64)
                .ok_or_else(|| "an offset has no y".to_owned())?;
            return Ok(step as i32);
        }
    }
    Ok(0)
}

/// Read a configured feature, which the pack writes either as one feature or as a sequence of them.
///
/// # Errors
///
/// Returns the type this code cannot read yet.
pub fn parse_configured(value: &ds_json::Value) -> Result<Vec<Feature>, String> {
    let kind = value
        .get("type")
        .and_then(ds_json::Value::as_str)
        .unwrap_or_default();
    match kind {
        "minecraft:ore" => Ok(vec![Feature::Ore(Ore::parse(value)?)]),
        "minecraft:monster_room" => Ok(vec![Feature::MonsterRoom(MonsterRoom)]),
        "minecraft:spring_feature" => Ok(vec![Feature::Spring(Spring::parse(value)?)]),
        "minecraft:speleothem" => Ok(vec![Feature::Speleothem(Speleothem::parse(value)?)]),
        "minecraft:speleothem_cluster" => Ok(vec![Feature::SpeleothemCluster(
            SpeleothemCluster::parse(value)?,
        )]),
        "minecraft:simple_random_selector" => {
            let entries = value
                .get("features")
                .and_then(ds_json::Value::as_array)
                .ok_or_else(|| "a selector has no features".to_owned())?;
            let mut out = Vec::with_capacity(entries.len());
            for entry in entries {
                let inner = entry
                    .get("feature")
                    .ok_or_else(|| "a selector entry has no feature".to_owned())?;
                let mut parsed = parse_configured(inner)?;
                if parsed.len() != 1 {
                    return Err("a selector entry holds more than one feature".to_owned());
                }
                let placement = entry
                    .get("placement")
                    .and_then(ds_json::Value::as_array)
                    .ok_or_else(|| "a selector entry has no placement".to_owned())?;
                let (direction, max_steps) = scan_of(placement)?;
                let offset_y = offset_of(placement)?;
                out.push(SelectorEntry {
                    feature: Box::new(parsed.remove(0)),
                    direction,
                    max_steps,
                    offset_y,
                });
            }
            Ok(vec![Feature::Selector(out)])
        }
        "minecraft:tree" => Ok(vec![Feature::Tree(Tree::parse(value)?)]),
        "minecraft:random_selector" => {
            // A selector does not have to name a default, and an entry or a default may be written inline as a
            // placed feature rather than named: this reads the named form, and says so when the pack uses the
            // other one instead of guessing at it.
            let default = match value.get("default") {
                None => None,
                Some(named) => Some(
                    named
                        .as_str()
                        .ok_or_else(|| {
                            "a random selector default is written inline, which this does not read yet"
                                .to_owned()
                        })?
                        .to_owned(),
                ),
            };
            let entries = value
                .get("features")
                .and_then(ds_json::Value::as_array)
                .ok_or_else(|| "a random selector has no features".to_owned())?;
            let mut out = Vec::with_capacity(entries.len());
            for entry in entries {
                let chance = entry
                    .get("chance")
                    .and_then(ds_json::Value::as_f64)
                    .ok_or_else(|| "a random selector entry has no chance".to_owned())?;
                let feature = entry
                    .get("feature")
                    .and_then(ds_json::Value::as_str)
                    .ok_or_else(|| {
                        "a random selector entry is written inline, which this does not read yet"
                            .to_owned()
                    })?;
                out.push(RandomEntry {
                    chance: chance as f32,
                    feature: feature.to_owned(),
                });
            }
            Ok(vec![Feature::RandomSelector {
                entries: out,
                default,
            }])
        }
        "minecraft:sequence" => {
            let features = value
                .get("features")
                .and_then(ds_json::Value::as_array)
                .ok_or_else(|| "a sequence has no features".to_owned())?;
            let mut out = Vec::new();
            for item in features {
                let inner = item.get("feature").unwrap_or(item);
                out.extend(parse_configured(inner)?);
            }
            Ok(out)
        }
        other => Err(format!(
            "{other} is not a configured feature this reads yet"
        )),
    }
}

/// One biome's feature steps: each step is a list of placed features, and the steps run in order.
#[derive(Debug, Clone, Default)]
pub struct BiomeFeatures {
    /// The steps, in order.
    pub steps: Vec<Vec<String>>,
}

impl BiomeFeatures {
    /// Read the steps from a biome file.
    ///
    /// # Errors
    ///
    /// Returns the shape that would not read.
    pub fn parse(value: &ds_json::Value) -> Result<Self, String> {
        let Some(features) = value.get("features").and_then(ds_json::Value::as_array) else {
            return Ok(Self::default());
        };
        let mut steps = Vec::with_capacity(features.len());
        for step in features {
            let Some(items) = step.as_array() else {
                return Err("a feature step is not a list".to_owned());
            };
            steps.push(
                items
                    .iter()
                    .filter_map(ds_json::Value::as_str)
                    .map(str::to_owned)
                    .collect(),
            );
        }
        Ok(Self { steps })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ds_noise::legacy::LegacyRandom;

    fn json(text: &str) -> ds_json::Value {
        ds_json::parse(text).expect("valid json")
    }

    #[test]
    fn an_ore_reads_its_size_its_discard_chance_and_its_targets() {
        let ore = Ore::parse(&json(
            r#"{"type":"minecraft:ore","discard_chance_on_air_exposure":0.5,"size":9,
                "targets":[{"state":"minecraft:diamond_ore",
                            "target":{"predicate_type":"minecraft:tag_match","tag":"minecraft:stone_ore_replaceables"}}]}"#,
        ))
        .expect("an ore");
        assert_eq!(ore.size, 9);
        assert!((ore.discard_on_air - 0.5).abs() < f32::EPSILON);
        assert_eq!(ore.targets.len(), 1);
        assert_eq!(ore.targets[0].state, "minecraft:diamond_ore");
    }

    #[test]
    fn a_sequence_of_ores_reads_as_the_ores_it_holds() {
        let ores = parse_configured(&json(
            r#"{"type":"minecraft:sequence","features":[
                 {"feature":{"type":"minecraft:ore","size":4,"targets":[]}},
                 {"feature":{"type":"minecraft:ore","size":6,"targets":[]}}]}"#,
        ))
        .expect("a sequence");
        assert_eq!(ores.len(), 2);
        let Feature::Ore(first) = &ores[0] else {
            panic!("a sequence of ores holds ores")
        };
        let Feature::Ore(second) = &ores[1] else {
            panic!("a sequence of ores holds ores")
        };
        assert_eq!(first.size, 4);
        assert_eq!(second.size, 6);
    }

    #[test]
    fn a_placed_ore_reads_its_modifiers_in_order() {
        let placed = PlacedFeature::parse(&json(
            r#"{"feature":"minecraft:ore_coal","placement":[
                 {"type":"minecraft:count","count":20},
                 {"type":"minecraft:in_square"},
                 {"type":"minecraft:height_range","height":{"type":"minecraft:trapezoid",
                    "min_inclusive":{"absolute":0},"max_inclusive":{"absolute":192}}},
                 {"type":"minecraft:biome"}]}"#,
        ))
        .expect("a placed feature");
        assert_eq!(placed.feature, "minecraft:ore_coal");
        assert!(matches!(
            placed.modifiers[0],
            Modifier::Count(Count::Constant(20))
        ));
        assert!(matches!(placed.modifiers[1], Modifier::InSquare));
        assert!(matches!(
            placed.modifiers[2],
            Modifier::HeightRange(HeightProvider::Trapezoid { plateau: 0, .. })
        ));
        assert!(matches!(placed.modifiers[3], Modifier::Biome));
    }

    /// The taiga's tree selector names *placed* features, which is what makes the trees a placement-layer problem
    /// and not only a geometry one: the entries are `spruce_checked`, `pine_checked` and a fallen tree.
    #[test]
    fn a_random_selector_reads_the_placed_features_it_names() {
        let features = parse_configured(&json(
            r#"{"type":"minecraft:random_selector","default":"minecraft:spruce_checked",
                "features":[{"chance":0.33333334,"feature":"minecraft:pine_checked"},
                            {"chance":0.0125,"feature":"minecraft:fallen_spruce_tree"}]}"#,
        ))
        .expect("a random selector");
        assert_eq!(features.len(), 1);
        let Feature::RandomSelector { entries, default } = &features[0] else {
            panic!("a random selector reads as one")
        };
        assert_eq!(default.as_deref(), Some("minecraft:spruce_checked"));
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].feature, "minecraft:pine_checked");
        assert!((entries[0].chance - 0.333_333_34).abs() < 1e-6);
        assert!((entries[1].chance - 0.0125).abs() < 1e-6);
    }

    /// `spruce_checked` is a placed feature whose whole placement is the sapling check.
    #[test]
    fn a_placed_feature_reads_its_block_predicate_filter() {
        let placed = PlacedFeature::parse(&json(
            r#"{"feature":"minecraft:spruce","placement":[
                 {"type":"minecraft:block_predicate_filter",
                  "predicate":{"type":"minecraft:would_survive","state":"minecraft:spruce_sapling"}}]}"#,
        ))
        .expect("a checked tree");
        assert_eq!(placed.feature, "minecraft:spruce");
        match &placed.modifiers[0] {
            Modifier::BlockPredicateFilter(BlockPredicate::WouldSurvive { block }) => {
                assert_eq!(block, "minecraft:spruce_sapling");
            }
            other => panic!("read as {other:?}"),
        }
    }

    /// The taiga's count is a weighted list: ten trees nine times in ten, eleven once.
    #[test]
    fn a_weighted_count_reads_its_distribution() {
        let count = Count::parse(&json(
            r#"{"type":"minecraft:weighted_list","distribution":[
                 {"data":10,"weight":9},{"data":11,"weight":1}]}"#,
        ))
        .expect("a weighted count");
        let Count::Weighted(list) = count else {
            panic!("a weighted list reads as one")
        };
        assert_eq!(list, vec![(10, 9), (11, 1)]);
    }

    /// A tree's placement is a count, a square, a water depth filter, a heightmap and the biome filter; the two
    /// that need the world are read here.
    #[test]
    fn a_placed_tree_reads_its_water_depth_and_its_heightmap() {
        let placed = PlacedFeature::parse(&json(
            r#"{"feature":"minecraft:trees_taiga","placement":[
                 {"type":"minecraft:surface_water_depth_filter","max_water_depth":0},
                 {"type":"minecraft:heightmap","heightmap":"OCEAN_FLOOR"}]}"#,
        ))
        .expect("a placed tree");
        assert!(matches!(
            placed.modifiers[0],
            Modifier::SurfaceWaterDepth { max_water_depth: 0 }
        ));
        assert!(matches!(
            placed.modifiers[1],
            Modifier::Heightmap(HeightmapKind::OceanFloor)
        ));
    }

    #[test]
    fn a_modifier_this_does_not_read_is_named_rather_than_ignored() {
        let error = Modifier::parse(&json(r#"{"type":"minecraft:environment_scan"}"#))
            .expect_err("an unread modifier");
        assert!(error.contains("minecraft:environment_scan"), "{error}");
    }
    /// The cluster the pack actually ships for dripstone caves, read field by field: a uniform radius and height,
    /// a clamped normal wetness, and the tag the base may replace.
    #[test]
    fn the_dripstone_cluster_reads() {
        let text = r##"{
            "type": "minecraft:speleothem_cluster",
            "base_block": "minecraft:dripstone_block",
            "chance_of_speleothem_at_max_distance_from_center": 0.1,
            "density": {"type": "minecraft:uniform", "max_exclusive": 0.7, "min_inclusive": 0.3},
            "floor_to_ceiling_search_range": 12,
            "height": {"type": "minecraft:uniform", "max_inclusive": 6, "min_inclusive": 3},
            "height_deviation": 3,
            "max_distance_from_center_affecting_height_bias": 8,
            "max_distance_from_edge_affecting_chance_of_speleothem": 3,
            "max_stalagmite_stalactite_height_diff": 1,
            "pointed_block": "minecraft:pointed_dripstone",
            "radius": {"type": "minecraft:uniform", "max_inclusive": 8, "min_inclusive": 2},
            "replaceable_blocks": "#minecraft:dripstone_replaceable_blocks",
            "speleothem_block_layer_thickness": {
                "type": "minecraft:uniform", "max_inclusive": 4, "min_inclusive": 2
            },
            "wetness": {
                "type": "minecraft:clamped_normal", "deviation": 0.3, "max": 0.9, "mean": 0.1,
                "min": 0.1
            }
        }"##;
        let cluster = SpeleothemCluster::parse(&json(text)).expect("the pack's cluster");
        assert_eq!(cluster.base_block, "minecraft:dripstone_block");
        assert_eq!(cluster.pointed_block, "minecraft:pointed_dripstone");
        assert_eq!(
            cluster.replaceable,
            "minecraft:dripstone_replaceable_blocks"
        );
        assert!(matches!(
            cluster.radius,
            IntProvider::Uniform { min: 2, max: 8 }
        ));
        assert!(matches!(
            cluster.height,
            IntProvider::Uniform { min: 3, max: 6 }
        ));
        assert!(matches!(
            cluster.speleothem_block_layer_thickness,
            IntProvider::Uniform { min: 2, max: 4 }
        ));
        assert!(matches!(
            cluster.wetness,
            FloatProvider::ClampedNormal { .. }
        ));
        match cluster.density {
            FloatProvider::Uniform { min, max } => {
                assert!((min - 0.3).abs() < 1e-6);
                assert!((max - 0.7).abs() < 1e-6);
            }
            other => panic!("density read as {other:?}"),
        }
        assert_eq!(cluster.floor_to_ceiling_search_range, 12);
        assert_eq!(cluster.max_stalagmite_stalactite_height_diff, 1);
    }
    /// An int provider draws from the stream and a constant costs no draw, which is what keeps a cluster's
    /// column aligned with the game's when a field it does not use is written as a constant.
    #[test]
    fn an_int_provider_draws_and_a_constant_costs_nothing() {
        let constant = IntProvider::Constant(5);
        let uniform = IntProvider::Uniform { min: 2, max: 8 };
        let mut with_constant = LegacyRandom::new(12_345);
        assert_eq!(constant.sample(&mut with_constant), 5);
        let mut fresh = LegacyRandom::new(12_345);
        assert_eq!(
            uniform.sample(&mut with_constant),
            uniform.sample(&mut fresh)
        );
        for _ in 0..32 {
            assert!((2..=8).contains(&uniform.sample(&mut fresh)));
        }
    }
}
