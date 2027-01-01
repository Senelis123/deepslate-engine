//! A structure template: the block list and the jigsaw blocks a piece is built from.
//!
//! The game ships templates as gzipped nbt under `data/minecraft/structure/<id>.nbt`: a size, a palette of
//! block states and a block list of positions into it. A jigsaw block's block entity carries the four things
//! the assembly needs - the pool to join to, the name it answers to, the name it looks for, and the two
//! priorities - and they are read here once, per rotation, because every draw the assembler makes works off
//! the rotated list.

use std::collections::BTreeMap;
use std::path::Path;

use ds_nbt::Tag;

use super::pool::Pool;
use super::{BBox, Direction, Error, ROTATIONS, Rotation};
use crate::block_state::BlockState;

/// How a jigsaw block may be joined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Joint {
    /// Both faces and both tops must line up.
    Aligned,
    /// The top may be any direction, so the piece may be rolled about the join.
    Rollable,
}

/// One jigsaw block of a template, in the rotation it will be used in.
#[derive(Debug, Clone)]
pub struct Jigsaw {
    /// Where the block sits, relative to the piece's own origin.
    pub pos: [i32; 3],
    /// The block state, rotated.
    pub state: BlockState,
    /// The face the jigsaw looks out of.
    pub front: Direction,
    /// The face it calls up.
    pub top: Direction,
    /// How the join may be made.
    pub joint: Joint,
    /// The name it answers to.
    pub name: String,
    /// The pool it joins to.
    pub pool: String,
    /// The name it looks for in the piece it joins to.
    pub target: String,
    /// Higher priorities are placed earlier.
    pub placement_priority: i32,
    /// Higher priorities are offered the joins first.
    pub selection_priority: i32,
}

impl Jigsaw {
    /// Whether the game lets this jigsaw attach to another one.
    #[must_use]
    pub fn can_attach(&self, other: &Self) -> bool {
        self.front == other.front.opposite()
            && (self.joint == Joint::Rollable || self.top == other.top)
            && self.target == other.name
    }
}

/// One block of a template, at its unrotated position.
#[derive(Debug, Clone)]
pub struct TemplateBlock {
    /// The block's position in the template.
    pub pos: [i32; 3],
    /// The block's state, unrotated.
    pub state: BlockState,
    /// The block's block entity data, when it has any.
    pub nbt: Option<Tag>,
}

/// One structure template.
#[derive(Debug)]
pub struct Template {
    /// The id the game names it by, such as `minecraft:trial_chambers/corridor/end_2`.
    pub id: String,
    /// The template's size in blocks.
    pub size: [i32; 3],
    /// Its blocks, in the order the file lists them.
    pub blocks: Vec<TemplateBlock>,
    /// Its jigsaw blocks, one list per rotation index.
    pub jigsaws: [Vec<Jigsaw>; 4],
    /// Its bounding box at the origin, one per rotation index.
    pub bounds: [BBox; 4],
}

impl Template {
    /// Read one template from its nbt file.
    pub fn load(id: &str, path: &Path) -> Result<Self, Error> {
        let bytes = std::fs::read(path)?;
        let raw = decompress(&bytes)?;
        let (_, root) = ds_nbt::read_named_root(&raw)?;
        let size = match root.get("size") {
            Some(Tag::List(list)) => {
                let values: Vec<i32> = list
                    .iter()
                    .filter_map(|tag| match tag {
                        Tag::Int(v) => Some(*v),
                        _ => None,
                    })
                    .collect();
                if values.len() != 3 {
                    return Err(Error::Missing(format!("a three-value size in {id}")));
                }
                [values[0], values[1], values[2]]
            }
            _ => return Err(Error::Missing(format!("the size of {id}"))),
        };
        let palette = read_palette(&root, id)?;
        let blocks = read_blocks(&root, &palette, id)?;
        let mut jigsaws: [Vec<Jigsaw>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
        let mut bounds = [BBox::from_corners([0, 0, 0], [0, 0, 0]); 4];
        for rotation in ROTATIONS {
            bounds[rotation.index()] = BBox::from_corners(
                rotation.transform([0, 0, 0]),
                rotation.transform([size[0] - 1, size[1] - 1, size[2] - 1]),
            );
        }
        for block in &blocks {
            if block.state.name() != "minecraft:jigsaw" {
                continue;
            }
            let Some(Tag::Compound(nbt)) = &block.nbt else {
                continue;
            };
            let joint = match nbt.get("joint") {
                Some(Tag::String(value)) if value == "rollable" => Joint::Rollable,
                Some(Tag::String(_)) => Joint::Aligned,
                _ => match orientation(&block.state) {
                    Some((front, _)) if front.horizontal() => Joint::Aligned,
                    Some(_) => Joint::Rollable,
                    None => Joint::Aligned,
                },
            };
            let name = string_or(nbt.get("name"), "minecraft:empty");
            let pool = string_or(nbt.get("pool"), "minecraft:empty");
            let target = string_or(nbt.get("target"), "minecraft:empty");
            let placement_priority = int_or(nbt.get("placement_priority"), 0);
            let selection_priority = int_or(nbt.get("selection_priority"), 0);
            for rotation in ROTATIONS {
                let state = rotate_state(&block.state, rotation);
                let Some((front, top)) = orientation(&state) else {
                    continue;
                };
                jigsaws[rotation.index()].push(Jigsaw {
                    pos: rotation.transform(block.pos),
                    state: state.clone(),
                    front,
                    top,
                    joint,
                    name: name.clone(),
                    pool: pool.clone(),
                    target: target.clone(),
                    placement_priority,
                    selection_priority,
                });
            }
        }
        Ok(Self {
            id: id.to_owned(),
            size,
            blocks,
            jigsaws,
            bounds,
        })
    }

    /// The template's jigsaw blocks in a rotation, in the order the file lists them.
    #[must_use]
    pub fn jigsaw_list(&self, rotation: Rotation) -> &[Jigsaw] {
        &self.jigsaws[rotation.index()]
    }

    /// The template's bounding box at a position, in a rotation.
    #[must_use]
    pub fn bounds_at(&self, pos: [i32; 3], rotation: Rotation) -> BBox {
        self.bounds[rotation.index()].moved(pos)
    }
}

fn decompress(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    use std::io::Read;
    // The templates are gzipped; a file that is not gzipped is read as it is, which is what the harness's own
    // fixtures are.
    if bytes.len() > 2 && bytes[0] == 0x1f && bytes[1] == 0x8b {
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(bytes)
            .read_to_end(&mut out)
            .map_err(Error::Io)?;
        Ok(out)
    } else {
        Ok(bytes.to_vec())
    }
}

fn read_palette(root: &Tag, id: &str) -> Result<Vec<BlockState>, Error> {
    let Some(Tag::List(list)) = root.get("palette") else {
        return Err(Error::Missing(format!("the palette of {id}")));
    };
    let mut states = Vec::with_capacity(list.len());
    for entry in list {
        let Tag::Compound(fields) = entry else {
            return Err(Error::Missing(format!("a palette entry in {id}")));
        };
        // The palette entry names its block `id` in this version and `Name` in older ones, and the same for
        // its properties, so both are read.
        let name = string_or(
            fields.get("id").or_else(|| fields.get("Name")),
            "minecraft:air",
        );
        let mut state = BlockState::new(name);
        if let Some(Tag::Compound(properties)) = fields
            .get("properties")
            .or_else(|| fields.get("Properties"))
        {
            for (key, value) in properties {
                if let Tag::String(value) = value {
                    state = state.with(key.clone(), value.clone());
                }
            }
        }
        states.push(state);
    }
    Ok(states)
}

fn read_blocks(root: &Tag, palette: &[BlockState], id: &str) -> Result<Vec<TemplateBlock>, Error> {
    let Some(Tag::List(list)) = root.get("blocks") else {
        return Ok(Vec::new());
    };
    let mut blocks = Vec::with_capacity(list.len());
    for entry in list {
        let Tag::Compound(fields) = entry else {
            continue;
        };
        let pos = match fields.get("pos") {
            Some(Tag::List(values)) if values.len() == 3 => {
                let mut out = [0i32; 3];
                for (slot, value) in out.iter_mut().zip(values) {
                    if let Tag::Int(number) = value {
                        *slot = *number;
                    }
                }
                out
            }
            _ => return Err(Error::Missing(format!("a block position in {id}"))),
        };
        let state = match fields.get("state") {
            Some(Tag::Int(index)) => palette
                .get(*index as usize)
                .cloned()
                .unwrap_or_else(|| BlockState::new("minecraft:air")),
            _ => return Err(Error::Missing(format!("a block state in {id}"))),
        };
        let nbt = fields.get("nbt").cloned();
        blocks.push(TemplateBlock { pos, state, nbt });
    }
    Ok(blocks)
}

fn string_or(tag: Option<&Tag>, fallback: &str) -> String {
    match tag {
        Some(Tag::String(value)) => value.clone(),
        _ => fallback.to_owned(),
    }
}

fn int_or(tag: Option<&Tag>, fallback: i32) -> i32 {
    match tag {
        Some(Tag::Int(value)) => *value,
        _ => fallback,
    }
}

/// The front and top a jigsaw block's orientation property names.
#[must_use]
pub fn orientation(state: &BlockState) -> Option<(Direction, Direction)> {
    let value = state.properties().get("orientation")?;
    let mut parts = value.split('_');
    let first = Direction::parse(parts.next()?)?;
    let second = Direction::parse(parts.next()?)?;
    Some((first, second))
}

/// A block state under a quarter turn: the properties that name a direction turn with it.
#[must_use]
pub fn rotate_state(state: &BlockState, rotation: Rotation) -> BlockState {
    if rotation == Rotation::None {
        return state.clone();
    }
    let mut out = BlockState::new(state.name());
    for (key, value) in state.properties() {
        let rotated = match key.as_str() {
            "facing" | "vertical_direction" => Direction::parse(value).map_or_else(
                || value.clone(),
                |direction| rotation.direction(direction).name().to_owned(),
            ),
            "axis" => match (value.as_str(), rotation) {
                ("x", Rotation::Clockwise90 | Rotation::CounterClockwise90) => "z".to_owned(),
                ("z", Rotation::Clockwise90 | Rotation::CounterClockwise90) => "x".to_owned(),
                _ => value.clone(),
            },
            "orientation" => {
                let mut parts = value.split('_');
                match (parts.next(), parts.next()) {
                    (Some(first), Some(second)) => {
                        let front = Direction::parse(first).unwrap_or(Direction::North);
                        let top = Direction::parse(second).unwrap_or(Direction::Up);
                        let front = rotation.direction(front);
                        let top = if top.horizontal() {
                            rotation.direction(top)
                        } else {
                            top
                        };
                        format!("{}_{}", front.name(), top.name())
                    }
                    _ => value.clone(),
                }
            }
            "rotation" => match value.parse::<i32>() {
                Ok(quarters) => ((quarters + 4 * rotation.index() as i32) & 15).to_string(),
                Err(_) => value.clone(),
            },
            _ => value.clone(),
        };
        out = out.with(key.clone(), rotated);
    }
    // The horizontal booleans are named by the direction, so a turn renames them.
    if state.properties().contains_key("north") {
        let mut renamed = BlockState::new(state.name());
        for (key, value) in state.properties() {
            let new_key = match Direction::parse(key) {
                Some(direction) if direction.horizontal() => {
                    rotation.direction(direction).name().to_owned()
                }
                _ => key.clone(),
            };
            renamed = renamed.with(new_key, value.clone());
        }
        return renamed;
    }
    out
}

/// Read every template the pools name, out of the pack's `structure` directory.
pub fn load_all(
    structure_dir: &Path,
    pools: &BTreeMap<String, Pool>,
) -> Result<BTreeMap<String, Template>, Error> {
    let mut wanted: Vec<String> = Vec::new();
    for pool in pools.values() {
        for element in &pool.elements {
            if !wanted.contains(&element.template) {
                wanted.push(element.template.clone());
            }
        }
    }
    wanted.sort();
    let mut templates = BTreeMap::new();
    for id in wanted {
        let path = template_path(structure_dir, &id);
        // A pool elsewhere in the pack can name a template its own data pack does not ship; the structure under
        // test does not use it, so it is left out rather than failing the load.
        if !path.exists() {
            continue;
        }
        let template = Template::load(&id, &path)?;
        templates.insert(id, template);
    }
    Ok(templates)
}

/// Where a template id lives on disk.
#[must_use]
pub fn template_path(structure_dir: &Path, id: &str) -> std::path::PathBuf {
    let name = id.strip_prefix("minecraft:").unwrap_or(id);
    structure_dir.join(format!("{name}.nbt"))
}
