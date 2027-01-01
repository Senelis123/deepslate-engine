//! The vanilla terrain specification, read from the game's own worldgen data.
//!
//! Vanilla terrain is not a heightmap formula in the source any more: it is a graph of density functions
//! named by a noise router, evaluated per block, then carved and surfaced by rules that are themselves
//! data. The game ships that graph as JSON in its data pack, so the specification can be read rather than
//! remembered. This crate reads it and reports its shape.
//!
//! Nothing here generates terrain yet. What it does is turn "match vanilla" into something with edges: the
//! router has a known number of named outputs, they are built from a known set of node types, the deepest
//! chain is a known length, and the noise definitions the graph refers to are a known list. A generator
//! that gets those wrong is wrong before it evaluates a single block.

pub mod aquifer;
pub mod block_state;
pub mod canyon;
pub mod carver;
pub mod carving;
pub mod cave;
pub mod climate;
pub mod compile;
pub mod density;
pub mod feature;
pub mod feature_stage;
pub mod generate;
pub mod provider;
pub mod structure;
pub mod surface;
pub mod surface_pass;
pub mod trig;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ds_json::Value;

/// One noise settings file: the numbers a terrain generator is configured with.
#[derive(Debug, Clone)]
pub struct NoiseSettings {
    /// The file's name without its extension, which is the id the game refers to it by.
    pub id: String,
    /// The y of the sea surface.
    pub sea_level: i32,
    /// The lowest block of the world.
    pub min_y: i32,
    /// How tall the world is, in blocks.
    pub height: i32,
    /// The named density functions, which is the terrain graph.
    pub router: BTreeMap<String, Value>,
    /// The whole document, for the parts this crate does not type yet.
    pub document: Value,
}

/// What can go wrong reading worldgen data.
#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Json(ds_json::JsonError),
    /// The document is missing something the format requires.
    Missing(&'static str),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(error) => write!(f, "io: {error}"),
            Error::Json(error) => write!(f, "json: {error}"),
            Error::Missing(what) => write!(f, "the document has no {what}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(source: std::io::Error) -> Self {
        Error::Io(source)
    }
}

impl From<ds_json::JsonError> for Error {
    fn from(source: ds_json::JsonError) -> Self {
        Error::Json(source)
    }
}

fn integer(document: &Value, key: &str) -> Option<i32> {
    document
        .get(key)
        .and_then(Value::as_i64)
        .map(|value| value as i32)
}

/// Read one noise settings file.
pub fn load_noise_settings(path: &Path) -> Result<NoiseSettings, Error> {
    let text = std::fs::read_to_string(path)?;
    let document = ds_json::parse(&text)?;
    let id = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("unknown")
        .to_owned();
    let noise = document.get("noise").ok_or(Error::Missing("noise"))?;
    let router = document
        .get("noise_router")
        .and_then(Value::as_object)
        .ok_or(Error::Missing("noise_router"))?;
    Ok(NoiseSettings {
        id,
        sea_level: integer(&document, "sea_level").ok_or(Error::Missing("sea_level"))?,
        min_y: integer(noise, "min_y").ok_or(Error::Missing("noise.min_y"))?,
        height: integer(noise, "height").ok_or(Error::Missing("noise.height"))?,
        router: router.clone(),
        document,
    })
}

/// The shape of a density function graph.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RouterSummary {
    /// Named router outputs.
    pub outputs: usize,
    /// How many nodes of each type the graph holds, counting each occurrence.
    pub node_types: BTreeMap<String, usize>,
    /// The longest chain from a router output to a leaf.
    pub deepest: usize,
    /// Every noise definition the graph refers to.
    pub noises: BTreeSet<String>,
    /// Total nodes visited, which is the size of the graph rather than of its description.
    pub nodes: usize,
}

fn walk(value: &Value, depth: usize, summary: &mut RouterSummary) {
    summary.deepest = summary.deepest.max(depth);
    match value {
        Value::Object(map) => {
            if let Some(kind) = map.get("type").and_then(Value::as_str) {
                summary.nodes += 1;
                *summary.node_types.entry(kind.to_owned()).or_insert(0) += 1;
            }
            if let Some(noise) = map.get("noise").and_then(Value::as_str) {
                summary.noises.insert(noise.to_owned());
            }
            for (key, child) in map {
                // The type name and the noise id are leaves, not children to descend into.
                if key == "type" || key == "noise" {
                    continue;
                }
                walk(child, depth + 1, summary);
            }
        }
        Value::Array(items) => {
            for item in items {
                walk(item, depth + 1, summary);
            }
        }
        _ => {}
    }
}

/// Summarise a router: its outputs, the node types it is built from, its depth and its noise inputs.
#[must_use]
pub fn summarise(settings: &NoiseSettings) -> RouterSummary {
    let mut summary = RouterSummary {
        outputs: settings.router.len(),
        ..RouterSummary::default()
    };
    for function in settings.router.values() {
        walk(function, 1, &mut summary);
    }
    summary
}

/// One noise definition: the octave range and the amplitude of each octave.
///
/// 26.4 writes this as `base_octave`, `octave_count`, `base_amplitude` and `amplitude_modifiers`; older
/// versions wrote `firstOctave` and `amplitudes`. Both are read, because a version matrix that cannot read
/// the version it targets is not a matrix.
#[derive(Debug, Clone, PartialEq)]
pub struct NoiseDefinition {
    pub id: String,
    pub base_octave: i32,
    pub base_amplitude: f64,
    pub octave_count: usize,
    pub amplitude_modifiers: Vec<f64>,
}

impl NoiseDefinition {
    /// The definition in the form the noise crate builds a field from.
    #[must_use]
    pub fn to_noise(&self) -> ds_noise::seed::NoiseDefinition {
        ds_noise::seed::NoiseDefinition {
            base_octave: self.base_octave,
            base_amplitude: self.base_amplitude,
            octave_count: self.octave_count,
            amplitude_modifiers: self.amplitude_modifiers.clone(),
        }
    }
}

/// Read every noise definition in a pack's `noise` directory.
pub fn load_noise_definitions(dir: &Path) -> Result<Vec<NoiseDefinition>, Error> {
    let mut out = Vec::new();
    for path in json_files(dir)? {
        let document = ds_json::parse(&std::fs::read_to_string(&path)?)?;
        let id = file_id(&path, dir);
        let base_octave = document
            .get("base_octave")
            .or_else(|| document.get("firstOctave"))
            .and_then(Value::as_i64)
            .unwrap_or(0) as i32;
        let base_amplitude = document
            .get("base_amplitude")
            .and_then(Value::as_f64)
            .unwrap_or(1.0);
        let mut amplitude_modifiers = Vec::new();
        for key in ["amplitude_modifiers", "amplitudes"] {
            if let Some(values) = document.get(key).and_then(Value::as_array) {
                for value in values {
                    amplitude_modifiers.push(value.as_f64().unwrap_or(0.0));
                }
                break;
            }
        }
        // The two shapes count octaves differently. The current shape names its octave count and defaults to
        // one octave, so a definition with only a base octave and a base amplitude is a single field. The older
        // shape gives a list of amplitudes and no count, and there one amplitude is one octave.
        let legacy = document.get("firstOctave").is_some() || document.get("amplitudes").is_some();
        let default_count = if legacy {
            amplitude_modifiers.len().max(1)
        } else {
            1
        };
        let octave_count = document
            .get("octave_count")
            .and_then(Value::as_i64)
            .map_or(default_count, |count| count.max(1) as usize);
        out.push(NoiseDefinition {
            id,
            base_octave,
            base_amplitude,
            octave_count,
            amplitude_modifiers,
        });
    }
    out.sort_by(|left, right| left.id.cmp(&right.id));
    Ok(out)
}

fn json_files(dir: &Path) -> Result<Vec<std::path::PathBuf>, Error> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        for entry in std::fs::read_dir(&current)? {
            let path = entry?.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|extension| extension.to_str()) == Some("json") {
                out.push(path);
            }
        }
    }
    out.sort();
    Ok(out)
}

fn file_id(path: &Path, root: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    let mut id = String::from("minecraft:");
    let mut first = true;
    for component in relative.components() {
        if !first {
            id.push('/');
        }
        first = false;
        let text = component.as_os_str().to_string_lossy();
        match text.strip_suffix(".json") {
            Some(stem) => id.push_str(stem),
            None => id.push_str(&text),
        }
    }
    id
}

/// The density functions a pack defines, by id, because a router refers to them by name rather than
/// holding them inline.
#[derive(Debug, Clone, Default)]
pub struct DensityFunctions {
    documents: BTreeMap<String, Value>,
}

impl DensityFunctions {
    /// Read every density function in a pack's `density_function` directory, including subdirectories.
    pub fn load(dir: &Path) -> Result<Self, Error> {
        let mut documents = BTreeMap::new();
        for path in json_files(dir)? {
            let document = ds_json::parse(&std::fs::read_to_string(&path)?)?;
            documents.insert(file_id(&path, dir), document);
        }
        Ok(DensityFunctions { documents })
    }

    /// Build a set from documents that are already parsed, which is what the tests use.
    #[must_use]
    pub fn from_documents(documents: BTreeMap<String, Value>) -> Self {
        DensityFunctions { documents }
    }

    /// The document for an id, if the pack defines it.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Value> {
        self.documents.get(id)
    }

    /// Every id the pack defines.
    pub fn ids(&self) -> impl Iterator<Item = &String> {
        self.documents.keys()
    }

    /// How many functions the pack defines.
    #[must_use]
    pub fn len(&self) -> usize {
        self.documents.len()
    }

    /// Whether the pack defines no functions at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.documents.is_empty()
    }
}

/// A summary of a router once its references are followed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResolvedSummary {
    /// Named router outputs.
    pub outputs: usize,
    /// How many nodes of each type the resolved graph holds, counting each occurrence.
    pub node_types: BTreeMap<String, usize>,
    /// The longest chain from a router output to a leaf.
    pub deepest: usize,
    /// Every noise definition the graph refers to.
    pub noises: BTreeSet<String>,
    /// Every density function the router reaches.
    pub functions_reached: BTreeSet<String>,
    /// Total nodes visited, which is the size of the graph rather than of its description.
    pub nodes: usize,
    /// References the pack does not define, which would be a broken specification.
    pub unresolved: BTreeSet<String>,
    /// Built-in functions the graph names directly, such as `y`, which have no file.
    pub builtins: BTreeSet<String>,
}

fn resolve(
    value: &Value,
    functions: &DensityFunctions,
    depth: usize,
    stack: &mut Vec<String>,
    summary: &mut ResolvedSummary,
) {
    summary.deepest = summary.deepest.max(depth);
    match value {
        Value::String(id) => {
            if !id.contains(':') {
                // A bare name is one of the format's built-in functions (`y`, `interpolate_linear`), not a
                // reference to a file: there is nothing to resolve and nothing to look up.
                summary.builtins.insert(id.clone());
                return;
            }
            if let Some(document) = functions.get(id) {
                if stack.iter().any(|seen| seen == id) {
                    return;
                }
                summary.functions_reached.insert(id.clone());
                stack.push(id.clone());
                resolve(document, functions, depth, stack, summary);
                stack.pop();
            } else {
                summary.unresolved.insert(id.clone());
            }
        }
        Value::Object(map) => {
            if let Some(kind) = map.get("type").and_then(Value::as_str) {
                summary.nodes += 1;
                *summary.node_types.entry(kind.to_owned()).or_insert(0) += 1;
            }
            if let Some(noise) = map.get("noise").and_then(Value::as_str) {
                summary.noises.insert(noise.to_owned());
            }
            for (key, child) in map {
                if key == "type" || key == "noise" {
                    continue;
                }
                resolve(child, functions, depth + 1, stack, summary);
            }
        }
        Value::Array(items) => {
            for item in items {
                resolve(item, functions, depth + 1, stack, summary);
            }
        }
        _ => {}
    }
}

/// Summarise a router, following its references into the pack's density functions.
#[must_use]
pub fn summarise_resolved(
    settings: &NoiseSettings,
    functions: &DensityFunctions,
) -> ResolvedSummary {
    let mut summary = ResolvedSummary {
        outputs: settings.router.len(),
        ..ResolvedSummary::default()
    };
    let mut stack = Vec::new();
    for function in settings.router.values() {
        resolve(function, functions, 1, &mut stack, &mut summary);
    }
    summary
}

/// The noise fields a pack's definitions describe, built once and sampled many times.
///
/// The seeds are the game's: each field is derived from the world seed, its own name and its octave index, so
/// two worlds that differ in seed differ in every field and two runs of the same world do not.
#[derive(Debug, Clone, Default)]
pub struct NoiseSet {
    noises: BTreeMap<String, ds_noise::seed::VanillaNoise>,
    world: Option<ds_noise::seed::WorldNoise>,
    /// The blended noise, built once and reused: it is three stacks of smeared fields, which is far too much
    /// work to rebuild per sample and is a pure function of the world seed and its parameters.
    blended: std::cell::RefCell<
        Option<(
            ds_noise::blended::BlendParameters,
            ds_noise::blended::BlendedNoise,
        )>,
    >,
    /// The End's island field, built once from the world seed for the same reason.
    end_islands: std::cell::RefCell<Option<ds_noise::end_islands::EndIslands>>,
}

impl NoiseSet {
    /// The world's noise source, which is what a positional factory is forked from.
    ///
    /// The aquifer's cells draw their centres from a stream keyed on their own coordinates, and that stream is
    /// the world seed's fork for the aquifer's own name, so the grid is the same in every chunk of a world.
    #[must_use]
    pub fn world(&self) -> Option<&ds_noise::seed::WorldNoise> {
        self.world.as_ref()
    }

    /// Build every noise a pack defines, from a world seed.
    #[must_use]
    pub fn from_definitions(world_seed: i64, definitions: &[NoiseDefinition]) -> Self {
        let world = ds_noise::seed::WorldNoise::new(world_seed);
        let mut noises = BTreeMap::new();
        for definition in definitions {
            noises.insert(
                definition.id.clone(),
                ds_noise::seed::VanillaNoise::new(&world, &definition.id, &definition.to_noise()),
            );
        }
        NoiseSet {
            noises,
            world: Some(world),
            blended: std::cell::RefCell::new(None),
            end_islands: std::cell::RefCell::new(None),
        }
    }

    /// The blended noise's value at a point, built on first use for these parameters.
    ///
    /// This is the noise behind `minecraft:old_blended_noise`, which the overworld's base terrain is made of.
    #[must_use]
    pub fn blended_value(
        &self,
        parameters: ds_noise::blended::BlendParameters,
        x: f64,
        y: f64,
        z: f64,
    ) -> f32 {
        let mut cache = self.blended.borrow_mut();
        let rebuild = match cache.as_ref() {
            Some((cached, _)) => *cached != parameters,
            None => true,
        };
        if rebuild {
            let Some(world) = self.world else {
                return 0.0;
            };
            *cache = Some((
                parameters,
                ds_noise::blended::BlendedNoise::new(&world, parameters),
            ));
        }
        match cache.as_ref() {
            Some((_, noise)) => noise.at(x, y, z),
            None => 0.0,
        }
    }

    /// The End's island density at a point, built on first use.
    ///
    /// This is what `minecraft:end_outer_islands` evaluates: a simplex-noise height field over a fixed lattice
    /// of island centres, drawn from the legacy generator rather than from the world's noise stream.
    #[must_use]
    pub fn end_island_value(&self, x: f64, z: f64) -> f32 {
        let mut cache = self.end_islands.borrow_mut();
        if cache.is_none() {
            let Some(world) = self.world else {
                return 0.0;
            };
            *cache = Some(ds_noise::end_islands::EndIslands::new(world.seed()));
        }
        match cache.as_ref() {
            Some(islands) => islands.at(x, z),
            None => 0.0,
        }
    }

    /// One field by id.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&ds_noise::seed::VanillaNoise> {
        self.noises.get(id)
    }

    /// The index of a field in the set, which is what a compiled graph stores instead of a name.
    #[must_use]
    pub fn index_of(&self, id: &str) -> Option<usize> {
        self.noises.keys().position(|name| name == id)
    }

    /// A field by index.
    #[must_use]
    pub fn field(&self, index: usize) -> Option<&ds_noise::seed::VanillaNoise> {
        self.noises.values().nth(index)
    }

    /// How many fields the set holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.noises.len()
    }

    /// Whether the set is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.noises.is_empty()
    }
}
