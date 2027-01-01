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
#[derive(Debug, Clone, Copy)]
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
            other => Err(format!("{other} is not a count provider this reads yet")),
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
        "minecraft:ore" => true,
        "minecraft:speleothem" => true,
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

/// A configured feature this stage can place.
#[derive(Debug, Clone)]
pub enum Feature {
    /// An ore: a vein of one block through another.
    Ore(Ore),
    /// A speleothem: a pointed block grown from a base, which is what the dripstone features are.
    Speleothem(Speleothem),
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
        let replaceable = value
            .get("replaceable_blocks")
            .and_then(ds_json::Value::as_str)
            .ok_or_else(|| "a speleothem has no replaceable_blocks".to_owned())?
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
        "minecraft:speleothem" => Ok(vec![Feature::Speleothem(Speleothem::parse(value)?)]),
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

    #[test]
    fn a_modifier_this_does_not_read_is_named_rather_than_ignored() {
        let error = Modifier::parse(&json(r#"{"type":"minecraft:environment_scan"}"#))
            .expect_err("an unread modifier");
        assert!(error.contains("minecraft:environment_scan"), "{error}");
    }
}
