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
    ) {
        if depth > MAX_DEPTH {
            return;
        }
        let room = &self.pieces[self.room].bbox;
        if (foot[0] - room.min_x).abs() > MAX_DISTANCE
            || (foot[2] - room.min_z).abs() > MAX_DISTANCE
        {
            return;
        }
        let Some(piece) = self.create_random_piece(random, foot, direction, depth + 1) else {
            return;
        };
        self.pieces.push(piece);
        let index = self.pieces.len() - 1;
        self.add_children(index, random);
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
                        self.generate_and_add(random, foot, direction, depth);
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
                match piece.orientation {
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
                }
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
