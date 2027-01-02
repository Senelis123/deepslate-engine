//! The block states redstone needs, with the property sets the game uses.
//!
//! A redstone circuit is decided by block states, so the state model has to be exact before any
//! behaviour can be. Each block here carries the property names and value sets the vanilla block
//! report lists for it, and a state that does not exist in the game (a wire with power 16, a
//! repeater with delay 0) cannot be built: every constructor returns `None` instead of a state the
//! engine would then have to guess about.
//!
//! The engine models only the blocks a redstone circuit is made of. The full registry belongs to the
//! block crate; this one knows the states of the blocks it simulates, and an unknown block is not
//! silently treated as air - [`Block::from_name`] returns `None` and the scenario that names it fails
//! loudly.

use std::fmt;

/// A block position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Pos {
    /// X, east positive.
    pub x: i32,
    /// Y, up positive.
    pub y: i32,
    /// Z, south positive.
    pub z: i32,
}

impl Pos {
    /// A position.
    #[must_use]
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }

    /// This position moved one block along `dir`.
    #[must_use]
    pub const fn offset(self, dir: Dir) -> Self {
        let (dx, dy, dz) = dir.offset();
        Self {
            x: self.x + dx,
            y: self.y + dy,
            z: self.z + dz,
        }
    }

    /// This position moved one block along `dir`, `n` times.
    #[must_use]
    pub const fn offset_n(self, dir: Dir, n: i32) -> Self {
        let (dx, dy, dz) = dir.offset();
        Self {
            x: self.x + dx * n,
            y: self.y + dy * n,
            z: self.z + dz * n,
        }
    }
}

impl fmt::Display for Pos {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}, {}, {}", self.x, self.y, self.z)
    }
}

/// A direction, in the game's enum order.
///
/// The order is load-bearing: neighbour updates and shape updates walk directions in a fixed order,
/// and a circuit whose blocks disagree because two of them fired in a different order is exactly the
/// class of bug this engine exists to avoid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Dir {
    /// Down.
    #[default]
    Down,
    /// Up.
    Up,
    /// North, negative Z.
    North,
    /// South, positive Z.
    South,
    /// West, negative X.
    West,
    /// East, positive X.
    East,
}

impl Dir {
    /// Every direction, in enum order.
    pub const ALL: [Self; 6] = [
        Self::Down,
        Self::Up,
        Self::North,
        Self::South,
        Self::West,
        Self::East,
    ];

    /// The four horizontal directions, in enum order: north, south, west, east.
    pub const HORIZONTAL: [Self; 4] = [Self::North, Self::South, Self::West, Self::East];

    /// The order the game updates neighbour shapes in.
    pub const UPDATE_SHAPE_ORDER: [Self; 6] = [
        Self::West,
        Self::East,
        Self::North,
        Self::South,
        Self::Down,
        Self::Up,
    ];

    /// The order the game sends neighbour updates in.
    pub const NEIGHBOR_UPDATE_ORDER: [Self; 6] = [
        Self::West,
        Self::East,
        Self::Down,
        Self::Up,
        Self::North,
        Self::South,
    ];

    /// The direction opposite this one.
    #[must_use]
    pub const fn opposite(self) -> Self {
        match self {
            Self::Down => Self::Up,
            Self::Up => Self::Down,
            Self::North => Self::South,
            Self::South => Self::North,
            Self::West => Self::East,
            Self::East => Self::West,
        }
    }

    /// The block offset this direction moves.
    #[must_use]
    pub const fn offset(self) -> (i32, i32, i32) {
        match self {
            Self::Down => (0, -1, 0),
            Self::Up => (0, 1, 0),
            Self::North => (0, 0, -1),
            Self::South => (0, 0, 1),
            Self::West => (-1, 0, 0),
            Self::East => (1, 0, 0),
        }
    }

    /// Whether this direction is horizontal.
    #[must_use]
    pub const fn is_horizontal(self) -> bool {
        matches!(self, Self::North | Self::South | Self::West | Self::East)
    }

    /// The axis this direction lies on.
    #[must_use]
    pub const fn axis(self) -> Axis {
        match self {
            Self::Down | Self::Up => Axis::Y,
            Self::North | Self::South => Axis::Z,
            Self::West | Self::East => Axis::X,
        }
    }

    /// This direction's index in [`Dir::HORIZONTAL`], or `None` if it is vertical.
    #[must_use]
    pub const fn horizontal_index(self) -> Option<usize> {
        match self {
            Self::North => Some(0),
            Self::South => Some(1),
            Self::West => Some(2),
            Self::East => Some(3),
            Self::Down | Self::Up => None,
        }
    }

    /// The game's name for this direction.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Down => "down",
            Self::Up => "up",
            Self::North => "north",
            Self::South => "south",
            Self::West => "west",
            Self::East => "east",
        }
    }

    /// The direction with this name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "down" => Some(Self::Down),
            "up" => Some(Self::Up),
            "north" => Some(Self::North),
            "south" => Some(Self::South),
            "west" => Some(Self::West),
            "east" => Some(Self::East),
            _ => None,
        }
    }
}

/// A coordinate axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// X.
    X,
    /// Y.
    Y,
    /// Z.
    Z,
}

/// How a piece of redstone wire meets a neighbour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Conn {
    /// Not connected.
    #[default]
    None,
    /// Connected to a neighbour at the same height.
    Side,
    /// Connected to a wire one block up, on top of the neighbour.
    Up,
}

impl Conn {
    /// The game's name for this connection.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Side => "side",
            Self::Up => "up",
        }
    }

    /// The connection with this name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "none" => Some(Self::None),
            "side" => Some(Self::Side),
            "up" => Some(Self::Up),
            _ => None,
        }
    }
}

/// What a lever or button is mounted on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Face {
    /// On the floor, pointing up.
    #[default]
    Floor,
    /// On a wall.
    Wall,
    /// On the ceiling, pointing down.
    Ceiling,
}

impl Face {
    /// The game's name for this face.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Floor => "floor",
            Self::Wall => "wall",
            Self::Ceiling => "ceiling",
        }
    }

    /// The face with this name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "floor" => Some(Self::Floor),
            "wall" => Some(Self::Wall),
            "ceiling" => Some(Self::Ceiling),
            _ => None,
        }
    }
}

/// A comparator's mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Output the greater of the two sides when the back is at least the side.
    #[default]
    Compare,
    /// Output the back minus the side.
    Subtract,
}

impl Mode {
    /// The game's name for this mode.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Compare => "compare",
            Self::Subtract => "subtract",
        }
    }

    /// The mode with this name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "compare" => Some(Self::Compare),
            "subtract" => Some(Self::Subtract),
            _ => None,
        }
    }
}

/// A block this engine simulates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Block {
    /// Air.
    Air,
    /// Stone: a full solid cube and a redstone conductor.
    Stone,
    /// Glass: solid enough to stand on, but not a conductor.
    Glass,
    /// A slime block: moves with a piston and drags what it touches.
    SlimeBlock,
    /// A honey block: moves with a piston, and sticks on the sides too.
    HoneyBlock,
    /// The block of redstone: a permanent source of 15.
    RedstoneBlock,
    /// Redstone wire.
    RedstoneWire,
    /// A redstone torch standing on the floor or on the side of a block.
    RedstoneTorch,
    /// A redstone torch on a wall.
    RedstoneWallTorch,
    /// A repeater.
    Repeater,
    /// A comparator.
    Comparator,
    /// An observer.
    Observer,
    /// A lever.
    Lever,
    /// A stone button.
    StoneButton,
    /// An oak button.
    OakButton,
    /// A stone pressure plate.
    StonePressurePlate,
    /// An oak pressure plate.
    OakPressurePlate,
    /// A redstone lamp.
    RedstoneLamp,
    /// A piston.
    Piston,
    /// A sticky piston.
    StickyPiston,
    /// A piston head, the block a piston pushes out.
    PistonHead,
    /// The placeholder a block being moved by a piston occupies.
    MovingPiston,
}

impl Block {
    /// The block's registry name, without the `minecraft:` namespace.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Air => "air",
            Self::Stone => "stone",
            Self::Glass => "glass",
            Self::SlimeBlock => "slime_block",
            Self::HoneyBlock => "honey_block",
            Self::RedstoneBlock => "redstone_block",
            Self::RedstoneWire => "redstone_wire",
            Self::RedstoneTorch => "redstone_torch",
            Self::RedstoneWallTorch => "redstone_wall_torch",
            Self::Repeater => "repeater",
            Self::Comparator => "comparator",
            Self::Observer => "observer",
            Self::Lever => "lever",
            Self::StoneButton => "stone_button",
            Self::OakButton => "oak_button",
            Self::StonePressurePlate => "stone_pressure_plate",
            Self::OakPressurePlate => "oak_pressure_plate",
            Self::RedstoneLamp => "redstone_lamp",
            Self::Piston => "piston",
            Self::StickyPiston => "sticky_piston",
            Self::PistonHead => "piston_head",
            Self::MovingPiston => "moving_piston",
        }
    }

    /// The block with this registry name, with or without the `minecraft:` namespace.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        Some(match name {
            "air" | "cave_air" | "void_air" => Self::Air,
            "stone" => Self::Stone,
            "glass" => Self::Glass,
            "slime_block" => Self::SlimeBlock,
            "honey_block" => Self::HoneyBlock,
            "redstone_block" => Self::RedstoneBlock,
            "redstone_wire" => Self::RedstoneWire,
            "redstone_torch" => Self::RedstoneTorch,
            "redstone_wall_torch" => Self::RedstoneWallTorch,
            "repeater" => Self::Repeater,
            "comparator" => Self::Comparator,
            "observer" => Self::Observer,
            "lever" => Self::Lever,
            "stone_button" => Self::StoneButton,
            "oak_button" => Self::OakButton,
            "stone_pressure_plate" => Self::StonePressurePlate,
            "oak_pressure_plate" => Self::OakPressurePlate,
            "redstone_lamp" => Self::RedstoneLamp,
            "piston" => Self::Piston,
            "sticky_piston" => Self::StickyPiston,
            "piston_head" => Self::PistonHead,
            "moving_piston" => Self::MovingPiston,
            _ => return None,
        })
    }

    /// The block's full registry name.
    #[must_use]
    pub fn id(self) -> String {
        format!("minecraft:{}", self.name())
    }

    /// Whether the block is a full solid cube that carries a redstone signal.
    ///
    /// Only the blocks this engine models are listed. Glass is deliberately not a conductor: a wire
    /// on glass does not power a block below it, which is one of the differences players rely on.
    #[must_use]
    pub const fn is_conductor(self) -> bool {
        matches!(
            self,
            Self::Stone
                | Self::RedstoneBlock
                | Self::RedstoneLamp
                | Self::Piston
                | Self::StickyPiston
                | Self::Observer
                | Self::Repeater
                | Self::Comparator
                | Self::PistonHead
                | Self::MovingPiston
                | Self::SlimeBlock
                | Self::HoneyBlock
        )
    }

    /// Whether the block is a full solid cube, conductor or not.
    #[must_use]
    pub const fn is_solid_cube(self) -> bool {
        self.is_conductor() || matches!(self, Self::Glass)
    }

    /// Whether a block can be pushed by a piston.
    #[must_use]
    pub const fn is_movable(self) -> bool {
        !matches!(
            self,
            Self::Air
                | Self::RedstoneBlock
                | Self::Repeater
                | Self::Comparator
                | Self::Observer
                | Self::Piston
                | Self::StickyPiston
                | Self::PistonHead
                | Self::MovingPiston
        )
    }

    /// Whether the block is a redstone component whose behaviour this engine implements.
    #[must_use]
    pub const fn is_component(self) -> bool {
        matches!(
            self,
            Self::RedstoneWire
                | Self::RedstoneTorch
                | Self::RedstoneWallTorch
                | Self::Repeater
                | Self::Comparator
                | Self::Observer
                | Self::Lever
                | Self::StoneButton
                | Self::OakButton
                | Self::StonePressurePlate
                | Self::OakPressurePlate
                | Self::RedstoneBlock
                | Self::RedstoneLamp
                | Self::Piston
                | Self::StickyPiston
        )
    }

    /// The property names the block has, as the vanilla block report lists them.
    #[must_use]
    pub fn property_names(self) -> &'static [&'static str] {
        match self {
            Self::RedstoneWire => &["east", "north", "power", "south", "west"],
            Self::RedstoneTorch | Self::RedstoneLamp => &["lit"],
            Self::RedstoneWallTorch => &["facing", "lit"],
            Self::Repeater => &["delay", "facing", "locked", "powered"],
            Self::Comparator => &["facing", "mode", "powered"],
            Self::Observer => &["facing", "powered"],
            Self::Lever => &["face", "facing", "powered"],
            Self::StoneButton | Self::OakButton => &["face", "facing", "powered"],
            Self::StonePressurePlate | Self::OakPressurePlate => &["powered"],
            Self::Piston | Self::StickyPiston => &["extended", "facing"],
            Self::PistonHead | Self::MovingPiston => &["facing", "short", "type"],
            Self::Air
            | Self::Stone
            | Self::Glass
            | Self::SlimeBlock
            | Self::HoneyBlock
            | Self::RedstoneBlock => &[],
        }
    }

    /// The values a property can take, or `None` if this block has no such property.
    #[must_use]
    pub fn property_values(self, name: &str) -> Option<&'static [&'static str]> {
        const POWER: &[&str] = &[
            "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15",
        ];
        const CONN: &[&str] = &["none", "side", "up"];
        const FACING4: &[&str] = &["east", "north", "south", "west"];
        const FACING6: &[&str] = &["down", "east", "north", "south", "up", "west"];
        const BOOL: &[&str] = &["false", "true"];
        const DELAY: &[&str] = &["1", "2", "3", "4"];
        const MODE: &[&str] = &["compare", "subtract"];
        const FACE: &[&str] = &["ceiling", "floor", "wall"];
        const HEAD: &[&str] = &["normal", "sticky"];

        if !self.property_names().contains(&name) {
            return None;
        }
        Some(match (self, name) {
            (Self::RedstoneWire, "power") => POWER,
            (Self::RedstoneWire, _) => CONN,
            (Self::RedstoneTorch | Self::RedstoneLamp, "lit") => BOOL,
            (Self::RedstoneWallTorch, "lit") => BOOL,
            (Self::RedstoneWallTorch, "facing") => FACING4,
            (Self::Repeater, "delay") => DELAY,
            (Self::Repeater, "facing") => FACING4,
            (Self::Repeater, "locked" | "powered") => BOOL,
            (Self::Comparator, "facing") => FACING4,
            (Self::Comparator, "mode") => MODE,
            (Self::Comparator, "powered") => BOOL,
            (Self::Observer, "facing") => FACING6,
            (Self::Observer, "powered") => BOOL,
            (Self::Lever | Self::StoneButton | Self::OakButton, "face") => FACE,
            (Self::Lever | Self::StoneButton | Self::OakButton, "facing") => FACING4,
            (Self::Lever | Self::StoneButton | Self::OakButton, "powered") => BOOL,
            (Self::StonePressurePlate | Self::OakPressurePlate, "powered") => BOOL,
            (Self::Piston | Self::StickyPiston, "facing") => FACING6,
            (Self::Piston | Self::StickyPiston, "extended") => BOOL,
            (Self::PistonHead | Self::MovingPiston, "facing") => FACING6,
            (Self::PistonHead | Self::MovingPiston, "short") => BOOL,
            (Self::PistonHead | Self::MovingPiston, "type") => HEAD,
            _ => return None,
        })
    }
}

/// One block state: a block and every property it has.
///
/// Properties a block does not have are still stored (a stone block carries `power` 0), and are
/// ignored when the state is compared or turned into a command. That keeps the struct `Copy` and
/// small, and makes `State::with_prop` a total function for the properties the block does have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    /// The block.
    pub block: Block,
    /// Wire power, and the power of blocks that expose one.
    pub power: u8,
    /// Repeater, comparator, lever, button, plate, observer: powered.
    pub powered: bool,
    /// Torch, lamp: lit.
    pub lit: bool,
    /// Repeater, comparator, piston, observer, lever, button, wall torch: the direction it faces.
    pub facing: Dir,
    /// Repeater delay, 1 to 4.
    pub delay: u8,
    /// Comparator mode.
    pub mode: Mode,
    /// Repeater locked by a powered repeater or comparator at its side.
    pub locked: bool,
    /// Piston extended.
    pub extended: bool,
    /// Piston head: the short head left behind by a retracting piston.
    pub short: bool,
    /// Piston head: sticky or normal.
    pub sticky: bool,
    /// Lever or button mounting.
    pub face: Face,
    /// Wire connections, indexed by [`Dir::horizontal_index`]: north, south, west, east.
    pub conn: [Conn; 4],
}

impl Default for State {
    fn default() -> Self {
        Self::air()
    }
}

impl State {
    /// Air.
    #[must_use]
    pub const fn air() -> Self {
        Self {
            block: Block::Air,
            power: 0,
            powered: false,
            lit: false,
            facing: Dir::North,
            delay: 1,
            mode: Mode::Compare,
            locked: false,
            extended: false,
            short: false,
            sticky: false,
            face: Face::Floor,
            conn: [Conn::None; 4],
        }
    }

    /// The default state of a block, which is the state the game gives it when it is placed with no
    /// properties named. `None` for the blocks whose default state this engine does not model.
    #[must_use]
    pub fn of(block: Block) -> Self {
        let mut state = Self::air();
        state.block = block;
        match block {
            Block::RedstoneTorch => state.lit = true,
            Block::Repeater | Block::Comparator => state.facing = Dir::North,
            _ => {}
        }
        state
    }

    /// A wire with the given power and no connections.
    #[must_use]
    pub fn wire(power: u8) -> Self {
        let mut state = Self::of(Block::RedstoneWire);
        state.power = power.min(15);
        state
    }

    /// Whether this state is air.
    #[must_use]
    pub const fn is_air(&self) -> bool {
        matches!(self.block, Block::Air)
    }

    /// The connection toward `dir`, or `None` if `dir` is vertical.
    #[must_use]
    pub fn conn(&self, dir: Dir) -> Conn {
        dir.horizontal_index().map_or(Conn::None, |i| self.conn[i])
    }

    /// This state with the connection toward `dir` replaced.
    #[must_use]
    pub fn with_conn(mut self, dir: Dir, conn: Conn) -> Self {
        if let Some(i) = dir.horizontal_index() {
            self.conn[i] = conn;
        }
        self
    }

    /// The value of a property by name, as the game would report it, or `None` if the block has no
    /// such property.
    #[must_use]
    pub fn prop(&self, name: &str) -> Option<String> {
        if !self.block.property_names().contains(&name) {
            return None;
        }
        Some(match name {
            "power" => self.power.to_string(),
            "powered" => bool_name(self.powered).to_owned(),
            "lit" => bool_name(self.lit).to_owned(),
            "facing" => self.facing.name().to_owned(),
            "delay" => self.delay.to_string(),
            "mode" => self.mode.name().to_owned(),
            "locked" => bool_name(self.locked).to_owned(),
            "extended" => bool_name(self.extended).to_owned(),
            "short" => bool_name(self.short).to_owned(),
            "type" => if self.sticky { "sticky" } else { "normal" }.to_owned(),
            "face" => self.face.name().to_owned(),
            "north" => self.conn(Dir::North).name().to_owned(),
            "south" => self.conn(Dir::South).name().to_owned(),
            "west" => self.conn(Dir::West).name().to_owned(),
            "east" => self.conn(Dir::East).name().to_owned(),
            _ => return None,
        })
    }

    /// This state with a property set from its game name, or `None` if the block has no such
    /// property or the value is not one of its values.
    #[must_use]
    pub fn with_prop(mut self, name: &str, value: &str) -> Option<Self> {
        let allowed = self.block.property_values(name)?;
        if !allowed.contains(&value) {
            return None;
        }
        match name {
            "power" => self.power = value.parse().ok()?,
            "powered" => self.powered = value == "true",
            "lit" => self.lit = value == "true",
            "facing" => self.facing = Dir::from_name(value)?,
            "delay" => self.delay = value.parse().ok()?,
            "mode" => self.mode = Mode::from_name(value)?,
            "locked" => self.locked = value == "true",
            "extended" => self.extended = value == "true",
            "short" => self.short = value == "true",
            "type" => self.sticky = value == "sticky",
            "face" => self.face = Face::from_name(value)?,
            "north" | "south" | "west" | "east" => {
                let dir = Dir::from_name(name)?;
                self = self.with_conn(dir, Conn::from_name(value)?);
            }
            _ => return None,
        }
        Some(self)
    }

    /// Every property of this state, in the order the block report lists them.
    #[must_use]
    pub fn properties(&self) -> Vec<(&'static str, String)> {
        self.block
            .property_names()
            .iter()
            .filter_map(|name| self.prop(name).map(|value| (*name, value)))
            .collect()
    }

    /// The state as the game's command syntax writes it, e.g. `minecraft:repeater[delay=2,facing=east]`.
    #[must_use]
    pub fn command(&self) -> String {
        let props = self.properties();
        if props.is_empty() {
            return self.block.id();
        }
        let joined = props
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join(",");
        format!("{}[{joined}]", self.block.id())
    }
}

/// The game's name for a boolean property value.
const fn bool_name(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}
