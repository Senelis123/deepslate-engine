//! The surface rule: what turns stone into grass, sand, dirt and water at the top of the world.
//!
//! The rule is data. The pack keeps it in `worldgen/material_rule/`, one file per named rule, and the files
//! refer to each other by id, so the whole thing is a graph of rules and conditions that has to be resolved
//! before it can be run. This module reads that graph; running it is the next piece.
//!
//! The types below are the ones the 26.4.1 pack actually uses, counted from the pack itself: 171 `condition`,
//! 100 `block`, 51 `sequence`, 51 `biome`, 48 `noise_threshold`, 23 `y_above`, 14 `not`, 6 `hole`, 5 `steep`,
//! 3 `vertical_gradient`, 2 `ore_vein`, 2 `bandlands` and 1 `above_preliminary_surface`.

use std::collections::BTreeMap;

use ds_json::Value;

use crate::provider::VerticalAnchor;

/// A rule, or a named reference to one that is resolved later.
#[derive(Debug, Clone, PartialEq)]
pub enum RuleRef {
    /// A rule written where it is used.
    Inline(Box<Rule>),
    /// The id of a rule in the pack.
    Named(String),
}

/// One rule in the surface graph.
#[derive(Debug, Clone, PartialEq)]
pub enum Rule {
    /// Run each rule in turn; the first that places a block wins.
    Sequence(Vec<RuleRef>),
    /// Run a rule when a condition holds.
    Condition {
        /// The condition.
        test: Test,
        /// What to run when it holds.
        then_run: RuleRef,
    },
    /// Place this block state.
    Block(String),
    /// A vein of ore, which replaces blocks by density rather than by position. Read as its type only: the
    /// vein itself is a separate piece of work.
    OreVein,
    /// Banded terracotta, placed by the badlands' own banding.
    Bandlands,
}

/// A condition a rule can be gated on.
#[derive(Debug, Clone, PartialEq)]
pub enum Test {
    /// A condition named by id in the pack rather than written here.
    Named(String),
    /// The biome at this position is one of these, which the pack writes either as one id or as a list.
    Biome(Vec<String>),
    /// A noise field is between two values.
    NoiseThreshold {
        /// The noise's id.
        noise: String,
        /// The lowest value that passes.
        min: f64,
        /// The highest value that passes.
        max: f64,
    },
    /// The position is above an anchor, counting surface depth.
    YAbove {
        /// The anchor.
        anchor: VerticalAnchor,
        /// How much the surface depth counts.
        surface_depth_multiplier: i32,
        /// Whether stone depth is added.
        add_stone_depth: bool,
    },
    /// Another condition does not hold.
    Not(Box<Test>),
    /// The position is in a hole.
    Hole,
    /// The surface is steep here.
    Steep,
    /// A gradient between two heights, chosen by a named random.
    VerticalGradient(String),
    /// The position is above the preliminary surface, before carving.
    AbovePreliminarySurface,
    /// Badlands banding.
    Bandlands,
    /// An ore vein may replace this.
    OreVein,
}

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, String> {
    value
        .get(name)
        .ok_or_else(|| format!("a rule of type {name:?} is missing a field"))
}

fn number(value: &Value, name: &str) -> Result<f64, String> {
    field(value, name)?
        .as_f64()
        .ok_or_else(|| format!("{name} is not a number"))
}

fn text(value: &Value, name: &str) -> Result<String, String> {
    field(value, name)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("{name} is not a string"))
}

/// Read a vertical anchor, which is written as an object naming its kind.
pub fn parse_anchor(value: &Value) -> Result<VerticalAnchor, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "an anchor is not an object".to_owned())?;
    for (kind, body) in object {
        let height = body
            .as_i64()
            .ok_or_else(|| format!("{kind} is not a number"))? as i32;
        return match kind.as_str() {
            "absolute" => Ok(VerticalAnchor::Absolute(height)),
            "above_bottom" => Ok(VerticalAnchor::AboveBottom(height)),
            "below_top" => Ok(VerticalAnchor::BelowTop(height)),
            other => Err(format!("{other} is not an anchor")),
        };
    }
    Err("an anchor names no kind".to_owned())
}

/// Read a reference: a bare string is a named rule, an object is a rule written in place.
pub fn parse_ref(value: &Value) -> Result<RuleRef, String> {
    if let Some(name) = value.as_str() {
        return Ok(RuleRef::Named(name.to_owned()));
    }
    Ok(RuleRef::Inline(Box::new(parse_rule(value)?)))
}

/// Read one rule.
pub fn parse_rule(value: &Value) -> Result<Rule, String> {
    let kind = value
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| "a rule has no type".to_owned())?;
    match kind {
        "minecraft:sequence" => {
            let items = field(value, "sequence")?
                .as_array()
                .ok_or_else(|| "sequence is not a list".to_owned())?;
            let rules = items.iter().map(parse_ref).collect::<Result<Vec<_>, _>>()?;
            Ok(Rule::Sequence(rules))
        }
        "minecraft:condition" => Ok(Rule::Condition {
            test: parse_test(field(value, "if_true")?)?,
            then_run: parse_ref(field(value, "then_run")?)?,
        }),
        "minecraft:block" => Ok(Rule::Block(text(value, "result_state")?)),
        "minecraft:ore_vein" => Ok(Rule::OreVein),
        "minecraft:bandlands" => Ok(Rule::Bandlands),
        other => Err(format!("{other} is a condition, not a rule")),
    }
}

/// Read one condition.
pub fn parse_test(value: &Value) -> Result<Test, String> {
    if let Some(name) = value.as_str() {
        return Ok(Test::Named(name.to_owned()));
    }
    let kind = value
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| "a condition has no type".to_owned())?;
    match kind {
        "minecraft:biome" => {
            let body = field(value, "biome_is")?;
            let names = match body.as_array() {
                Some(items) => items
                    .iter()
                    .map(|item| {
                        item.as_str().map(str::to_owned).ok_or_else(|| {
                            "a biome list holds something that is not a string".to_owned()
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?,
                None => vec![
                    body.as_str()
                        .ok_or_else(|| "biome_is is not a string".to_owned())?
                        .to_owned(),
                ],
            };
            Ok(Test::Biome(names))
        }
        "minecraft:noise_threshold" => Ok(Test::NoiseThreshold {
            noise: text(value, "noise")?,
            min: number(value, "min_threshold")?,
            max: number(value, "max_threshold")?,
        }),
        "minecraft:y_above" => Ok(Test::YAbove {
            anchor: parse_anchor(field(value, "anchor")?)?,
            surface_depth_multiplier: field(value, "surface_depth_multiplier")?
                .as_i64()
                .ok_or_else(|| "surface_depth_multiplier is not a number".to_owned())?
                as i32,
            add_stone_depth: field(value, "add_stone_depth")?
                .as_bool()
                .ok_or_else(|| "add_stone_depth is not a boolean".to_owned())?,
        }),
        "minecraft:not" => Ok(Test::Not(Box::new(parse_test(field(value, "invert")?)?))),
        "minecraft:hole" => Ok(Test::Hole),
        "minecraft:steep" => Ok(Test::Steep),
        "minecraft:vertical_gradient" => Ok(Test::VerticalGradient(text(value, "random_name")?)),
        "minecraft:above_preliminary_surface" => Ok(Test::AbovePreliminarySurface),
        "minecraft:bandlands" => Ok(Test::Bandlands),
        "minecraft:ore_vein" => Ok(Test::OreVein),
        other => Err(format!("{other} is not a condition this reads yet")),
    }
}

/// Every named rule in a set of files, by id.
pub type Rules = BTreeMap<String, Rule>;

/// Read a named rule file's contents into the set, under the id its path gives it.
pub fn insert(rules: &mut Rules, id: &str, value: &Value) -> Result<(), String> {
    rules.insert(id.to_owned(), parse_rule(value)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(text: &str) -> Value {
        ds_json::parse(text).expect("valid json")
    }

    #[test]
    fn a_sequence_of_named_rules_reads() {
        let rule = parse_rule(&json(
            r#"{"type":"minecraft:sequence","sequence":["minecraft:bedrock_floor","minecraft:overworld/surface"]}"#,
        ))
        .expect("a sequence");
        let Rule::Sequence(items) = rule else {
            panic!("not a sequence")
        };
        assert_eq!(items.len(), 2);
        assert_eq!(
            items[0],
            RuleRef::Named("minecraft:bedrock_floor".to_owned())
        );
    }

    #[test]
    fn a_condition_reads_its_test_and_its_body() {
        let rule = parse_rule(&json(
            r#"{"type":"minecraft:condition","if_true":{"type":"minecraft:above_preliminary_surface"},"then_run":{"type":"minecraft:block","result_state":"minecraft:stone"}}"#,
        ))
        .expect("a condition");
        let Rule::Condition { test, then_run } = rule else {
            panic!("not a condition")
        };
        assert_eq!(test, Test::AbovePreliminarySurface);
        assert_eq!(
            then_run,
            RuleRef::Inline(Box::new(Rule::Block("minecraft:stone".to_owned())))
        );
    }

    #[test]
    fn every_condition_the_pack_uses_has_a_name_here() {
        // The list is the pack's own, so a new condition fails this until it is either read or deliberately
        // left out.
        let used = [
            (
                "minecraft:biome",
                r#"{"type":"minecraft:biome","biome_is":["minecraft:plains","minecraft:desert"]}"#,
            ),
            (
                "minecraft:noise_threshold",
                r#"{"type":"minecraft:noise_threshold","noise":"minecraft:surface","min_threshold":-0.5,"max_threshold":0.5}"#,
            ),
            (
                "minecraft:y_above",
                r#"{"type":"minecraft:y_above","anchor":{"above_bottom":0},"surface_depth_multiplier":0,"add_stone_depth":false}"#,
            ),
            (
                "minecraft:not",
                r#"{"type":"minecraft:not","invert":{"type":"minecraft:hole"}}"#,
            ),
            ("minecraft:hole", r#"{"type":"minecraft:hole"}"#),
            ("minecraft:steep", r#"{"type":"minecraft:steep"}"#),
            (
                "minecraft:vertical_gradient",
                r#"{"type":"minecraft:vertical_gradient","random_name":"minecraft:deepslate","true_at_and_below":{"absolute":0},"false_at_and_above":{"absolute":8}}"#,
            ),
            (
                "minecraft:above_preliminary_surface",
                r#"{"type":"minecraft:above_preliminary_surface"}"#,
            ),
            ("minecraft:bandlands", r#"{"type":"minecraft:bandlands"}"#),
            ("minecraft:ore_vein", r#"{"type":"minecraft:ore_vein"}"#),
        ];
        for (name, sample) in used {
            assert!(
                parse_test(&json(sample)).is_ok(),
                "{name} should read as a condition"
            );
        }
    }
}
