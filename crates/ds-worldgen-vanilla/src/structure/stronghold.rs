//! Where a stronghold starts, and what it is built from.
//!
//! The stronghold set is the only one placed by rings: `concentric_rings` walks a circle around the world origin and
//! picks a preferred biome near each point. Everything here is the ring half; the pieces are next.
//!
//! The ring walk is the game's own: a `LegacyRandomSource` seeded with the level seed draws the starting angle, then
//! one distance per position, forking a random for each biome search. A position that the biome search moves is only
//! moved within 112 blocks, so the initial point is what says whether the walk is right.

use ds_noise::legacy::LegacyRandom;

use super::{BBox, Direction};

/// The `concentric_rings` placement the pack writes for `minecraft:strongholds`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rings {
    /// How many positions the walk produces.
    pub count: i32,
    /// The ring spacing in chunks, which every distance is a multiple of.
    pub distance: i32,
    /// How many positions share a ring before the walk widens.
    pub spread: i32,
}

impl Default for Rings {
    fn default() -> Self {
        // `data/minecraft/worldgen/structure_set/strongholds.json` in the 26.4 pack.
        Self {
            count: 128,
            distance: 32,
            spread: 3,
        }
    }
}

impl Rings {
    /// Every ring position, in the order the game walks them, in chunks.
    ///
    /// Each position is where the game starts looking for a preferred biome; the stronghold's own chunk is that
    /// position moved by the search, which reaches 112 blocks.
    pub fn positions(&self, seed: i64) -> Vec<(i32, i32)> {
        let mut random = LegacyRandom::new(seed);
        let mut angle = random.next_double() * std::f64::consts::TAU;
        let mut in_circle = 0;
        let mut circle = 0;
        let mut spread = self.spread;
        let mut positions = Vec::with_capacity(usize::try_from(self.count).unwrap_or(0));
        for index in 0..self.count {
            #[allow(clippy::cast_precision_loss)]
            let distance = f64::from(4 * self.distance + self.distance * circle * 6)
                + (random.next_double() - 0.5) * f64::from(self.distance) * 2.5;
            #[allow(clippy::cast_possible_truncation)]
            let x = (angle.cos() * distance).round() as i32;
            #[allow(clippy::cast_possible_truncation)]
            let z = (angle.sin() * distance).round() as i32;
            positions.push((x, z));
            // The game forks a random here for the biome search, which draws one long from the walk's random.
            let _fork = random.next_long();
            angle += std::f64::consts::TAU / f64::from(spread);
            in_circle += 1;
            if in_circle == spread {
                circle += 1;
                in_circle = 0;
                spread += 2 * spread / (circle + 1);
                spread = spread.min(self.count - index);
                angle += random.next_double() * std::f64::consts::TAU;
            }
        }
        positions
    }
}

#[cfg(test)]
mod tests {
    use super::Rings;

    /// The answer key at `/workspace/key3/stronghold` (seed 14) records its stronghold in chunk (109, 46), and the
    /// biome search found a preferred biome without moving: the walk's second position is that chunk.
    #[test]
    fn the_walk_lands_on_the_keys_stronghold() {
        let positions = Rings::default().positions(14);
        assert_eq!(positions.len(), 128);
        assert_eq!(positions[1], (109, 46));
    }
}

/// Where the game puts a stronghold's start room: `StrongholdPieces.MAGIC_START_Y`.
pub const MAGIC_START_Y: i32 = 64;

/// How deep the piece tree may go.
const MAX_DEPTH: i32 = 50;

/// How far from the start a piece may reach, in blocks.
const MAX_HORIZONTAL_SPREAD: i32 = 112;

/// The small door a piece opens with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Door {
    /// An open doorway.
    Opening,
    /// An oak door.
    WoodDoor,
    /// Iron bars.
    Grates,
    /// An iron door.
    IronDoor,
}

/// The kinds of piece a stronghold is made of, named the way the game's save files name them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The start room.
    Start,
    /// A straight corridor.
    Straight,
    /// A hall of cells.
    PrisonHall,
    /// A left turn.
    LeftTurn,
    /// A right turn.
    RightTurn,
    /// A four-way room.
    RoomCrossing,
    /// A staircase that keeps its level.
    StraightStairsDown,
    /// A staircase down.
    StairsDown,
    /// The five-way crossing.
    FiveCrossing,
    /// A corridor with a chest.
    ChestCorridor,
    /// The library.
    Library,
    /// The portal room.
    PortalRoom,
    /// A corridor that fills a gap.
    FillerCorridor,
}

/// One piece of a stronghold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    /// Which piece this is.
    pub kind: Kind,
    /// The box it fills.
    pub bbox: BBox,
    /// How far from the start it was reached.
    pub depth: i32,
    /// Which way it faces.
    pub orientation: Direction,
    /// The door it was entered through.
    pub door: Door,
    /// Straight: whether it has a door on its left.
    pub left_child: bool,
    /// Straight: whether it has a door on its right.
    pub right_child: bool,
    /// Stairs: whether it is the start room, which imposes the first crossing.
    pub is_source: bool,
    /// Five-way crossing: its four doors.
    pub left_low: bool,
    /// Five-way crossing.
    pub left_high: bool,
    /// Five-way crossing.
    pub right_low: bool,
    /// Five-way crossing.
    pub right_high: bool,
    /// Room crossing: which of its five shapes it takes.
    pub room_type: i32,
    /// Library: whether it is the tall one.
    pub tall: bool,
}

/// A whole stronghold: the pieces, in the order the game added them.
#[derive(Debug, Clone)]
pub struct Stronghold {
    /// The chunk the start room was placed in.
    pub chunk: (i32, i32),
    /// The pieces.
    pub pieces: Vec<Piece>,
}

/// `BoundingBox.orientBox`.
#[allow(clippy::too_many_arguments)]
fn orient_box(foot: [i32; 3], offset: [i32; 3], size: [i32; 3], direction: Direction) -> BBox {
    let [fx, fy, fz] = foot;
    let [ox, oy, oz] = offset;
    let [width, height, depth] = size;
    let (min_x, min_z, max_x, max_z) = match direction {
        Direction::North => (fx + ox, fz - depth + 1 + oz, fx + width - 1 + ox, fz + oz),
        Direction::West => (fx - depth + 1 + oz, fz + ox, fx + oz, fz + width - 1 + ox),
        Direction::East => (fx + oz, fz + ox, fx + depth - 1 + oz, fz + width - 1 + ox),
        Direction::South | Direction::Up | Direction::Down => {
            (fx + ox, fz + oz, fx + width - 1 + ox, fz + depth - 1 + oz)
        }
    };
    BBox {
        min_x,
        min_y: fy + oy,
        min_z,
        max_x,
        max_y: fy + height - 1 + oy,
        max_z,
    }
}

/// `StructurePiece.makeBoundingBox`, which only turns the box when the piece runs along x.
fn make_box(at: [i32; 3], direction: Direction, size: [i32; 3]) -> BBox {
    let [x, y, z] = at;
    let [width, height, depth] = size;
    let along_z = matches!(direction, Direction::North | Direction::South);
    let (span_x, span_z) = if along_z {
        (width, depth)
    } else {
        (depth, width)
    };
    BBox {
        min_x: x,
        min_y: y,
        min_z: z,
        max_x: x + span_x - 1,
        max_y: y + height - 1,
        max_z: z + span_z - 1,
    }
}

/// `Plane.HORIZONTAL.getRandomDirection`.
fn horizontal_direction(random: &mut LegacyRandom) -> Direction {
    match random.next_int_bounded(4) {
        0 => Direction::North,
        1 => Direction::East,
        2 => Direction::South,
        _ => Direction::West,
    }
}

/// `randomSmallDoor`.
fn random_small_door(random: &mut LegacyRandom) -> Door {
    match random.next_int_bounded(5) {
        2 => Door::WoodDoor,
        3 => Door::Grates,
        4 => Door::IronDoor,
        _ => Door::Opening,
    }
}

/// The piece weights, with the depth each needs and how many the game allows. A limit of zero is no limit.
const WEIGHTS: [(Kind, i32, i32, i32); 11] = [
    (Kind::Straight, 40, 0, 0),
    (Kind::PrisonHall, 5, 5, 0),
    (Kind::LeftTurn, 20, 0, 0),
    (Kind::RightTurn, 20, 0, 0),
    (Kind::RoomCrossing, 10, 6, 0),
    (Kind::StraightStairsDown, 5, 5, 0),
    (Kind::StairsDown, 5, 5, 0),
    (Kind::FiveCrossing, 5, 4, 0),
    (Kind::ChestCorridor, 5, 4, 0),
    // The library only appears deeper than four pieces in, and the portal room deeper than five.
    (Kind::Library, 10, 2, 5),
    (Kind::PortalRoom, 20, 1, 6),
];

/// The piece tree as it is built: the pieces so far, the ones still to grow, and the weights' counts.
struct Builder {
    pieces: Vec<Piece>,
    pending: Vec<usize>,
    counts: [i32; WEIGHTS.len()],
    imposed: Option<Kind>,
    previous: Option<usize>,
    start: BBox,
    portal: bool,
}

impl Builder {
    fn collides(&self, bbox: &BBox) -> bool {
        self.pieces.iter().any(|piece| piece.bbox.intersects(bbox))
    }

    /// `generateAndAddPiece`.
    fn generate_and_add(
        &mut self,
        foot: [i32; 3],
        direction: Direction,
        depth: i32,
        random: &mut LegacyRandom,
    ) -> Option<usize> {
        if depth > MAX_DEPTH {
            return None;
        }
        if (foot[0] - self.start.min_x).abs() > MAX_HORIZONTAL_SPREAD
            || (foot[2] - self.start.min_z).abs() > MAX_HORIZONTAL_SPREAD
        {
            return None;
        }
        let piece = match self.from_small_door(foot, direction, depth + 1, random) {
            Some(piece) => piece,
            None => {
                if std::env::var("DS_SH_TRACE").is_ok() {
                    eprintln!("  no piece at {foot:?} {direction:?} depth {depth}");
                }
                return None;
            }
        };
        self.pieces.push(piece);
        let index = self.pieces.len() - 1;
        self.pending.push(index);
        Some(index)
    }

    /// `generatePieceFromSmallDoor`: the weighted pick, then the filler that fills a gap when nothing fits.
    fn from_small_door(
        &mut self,
        foot: [i32; 3],
        direction: Direction,
        depth: i32,
        random: &mut LegacyRandom,
    ) -> Option<Piece> {
        let total: i32 = WEIGHTS.iter().map(|(_, weight, _, _)| weight).sum();
        let has_any = WEIGHTS
            .iter()
            .enumerate()
            .any(|(index, (_, _, max, _))| *max > 0 && self.counts[index] < *max);
        if !has_any {
            if std::env::var("DS_SH_TRACE").is_ok() {
                eprintln!("  no weights left at {foot:?}");
            }
            return None;
        }
        if let Some(kind) = self.imposed.take()
            && let Some(piece) = self.create(kind, foot, direction, depth, random)
        {
            return Some(piece);
        }
        for _ in 0..5 {
            let mut selection = random.next_int_bounded(total);
            for (index, (kind, weight, max, min_depth)) in WEIGHTS.iter().enumerate() {
                selection -= weight;
                if selection >= 0 {
                    continue;
                }
                let allowed = (*max == 0 || self.counts[index] < *max) && depth >= *min_depth;
                if !allowed || self.previous == Some(index) {
                    break;
                }
                if let Some(piece) = self.create(*kind, foot, direction, depth, random) {
                    self.counts[index] += 1;
                    self.previous = Some(index);
                    return Some(piece);
                }
            }
        }
        let box_of = self.filler_box(foot, direction);
        let bbox = box_of?;
        if bbox.min_y <= 1 {
            return None;
        }
        Some(Piece {
            kind: Kind::FillerCorridor,
            bbox,
            depth,
            orientation: direction,
            door: Door::Opening,
            left_child: false,
            right_child: false,
            is_source: false,
            left_low: false,
            left_high: false,
            right_low: false,
            right_high: false,
            room_type: 0,
            tall: false,
        })
    }

    /// `FillerCorridor.findPieceBox`: the gap in front of the piece, at most three long.
    fn filler_box(&self, foot: [i32; 3], direction: Direction) -> Option<BBox> {
        let first = orient_box(foot, [-1, -1, 0], [5, 5, 4], direction);
        let blocker = self
            .pieces
            .iter()
            .find(|piece| piece.bbox.intersects(&first))?;
        if blocker.bbox.min_y != first.min_y {
            return None;
        }
        for depth in (1..=2).rev() {
            let box_short = orient_box(foot, [-1, -1, 0], [5, 5, depth], direction);
            if !blocker.bbox.intersects(&box_short) {
                return Some(orient_box(foot, [-1, -1, 0], [5, 5, depth + 1], direction));
            }
        }
        None
    }

    /// `findAndCreatePieceFactory`: the box first, the piece's own draws only once the box is good and free.
    fn create(
        &self,
        kind: Kind,
        foot: [i32; 3],
        direction: Direction,
        depth: i32,
        random: &mut LegacyRandom,
    ) -> Option<Piece> {
        let mut piece = |bbox: BBox| Piece {
            kind,
            bbox,
            depth,
            orientation: direction,
            door: Door::Opening,
            left_child: false,
            right_child: false,
            is_source: false,
            left_low: false,
            left_high: false,
            right_low: false,
            right_high: false,
            room_type: 0,
            tall: false,
        };
        let (offset, size) = match kind {
            Kind::Start | Kind::StairsDown => ([-1, -7, 0], [5, 11, 5]),
            Kind::Straight | Kind::ChestCorridor => ([-1, -1, 0], [5, 5, 7]),
            Kind::PrisonHall => ([-1, -1, 0], [9, 5, 11]),
            Kind::LeftTurn | Kind::RightTurn => ([-1, -1, 0], [5, 5, 5]),
            Kind::RoomCrossing => ([-4, -1, 0], [11, 7, 11]),
            Kind::StraightStairsDown => ([-1, -7, 0], [5, 11, 8]),
            Kind::FiveCrossing => ([-4, -3, 0], [10, 9, 11]),
            Kind::Library => ([-4, -1, 0], [14, 11, 15]),
            Kind::PortalRoom => ([-4, -1, 0], [11, 8, 16]),
            Kind::FillerCorridor => return None,
        };
        let mut bbox = orient_box(foot, offset, size, direction);
        if bbox.min_y <= 10 {
            return None;
        }
        if kind == Kind::Library && self.collides(&bbox) {
            // The tall library is tried first, then the short one.
            let short = orient_box(foot, offset, [14, 6, 15], direction);
            if short.min_y <= 10 || self.collides(&short) {
                return None;
            }
            bbox = short;
        } else if self.collides(&bbox) {
            return None;
        }
        let mut piece = piece(bbox);
        match kind {
            Kind::Start => {
                piece.door = Door::Opening;
                piece.is_source = true;
            }
            Kind::Straight => {
                piece.door = random_small_door(random);
                piece.left_child = random.next_int_bounded(2) == 0;
                piece.right_child = random.next_int_bounded(2) == 0;
            }
            Kind::RoomCrossing => {
                piece.door = random_small_door(random);
                piece.room_type = random.next_int_bounded(5);
            }
            Kind::FiveCrossing => {
                piece.door = random_small_door(random);
                piece.left_low = random.next_boolean();
                piece.left_high = random.next_boolean();
                piece.right_low = random.next_boolean();
                piece.right_high = random.next_int_bounded(3) > 0;
            }
            Kind::Library => {
                piece.door = random_small_door(random);
                piece.tall = bbox.max_y - bbox.min_y > 6;
            }
            Kind::PortalRoom => {}
            Kind::PrisonHall
            | Kind::LeftTurn
            | Kind::RightTurn
            | Kind::StairsDown
            | Kind::StraightStairsDown
            | Kind::ChestCorridor => {
                piece.door = random_small_door(random);
            }
            Kind::FillerCorridor => return None,
        }
        Some(piece)
    }

    /// The foot position of a door on the piece, in the piece's own frame.
    fn door_foot(
        &self,
        bbox: &BBox,
        orientation: Direction,
        x_off: i32,
        y_off: i32,
    ) -> ([i32; 3], Direction) {
        match orientation {
            Direction::North => (
                [bbox.min_x + x_off, bbox.min_y + y_off, bbox.min_z - 1],
                orientation,
            ),
            Direction::South => (
                [bbox.min_x + x_off, bbox.min_y + y_off, bbox.max_z + 1],
                orientation,
            ),
            Direction::West => (
                [bbox.min_x - 1, bbox.min_y + y_off, bbox.min_z + x_off],
                orientation,
            ),
            Direction::East => (
                [bbox.max_x + 1, bbox.min_y + y_off, bbox.min_z + x_off],
                orientation,
            ),
            Direction::Up | Direction::Down => (bbox_center_floor(bbox), orientation),
        }
    }

    /// A door on the piece's left side.
    fn left_foot(
        &self,
        bbox: &BBox,
        orientation: Direction,
        y_off: i32,
        z_off: i32,
    ) -> ([i32; 3], Direction) {
        match orientation {
            Direction::North | Direction::South => (
                [bbox.min_x - 1, bbox.min_y + y_off, bbox.min_z + z_off],
                Direction::West,
            ),
            Direction::West => (
                [bbox.min_x + z_off, bbox.min_y + y_off, bbox.min_z - 1],
                Direction::North,
            ),
            Direction::East => (
                [bbox.min_x + z_off, bbox.min_y + y_off, bbox.max_z + 1],
                Direction::South,
            ),
            Direction::Up | Direction::Down => (bbox_center_floor(bbox), orientation),
        }
    }

    /// A door on the piece's right side.
    fn right_foot(
        &self,
        bbox: &BBox,
        orientation: Direction,
        y_off: i32,
        z_off: i32,
    ) -> ([i32; 3], Direction) {
        match orientation {
            Direction::North | Direction::South => (
                [bbox.max_x + 1, bbox.min_y + y_off, bbox.min_z + z_off],
                Direction::East,
            ),
            Direction::West | Direction::East => (
                [bbox.min_x + z_off, bbox.min_y + y_off, bbox.max_z + 1],
                Direction::South,
            ),
            Direction::Up | Direction::Down => (bbox_center_floor(bbox), orientation),
        }
    }
}

/// A stand-in foot for a piece with no horizontal orientation, which the game never builds.
fn bbox_center_floor(bbox: &BBox) -> [i32; 3] {
    [
        (bbox.min_x + bbox.max_x) / 2,
        bbox.min_y,
        (bbox.min_z + bbox.max_z) / 2,
    ]
}

impl Builder {
    /// `addChildren` for one piece: which doors it grows and where.
    fn add_children(&mut self, index: usize, random: &mut LegacyRandom) {
        let piece = self.pieces[index].clone();
        let bbox = piece.bbox;
        let orientation = piece.orientation;
        let depth = piece.depth;
        match piece.kind {
            Kind::Start => {
                // The start room always grows into a five-way crossing first.
                self.imposed = Some(Kind::FiveCrossing);
                let (foot, direction) = self.door_foot(&bbox, orientation, 1, 1);
                self.generate_and_add(foot, direction, depth, random);
            }
            Kind::Straight => {
                let (foot, direction) = self.door_foot(&bbox, orientation, 1, 1);
                self.generate_and_add(foot, direction, depth, random);
                if piece.left_child {
                    let (foot, direction) = self.left_foot(&bbox, orientation, 1, 2);
                    self.generate_and_add(foot, direction, depth, random);
                }
                if piece.right_child {
                    let (foot, direction) = self.right_foot(&bbox, orientation, 1, 2);
                    self.generate_and_add(foot, direction, depth, random);
                }
            }
            Kind::LeftTurn => {
                let turning_left = !matches!(orientation, Direction::North | Direction::East);
                let (foot, direction) = if turning_left {
                    self.left_foot(&bbox, orientation, 1, 1)
                } else {
                    self.right_foot(&bbox, orientation, 1, 1)
                };
                self.generate_and_add(foot, direction, depth, random);
            }
            Kind::RightTurn => {
                let turning_left = !matches!(orientation, Direction::North | Direction::East);
                let (foot, direction) = if turning_left {
                    self.left_foot(&bbox, orientation, 1, 1)
                } else {
                    self.right_foot(&bbox, orientation, 1, 1)
                };
                self.generate_and_add(foot, direction, depth, random);
            }
            Kind::RoomCrossing => {
                let (foot, direction) = self.door_foot(&bbox, orientation, 4, 1);
                self.generate_and_add(foot, direction, depth, random);
                let (foot, direction) = self.left_foot(&bbox, orientation, 1, 4);
                self.generate_and_add(foot, direction, depth, random);
                let (foot, direction) = self.right_foot(&bbox, orientation, 1, 4);
                self.generate_and_add(foot, direction, depth, random);
            }
            Kind::FiveCrossing => {
                let (mut z_low, mut z_high) = (3, 5);
                if matches!(orientation, Direction::West | Direction::North) {
                    z_low = 8 - z_low;
                    z_high = 8 - z_high;
                }
                let (foot, direction) = self.door_foot(&bbox, orientation, 5, 1);
                self.generate_and_add(foot, direction, depth, random);
                if piece.left_low {
                    let (foot, direction) = self.left_foot(&bbox, orientation, z_low, 1);
                    self.generate_and_add(foot, direction, depth, random);
                }
                if piece.left_high {
                    let (foot, direction) = self.left_foot(&bbox, orientation, z_high, 7);
                    self.generate_and_add(foot, direction, depth, random);
                }
                if piece.right_low {
                    let (foot, direction) = self.right_foot(&bbox, orientation, z_low, 1);
                    self.generate_and_add(foot, direction, depth, random);
                }
                if piece.right_high {
                    let (foot, direction) = self.right_foot(&bbox, orientation, z_high, 7);
                    self.generate_and_add(foot, direction, depth, random);
                }
            }
            Kind::StairsDown
            | Kind::PrisonHall
            | Kind::StraightStairsDown
            | Kind::ChestCorridor
            | Kind::FillerCorridor => {
                let (foot, direction) = self.door_foot(&bbox, orientation, 1, 1);
                self.generate_and_add(foot, direction, depth, random);
            }
            // The library and the portal room end the walk: neither grows a child.
            Kind::Library | Kind::PortalRoom => {}
        }
    }

    /// `StructurePiecesBuilder.moveBelowSeaLevel`.
    fn move_below_sea_level(
        &mut self,
        sea_level: i32,
        min_y: i32,
        random: &mut LegacyRandom,
        offset: i32,
    ) {
        let Some(union) = self
            .pieces
            .iter()
            .fold(None::<BBox>, |acc, piece| match acc {
                None => Some(piece.bbox),
                Some(acc) => Some(BBox {
                    min_x: acc.min_x.min(piece.bbox.min_x),
                    min_y: acc.min_y.min(piece.bbox.min_y),
                    min_z: acc.min_z.min(piece.bbox.min_z),
                    max_x: acc.max_x.max(piece.bbox.max_x),
                    max_y: acc.max_y.max(piece.bbox.max_y),
                    max_z: acc.max_z.max(piece.bbox.max_z),
                }),
            })
        else {
            return;
        };
        let max_y = sea_level - offset;
        let mut y1 = (union.max_y - union.min_y + 1) + min_y + 1;
        if y1 < max_y {
            y1 += random.next_int_bounded(max_y - y1);
        }
        let dy = y1 - union.max_y;
        for piece in &mut self.pieces {
            piece.bbox.min_y += dy;
            piece.bbox.max_y += dy;
        }
    }
}

/// The stronghold a chunk holds, or nothing when the game would have retried and failed.
///
/// The game retries with `setLargeFeatureSeed(seed + tries, chunkX, chunkZ)` until the piece tree has a portal room,
/// which is what makes the start deterministic and what this repeats.
pub fn start_for(seed: i64, chunk: (i32, i32), sea_level: i32, min_y: i32) -> Option<Stronghold> {
    for tries in 0..16 {
        let mut random = LegacyRandom::new(0);
        random.set_large_feature_seed(seed + tries, chunk.0, chunk.1);
        let west = chunk.0 * 16 + 2;
        let north = chunk.1 * 16 + 2;
        let direction = horizontal_direction(&mut random);
        let bbox = make_box([west, MAGIC_START_Y, north], direction, [5, 11, 5]);
        let mut builder = Builder {
            pieces: vec![Piece {
                kind: Kind::Start,
                bbox,
                depth: 0,
                orientation: direction,
                door: Door::Opening,
                left_child: false,
                right_child: false,
                is_source: true,
                left_low: false,
                left_high: false,
                right_low: false,
                right_high: false,
                room_type: 0,
                tall: false,
            }],
            pending: Vec::new(),
            counts: [0; WEIGHTS.len()],
            imposed: None,
            previous: None,
            start: bbox,
            portal: false,
        };
        // The game grows the start room's children before it pops anything, so the first draw is against the
        // children's count, not against a list holding only the start.
        builder.add_children(0, &mut random);
        while !builder.pending.is_empty() {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let pick = random.next_int_bounded(builder.pending.len() as i32) as usize;
            let index = builder.pending.remove(pick);
            builder.add_children(index, &mut random);
        }
        builder.move_below_sea_level(sea_level, min_y, &mut random, 10);
        if builder
            .pieces
            .iter()
            .any(|piece| piece.kind == Kind::PortalRoom)
        {
            return Some(Stronghold {
                chunk,
                pieces: builder.pieces,
            });
        }
        let _ = builder.portal;
    }
    None
}
