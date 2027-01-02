//! The game's mineshaft: a room with corridors running off it, crossings, stairs and the drops that join them.
//!
//! This is not a jigsaw. `MineshaftStructure` builds its own piece list: a placement test per chunk, a room at the
//! chunk's corner, and a recursive walk that adds corridors, crossings and stairs until the depth runs out. The
//! order of the draws is the whole algorithm, so every method here follows the jar's own order of statements.
//!
//! Read from `MineshaftStructure.java` and `MineshaftPieces.java` of the 26.4.1 server jar.

use ds_noise::legacy::LegacyRandom;

use super::{BBox, Direction};

/// The frequency the `mineshafts` structure set carries, with spacing 1 and separation 0 so every chunk is a
/// candidate and this alone decides.
const FREQUENCY: f64 = 0.004;

/// How deep the walk goes before it stops adding pieces.
const MAX_DEPTH: i32 = 8;

/// How far from the start's own corner a piece may be placed.
const MAX_DISTANCE: i32 = 80;

/// The wood a mineshaft is built from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wood {
    /// Oak, the normal mineshaft.
    Oak,
    /// Dark oak, the mesa one.
    DarkOak,
}

/// What a piece is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The room the whole mineshaft hangs from.
    Room,
    /// A corridor, five blocks a section.
    Corridor,
    /// A crossing, three ways in and sometimes two floors.
    Crossing,
    /// A staircase down.
    Stairs,
}

/// One piece: what it is, where it sits, and the draws that decide how it is built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    /// What kind of piece this is.
    pub kind: Kind,
    /// Its box, in world coordinates.
    pub bbox: BBox,
    /// How deep in the walk it was placed.
    pub depth: i32,
    /// The direction it runs in.
    pub orientation: Direction,
    /// Corridor: whether it carries rails.
    pub has_rails: bool,
    /// Corridor: whether it is the spider one.
    pub spider_corridor: bool,
    /// Corridor: how many five-block sections it has.
    pub sections: i32,
    /// Crossing: whether it has two floors.
    pub two_floored: bool,
    /// Room: the boxes its children open into, kept in the game's own coordinates.
    pub entrances: Vec<BBox>,
}

/// One mineshaft, as the game would build it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mineshaft {
    /// The start's chunk.
    pub chunk: (i32, i32),
    /// The room and everything under it, in the order they were added.
    pub pieces: Vec<Piece>,
}

impl Mineshaft {
    /// The box the whole mineshaft covers.
    #[must_use]
    pub fn bbox(&self) -> BBox {
        let mut out = self.pieces[0].bbox;
        for piece in &self.pieces[1..] {
            out.encapsulate(&piece.bbox);
        }
        out
    }
}

/// Whether this chunk passes the placement test: the mineshaft set is `random_spread` with spacing 1 and
/// separation 0, so every chunk is a candidate and the frequency alone decides.
#[must_use]
pub fn is_candidate(seed: i64, chunk: (i32, i32)) -> bool {
    let mut random = LegacyRandom::new(0);
    random.set_large_feature_seed(seed, chunk.0, chunk.1);
    random.next_double() < FREQUENCY
}

/// The mineshaft this chunk's placement test gives, if any. The biome test and the height map belong to the caller:
/// this is what the structure's own `findGenerationPoint` does.
#[must_use]
pub fn start_for(seed: i64, chunk: (i32, i32)) -> Option<Mineshaft> {
    if !is_candidate(seed, chunk) {
        return None;
    }
    let mut random = LegacyRandom::new(0);
    random.set_large_feature_seed(seed, chunk.0, chunk.1);
    // `findGenerationPoint` throws one double away before the room is built.
    random.next_double();
    let west = chunk.0 * 16 + 2;
    let north = chunk.1 * 16 + 2;
    let room = Piece {
        kind: Kind::Room,
        bbox: BBox {
            min_x: west,
            min_y: 50,
            min_z: north,
            max_x: west + 7 + random.next_int_bounded(6),
            max_y: 54 + random.next_int_bounded(6),
            max_z: north + 7 + random.next_int_bounded(6),
        },
        depth: 0,
        orientation: Direction::North,
        has_rails: false,
        spider_corridor: false,
        sections: 0,
        two_floored: false,
        entrances: Vec::new(),
    };
    let mut builder = Builder {
        pieces: vec![room],
        room: 0,
    };
    let room_index = 0;
    builder.add_children(room_index, &mut random);
    let dy = builder.move_below_sea_level(63, -64, &mut random, 10);
    let _ = dy;
    Some(Mineshaft {
        chunk,
        pieces: builder.pieces,
    })
}

/// The piece list as the game builds it, with the collision test its `StructurePiecesBuilder` does.
struct Builder {
    pieces: Vec<Piece>,
    /// The room, which is the piece every `generateAndAddPiece` call compares its distance against.
    room: usize,
}

impl Builder {
    /// Whether a box hits a piece that is already placed.
    fn collides(&self, bbox: &BBox) -> bool {
        self.pieces.iter().any(|piece| piece.bbox.intersects(bbox))
    }

    /// `MineshaftPieces.generateAndAddPiece`: depth and distance first, then the draw, then the child's own walk.
    fn generate_and_add(
        &mut self,
        random: &mut LegacyRandom,
        foot: [i32; 3],
        direction: Direction,
        depth: i32,
    ) -> Option<BBox> {
        if depth > MAX_DEPTH {
            return None;
        }
        let room = &self.pieces[self.room].bbox;
        if (foot[0] - room.min_x).abs() > MAX_DISTANCE
            || (foot[2] - room.min_z).abs() > MAX_DISTANCE
        {
            return None;
        }
        let piece = self.create_random_piece(random, foot, direction, depth + 1)?;
        let bbox = piece.bbox;
        self.pieces.push(piece);
        let index = self.pieces.len() - 1;
        self.add_children(index, random);
        Some(bbox)
    }

    /// `MineshaftPieces.createRandomShaftPiece`: one draw of a hundred picks the kind.
    fn create_random_piece(
        &mut self,
        random: &mut LegacyRandom,
        foot: [i32; 3],
        direction: Direction,
        depth: i32,
    ) -> Option<Piece> {
        let selection = random.next_int_bounded(100);
        if selection >= 80 {
            let bbox = self.find_crossing(random, foot, direction)?;
            Some(Piece {
                kind: Kind::Crossing,
                two_floored: bbox.max_y - bbox.min_y + 1 > 3,
                bbox,
                depth,
                orientation: direction,
                has_rails: false,
                spider_corridor: false,
                sections: 0,
                entrances: Vec::new(),
            })
        } else if selection >= 70 {
            let bbox = self.find_stairs(foot, direction)?;
            Some(Piece {
                kind: Kind::Stairs,
                bbox,
                depth,
                orientation: direction,
                has_rails: false,
                spider_corridor: false,
                sections: 0,
                two_floored: false,
                entrances: Vec::new(),
            })
        } else {
            let bbox = self.find_corridor(random, foot, direction)?;
            let has_rails = random.next_int_bounded(3) == 0;
            let spider_corridor = !has_rails && random.next_int_bounded(23) == 0;
            let sections = if direction == Direction::North || direction == Direction::South {
                (bbox.max_z - bbox.min_z + 1) / 5
            } else {
                (bbox.max_x - bbox.min_x + 1) / 5
            };
            Some(Piece {
                kind: Kind::Corridor,
                bbox,
                depth,
                orientation: direction,
                has_rails,
                spider_corridor,
                sections,
                two_floored: false,
                entrances: Vec::new(),
            })
        }
    }

    /// `MineShaftCorridor.findCorridorSize`: the length is a draw of three plus two, walked down until one fits.
    fn find_corridor(
        &self,
        random: &mut LegacyRandom,
        foot: [i32; 3],
        direction: Direction,
    ) -> Option<BBox> {
        let mut length = random.next_int_bounded(3) + 2;
        while length > 0 {
            let block_length = length * 5;
            let mut bbox = match direction {
                Direction::South => BBox {
                    min_x: 0,
                    min_y: 0,
                    min_z: 0,
                    max_x: 2,
                    max_y: 2,
                    max_z: block_length - 1,
                },
                Direction::West => BBox {
                    min_x: -(block_length - 1),
                    min_y: 0,
                    min_z: 0,
                    max_x: 0,
                    max_y: 2,
                    max_z: 2,
                },
                Direction::East => BBox {
                    min_x: 0,
                    min_y: 0,
                    min_z: 0,
                    max_x: block_length - 1,
                    max_y: 2,
                    max_z: 2,
                },
                _ => BBox {
                    min_x: 0,
                    min_y: 0,
                    min_z: -(block_length - 1),
                    max_x: 2,
                    max_y: 2,
                    max_z: 0,
                },
            };
            bbox = bbox.moved(foot);
            if !self.collides(&bbox) {
                return Some(bbox);
            }
            length -= 1;
        }
        None
    }

    /// `MineShaftCrossing.findCrossing`: one draw of four for the tall one.
    fn find_crossing(
        &self,
        random: &mut LegacyRandom,
        foot: [i32; 3],
        direction: Direction,
    ) -> Option<BBox> {
        let top = if random.next_int_bounded(4) == 0 {
            6
        } else {
            2
        };
        let mut bbox = match direction {
            Direction::South => BBox {
                min_x: -1,
                min_y: 0,
                min_z: 0,
                max_x: 3,
                max_y: top,
                max_z: 4,
            },
            Direction::West => BBox {
                min_x: -4,
                min_y: 0,
                min_z: -1,
                max_x: 0,
                max_y: top,
                max_z: 3,
            },
            Direction::East => BBox {
                min_x: 0,
                min_y: 0,
                min_z: -1,
                max_x: 4,
                max_y: top,
                max_z: 3,
            },
            _ => BBox {
                min_x: -1,
                min_y: 0,
                min_z: -4,
                max_x: 3,
                max_y: top,
                max_z: 0,
            },
        };
        bbox = bbox.moved(foot);
        if self.collides(&bbox) {
            None
        } else {
            Some(bbox)
        }
    }

    /// `MineShaftStairs.findStairs`: no draw at all.
    fn find_stairs(&self, foot: [i32; 3], direction: Direction) -> Option<BBox> {
        let mut bbox = match direction {
            Direction::South => BBox {
                min_x: 0,
                min_y: -5,
                min_z: 0,
                max_x: 2,
                max_y: 2,
                max_z: 8,
            },
            Direction::West => BBox {
                min_x: -8,
                min_y: -5,
                min_z: 0,
                max_x: 0,
                max_y: 2,
                max_z: 2,
            },
            Direction::East => BBox {
                min_x: 0,
                min_y: -5,
                min_z: 0,
                max_x: 8,
                max_y: 2,
                max_z: 2,
            },
            _ => BBox {
                min_x: 0,
                min_y: -5,
                min_z: -8,
                max_x: 2,
                max_y: 2,
                max_z: 0,
            },
        };
        bbox = bbox.moved(foot);
        if self.collides(&bbox) {
            None
        } else {
            Some(bbox)
        }
    }

    /// The piece's own `addChildren`.
    #[allow(clippy::too_many_lines)]
    fn add_children(&mut self, index: usize, random: &mut LegacyRandom) {
        let piece = self.pieces[index].clone();
        let depth = piece.depth;
        let bbox = piece.bbox;
        match piece.kind {
            Kind::Room => {
                let mut height_space = bbox.max_y - bbox.min_y + 1 - 3 - 1;
                if height_space <= 0 {
                    height_space = 1;
                }
                let x_span = bbox.max_x - bbox.min_x + 1;
                let z_span = bbox.max_z - bbox.min_z + 1;
                for direction in [
                    Direction::North,
                    Direction::South,
                    Direction::West,
                    Direction::East,
                ] {
                    let mut pos = 0;
                    let span = if direction == Direction::North || direction == Direction::South {
                        x_span
                    } else {
                        z_span
                    };
                    while pos < span {
                        pos += random.next_int_bounded(span);
                        if pos + 3 > span {
                            break;
                        }
                        let y = bbox.min_y + random.next_int_bounded(height_space) + 1;
                        let foot = match direction {
                            Direction::North => [bbox.min_x + pos, y, bbox.min_z - 1],
                            Direction::South => [bbox.min_x + pos, y, bbox.max_z + 1],
                            Direction::West => [bbox.min_x - 1, y, bbox.min_z + pos],
                            _ => [bbox.max_x + 1, y, bbox.min_z + pos],
                        };
                        let child = self.generate_and_add(random, foot, direction, depth);
                        if let Some(child_box) = child {
                            let entrance = match direction {
                                Direction::North => BBox {
                                    min_x: child_box.min_x,
                                    min_y: child_box.min_y,
                                    min_z: bbox.min_z,
                                    max_x: child_box.max_x,
                                    max_y: child_box.max_y,
                                    max_z: bbox.min_z + 1,
                                },
                                Direction::South => BBox {
                                    min_x: child_box.min_x,
                                    min_y: child_box.min_y,
                                    min_z: bbox.max_z - 1,
                                    max_x: child_box.max_x,
                                    max_y: child_box.max_y,
                                    max_z: bbox.max_z,
                                },
                                Direction::West => BBox {
                                    min_x: bbox.min_x,
                                    min_y: child_box.min_y,
                                    min_z: child_box.min_z,
                                    max_x: bbox.min_x + 1,
                                    max_y: child_box.max_y,
                                    max_z: child_box.max_z,
                                },
                                _ => BBox {
                                    min_x: bbox.max_x - 1,
                                    min_y: child_box.min_y,
                                    min_z: child_box.min_z,
                                    max_x: bbox.max_x,
                                    max_y: child_box.max_y,
                                    max_z: child_box.max_z,
                                },
                            };
                            self.pieces[index].entrances.push(entrance);
                        }
                        pos += 4;
                    }
                }
            }
            Kind::Corridor => {
                let selection = random.next_int_bounded(4);
                let y = bbox.min_y - 1 + random.next_int_bounded(3);
                match piece.orientation {
                    Direction::South => {
                        if selection <= 1 {
                            self.generate_and_add(
                                random,
                                [bbox.min_x, y, bbox.max_z + 1],
                                Direction::South,
                                depth,
                            );
                        } else if selection == 2 {
                            self.generate_and_add(
                                random,
                                [bbox.min_x - 1, y, bbox.max_z - 3],
                                Direction::West,
                                depth,
                            );
                        } else {
                            self.generate_and_add(
                                random,
                                [bbox.max_x + 1, y, bbox.max_z - 3],
                                Direction::East,
                                depth,
                            );
                        }
                    }
                    Direction::West => {
                        if selection <= 1 {
                            self.generate_and_add(
                                random,
                                [bbox.min_x - 1, y, bbox.min_z],
                                Direction::West,
                                depth,
                            );
                        } else if selection == 2 {
                            self.generate_and_add(
                                random,
                                [bbox.min_x, y, bbox.min_z - 1],
                                Direction::North,
                                depth,
                            );
                        } else {
                            self.generate_and_add(
                                random,
                                [bbox.min_x, y, bbox.max_z + 1],
                                Direction::South,
                                depth,
                            );
                        }
                    }
                    Direction::East => {
                        if selection <= 1 {
                            self.generate_and_add(
                                random,
                                [bbox.max_x + 1, y, bbox.min_z],
                                Direction::East,
                                depth,
                            );
                        } else if selection == 2 {
                            self.generate_and_add(
                                random,
                                [bbox.max_x - 3, y, bbox.min_z - 1],
                                Direction::North,
                                depth,
                            );
                        } else {
                            self.generate_and_add(
                                random,
                                [bbox.max_x - 3, y, bbox.max_z + 1],
                                Direction::South,
                                depth,
                            );
                        }
                    }
                    _ => {
                        if selection <= 1 {
                            self.generate_and_add(
                                random,
                                [bbox.min_x, y, bbox.min_z - 1],
                                Direction::North,
                                depth,
                            );
                        } else if selection == 2 {
                            self.generate_and_add(
                                random,
                                [bbox.min_x - 1, y, bbox.min_z],
                                Direction::West,
                                depth,
                            );
                        } else {
                            self.generate_and_add(
                                random,
                                [bbox.max_x + 1, y, bbox.min_z],
                                Direction::East,
                                depth,
                            );
                        }
                    }
                }
                if depth < 8 {
                    if piece.orientation != Direction::North
                        && piece.orientation != Direction::South
                    {
                        let mut x = bbox.min_x + 3;
                        while x + 3 <= bbox.max_x {
                            let pick = random.next_int_bounded(5);
                            if pick == 0 {
                                self.generate_and_add(
                                    random,
                                    [x, bbox.min_y, bbox.min_z - 1],
                                    Direction::North,
                                    depth + 1,
                                );
                            } else if pick == 1 {
                                self.generate_and_add(
                                    random,
                                    [x, bbox.min_y, bbox.max_z + 1],
                                    Direction::South,
                                    depth + 1,
                                );
                            }
                            x += 5;
                        }
                    } else {
                        let mut z = bbox.min_z + 3;
                        while z + 3 <= bbox.max_z {
                            let pick = random.next_int_bounded(5);
                            if pick == 0 {
                                self.generate_and_add(
                                    random,
                                    [bbox.min_x - 1, bbox.min_y, z],
                                    Direction::West,
                                    depth + 1,
                                );
                            } else if pick == 1 {
                                self.generate_and_add(
                                    random,
                                    [bbox.max_x + 1, bbox.min_y, z],
                                    Direction::East,
                                    depth + 1,
                                );
                            }
                            z += 5;
                        }
                    }
                }
            }
            Kind::Crossing => {
                let y = bbox.min_y;
                match piece.orientation {
                    Direction::South => {
                        self.generate_and_add(
                            random,
                            [bbox.min_x + 1, y, bbox.max_z + 1],
                            Direction::South,
                            depth,
                        );
                        self.generate_and_add(
                            random,
                            [bbox.min_x - 1, y, bbox.min_z + 1],
                            Direction::West,
                            depth,
                        );
                        self.generate_and_add(
                            random,
                            [bbox.max_x + 1, y, bbox.min_z + 1],
                            Direction::East,
                            depth,
                        );
                    }
                    Direction::West => {
                        self.generate_and_add(
                            random,
                            [bbox.min_x + 1, y, bbox.min_z - 1],
                            Direction::North,
                            depth,
                        );
                        self.generate_and_add(
                            random,
                            [bbox.min_x + 1, y, bbox.max_z + 1],
                            Direction::South,
                            depth,
                        );
                        self.generate_and_add(
                            random,
                            [bbox.min_x - 1, y, bbox.min_z + 1],
                            Direction::West,
                            depth,
                        );
                    }
                    Direction::East => {
                        self.generate_and_add(
                            random,
                            [bbox.min_x + 1, y, bbox.min_z - 1],
                            Direction::North,
                            depth,
                        );
                        self.generate_and_add(
                            random,
                            [bbox.min_x + 1, y, bbox.max_z + 1],
                            Direction::South,
                            depth,
                        );
                        self.generate_and_add(
                            random,
                            [bbox.max_x + 1, y, bbox.min_z + 1],
                            Direction::East,
                            depth,
                        );
                    }
                    _ => {
                        self.generate_and_add(
                            random,
                            [bbox.min_x + 1, y, bbox.min_z - 1],
                            Direction::North,
                            depth,
                        );
                        self.generate_and_add(
                            random,
                            [bbox.min_x - 1, y, bbox.min_z + 1],
                            Direction::West,
                            depth,
                        );
                        self.generate_and_add(
                            random,
                            [bbox.max_x + 1, y, bbox.min_z + 1],
                            Direction::East,
                            depth,
                        );
                    }
                }
                // The upper floor draws its three exits one at a time: each is its own coin, not one coin for the
                // whole floor. Reading it as one shared draw put the walk out of step from the next piece on.
                if piece.two_floored {
                    let top = bbox.min_y + 3 + 1;
                    if random.next_boolean() {
                        self.generate_and_add(
                            random,
                            [bbox.min_x + 1, top, bbox.min_z - 1],
                            Direction::North,
                            depth,
                        );
                    }
                    if random.next_boolean() {
                        self.generate_and_add(
                            random,
                            [bbox.min_x - 1, top, bbox.min_z + 1],
                            Direction::West,
                            depth,
                        );
                    }
                    if random.next_boolean() {
                        self.generate_and_add(
                            random,
                            [bbox.max_x + 1, top, bbox.min_z + 1],
                            Direction::East,
                            depth,
                        );
                    }
                    if random.next_boolean() {
                        self.generate_and_add(
                            random,
                            [bbox.min_x + 1, top, bbox.max_z + 1],
                            Direction::South,
                            depth,
                        );
                    }
                }
            }
            Kind::Stairs => {
                let y = bbox.min_y;
                let _ = match piece.orientation {
                    Direction::South => self.generate_and_add(
                        random,
                        [bbox.min_x, y, bbox.max_z + 1],
                        Direction::South,
                        depth,
                    ),
                    Direction::West => self.generate_and_add(
                        random,
                        [bbox.min_x - 1, y, bbox.min_z],
                        Direction::West,
                        depth,
                    ),
                    Direction::East => self.generate_and_add(
                        random,
                        [bbox.max_x + 1, y, bbox.min_z],
                        Direction::East,
                        depth,
                    ),
                    _ => self.generate_and_add(
                        random,
                        [bbox.min_x, y, bbox.min_z - 1],
                        Direction::North,
                        depth,
                    ),
                };
            }
        }
    }

    /// `StructurePiecesBuilder.moveBelowSeaLevel`: the whole mineshaft is pushed down so its top sits below
    /// `sea_level - offset`, with one more draw when there is room for it.
    fn move_below_sea_level(
        &mut self,
        sea_level: i32,
        min_y: i32,
        random: &mut LegacyRandom,
        offset: i32,
    ) -> i32 {
        let max_y = sea_level - offset;
        let bbox = self.bbox();
        let span = bbox.max_y - bbox.min_y + 1;
        let mut top = span + min_y + 1;
        if top < max_y {
            top += random.next_int_bounded(max_y - top);
        }
        let dy = top - bbox.max_y;
        for piece in &mut self.pieces {
            piece.bbox = piece.bbox.moved([0, dy, 0]);
        }
        dy
    }

    /// The box the pieces so far cover.
    fn bbox(&self) -> BBox {
        let mut out = self.pieces[0].bbox;
        for piece in &self.pieces[1..] {
            out.encapsulate(&piece.bbox);
        }
        out
    }
}

/// The blocks a piece writes, with the helpers the game's `StructurePiece` gives it.
///
/// Every coordinate here is the piece's own: `getWorldPos` adds the piece's box corner, and the chunk's box decides
/// what may be written at all. The draws are the game's, in the game's order.
#[allow(missing_debug_implementations)]
pub struct Placer<'a, W: crate::feature_stage::World> {
    /// Where the blocks go.
    pub world: &'a mut W,
    /// The piece being written.
    pub piece: &'a Piece,
    /// The chunk being written, which is what the game clips every placement to.
    pub chunk_bbox: BBox,
    /// The wood this mineshaft is built from.
    pub wood: Wood,
    /// The random the piece draws from, seeded per chunk.
    pub random: &'a mut LegacyRandom,
}

impl<W: crate::feature_stage::World> Placer<'_, W> {
    /// `getWorldPos`: the piece's own coordinates to the world's. The two horizontal axes turn with the piece's
    /// orientation, so a corridor's `x` runs along its width and its `z` along its length whichever way it faces.
    fn world_pos(&self, x: i32, y: i32, z: i32) -> [i32; 3] {
        // Only the corridor and the stairs carry an orientation; the game's room and crossing leave it unset, and a
        // piece without one takes the coordinates it is handed as world coordinates.
        if matches!(self.piece.kind, Kind::Room | Kind::Crossing) {
            return [x, y, z];
        }
        let bbox = &self.piece.bbox;
        let (world_x, world_z) = match self.piece.orientation {
            Direction::North => (bbox.min_x + x, bbox.max_z - z),
            Direction::West => (bbox.max_x - z, bbox.min_z + x),
            Direction::East => (bbox.min_x + z, bbox.min_z + x),
            Direction::South | Direction::Up | Direction::Down => (bbox.min_x + x, bbox.min_z + z),
        };
        [world_x, bbox.min_y + y, world_z]
    }

    /// The block already there, inside the chunk box; air outside it.
    fn get_block(&self, x: i32, y: i32, z: i32) -> Option<crate::block_state::BlockState> {
        let pos = self.world_pos(x, y, z);
        if !self.chunk_bbox.contains(pos) {
            return None;
        }
        self.world.state(pos[0], pos[1], pos[2])
    }

    fn name_at(&self, x: i32, y: i32, z: i32) -> String {
        self.get_block(x, y, z).map_or_else(
            || "minecraft:air".to_owned(),
            |state| state.name().to_owned(),
        )
    }

    /// `canBeReplaced`: a piece may not write over the mineshaft's own wood.
    fn can_be_replaced(&self, x: i32, y: i32, z: i32) -> bool {
        let name = self.name_at(x, y, z);
        !matches!(
            name.as_str(),
            "minecraft:oak_planks"
                | "minecraft:oak_log"
                | "minecraft:oak_fence"
                | "minecraft:dark_oak_planks"
                | "minecraft:dark_oak_log"
                | "minecraft:dark_oak_fence"
                | "minecraft:iron_chain"
        )
    }

    /// `placeBlock`.
    fn place_block(&mut self, name: &str, x: i32, y: i32, z: i32) {
        let pos = self.world_pos(x, y, z);
        if !self.chunk_bbox.contains(pos) || !self.can_be_replaced(x, y, z) {
            return;
        }
        self.world.set(
            pos[0],
            pos[1],
            pos[2],
            &crate::block_state::BlockState::new(name),
        );
    }

    /// `generateBox`: the shell in `edge`, the inside in `fill`.
    #[allow(clippy::too_many_arguments)]
    fn generate_box(
        &mut self,
        x0: i32,
        y0: i32,
        z0: i32,
        x1: i32,
        y1: i32,
        z1: i32,
        edge: &str,
        fill: &str,
    ) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    if y != y0 && y != y1 && x != x0 && x != x1 && z != z0 && z != z1 {
                        self.place_block(fill, x, y, z);
                    } else {
                        self.place_block(edge, x, y, z);
                    }
                }
            }
        }
    }

    /// `generateUpperHalfSphere`: the room's dome, one draw-free pass over the box.
    #[allow(clippy::too_many_arguments, clippy::cast_precision_loss)]
    fn generate_upper_half_sphere(
        &mut self,
        x0: i32,
        y0: i32,
        z0: i32,
        x1: i32,
        y1: i32,
        z1: i32,
        fill: &str,
    ) {
        let diag_x = (x1 - x0 + 1) as f32;
        let diag_y = (y1 - y0 + 1) as f32;
        let diag_z = (z1 - z0 + 1) as f32;
        let cx = x0 as f32 + diag_x / 2.0;
        let cz = z0 as f32 + diag_z / 2.0;
        for y in y0..=y1 {
            let ny = (y - y0) as f32 / diag_y;
            for x in x0..=x1 {
                let nx = (x as f32 - cx) / (diag_x * 0.5);
                for z in z0..=z1 {
                    let nz = (z as f32 - cz) / (diag_z * 0.5);
                    let dist = nx * nx + ny * ny + nz * nz;
                    if dist <= 1.05 {
                        self.place_block(fill, x, y, z);
                    }
                }
            }
        }
    }
}

/// Whether the piece is in a spot the game refuses to build in: liquid anywhere on its box's skin.
fn is_in_invalid_location<W: crate::feature_stage::World>(
    world: &W,
    piece: &Piece,
    chunk_bbox: &BBox,
) -> bool {
    let x0 = (piece.bbox.min_x - 1).max(chunk_bbox.min_x);
    let y0 = (piece.bbox.min_y - 1).max(chunk_bbox.min_y);
    let z0 = (piece.bbox.min_z - 1).max(chunk_bbox.min_z);
    let x1 = (piece.bbox.max_x + 1).min(chunk_bbox.max_x);
    let y1 = (piece.bbox.max_y + 1).min(chunk_bbox.max_y);
    let z1 = (piece.bbox.max_z + 1).min(chunk_bbox.max_z);
    let liquid = |x: i32, y: i32, z: i32| {
        world
            .state(x, y, z)
            .is_some_and(|state| matches!(state.name(), "minecraft:water" | "minecraft:lava"))
    };
    for x in x0..=x1 {
        for z in z0..=z1 {
            if liquid(x, y0, z) || liquid(x, y1, z) {
                return true;
            }
        }
    }
    for x in x0..=x1 {
        for y in y0..=y1 {
            if liquid(x, y, z0) || liquid(x, y, z1) {
                return true;
            }
        }
    }
    for z in z0..=z1 {
        for y in y0..=y1 {
            if liquid(x0, y, z) || liquid(x1, y, z) {
                return true;
            }
        }
    }
    false
}

/// Write every piece that reaches a chunk, the way `StructureStart.placeInChunk` does.
pub fn place_in_chunk<W: crate::feature_stage::World>(
    mineshaft: &Mineshaft,
    chunk: (i32, i32),
    world: &mut W,
    random: &mut LegacyRandom,
    min_y: i32,
    max_y: i32,
) {
    for piece in &mineshaft.pieces {
        place_piece(piece, chunk, world, random, min_y, max_y);
    }
}

/// Write one piece into a chunk: `StructurePiece.postProcess`, with the piece's own random drawn in the order the
/// game draws it.
#[allow(clippy::too_many_lines)]
pub fn place_piece<W: crate::feature_stage::World>(
    piece: &Piece,
    chunk: (i32, i32),
    world: &mut W,
    random: &mut LegacyRandom,
    min_y: i32,
    max_y: i32,
) {
    let chunk_bbox = BBox {
        min_x: chunk.0 * 16,
        min_y,
        min_z: chunk.1 * 16,
        max_x: chunk.0 * 16 + 15,
        max_y: max_y - 1,
        max_z: chunk.1 * 16 + 15,
    };
    if !piece.bbox.intersects(&chunk_bbox) {
        return;
    }
    if std::env::var("DS_MINESHAFT_NO_INVALID").is_err()
        && is_in_invalid_location(world, piece, &chunk_bbox)
    {
        if std::env::var("DS_MINESHAFT_TRACE").is_ok() {
            eprintln!(
                "  skipped {:?} {:?} invalid location",
                piece.kind, piece.bbox
            );
        }
        return;
    }
    {
        let mut placer = Placer {
            world,
            piece,
            chunk_bbox,
            wood: Wood::Oak,
            random,
        };
        let span_y = piece.bbox.max_y - piece.bbox.min_y;
        match piece.kind {
            Kind::Room => {
                // The room has no orientation, so it hands its own box coordinates in and they are world ones.
                placer.generate_box(
                    piece.bbox.min_x,
                    piece.bbox.min_y + 1,
                    piece.bbox.min_z,
                    piece.bbox.max_x,
                    piece.bbox.min_y + 3.min(span_y),
                    piece.bbox.max_z,
                    "minecraft:cave_air",
                    "minecraft:cave_air",
                );
                for entrance in &piece.entrances {
                    placer.generate_box(
                        entrance.min_x,
                        entrance.max_y - 2,
                        entrance.min_z,
                        entrance.max_x,
                        entrance.max_y,
                        entrance.max_z,
                        "minecraft:cave_air",
                        "minecraft:cave_air",
                    );
                }
                placer.generate_upper_half_sphere(
                    piece.bbox.min_x,
                    piece.bbox.min_y + 4,
                    piece.bbox.min_z,
                    piece.bbox.max_x,
                    piece.bbox.max_y,
                    piece.bbox.max_z,
                    "minecraft:cave_air",
                );
            }
            Kind::Stairs => {
                placer.generate_box(0, 5, 0, 2, 7, 1, "minecraft:cave_air", "minecraft:cave_air");
                placer.generate_box(0, 0, 7, 2, 2, 8, "minecraft:cave_air", "minecraft:cave_air");
                for i in 0..5 {
                    let drop = i32::from(i < 4);
                    placer.generate_box(
                        0,
                        5 - i - drop,
                        2 + i,
                        2,
                        7 - i,
                        2 + i,
                        "minecraft:cave_air",
                        "minecraft:cave_air",
                    );
                }
            }
            Kind::Corridor => {
                let length = piece.sections * 5 - 1;
                placer.generate_box(
                    0,
                    0,
                    0,
                    2,
                    1,
                    length,
                    "minecraft:cave_air",
                    "minecraft:cave_air",
                );
                placer.generate_maybe_box(
                    0.8,
                    0,
                    2,
                    0,
                    2,
                    2,
                    length,
                    "minecraft:cave_air",
                    "minecraft:cave_air",
                    false,
                );
                if piece.spider_corridor {
                    placer.generate_maybe_box(
                        0.6,
                        0,
                        0,
                        0,
                        2,
                        1,
                        length,
                        "minecraft:cobweb",
                        "minecraft:cave_air",
                        true,
                    );
                }
                let mut has_placed_spider = false;
                for section in 0..piece.sections {
                    let z = 2 + section * 5;
                    placer.place_support(0, 0, z, 2, 2);
                    placer.maybe_place_cobweb(0.1, 0, 2, z - 1);
                    placer.maybe_place_cobweb(0.1, 2, 2, z - 1);
                    placer.maybe_place_cobweb(0.1, 0, 2, z + 1);
                    placer.maybe_place_cobweb(0.1, 2, 2, z + 1);
                    placer.maybe_place_cobweb(0.05, 0, 2, z - 2);
                    placer.maybe_place_cobweb(0.05, 2, 2, z - 2);
                    placer.maybe_place_cobweb(0.05, 0, 2, z + 2);
                    placer.maybe_place_cobweb(0.05, 2, 2, z + 2);
                    if placer.random.next_int_bounded(100) == 0 {
                        placer.create_chest(2, 0, z - 1);
                    }
                    if placer.random.next_int_bounded(100) == 0 {
                        placer.create_chest(0, 0, z + 1);
                    }
                    if piece.spider_corridor && !has_placed_spider {
                        let new_z = z - 1 + placer.random.next_int_bounded(3);
                        let pos = placer.world_pos(1, 0, new_z);
                        if placer.chunk_bbox.contains(pos) && placer.is_interior(1, 0, new_z) {
                            has_placed_spider = true;
                            placer.place_block("minecraft:spawner", 1, 0, new_z);
                        }
                    }
                }
                for x in 0..=2 {
                    for zx in 0..=length {
                        placer.set_planks_block(x, -1, zx);
                    }
                }
                placer.place_double_lower_or_upper_support(0, -1, 2);
                if piece.sections > 1 {
                    placer.place_double_lower_or_upper_support(0, -1, length - 2);
                }
                if piece.has_rails {
                    for zx in 0..=length {
                        let floor = placer.name_at(1, -1, zx);
                        let air = matches!(
                            floor.as_str(),
                            "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
                        );
                        if !air && Placer::<W>::is_sturdy(&floor) {
                            let probability = if placer.is_interior(1, 0, zx) {
                                0.7
                            } else {
                                0.9
                            };
                            placer.maybe_generate_block(probability, 1, 0, zx, "minecraft:rail");
                        }
                    }
                }
            }
            Kind::Crossing => {
                // The game writes these in its box's own coordinates, which its `generateBox` then offsets by the
                // same corner again. The offsets are kept as they are: matching the game means matching the quirk.
                let x0 = piece.bbox.min_x;
                let y0 = piece.bbox.min_y;
                let z0 = piece.bbox.min_z;
                let x1 = piece.bbox.max_x;
                let y1 = piece.bbox.max_y;
                let z1 = piece.bbox.max_z;
                // The crossing hands the box's own corner coordinates to `generateBox`, which offsets them by the
                // corner a second time. That is the game's behaviour and it is kept: these are not local offsets.
                let local = |x: i32, y: i32, z: i32| [x, y, z];
                if piece.two_floored {
                    let mut a = local(x0 + 1, y0, z0);
                    let mut b = local(x1 - 1, y0 + 3 - 1, z1);
                    placer.generate_box(
                        a[0],
                        a[1],
                        a[2],
                        b[0],
                        b[1],
                        b[2],
                        "minecraft:cave_air",
                        "minecraft:cave_air",
                    );
                    a = local(x0, y0, z0 + 1);
                    b = local(x1, y0 + 3 - 1, z1 - 1);
                    placer.generate_box(
                        a[0],
                        a[1],
                        a[2],
                        b[0],
                        b[1],
                        b[2],
                        "minecraft:cave_air",
                        "minecraft:cave_air",
                    );
                    a = local(x0 + 1, y1 - 2, z0);
                    b = local(x1 - 1, y1, z1);
                    placer.generate_box(
                        a[0],
                        a[1],
                        a[2],
                        b[0],
                        b[1],
                        b[2],
                        "minecraft:cave_air",
                        "minecraft:cave_air",
                    );
                    a = local(x0, y1 - 2, z0 + 1);
                    b = local(x1, y1, z1 - 1);
                    placer.generate_box(
                        a[0],
                        a[1],
                        a[2],
                        b[0],
                        b[1],
                        b[2],
                        "minecraft:cave_air",
                        "minecraft:cave_air",
                    );
                    a = local(x0 + 1, y0 + 3, z0 + 1);
                    b = local(x1 - 1, y0 + 3, z1 - 1);
                    placer.generate_box(
                        a[0],
                        a[1],
                        a[2],
                        b[0],
                        b[1],
                        b[2],
                        "minecraft:cave_air",
                        "minecraft:cave_air",
                    );
                } else {
                    let mut a = local(x0 + 1, y0, z0);
                    let mut b = local(x1 - 1, y1, z1);
                    placer.generate_box(
                        a[0],
                        a[1],
                        a[2],
                        b[0],
                        b[1],
                        b[2],
                        "minecraft:cave_air",
                        "minecraft:cave_air",
                    );
                    a = local(x0, y0, z0 + 1);
                    b = local(x1, y1, z1 - 1);
                    placer.generate_box(
                        a[0],
                        a[1],
                        a[2],
                        b[0],
                        b[1],
                        b[2],
                        "minecraft:cave_air",
                        "minecraft:cave_air",
                    );
                }
                let pillars = [
                    local(x0 + 1, y0, z0 + 1),
                    local(x0 + 1, y0, z1 - 1),
                    local(x1 - 1, y0, z0 + 1),
                    local(x1 - 1, y0, z1 - 1),
                ];
                let top = y1;
                for pillar in pillars {
                    placer.place_support_pillar(pillar[0], pillar[1], pillar[2], top);
                }
                let floor_y = y0 - 1;
                for x in x0..=x1 {
                    for z in z0..=z1 {
                        placer.set_planks_block(x, floor_y, z);
                    }
                }
            }
        }
    }
}

impl<W: crate::feature_stage::World> Placer<'_, W> {
    /// Whether a block is one the mineshaft may write through: air, a liquid, or a plant.
    fn is_replaceable(name: &str) -> bool {
        matches!(
            name,
            "minecraft:air"
                | "minecraft:cave_air"
                | "minecraft:void_air"
                | "minecraft:water"
                | "minecraft:lava"
                | "minecraft:glow_lichen"
                | "minecraft:seagrass"
                | "minecraft:tall_seagrass"
        )
    }

    /// Whether a block can carry a column: a stand-in for the game's `isFaceSturdy` upward.
    /// The game's `isAir`: air, cave air and void air are all air to it.
    fn is_air(name: &str) -> bool {
        matches!(
            name,
            "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
        )
    }

    fn is_sturdy(name: &str) -> bool {
        !Self::is_replaceable(name)
    }

    /// `isInterior`: inside the chunk box and below the world's ocean floor height.
    fn is_interior(&self, x: i32, y: i32, z: i32) -> bool {
        let pos = self.world_pos(x, y + 1, z);
        if !self.chunk_bbox.contains(pos) {
            return false;
        }
        let top = self.world.top(pos[0], pos[2]).unwrap_or(i32::MIN);
        pos[1] < top + 1
    }

    /// `generateMaybeBox`.
    #[allow(clippy::too_many_arguments)]
    fn generate_maybe_box(
        &mut self,
        probability: f32,
        x0: i32,
        y0: i32,
        z0: i32,
        x1: i32,
        y1: i32,
        z1: i32,
        edge: &str,
        fill: &str,
        has_to_be_inside: bool,
    ) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    if self.random.next_float() <= probability
                        && (!has_to_be_inside || self.is_interior(x, y, z))
                    {
                        if y != y0 && y != y1 && x != x0 && x != x1 && z != z0 && z != z1 {
                            self.place_block(fill, x, y, z);
                        } else {
                            self.place_block(edge, x, y, z);
                        }
                    }
                }
            }
        }
    }

    /// `maybeGenerateBlock`.
    fn maybe_generate_block(&mut self, probability: f32, x: i32, y: i32, z: i32, name: &str) {
        if self.random.next_float() < probability {
            self.place_block(name, x, y, z);
        }
    }

    /// `isSupportingBox`.
    fn is_supporting_box(&self, x0: i32, x1: i32, y1: i32, z0: i32) -> bool {
        for x in x0..=x1 {
            if Self::is_air(&self.name_at(x, y1 + 1, z0)) {
                return false;
            }
        }
        true
    }

    /// `hasSturdyNeighbours`: two faces that could hold a cobweb.
    fn has_sturdy_neighbours(&self, x: i32, y: i32, z: i32, count: i32) -> bool {
        let mut sturdy = 0;
        for offset in [
            [1, 0, 0],
            [-1, 0, 0],
            [0, 1, 0],
            [0, -1, 0],
            [0, 0, 1],
            [0, 0, -1],
        ] {
            let pos = self.world_pos(x + offset[0], y + offset[1], z + offset[2]);
            if self.chunk_bbox.contains(pos)
                && Self::is_sturdy(&self.name_at(x + offset[0], y + offset[1], z + offset[2]))
            {
                sturdy += 1;
                if sturdy >= count {
                    return true;
                }
            }
        }
        false
    }

    /// `maybePlaceCobWeb`.
    fn maybe_place_cobweb(&mut self, probability: f32, x: i32, y: i32, z: i32) {
        if self.is_interior(x, y, z)
            && self.random.next_float() < probability
            && self.has_sturdy_neighbours(x, y, z, 2)
        {
            self.place_block("minecraft:cobweb", x, y, z);
        }
    }

    /// `setPlanksBlock`: a floor under a block that cannot hold itself up.
    fn set_planks_block(&mut self, x: i32, y: i32, z: i32) {
        if self.is_interior(x, y, z) {
            let pos = self.world_pos(x, y, z);
            if !self.chunk_bbox.contains(pos) {
                return;
            }
            let existing = self.name_at(x, y, z);
            if Self::is_replaceable(&existing) {
                self.world.set(
                    pos[0],
                    pos[1],
                    pos[2],
                    &crate::block_state::BlockState::new("minecraft:oak_planks"),
                );
            }
        }
    }

    /// `placeSupport`.
    #[allow(clippy::too_many_arguments)]
    fn place_support(&mut self, x0: i32, y0: i32, z: i32, y1: i32, x1: i32) {
        if !self.is_supporting_box(x0, x1, y1, z) {
            return;
        }
        self.generate_box(
            x0,
            y0,
            z,
            x0,
            y1 - 1,
            z,
            "minecraft:oak_fence",
            "minecraft:cave_air",
        );
        self.generate_box(
            x1,
            y0,
            z,
            x1,
            y1 - 1,
            z,
            "minecraft:oak_fence",
            "minecraft:cave_air",
        );
        if self.random.next_int_bounded(4) == 0 {
            self.generate_box(
                x0,
                y1,
                z,
                x0,
                y1,
                z,
                "minecraft:oak_planks",
                "minecraft:cave_air",
            );
            self.generate_box(
                x1,
                y1,
                z,
                x1,
                y1,
                z,
                "minecraft:oak_planks",
                "minecraft:cave_air",
            );
        } else {
            self.generate_box(
                x0,
                y1,
                z,
                x1,
                y1,
                z,
                "minecraft:oak_planks",
                "minecraft:cave_air",
            );
            self.maybe_generate_block(0.05, x0 + 1, y1, z - 1, "minecraft:wall_torch");
            self.maybe_generate_block(0.05, x0 + 1, y1, z + 1, "minecraft:wall_torch");
        }
    }

    /// `fillColumnBetween`: a column of one block from bottom up to, not including, top.
    fn fill_column_between(&mut self, name: &str, x: i32, bottom: i32, top: i32, z: i32) {
        for y in bottom..top {
            let pos = self.world_pos(x, y, z);
            if self.chunk_bbox.contains(pos) {
                self.world.set(
                    pos[0],
                    pos[1],
                    pos[2],
                    &crate::block_state::BlockState::new(name),
                );
            }
        }
    }

    /// `fillPillarDownOrChainUp`: a log down to the floor, or a chain up to the roof.
    fn fill_pillar_down_or_chain_up(&mut self, x: i32, y: i32, z: i32) {
        let pos = self.world_pos(x, y, z);
        if !self.chunk_bbox.contains(pos) {
            return;
        }
        let world_y = pos[1];
        let mut distance = 1;
        let mut check_below = true;
        let mut check_above = true;
        while check_below || check_above {
            if check_below {
                let below = self.name_at(x, y - distance, z);
                if std::env::var("DS_MINESHAFT_TRACE_SUPPORTS").is_ok() {
                    eprintln!("    below at distance {distance}: {below}");
                }
                let empty_below = Self::is_replaceable(&below) && below != "minecraft:lava";
                if !empty_below && Self::is_sturdy(&below) {
                    self.fill_column_between(
                        "minecraft:oak_log",
                        x,
                        world_y - distance + 1,
                        world_y,
                        z,
                    );
                    return;
                }
                check_below =
                    distance <= 20 && empty_below && world_y - distance > self.chunk_bbox.min_y + 1;
            }
            if check_above {
                let above = self.name_at(x, y + distance, z);
                let empty_above = Self::is_replaceable(&above);
                if !empty_above && Self::is_sturdy(&above) {
                    self.place_block("minecraft:oak_fence", x, y + 1, z);
                    self.fill_column_between(
                        "minecraft:iron_chain",
                        x,
                        world_y + 2,
                        world_y + distance,
                        z,
                    );
                    return;
                }
                check_above =
                    distance <= 50 && empty_above && world_y + distance < self.chunk_bbox.max_y;
            }
            distance += 1;
        }
    }

    /// `placeDoubleLowerOrUpperSupport`.
    fn place_double_lower_or_upper_support(&mut self, x: i32, y: i32, z: i32) {
        let trace = std::env::var("DS_MINESHAFT_TRACE_SUPPORTS").is_ok();
        if self.name_at(x, y, z) == "minecraft:oak_planks" {
            if trace {
                eprintln!("  support at {x},{y},{z} has a plank");
            }
            self.fill_pillar_down_or_chain_up(x, y, z);
        }
        if self.name_at(x + 2, y, z) == "minecraft:oak_planks" {
            if trace {
                eprintln!("  support at {},{} has a plank", x + 2, z);
            }
            self.fill_pillar_down_or_chain_up(x + 2, y, z);
        }
    }

    /// `createChest`: the mineshaft's chest is a rail block and a chest minecart, not a chest block.
    fn create_chest(&mut self, x: i32, y: i32, z: i32) {
        let pos = self.world_pos(x, y, z);
        if !self.chunk_bbox.contains(pos) {
            return;
        }
        if !Self::is_air(&self.name_at(x, y, z)) {
            return;
        }
        let below = self.world.state(pos[0], pos[1] - 1, pos[2]);
        if below.is_none() {
            return;
        }
        let _shape = self.random.next_boolean();
        self.place_block("minecraft:rail", x, y, z);
        let _loot_seed = self.random.next_long();
    }

    /// `placeSupportPillar` on a crossing.
    fn place_support_pillar(&mut self, x: i32, y0: i32, z: i32, y1: i32) {
        if !Self::is_air(&self.name_at(x, y1 + 1, z)) {
            self.generate_box(
                x,
                y0,
                z,
                x,
                y1,
                z,
                "minecraft:oak_planks",
                "minecraft:cave_air",
            );
        }
    }
}
