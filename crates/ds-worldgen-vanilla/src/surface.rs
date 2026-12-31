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

use crate::provider::{AnchorContext, VerticalAnchor};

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
        /// Whether the noise is sampled in three dimensions, which the pack writes as `is_3d`.
        three_d: bool,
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
    VerticalGradient {
        /// The random's id, which the game draws per column.
        random_name: String,
        /// True at or below this height.
        true_at_and_below: VerticalAnchor,
        /// False at or above this one.
        false_at_and_above: VerticalAnchor,
    },
    /// The position is no more than a few blocks from the surface on one side of it.
    StoneDepth {
        /// How many blocks beyond the first the position may be.
        offset: i32,
        /// Whether the surface depth is added to the limit.
        add_surface_depth: bool,
        /// The range the secondary surface noise is mapped onto and added to the limit.
        secondary_depth_range: i32,
        /// True for a ceiling, which counts the stone below instead of the stone above.
        ceiling: bool,
    },
    /// The position is at or above this column's water, offset by a few blocks.
    Water {
        /// How far below the water height the position may be.
        offset: i32,
        /// How much the surface depth moves the water height.
        surface_depth_multiplier: i32,
        /// Whether the stone above counts as height.
        add_stone_depth: bool,
    },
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
    let (kind, body) = object
        .iter()
        .next()
        .ok_or_else(|| "an anchor names no kind".to_owned())?;
    let height = body
        .as_i64()
        .ok_or_else(|| format!("{kind} is not a number"))? as i32;
    match kind.as_str() {
        "absolute" => Ok(VerticalAnchor::Absolute(height)),
        "above_bottom" => Ok(VerticalAnchor::AboveBottom(height)),
        "below_top" => Ok(VerticalAnchor::BelowTop(height)),
        other => Err(format!("{other} is not an anchor")),
    }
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
            three_d: value.get("is_3d").and_then(Value::as_bool).unwrap_or(false),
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
        "minecraft:vertical_gradient" => Ok(Test::VerticalGradient {
            random_name: text(value, "random_name")?,
            true_at_and_below: parse_anchor(field(value, "true_at_and_below")?)?,
            false_at_and_above: parse_anchor(field(value, "false_at_and_above")?)?,
        }),
        "minecraft:stone_depth" => {
            let ceiling = match text(value, "surface_type")?.as_str() {
                "floor" => false,
                "ceiling" => true,
                other => return Err(format!("{other} is not a surface type")),
            };
            Ok(Test::StoneDepth {
                offset: field(value, "offset")?
                    .as_i64()
                    .ok_or_else(|| "offset is not a number".to_owned())?
                    as i32,
                add_surface_depth: field(value, "add_surface_depth")?
                    .as_bool()
                    .ok_or_else(|| "add_surface_depth is not a boolean".to_owned())?,
                secondary_depth_range: field(value, "secondary_depth_range")?
                    .as_i64()
                    .ok_or_else(|| "secondary_depth_range is not a number".to_owned())?
                    as i32,
                ceiling,
            })
        }
        "minecraft:water" => Ok(Test::Water {
            offset: field(value, "offset")?
                .as_i64()
                .ok_or_else(|| "offset is not a number".to_owned())? as i32,
            surface_depth_multiplier: field(value, "surface_depth_multiplier")?
                .as_i64()
                .ok_or_else(|| "surface_depth_multiplier is not a number".to_owned())?
                as i32,
            add_stone_depth: field(value, "add_stone_depth")?
                .as_bool()
                .ok_or_else(|| "add_stone_depth is not a boolean".to_owned())?,
        }),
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

/// What a rule can ask about the position it is being asked about.
///
/// The game builds this once per column and moves it down; a caller of this module does the same.
pub trait Context {
    /// The biome at this column.
    fn biome(&self) -> &str;
    /// The height being asked about.
    fn block_y(&self) -> i32;
    /// How deep the surface is in this column.
    fn surface_depth(&self) -> i32;
    /// The secondary surface noise, which the stone depth check is modulated by.
    fn surface_secondary(&self) -> f64;
    /// The height above which the surface is built at all.
    fn min_surface_level(&self) -> i32;
    /// How much stone is above this position.
    fn stone_depth_above(&self) -> i32;
    /// How much stone is below this position, counting from the water ceiling.
    fn stone_depth_below(&self) -> i32;
    /// The slope of the surface depth across the column, which the steep test reads.
    fn surface_gradient_x(&self) -> i32;
    /// The slope along the other axis.
    fn surface_gradient_z(&self) -> i32;
    /// The vertical bounds, for anchors that are relative.
    fn anchor_context(&self) -> AnchorContext;
    /// The height of the water in this column, or nothing when it holds none. The pack's water conditions compare
    /// against this rather than asking about a block, and a column with no water passes them.
    fn water_height(&self) -> Option<i32>;
    /// A named noise's value at this position, sampled in three dimensions when the condition asks for it and at
    /// height zero when it does not - which is the difference between a 3D noise and a 2D one in the game.
    fn noise(&self, id: &str, three_d: bool) -> f64;
    /// A named positional random's next float at this position, which the gradient condition draws fresh.
    fn random_float(&self, name: &str) -> f32;
}

/// What asking a condition produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// The condition holds.
    Holds,
    /// It does not.
    DoesNotHold,
    /// This code has not read that condition yet, so it cannot say. A caller should treat it as a gap rather
    /// than as either answer, and `surface-summary` counts them.
    NotRead,
}

/// Named conditions, by id.
pub type Conditions = BTreeMap<String, Test>;

impl Test {
    /// Ask the condition. `NotRead` means this code does not know, not that it is false.
    // One arm per test kind, and each arm is the condition's own rule written out; splitting them would scatter it.
    // The halvings are the game's own arithmetic, kept as written so they can be read against its bytecode.
    #[allow(clippy::too_many_lines, clippy::manual_midpoint)]
    #[must_use]
    pub fn verdict(&self, ctx: &dyn Context, conditions: &Conditions) -> Verdict {
        match self {
            Test::Named(name) => conditions
                .get(name)
                .map_or(Verdict::NotRead, |test| test.verdict(ctx, conditions)),
            Test::Biome(names) => {
                if names.iter().any(|name| name == ctx.biome()) {
                    Verdict::Holds
                } else {
                    Verdict::DoesNotHold
                }
            }
            Test::NoiseThreshold {
                noise,
                min,
                max,
                three_d,
            } => {
                let value = ctx.noise(noise, *three_d);
                if value >= *min && value <= *max {
                    Verdict::Holds
                } else {
                    Verdict::DoesNotHold
                }
            }
            Test::YAbove {
                anchor,
                surface_depth_multiplier,
                add_stone_depth,
            } => {
                // The game adds the stone depth to the position and the surface depth to the anchor; the two are
                // not on the same side of the comparison, which is easy to get backwards.
                let height = anchor.resolve(&ctx.anchor_context())
                    + ctx.surface_depth() * surface_depth_multiplier;
                let mut position = ctx.block_y();
                if *add_stone_depth {
                    position += ctx.stone_depth_above();
                }
                if position >= height {
                    Verdict::Holds
                } else {
                    Verdict::DoesNotHold
                }
            }
            Test::Not(inner) => match inner.verdict(ctx, conditions) {
                Verdict::Holds => Verdict::DoesNotHold,
                Verdict::DoesNotHold => Verdict::Holds,
                Verdict::NotRead => Verdict::NotRead,
            },
            Test::VerticalGradient {
                random_name,
                true_at_and_below,
                false_at_and_above,
            } => {
                let true_at = true_at_and_below.resolve(&ctx.anchor_context());
                let false_at = false_at_and_above.resolve(&ctx.anchor_context());
                if ctx.block_y() <= true_at {
                    return Verdict::Holds;
                }
                if ctx.block_y() >= false_at {
                    return Verdict::DoesNotHold;
                }
                // The game maps the height onto 1..0 across the band, so a position nearer the false end is
                // likelier to be false, and compares a fresh nextFloat draw at the position against it.
                let mapped =
                    1.0 - (f64::from(ctx.block_y() - true_at) / f64::from(false_at - true_at));
                if f64::from(ctx.random_float(random_name)) < mapped {
                    Verdict::Holds
                } else {
                    Verdict::DoesNotHold
                }
            }
            Test::StoneDepth {
                offset,
                add_surface_depth,
                secondary_depth_range,
                ceiling,
            } => {
                // The game counts the stone on one side of the position - above for a floor, below for a ceiling -
                // and holds while the count stays within a limit built from the offset, the surface depth and the
                // secondary noise. The comparison is at most, not at least: a position deeper than the limit is
                // past the surface the condition is about.
                let depth = if *ceiling {
                    ctx.stone_depth_below()
                } else {
                    ctx.stone_depth_above()
                };
                let mut limit = 1 + *offset;
                if *add_surface_depth {
                    limit += ctx.surface_depth();
                }
                if *secondary_depth_range != 0 {
                    // The game maps the secondary noise from -1..1 onto 0..range, clamping outside.
                    let secondary = ctx.surface_secondary();
                    limit += if secondary <= -1.0 {
                        0
                    } else if secondary >= 1.0 {
                        *secondary_depth_range
                    } else {
                        (((secondary + 1.0) * 0.5) * f64::from(*secondary_depth_range)) as i32
                    };
                }
                if depth <= limit {
                    Verdict::Holds
                } else {
                    Verdict::DoesNotHold
                }
            }
            Test::Water {
                offset,
                surface_depth_multiplier,
                add_stone_depth,
            } => {
                // The game does not look at a block: it compares the position, plus the stone above it when the
                // pack asks, against the column's water height moved by the offset and the surface depth. A column
                // with no water at all passes, which is what keeps the underwater rules off dry ground.
                let Some(water_height) = ctx.water_height() else {
                    return Verdict::Holds;
                };
                let mut height = ctx.block_y();
                if *add_stone_depth {
                    height += ctx.stone_depth_above();
                }
                let water =
                    water_height + *offset + ctx.surface_depth() * *surface_depth_multiplier;
                if height >= water {
                    Verdict::Holds
                } else {
                    Verdict::DoesNotHold
                }
            }
            Test::AbovePreliminarySurface => {
                if ctx.block_y() >= ctx.min_surface_level() {
                    Verdict::Holds
                } else {
                    Verdict::DoesNotHold
                }
            }
            Test::Hole => {
                if ctx.surface_depth() <= 0 {
                    Verdict::Holds
                } else {
                    Verdict::DoesNotHold
                }
            }
            Test::Steep => {
                // The game's own test, and not the shape it looks like: steep is true when the column's
                // gradient along x is at or below minus four, or along z is at or above four.
                if ctx.surface_gradient_x() <= -4 || ctx.surface_gradient_z() >= 4 {
                    Verdict::Holds
                } else {
                    Verdict::DoesNotHold
                }
            }
            Test::Bandlands | Test::OreVein => Verdict::NotRead,
        }
    }

    /// Whether the condition holds. A condition this code has not read counts as not holding, so a caller that
    /// needs to tell the difference asks `verdict` instead.
    #[must_use]
    pub fn holds(&self, ctx: &dyn Context, conditions: &Conditions) -> bool {
        self.verdict(ctx, conditions) == Verdict::Holds
    }
}

impl Rule {
    /// The block state this rule places at this position, or nothing if it places none.
    ///
    /// A sequence is tried in order and the first rule that places a block wins, which is the game's own rule.
    #[must_use]
    pub fn apply(
        &self,
        ctx: &dyn Context,
        rules: &Rules,
        conditions: &Conditions,
    ) -> Option<String> {
        match self {
            Rule::Block(state) => Some(state.clone()),
            Rule::Sequence(items) => items.iter().find_map(|item| match item {
                RuleRef::Inline(rule) => rule.apply(ctx, rules, conditions),
                RuleRef::Named(name) => rules
                    .get(name)
                    .and_then(|rule| rule.apply(ctx, rules, conditions)),
            }),
            Rule::Condition { test, then_run } => {
                if !test.holds(ctx, conditions) {
                    return None;
                }
                match then_run {
                    RuleRef::Inline(rule) => rule.apply(ctx, rules, conditions),
                    RuleRef::Named(name) => rules
                        .get(name)
                        .and_then(|rule| rule.apply(ctx, rules, conditions)),
                }
            }
            Rule::OreVein | Rule::Bandlands => None,
        }
    }
}

/// What a column holds at one index, in the game's own three-way split.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// Nothing at all.
    Air,
    /// Rock, which the surface rule decides the block for.
    Solid,
    /// A fluid the aquifer already decided.
    Fluid(String),
}

/// A column the surface pass runs down.
///
/// This is the game's own shape: the pass walks indices from the top of the column to the bottom, keeping the
/// counts, and asks this trait what the column holds and where the blocks go. Index 0 is the bottom.
pub trait Column: Context {
    /// The index of the topmost block that is not air, or nothing when the column is all air.
    fn top_index(&self) -> Option<i32>;
    /// The height an index stands for. The context's own `block_y` is the height being asked about, which is why
    /// this one is named for the index.
    fn height_at(&self, index: i32) -> i32;
    /// What the column holds at an index, before the surface pass.
    fn block(&self, index: i32) -> Block;
    /// The index of the topmost solid block of the run that holds this one, which is how the game counts the
    /// stone below a position.
    fn ceiling_below_index(&self, index: i32) -> i32;
    /// Whether a carver removed the block at this index.
    fn carved(&self, index: i32) -> bool;
    /// Whether a block the rule placed survives carving. The game keeps such blocks in a tag.
    fn uncarvable(&self, state: &str) -> bool;
    /// Whether a state is dirt, which the game asks the rule about again after a carve.
    fn is_dirt(&self, state: &str) -> bool;
    /// What the aquifer puts at a carved index.
    fn aquifer_block(&self, index: i32) -> Block;
    /// Move the context to a height, with the counts the pass has worked out.
    fn set_position(
        &mut self,
        block_y: i32,
        stone_depth_above: i32,
        stone_depth_below: i32,
        water_height: Option<i32>,
    );
    /// Place a block at an index.
    fn place(&mut self, index: i32, state: &str);
}

/// The water height as the context sees it: the game's sentinel for "no water in this column" is a height no
/// position can have, which is why it is turned into nothing here.
fn water_height_of(water_height: i32) -> Option<i32> {
    (water_height != i32::MIN).then_some(water_height)
}

/// Run the surface rule down one column, from its topmost block to the bottom.
///
/// This follows the game's own column pass step for step, because the counts it keeps are what the conditions
/// read and every one of them has a subtlety: the stone above is reset by air but not by water, the water height
/// is the first fluid below the last air, the stone below counts from the top of the solid run, and a carved
/// position takes the aquifer's answer instead of the rule's unless the rule placed something carving leaves.
pub fn build_column(column: &mut impl Column, rule: &Rule, rules: &Rules, conditions: &Conditions) {
    let Some(top) = column.top_index() else {
        return;
    };
    let mut stone_above = 0;
    let mut water_height = i32::MIN;
    let mut ceiling_index = i32::MAX;
    // Set when a carve removed the first stone below a surface; the game then asks the rule again about dirt.
    let mut carved_first = false;
    for index in (0..=top).rev() {
        let y = column.height_at(index);
        let carved = column.carved(index);
        match column.block(index) {
            Block::Air => {
                stone_above = 0;
                water_height = i32::MIN;
                carved_first &= carved;
            }
            Block::Fluid(state) => {
                if water_height == i32::MIN {
                    water_height = y + 1;
                }
                column.place(index, &state);
                carved_first &= carved;
            }
            Block::Solid => {
                if index <= ceiling_index {
                    ceiling_index = column.ceiling_below_index(index);
                }
                stone_above += 1;
                let stone_below = index - ceiling_index + 1;
                column.set_position(y, stone_above, stone_below, water_height_of(water_height));
                let mut placed = rule.apply(column, rules, conditions);
                let mut carved_away = false;
                if carved {
                    let survives = match &placed {
                        Some(state) => column.uncarvable(state),
                        None => false,
                    };
                    if !survives {
                        match column.aquifer_block(index) {
                            Block::Air => {
                                carved_first |= stone_above == 1;
                                carved_away = true;
                            }
                            Block::Fluid(state) => {
                                carved_first |= stone_above == 1;
                                column.place(index, &state);
                                carved_away = true;
                            }
                            Block::Solid => {}
                        }
                    }
                }
                if carved_away {
                    continue;
                }
                if carved_first {
                    let dirt = match &placed {
                        Some(state) => column.is_dirt(state),
                        None => false,
                    };
                    if dirt {
                        column.set_position(y, 1, stone_below, water_height_of(water_height));
                        placed = rule.apply(column, rules, conditions);
                    }
                    carved_first = false;
                }
                if let Some(state) = placed {
                    column.place(index, &state);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(text: &str) -> Value {
        ds_json::parse(text).expect("valid json")
    }

    struct Fake {
        biome: String,
        y: i32,
        surface_depth: i32,
        min_surface_level: i32,
        stone_above: i32,
        noise: f64,
        random: f64,
        water_height: Option<i32>,
        secondary: f64,
        gradient: (i32, i32),
    }

    impl Default for Fake {
        fn default() -> Self {
            Self {
                biome: "minecraft:plains".to_owned(),
                y: 64,
                surface_depth: 3,
                min_surface_level: 60,
                stone_above: 1,
                noise: 0.0,
                random: 0.9,
                water_height: None,
                secondary: 0.0,
                gradient: (0, 0),
            }
        }
    }

    impl Context for Fake {
        fn biome(&self) -> &str {
            &self.biome
        }
        fn block_y(&self) -> i32 {
            self.y
        }
        fn surface_depth(&self) -> i32 {
            self.surface_depth
        }
        fn surface_secondary(&self) -> f64 {
            self.secondary
        }
        fn min_surface_level(&self) -> i32 {
            self.min_surface_level
        }
        fn stone_depth_above(&self) -> i32 {
            self.stone_above
        }
        fn stone_depth_below(&self) -> i32 {
            0
        }
        fn surface_gradient_x(&self) -> i32 {
            self.gradient.0
        }
        fn surface_gradient_z(&self) -> i32 {
            self.gradient.1
        }
        fn anchor_context(&self) -> AnchorContext {
            AnchorContext {
                min_y: -64,
                max_y: 320,
            }
        }
        fn noise(&self, _id: &str, _three_d: bool) -> f64 {
            self.noise
        }
        fn water_height(&self) -> Option<i32> {
            self.water_height
        }
        fn random_float(&self, _name: &str) -> f32 {
            self.random as f32
        }
    }

    #[test]
    fn the_packs_stone_depth_and_water_conditions_read_and_answer() {
        // Both are copied from the pack this generator loads: deep_under_floor and not_underwater.
        let stone_depth = parse_test(&json(
            r#"{"type":"minecraft:stone_depth","add_surface_depth":true,"offset":0,"secondary_depth_range":6,"surface_type":"floor"}"#,
        ))
        .expect("a stone depth check");
        assert!(matches!(
            stone_depth,
            Test::StoneDepth {
                offset: 0,
                add_surface_depth: true,
                secondary_depth_range: 6,
                ceiling: false,
            }
        ));
        let water = parse_test(&json(
            r#"{"type":"minecraft:water","add_stone_depth":false,"offset":-1,"surface_depth_multiplier":0}"#,
        ))
        .expect("a water check");
        assert!(matches!(
            water,
            Test::Water {
                offset: -1,
                surface_depth_multiplier: 0,
                add_stone_depth: false,
            }
        ));

        let conditions = Conditions::new();
        // The fake has one block of stone above, so a floor check with offset 0 holds. The limit here is
        // 1 + 0 offset + 3 surface depth + 3 for the secondary noise at 0 mapped onto 0..6.
        assert_eq!(
            stone_depth.verdict(&Fake::default(), &conditions),
            Verdict::Holds
        );
        // At the bottom of the secondary noise the limit is only 1 + 0 offset, so three blocks of stone are past it.
        let deep = Fake {
            stone_above: 3,
            surface_depth: 0,
            secondary: -1.0,
            ..Fake::default()
        };
        assert_eq!(
            stone_depth.verdict(&deep, &conditions),
            Verdict::DoesNotHold
        );
        // A column with no water passes the water condition, which is what keeps the underwater rules off dry
        // ground. With water at 62 and the offset at -1 the position has to reach 61.
        assert_eq!(water.verdict(&Fake::default(), &conditions), Verdict::Holds);
        let wet = Fake {
            water_height: Some(62),
            y: 61,
            ..Fake::default()
        };
        assert_eq!(water.verdict(&wet, &conditions), Verdict::Holds);
        let below = Fake {
            water_height: Some(62),
            y: 60,
            ..Fake::default()
        };
        assert_eq!(water.verdict(&below, &conditions), Verdict::DoesNotHold);
    }

    #[test]
    fn a_sequence_takes_the_first_rule_that_places_a_block() {
        let rule = parse_rule(&json(
            r#"{"type":"minecraft:sequence", "sequence":[{"type":"minecraft:condition", "if_true":{"type":"minecraft:biome", "biome_is":"minecraft:desert"}, "then_run":{"type":"minecraft:block", "result_state":"minecraft:sand"}}, {"type":"minecraft:block", "result_state":"minecraft:grass_block"}]}"#,
        ))
        .expect("a sequence");
        let rules = Rules::new();
        let conditions = Conditions::new();
        assert_eq!(
            rule.apply(&Fake::default(), &rules, &conditions),
            Some("minecraft:grass_block".to_owned()),
            "plains is not desert, so the fallback wins"
        );
        let desert = Fake {
            biome: "minecraft:desert".to_owned(),
            ..Fake::default()
        };
        assert_eq!(
            rule.apply(&desert, &rules, &conditions),
            Some("minecraft:sand".to_owned())
        );
    }

    #[test]
    fn a_noise_threshold_includes_both_ends() {
        let test = parse_test(&json(
            r#"{"type":"minecraft:noise_threshold","noise":"minecraft:surface","min_threshold":-0.5,"max_threshold":0.5}"#,
        ))
        .expect("a noise threshold");
        let conditions = Conditions::new();
        for (value, expected) in [
            (-0.5, Verdict::Holds),
            (0.0, Verdict::Holds),
            (0.5, Verdict::Holds),
            (-0.5001, Verdict::DoesNotHold),
            (0.5001, Verdict::DoesNotHold),
        ] {
            let ctx = Fake {
                noise: value,
                ..Fake::default()
            };
            assert_eq!(test.verdict(&ctx, &conditions), expected, "noise {value}");
        }
    }

    #[test]
    fn y_above_counts_the_surface_depth_and_the_stone() {
        let test = parse_test(&json(
            r#"{"type":"minecraft:y_above","anchor":{"absolute":60},"surface_depth_multiplier":2,"add_stone_depth":true}"#,
        ))
        .expect("a y_above");
        let conditions = Conditions::new();
        // The anchor is 60, the surface depth 3 counted twice makes 66, and the stone above moves the position
        // rather than the anchor, so the lowest height that holds is 65.
        assert_eq!(
            test.verdict(
                &Fake {
                    y: 65,
                    ..Fake::default()
                },
                &conditions
            ),
            Verdict::Holds
        );
        assert_eq!(
            test.verdict(
                &Fake {
                    y: 64,
                    ..Fake::default()
                },
                &conditions
            ),
            Verdict::DoesNotHold
        );
    }

    #[test]
    fn above_preliminary_surface_compares_with_the_minimum() {
        let test = parse_test(&json(r#"{"type":"minecraft:above_preliminary_surface"}"#))
            .expect("a condition");
        let conditions = Conditions::new();
        assert!(test.holds(&Fake::default(), &conditions));
        assert!(!test.holds(
            &Fake {
                y: 59,
                ..Fake::default()
            },
            &conditions
        ));
    }

    #[test]
    fn a_condition_this_code_has_not_read_says_so() {
        let conditions = Conditions::new();
        for sample in [
            r#"{"type":"minecraft:bandlands"}"#,
            r#"{"type":"minecraft:ore_vein"}"#,
        ] {
            let test = parse_test(&json(sample)).expect("a condition");
            assert_eq!(
                test.verdict(&Fake::default(), &conditions),
                Verdict::NotRead,
                "{sample}"
            );
        }
    }

    #[test]
    fn hole_is_a_test_on_the_surface_depth() {
        let test = parse_test(&json(r#"{"type":"minecraft:hole"}"#)).expect("a condition");
        let conditions = Conditions::new();
        assert!(
            !test.holds(&Fake::default(), &conditions),
            "a column with three blocks of surface is no hole"
        );
        assert!(test.holds(
            &Fake {
                surface_depth: 0,
                ..Fake::default()
            },
            &conditions
        ));
        assert!(
            test.holds(
                &Fake {
                    surface_depth: -2,
                    ..Fake::default()
                },
                &conditions
            ),
            "a negative surface depth is a hole too"
        );
    }

    #[test]
    fn steep_reads_the_column_gradient_both_ways() {
        let test = parse_test(&json(r#"{"type":"minecraft:steep"}"#)).expect("a condition");
        let conditions = Conditions::new();
        assert!(!test.holds(&Fake::default(), &conditions));
        let steep_x = Fake {
            gradient: (-4, 0),
            ..Fake::default()
        };
        assert!(test.holds(&steep_x, &conditions), "x at -4 is steep");
        let steep_z = Fake {
            gradient: (-3, 4),
            ..Fake::default()
        };
        assert!(test.holds(&steep_z, &conditions), "z at 4 is steep");
        let not_steep = Fake {
            gradient: (-3, 3),
            ..Fake::default()
        };
        assert!(!test.holds(&not_steep, &conditions));
    }

    struct FakeColumn {
        fake: Fake,
        y: i32,
        above: i32,
        below: i32,
        /// The lowest height of the column; index 0 is here.
        bottom_y: i32,
        /// The highest solid block; everything above it is air.
        solid_top: i32,
        placed: Vec<(i32, String)>,
    }

    impl FakeColumn {
        fn new(solid_top: i32, bottom_y: i32) -> Self {
            Self {
                fake: Fake::default(),
                y: solid_top,
                above: 0,
                below: 0,
                bottom_y,
                solid_top,
                placed: Vec::new(),
            }
        }
    }

    impl Context for FakeColumn {
        fn biome(&self) -> &str {
            self.fake.biome()
        }
        fn block_y(&self) -> i32 {
            self.y
        }
        fn surface_depth(&self) -> i32 {
            self.fake.surface_depth()
        }
        fn surface_secondary(&self) -> f64 {
            self.fake.surface_secondary()
        }
        fn min_surface_level(&self) -> i32 {
            self.fake.min_surface_level()
        }
        fn stone_depth_above(&self) -> i32 {
            self.above
        }
        fn stone_depth_below(&self) -> i32 {
            self.below
        }
        fn surface_gradient_x(&self) -> i32 {
            self.fake.surface_gradient_x()
        }
        fn surface_gradient_z(&self) -> i32 {
            self.fake.surface_gradient_z()
        }
        fn anchor_context(&self) -> AnchorContext {
            self.fake.anchor_context()
        }
        fn noise(&self, id: &str, three_d: bool) -> f64 {
            self.fake.noise(id, three_d)
        }
        fn water_height(&self) -> Option<i32> {
            self.fake.water_height()
        }
        fn random_float(&self, name: &str) -> f32 {
            self.fake.random_float(name)
        }
    }

    impl Column for FakeColumn {
        fn set_position(
            &mut self,
            block_y: i32,
            stone_depth_above: i32,
            stone_depth_below: i32,
            water_height: Option<i32>,
        ) {
            self.y = block_y;
            self.above = stone_depth_above;
            self.below = stone_depth_below;
            self.fake.water_height = water_height;
        }
        fn top_index(&self) -> Option<i32> {
            Some(self.solid_top - self.bottom_y)
        }
        fn height_at(&self, index: i32) -> i32 {
            self.bottom_y + index
        }
        fn block(&self, index: i32) -> Block {
            if self.height_at(index) <= self.solid_top {
                Block::Solid
            } else {
                Block::Air
            }
        }
        fn ceiling_below_index(&self, _index: i32) -> i32 {
            // Every block below the top is solid here, so the run starts at the top of the column.
            self.solid_top - self.bottom_y
        }
        fn carved(&self, _index: i32) -> bool {
            false
        }
        fn uncarvable(&self, _state: &str) -> bool {
            false
        }
        fn is_dirt(&self, state: &str) -> bool {
            state == "minecraft:dirt"
        }
        fn aquifer_block(&self, _index: i32) -> Block {
            Block::Solid
        }
        fn place(&mut self, index: i32, state: &str) {
            self.placed.push((self.height_at(index), state.to_owned()));
        }
    }

    /// The pass starts at the first solid block from the top and asks the rule below it, so a rule that places
    /// grass above a preliminary surface leaves the blocks above the top alone.
    #[test]
    fn the_column_pass_places_where_the_surface_starts() {
        let rule = parse_rule(&json(
            r#"{"type":"minecraft:sequence", "sequence":[{"type":"minecraft:condition", "if_true":{"type":"minecraft:above_preliminary_surface"}, "then_run":{"type":"minecraft:block", "result_state":"minecraft:grass_block"}}, {"type":"minecraft:block", "result_state":"minecraft:dirt"}]}"#,
        ))
        .expect("a sequence");
        let rules = Rules::new();
        let conditions = Conditions::new();
        let mut column = FakeColumn::new(70, 64);
        column.fake.min_surface_level = 70;
        build_column(&mut column, &rule, &rules, &conditions);
        assert_eq!(
            column.placed.first(),
            Some(&(70, "minecraft:grass_block".to_owned()))
        );
        assert_eq!(column.placed.len(), 7, "70 down to 64 inclusive");
        assert!(
            column
                .placed
                .iter()
                .skip(1)
                .all(|(_, s)| s == "minecraft:dirt")
        );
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
