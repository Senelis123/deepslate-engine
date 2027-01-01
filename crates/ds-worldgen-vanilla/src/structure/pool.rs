//! The pools, the elements inside them and the processors that decide what each block becomes.
//!
//! A pool is a weighted list of elements and a fallback; an element is one template plus the processors that
//! run over its blocks. The trial chambers name one processor list, `trial_chambers_copper_bulb_degradation`,
//! which weathers some copper bulbs and refuses to write over the blocks the game protects.

use std::collections::BTreeMap;
use std::path::Path;

use ds_json::Value;
use ds_noise::legacy::LegacyRandom;

use super::{Error, StructureRandom};
use crate::block_state::BlockState;

/// How a pool's pieces meet the terrain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Projection {
    /// The piece keeps its own height.
    Rigid,
    /// The piece is pushed onto the world surface by a gravity processor.
    TerrainMatching,
}

/// One test a processor rule makes against a block state.
#[derive(Debug, Clone)]
pub enum BlockTest {
    /// Any state of this block passes.
    Block(String),
    /// Any state of this block passes with a probability, which costs one draw per test.
    RandomBlock(String, f32),
}

/// One processor rule: a test on the template's own block, a test on the world, and the state to write.
#[derive(Debug, Clone)]
pub struct Rule {
    /// The test on the template's block.
    pub input: BlockTest,
    /// The state to write when the rule matches.
    pub output: BlockState,
}

/// A processor, as far as the trial chambers need them.
#[derive(Debug, Clone)]
pub enum Processor {
    /// The rules of `minecraft:rule`.
    Rules(Vec<Rule>),
    /// `minecraft:protected_blocks`: a block in this tag is never written over.
    ProtectedBlocks(String),
}

/// One element of a pool: a template, its processors and how it meets the terrain.
#[derive(Debug, Clone)]
pub struct Element {
    /// The template's id.
    pub template: String,
    /// Whether this element is the empty one, which stops the assembler when a draw picks it.
    pub empty: bool,
    /// The processors that run over it.
    pub processors: Vec<Processor>,
    /// How it meets the terrain.
    pub projection: Projection,
}

/// One pool: a weighted list of elements and the pool to fall back on.
#[derive(Debug, Clone)]
pub struct Pool {
    /// The id the game names it by.
    pub id: String,
    /// The elements, in file order.
    pub elements: Vec<Element>,
    /// One index per weight, so a draw is `nextInt(flat.len())` and the weights are already expanded.
    pub flat: Vec<usize>,
    /// The pool to fall back on when this one has nothing to offer.
    pub fallback: String,
}

impl Pool {
    /// The element a draw picks.
    #[must_use]
    pub fn random_element(&self, random: &mut LegacyRandom) -> Option<usize> {
        if self.flat.is_empty() {
            return None;
        }
        let index = random.next_int_bound(self.flat.len() as i32) as usize;
        Some(self.flat[index])
    }

    /// The elements in a shuffled order, duplicates and all, which is what the assembler walks.
    #[must_use]
    pub fn shuffled(&self, random: &mut LegacyRandom) -> Vec<usize> {
        let mut copy = self.flat.clone();
        super::shuffle(&mut copy, random);
        copy
    }

    /// The tallest element, which the expansion hack asks for. The trial chambers do not use it, but the
    /// number is cheap to give and keeps the pool complete.
    #[must_use]
    pub fn max_size(&self, heights: &BTreeMap<String, i32>) -> i32 {
        self.elements
            .iter()
            .filter_map(|element| heights.get(&element.template).copied())
            .max()
            .unwrap_or(0)
    }
}

/// One pool alias binding: how a pool id in a jigsaw becomes the pool that is actually used.
#[derive(Debug, Clone)]
pub enum AliasBinding {
    /// One alias, one of several targets, by weight.
    Random {
        /// The pool id being aliased.
        alias: String,
        /// The targets, with their weights.
        targets: Vec<(String, i32)>,
    },
    /// A group of bindings chosen by weight, then resolved in order.
    RandomGroup {
        /// The groups, each a list of bindings with a weight.
        groups: Vec<(Vec<AliasBinding>, i32)>,
    },
    /// One alias, one target.
    Direct {
        /// The pool id being aliased.
        alias: String,
        /// The pool it becomes.
        target: String,
    },
}

impl AliasBinding {
    /// Read one binding.
    pub fn load(value: &Value) -> Result<Self, Error> {
        let kind = match value.get("type") {
            Some(Value::String(kind)) => kind.clone(),
            _ => return Err(Error::Missing("a pool alias type".to_owned())),
        };
        match kind.as_str() {
            "minecraft:direct" => Ok(Self::Direct {
                alias: text(value, "alias")?,
                target: text(value, "target")?,
            }),
            "minecraft:random" => Ok(Self::Random {
                alias: text(value, "alias")?,
                targets: weighted(value.get("targets"))?,
            }),
            "minecraft:random_group" => {
                let mut groups = Vec::new();
                let Some(Value::Array(list)) = value.get("groups") else {
                    return Err(Error::Missing("alias groups".to_owned()));
                };
                for group in list {
                    let weight = match group.get("weight") {
                        Some(Value::Number(n)) => *n as i32,
                        _ => 1,
                    };
                    let mut bindings = Vec::new();
                    if let Some(Value::Array(data)) = group.get("data") {
                        for binding in data {
                            bindings.push(Self::load(binding)?);
                        }
                    }
                    groups.push((bindings, weight));
                }
                Ok(Self::RandomGroup { groups })
            }
            other => Err(Error::Missing(format!("a known pool alias, not {other}"))),
        }
    }

    fn resolve(
        &self,
        random: &mut LegacyRandom,
        out: &mut BTreeMap<String, String>,
    ) -> Result<(), Error> {
        match self {
            Self::Direct { alias, target } => {
                out.insert(alias.clone(), target.clone());
            }
            Self::Random { alias, targets } => {
                let target = weighted_pick(targets, random)?;
                out.insert(alias.clone(), target);
            }
            Self::RandomGroup { groups } => {
                let total: i32 = groups.iter().map(|(_, weight)| *weight).sum();
                let mut roll = random.next_weighted(total);
                for (bindings, weight) in groups {
                    roll -= weight;
                    if roll < 0 {
                        for binding in bindings {
                            binding.resolve(random, out)?;
                        }
                        break;
                    }
                }
            }
        }
        Ok(())
    }
}

fn weighted(value: Option<&Value>) -> Result<Vec<(String, i32)>, Error> {
    let Some(Value::Array(list)) = value else {
        return Err(Error::Missing("a weighted target list".to_owned()));
    };
    let mut out = Vec::new();
    for entry in list {
        let weight = match entry.get("weight") {
            Some(Value::Number(n)) => *n as i32,
            _ => 1,
        };
        let data = entry
            .get("data")
            .ok_or_else(|| Error::Missing("a weighted target".to_owned()))?;
        match data {
            Value::String(name) => out.push((name.clone(), weight)),
            other => out.push((text(other, "target")?, weight)),
        }
    }
    Ok(out)
}

fn weighted_pick(targets: &[(String, i32)], random: &mut LegacyRandom) -> Result<String, Error> {
    let total: i32 = targets.iter().map(|(_, weight)| *weight).sum();
    let mut roll = random.next_weighted(total);
    for (target, weight) in targets {
        roll -= weight;
        if roll < 0 {
            return Ok(target.clone());
        }
    }
    targets
        .first()
        .map(|(target, _)| target.clone())
        .ok_or_else(|| Error::Missing("a pool alias target".to_owned()))
}

/// Resolve every alias for one structure, the way `PoolAliasLookup.create` does: a random seeded by the
/// structure's own seed and its start position.
#[must_use]
pub fn alias_lookup(
    bindings: &[AliasBinding],
    seed: i64,
    pos: [i32; 3],
) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if bindings.is_empty() {
        return out;
    }
    // `RandomSource.create(seed).forkPositional()` draws one long from a source built on the seed and hands
    // *that* to the factory, and `at(pos)` xors the position's own seed into it.
    let mut base = LegacyRandom::new(seed);
    let fork_seed = base.next_long();
    let mut random = LegacyRandom::new(super::mth_seed(pos) ^ fork_seed);
    for binding in bindings {
        // A binding that cannot resolve leaves the alias alone, which is what an empty map means.
        let _ = binding.resolve(&mut random, &mut out);
    }
    out
}

fn text(value: &Value, key: &str) -> Result<String, Error> {
    match value.get(key) {
        Some(Value::String(s)) => Ok(s.clone()),
        _ => Err(Error::Missing(key.to_owned())),
    }
}

fn number(value: &Value, key: &str) -> Option<i64> {
    match value.get(key) {
        Some(Value::Number(n)) => Some(*n as i64),
        _ => None,
    }
}

/// Read every pool under a `template_pool` directory, keyed by the id the game uses.
pub fn load_pools(directory: &Path) -> Result<BTreeMap<String, Pool>, Error> {
    let processors = load_processor_lists(
        &directory
            .parent()
            .map_or_else(|| directory.to_path_buf(), Path::to_path_buf)
            .join("processor_list"),
    )?;
    let mut files = Vec::new();
    collect(directory, &mut files)?;
    files.sort();
    let mut pools = BTreeMap::new();
    for path in files {
        let id = id_for(directory, &path, "template_pool");
        let value = ds_json::parse(&std::fs::read_to_string(&path)?)?;
        let mut elements = Vec::new();
        let mut flat = Vec::new();
        if let Some(Value::Array(list)) = value.get("elements") {
            for entry in list {
                let weight = number(entry, "weight").unwrap_or(1).max(1) as usize;
                let Some(element) = entry.get("element") else {
                    continue;
                };
                let kind = match element.get("element_type") {
                    Some(Value::String(kind)) => kind.clone(),
                    _ => String::new(),
                };
                // An element that names no template is the empty one: it stops the assembler when a draw
                // picks it, and nothing else in the pools is shaped that way.
                let location = match element.get("location") {
                    Some(Value::String(name)) => Some(name.clone()),
                    _ => None,
                };
                let empty = kind == "minecraft:empty_pool_element" || location.is_none();
                let template = location.unwrap_or_else(|| "minecraft:empty".to_owned());
                let projection = match element.get("projection") {
                    Some(Value::String(name)) if name == "terrain_matching" => {
                        Projection::TerrainMatching
                    }
                    _ => Projection::Rigid,
                };
                let rules = read_processors(element.get("processors"), &processors)?;
                let index = elements.len();
                elements.push(Element {
                    template,
                    empty,
                    processors: rules,
                    projection,
                });
                for _ in 0..weight {
                    flat.push(index);
                }
            }
        }
        let fallback = value
            .get("fallback")
            .and_then(|value| match value {
                Value::String(name) => Some(name.clone()),
                _ => None,
            })
            .unwrap_or_else(|| "minecraft:empty".to_owned());
        pools.insert(
            id.clone(),
            Pool {
                id,
                elements,
                flat,
                fallback,
            },
        );
    }
    Ok(pools)
}

#[allow(clippy::unnecessary_wraps)]
fn read_processors(
    value: Option<&Value>,
    named: &BTreeMap<String, Vec<Processor>>,
) -> Result<Vec<Processor>, Error> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let list: &Vec<Value> = match value {
        Value::String(name) => {
            return Ok(named.get(name).cloned().unwrap_or_default());
        }
        Value::Array(list) => list,
        Value::Object(_) => match value.get("processors") {
            Some(Value::Array(list)) => list,
            _ => return Ok(Vec::new()),
        },
        _ => return Ok(Vec::new()),
    };
    let mut out = Vec::new();
    for entry in list {
        let kind = match entry.get("processor_type") {
            Some(Value::String(kind)) => kind.clone(),
            _ => continue,
        };
        match kind.as_str() {
            "minecraft:rule" => {
                let mut rules = Vec::new();
                if let Some(Value::Array(list)) = entry.get("rules") {
                    for rule in list {
                        let Some(input) = rule.get("input_predicate") else {
                            continue;
                        };
                        let name = match input.get("block") {
                            Some(Value::String(name)) => name.clone(),
                            _ => continue,
                        };
                        let predicate = match input.get("predicate_type") {
                            Some(Value::String(kind)) if kind == "minecraft:random_block_match" => {
                                let probability = match input.get("probability") {
                                    Some(Value::Number(n)) => *n as f32,
                                    _ => 0.0,
                                };
                                BlockTest::RandomBlock(name, probability)
                            }
                            _ => BlockTest::Block(name),
                        };
                        let Some(output) = rule.get("output_state") else {
                            continue;
                        };
                        let state_name = match output.get("id") {
                            Some(Value::String(name)) => name.clone(),
                            _ => continue,
                        };
                        let mut state = BlockState::new(state_name);
                        if let Some(Value::Object(properties)) = output.get("properties") {
                            for (key, value) in properties {
                                if let Value::String(value) = value {
                                    state = state.with(key.clone(), value.clone());
                                }
                            }
                        }
                        rules.push(Rule {
                            input: predicate,
                            output: state,
                        });
                    }
                }
                out.push(Processor::Rules(rules));
            }
            "minecraft:protected_blocks" => {
                let tag = match entry.get("value") {
                    Some(Value::String(name)) => name.clone(),
                    _ => continue,
                };
                out.push(Processor::ProtectedBlocks(tag));
            }
            _ => {}
        }
    }
    Ok(out)
}

fn load_processor_lists(directory: &Path) -> Result<BTreeMap<String, Vec<Processor>>, Error> {
    let mut files = Vec::new();
    collect(directory, &mut files)?;
    files.sort();
    let mut out = BTreeMap::new();
    for path in files {
        let id = id_for(directory, &path, "processor_list");
        let value = ds_json::parse(&std::fs::read_to_string(&path)?)?;
        let processors = read_processors(value.get("processors"), &BTreeMap::new())?;
        out.insert(id, processors);
    }
    Ok(out)
}

/// Read the block tags the processors ask about, expanding a tag that names another tag.
pub fn load_tags(directory: &Path) -> Result<BTreeMap<String, Vec<String>>, Error> {
    let mut files = Vec::new();
    collect(directory, &mut files)?;
    files.sort();
    let mut raw: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for path in files {
        let id = id_for(directory, &path, "tags/block");
        let value = ds_json::parse(&std::fs::read_to_string(&path)?)?;
        let mut values = Vec::new();
        if let Some(Value::Array(list)) = value.get("values") {
            for entry in list {
                match entry {
                    Value::String(name) => values.push(name.clone()),
                    Value::Object(_) => {
                        if let Some(Value::String(name)) = entry.get("id") {
                            values.push(name.clone());
                        }
                    }
                    _ => {}
                }
            }
        }
        raw.insert(id, values);
    }
    let mut expanded = BTreeMap::new();
    for (id, _) in raw.clone() {
        expanded.insert(id.clone(), expand(&id, &raw, 0));
    }
    Ok(expanded)
}

fn expand(id: &str, raw: &BTreeMap<String, Vec<String>>, depth: usize) -> Vec<String> {
    if depth > 8 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for value in raw.get(id).map_or(&[][..], Vec::as_slice) {
        if let Some(name) = value.strip_prefix('#') {
            for inner in expand(name, raw, depth + 1) {
                if !out.contains(&inner) {
                    out.push(inner);
                }
            }
        } else if !out.contains(value) {
            out.push(value.clone());
        }
    }
    out
}

fn collect(directory: &Path, out: &mut Vec<std::path::PathBuf>) -> Result<(), Error> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Ok(());
    };
    for entry in entries {
        let path = entry?.path();
        if path.is_dir() {
            collect(&path, out)?;
        } else if path.extension().and_then(std::ffi::OsStr::to_str) == Some("json") {
            out.push(path);
        }
    }
    Ok(())
}

fn id_for(root: &Path, path: &Path, prefix: &str) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    let name = relative
        .with_extension("")
        .to_string_lossy()
        .replace('\\', "/");
    let _ = prefix;
    format!("minecraft:{name}")
}
