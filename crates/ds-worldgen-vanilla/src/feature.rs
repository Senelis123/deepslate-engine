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

use crate::provider::VerticalAnchor;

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
        let Ok(entries) = std::fs::read_dir(directory) else {
            return Ok(Self { tags });
        };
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
                // An entry is either an id or an object naming one, and a tag may name another tag; only the ids
                // are kept here, which is enough for the ore predicates this reads.
                let id = item
                    .as_str()
                    .map(str::to_owned)
                    .or_else(|| item.get("id").and_then(ds_json::Value::as_str).map(str::to_owned));
                if let Some(id) = id {
                    if !id.starts_with('#') {
                        blocks.push(id);
                    }
                }
            }
            tags.insert(format!("minecraft:{name}"), blocks);
        }
        Ok(Self { tags })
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
    /// Every one of these holds.
    AllOf(Vec<Predicate>),
}

impl Predicate {
    /// Whether the block satisfies the predicate.
    #[must_use]
    pub fn test(&self, tags: &Tags, block: &str) -> bool {
        match self {
            Predicate::Tag(tag) => tags.contains(tag, block),
            Predicate::AllOf(items) => items.iter().all(|item| item.test(tags, block)),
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
            "minecraft:all_of" => {
                let rules = value
                    .get("rules")
                    .and_then(ds_json::Value::as_array)
                    .ok_or_else(|| "an all_of has no rules".to_owned())?;
                // A rule that is only a height bound does not narrow which blocks are replaced, so it is read as
                // always true here and named in the docs as not applied.
                let mut items = Vec::new();
                for rule in rules {
                    if rule.get("predicate_type").is_some() {
                        items.push(Self::parse(rule)?);
                    }
                }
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

/// One placement modifier a placed feature asks for.
#[derive(Debug, Clone)]
pub enum Modifier {
    /// Repeat each position this many times.
    Count(i32),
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
            "minecraft:count" => Ok(Modifier::Count(
                value
                    .get("count")
                    .and_then(ds_json::Value::as_i64)
                    .ok_or_else(|| "a count has no count".to_owned())? as i32,
            )),
            "minecraft:rarity_filter" => Ok(Modifier::Rarity(
                value
                    .get("chance")
                    .and_then(ds_json::Value::as_f64)
                    .ok_or_else(|| "a rarity filter has no chance".to_owned())? as f32,
            )),
            "minecraft:in_square" => Ok(Modifier::InSquare),
            "minecraft:height_range" => Ok(Modifier::HeightRange(HeightProvider::parse(
                value
                    .get("height")
                    .ok_or_else(|| "a height range has no height".to_owned())?,
            )?)),
            "minecraft:biome" => Ok(Modifier::Biome),
            other => Err(format!("{other} is not a placement modifier this reads yet")),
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
        Ok(Self {
            feature,
            modifiers,
        })
    }
}

/// Read a configured feature, which the pack writes either as one feature or as a sequence of them.
///
/// # Errors
///
/// Returns the type this code cannot read yet.
pub fn parse_configured(value: &ds_json::Value) -> Result<Vec<Ore>, String> {
    let kind = value
        .get("type")
        .and_then(ds_json::Value::as_str)
        .unwrap_or_default();
    match kind {
        "minecraft:ore" => Ok(vec![Ore::parse(value)?]),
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
        other => Err(format!("{other} is not a configured feature this reads yet")),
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
        assert_eq!(ores[0].size, 4);
        assert_eq!(ores[1].size, 6);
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
        assert!(matches!(placed.modifiers[0], Modifier::Count(20)));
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
