//! Compile a density function graph into a tree, once, so a chunk does not re-read JSON per block.
//!
//! The interpreter walks the parsed document on every evaluation, which costs about 5.7 us per call: fine for
//! checking that a graph is understood, hopeless for terrain, where one chunk is 98 304 calls. Compiling turns
//! the document into an enum tree once per graph, with references resolved and noise ids turned into indices,
//! and then evaluates that tree.
//!
//! The semantics are the interpreter's, node for node: the same arithmetic, arranged so it does not pay for
//! the arrangement on every call. A node the compiler does not know is refused at compile time rather than
//! discovered halfway down a column.

use ds_json::Value;

use crate::density::EvalError;
use crate::{DensityFunctions, NoiseSet};

/// Which coordinate a node reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
}

/// One knot of a compiled spline: where it sits, its derivative there, and its value.
#[derive(Debug, Clone)]
pub struct SplinePoint {
    pub location: f64,
    pub derivative: f64,
    pub value: Box<Node>,
}

/// One node of a compiled graph.
#[derive(Debug, Clone)]
pub enum Node {
    Constant(f64),
    Coordinate(Axis),
    Add(Box<Node>, Box<Node>),
    Sub(Box<Node>, Box<Node>),
    Mul(Box<Node>, Box<Node>),
    Div(Box<Node>, Box<Node>),
    Min(Box<Node>, Box<Node>),
    Max(Box<Node>, Box<Node>),
    Abs(Box<Node>),
    Negate(Box<Node>),
    Square(Box<Node>),
    Cube(Box<Node>),
    HalfNegative(Box<Node>),
    QuarterNegative(Box<Node>),
    Squeeze(Box<Node>),
    Clamp {
        input: Box<Node>,
        min: f64,
        max: f64,
    },
    Gradient {
        axis: Axis,
        from_coordinate: f64,
        to_coordinate: f64,
        from_value: f64,
        to_value: f64,
    },
    Lerp {
        alpha: Box<Node>,
        first: Box<Node>,
        second: Box<Node>,
    },
    RangeChoice {
        input: Box<Node>,
        min: f64,
        max: f64,
        when_in_range: Box<Node>,
        when_out_of_range: Box<Node>,
    },
    IntervalSelect {
        input: Box<Node>,
        thresholds: Vec<f64>,
        functions: Vec<Node>,
    },
    Slice {
        axis: Axis,
        coordinate: f64,
        input: Box<Node>,
    },
    Upscale {
        input: Box<Node>,
        axes: [crate::density::UpscaleAxis; 3],
    },
    BlendedNoise(ds_noise::blended::BlendParameters),
    Beardifier,
    EndOuterIslands,
    DistanceToPoint {
        point: [f64; 3],
        metric: String,
    },
    BlendAlpha,
    BlendOffset,
    BlendDensity(Box<Node>),
    Noise {
        field: usize,
        xz_scale: f64,
        y_scale: f64,
        shift_x: Box<Node>,
        shift_z: Box<Node>,
    },
    Shift {
        field: usize,
        swap: bool,
    },
    Spline {
        coordinate: Box<Node>,
        points: Vec<SplinePoint>,
    },
    FindTopSurface {
        density: Box<Node>,
        cell_height: Box<Node>,
        lower_bound: Box<Node>,
        upper_bound: Box<Node>,
    },
}

fn axis(value: &Value) -> Result<Axis, EvalError> {
    match value.as_str() {
        Some("x") => Ok(Axis::X),
        Some("y") => Ok(Axis::Y),
        Some("z") => Ok(Axis::Z),
        _ => Err(EvalError::BadArgument("axis")),
    }
}

fn number(value: &Value, name: &'static str) -> Result<f64, EvalError> {
    value.as_f64().ok_or(EvalError::BadArgument(name))
}

fn argument<'a>(node: &'a Value, name: &'static str) -> Result<&'a Value, EvalError> {
    node.get(name).ok_or(EvalError::MissingArgument(name))
}

fn boxed(
    node: &Value,
    functions: &DensityFunctions,
    noises: &NoiseSet,
) -> Result<Box<Node>, EvalError> {
    Ok(Box::new(compile(node, functions, noises)?))
}
/// Compile a node. A reference is followed here, so evaluation never resolves a name.
///
/// One dispatch table over the node types, which is why it is long: splitting it by type would put one table
/// in several places and make it harder to see that every type is covered.
#[allow(clippy::too_many_lines)]
pub fn compile(
    node: &Value,
    functions: &DensityFunctions,
    noises: &NoiseSet,
) -> Result<Node, EvalError> {
    if let Some(name) = node.as_str() {
        return match name {
            "y" | "interpolate_linear" => Ok(Node::Coordinate(Axis::Y)),
            "x" => Ok(Node::Coordinate(Axis::X)),
            "z" => Ok(Node::Coordinate(Axis::Z)),
            _ => match functions.get(name) {
                Some(document) => compile(document, functions, noises),
                None => Err(EvalError::Missing(name.to_owned())),
            },
        };
    }
    if let Some(value) = node.as_f64() {
        return Ok(Node::Constant(value));
    }
    let kind = node
        .get("type")
        .and_then(Value::as_str)
        .ok_or(EvalError::MissingArgument("type"))?;
    let left = || argument(node, "left").and_then(|value| boxed(value, functions, noises));
    let right = || argument(node, "right").and_then(|value| boxed(value, functions, noises));
    let input = || argument(node, "input").and_then(|value| boxed(value, functions, noises));
    Ok(match kind {
        "minecraft:add" => Node::Add(left()?, right()?),
        "minecraft:sub" => Node::Sub(left()?, right()?),
        "minecraft:mul" => Node::Mul(left()?, right()?),
        "minecraft:div" => Node::Div(left()?, right()?),
        "minecraft:min" => Node::Min(left()?, right()?),
        "minecraft:max" => Node::Max(left()?, right()?),
        "minecraft:abs" => Node::Abs(input()?),
        "minecraft:negate" => Node::Negate(input()?),
        "minecraft:square" => Node::Square(input()?),
        "minecraft:cube" => Node::Cube(input()?),
        "minecraft:half_negative" => Node::HalfNegative(input()?),
        "minecraft:quarter_negative" => Node::QuarterNegative(input()?),
        "minecraft:squeeze" => Node::Squeeze(input()?),
        // Memoisation is a performance concern, not arithmetic: the tree evaluates the same value.
        "minecraft:cache" => *input()?,
        "minecraft:clamp" => Node::Clamp {
            input: input()?,
            min: number(argument(node, "min")?, "min")?,
            max: number(argument(node, "max")?, "max")?,
        },
        "minecraft:gradient" => Node::Gradient {
            axis: axis(argument(node, "axis")?)?,
            from_coordinate: number(argument(node, "from_coordinate")?, "from_coordinate")?,
            to_coordinate: number(argument(node, "to_coordinate")?, "to_coordinate")?,
            from_value: number(argument(node, "from_value")?, "from_value")?,
            to_value: number(argument(node, "to_value")?, "to_value")?,
        },
        "minecraft:lerp" => Node::Lerp {
            alpha: boxed(argument(node, "alpha")?, functions, noises)?,
            first: boxed(argument(node, "first")?, functions, noises)?,
            second: boxed(argument(node, "second")?, functions, noises)?,
        },
        "minecraft:range_choice" => Node::RangeChoice {
            input: input()?,
            min: number(argument(node, "min_inclusive")?, "min_inclusive")?,
            max: number(argument(node, "max_exclusive")?, "max_exclusive")?,
            when_in_range: boxed(argument(node, "when_in_range")?, functions, noises)?,
            when_out_of_range: boxed(argument(node, "when_out_of_range")?, functions, noises)?,
        },
        "minecraft:interval_select" => {
            let thresholds = argument(node, "thresholds")?
                .as_array()
                .ok_or(EvalError::BadArgument("thresholds"))?
                .iter()
                .map(|value| number(value, "thresholds"))
                .collect::<Result<Vec<f64>, EvalError>>()?;
            let values = argument(node, "functions")?
                .as_array()
                .ok_or(EvalError::BadArgument("functions"))?;
            if values.len() != thresholds.len() + 1 {
                return Err(EvalError::BadArgument("functions"));
            }
            let compiled = values
                .iter()
                .map(|value| compile(value, functions, noises))
                .collect::<Result<Vec<Node>, EvalError>>()?;
            Node::IntervalSelect {
                input: input()?,
                thresholds,
                functions: compiled,
            }
        }
        "minecraft:slice" => Node::Slice {
            axis: axis(argument(node, "axis")?)?,
            coordinate: number(argument(node, "coordinate")?, "coordinate")?,
            input: input()?,
        },
        "minecraft:upscale" => Node::Upscale {
            input: input()?,
            axes: [
                crate::density::UpscaleAxis::parse(node.get("x"))?,
                crate::density::UpscaleAxis::parse(node.get("y"))?,
                crate::density::UpscaleAxis::parse(node.get("z"))?,
            ],
        },
        "minecraft:old_blended_noise" => {
            let parameter = |name: &'static str| -> Result<f64, crate::density::EvalError> {
                number(argument(node, name)?, name)
            };
            Node::BlendedNoise(ds_noise::blended::BlendParameters {
                xz_scale: parameter("xz_scale")?,
                y_scale: parameter("y_scale")?,
                xz_factor: parameter("xz_factor")?,
                y_factor: parameter("y_factor")?,
                smear_scale_multiplier: parameter("smear_scale_multiplier")?,
            })
        }
        "minecraft:beardifier" => Node::Beardifier,
        "minecraft:end_outer_islands" => Node::EndOuterIslands,
        "minecraft:distance_to_point" => {
            let point = argument(node, "point")?
                .as_array()
                .ok_or(crate::density::EvalError::BadArgument("point"))?;
            if point.len() != 3 {
                return Err(crate::density::EvalError::BadArgument("point"));
            }
            Node::DistanceToPoint {
                point: [
                    number(&point[0], "point")?,
                    number(&point[1], "point")?,
                    number(&point[2], "point")?,
                ],
                metric: argument(node, "metric")?
                    .as_str()
                    .ok_or(crate::density::EvalError::BadArgument("metric"))?
                    .to_owned(),
            }
        }
        "minecraft:blend_alpha" => Node::BlendAlpha,
        "minecraft:blend_offset" => Node::BlendOffset,
        "minecraft:blend_density" => Node::BlendDensity(input()?),
        "minecraft:noise" | "minecraft:shift_a" | "minecraft:shift_b" => {
            let id = argument(node, "noise")?
                .as_str()
                .ok_or(EvalError::BadArgument("noise"))?;
            let field = noises
                .index_of(id)
                .ok_or_else(|| EvalError::Missing(id.to_owned()))?;
            if kind == "minecraft:noise" {
                Node::Noise {
                    field,
                    xz_scale: number(argument(node, "xz_scale")?, "xz_scale")?,
                    y_scale: number(argument(node, "y_scale")?, "y_scale")?,
                    shift_x: match node.get("shift_x") {
                        Some(shift) => boxed(shift, functions, noises)?,
                        None => Box::new(Node::Constant(0.0)),
                    },
                    shift_z: match node.get("shift_z") {
                        Some(shift) => boxed(shift, functions, noises)?,
                        None => Box::new(Node::Constant(0.0)),
                    },
                }
            } else {
                Node::Shift {
                    field,
                    swap: kind == "minecraft:shift_b",
                }
            }
        }
        "minecraft:spline" => compile_spline(argument(node, "spline")?, functions, noises)?,
        "minecraft:find_top_surface" => Node::FindTopSurface {
            density: boxed(argument(node, "density")?, functions, noises)?,
            cell_height: boxed(argument(node, "cell_height")?, functions, noises)?,
            lower_bound: boxed(argument(node, "lower_bound")?, functions, noises)?,
            upper_bound: boxed(argument(node, "upper_bound")?, functions, noises)?,
        },
        other => return Err(EvalError::Unsupported(other.to_owned())),
    })
}

/// Compile a spline body: the coordinate it reads and its knots.
///
/// A knot's value may be another spline written without a `type`, which is how the format nests them.
fn compile_spline(
    spline: &Value,
    functions: &DensityFunctions,
    noises: &NoiseSet,
) -> Result<Node, EvalError> {
    let points = spline
        .get("points")
        .and_then(Value::as_array)
        .ok_or(EvalError::MissingArgument("points"))?;
    let mut compiled = Vec::with_capacity(points.len());
    for point in points {
        let value = argument(point, "value")?;
        let value = match value {
            Value::Object(map) if map.contains_key("points") => {
                compile_spline(value, functions, noises)?
            }
            other => compile(other, functions, noises)?,
        };
        compiled.push(SplinePoint {
            location: number(argument(point, "location")?, "location")?,
            derivative: point
                .get("derivative")
                .and_then(Value::as_f64)
                .unwrap_or(0.0),
            value: Box::new(value),
        });
    }
    Ok(Node::Spline {
        coordinate: boxed(argument(spline, "coordinate")?, functions, noises)?,
        points: compiled,
    })
}

/// Evaluate a compiled tree at a position.
#[allow(clippy::too_many_lines)]
/// The value of an upscale node at a point, evaluated exactly: the input is sampled at the corners of the node's
/// own cell and weighted. A provider that caches on the chunk's cell grid uses this to fill its corners.
#[must_use]
pub fn upscale_exact<L: NoiseLookup + ?Sized>(
    input: &Node,
    axes: [crate::density::UpscaleAxis; 3],
    x: f64,
    y: f64,
    z: f64,
    noises: &L,
) -> f64 {
    let mut coordinates = [x, y, z];
    let mut axes = axes;
    for (index, axis) in axes.iter_mut().enumerate() {
        if axis.mode == crate::density::UpscaleMode::CellIndex {
            coordinates[index] = (coordinates[index] / axis.cell_size).floor();
            *axis = crate::density::UpscaleAxis {
                cell_size: 1.0,
                mode: crate::density::UpscaleMode::NearestNeighbor,
            };
        }
    }
    let mut starts = [0.0_f64; 3];
    let mut fractions = [0.0_f64; 3];
    for (index, axis) in axes.iter().enumerate() {
        let (start, fraction) = axis.locate(coordinates[index]);
        starts[index] = start;
        fractions[index] = fraction;
    }
    if fractions.iter().all(|fraction| *fraction == 0.0) {
        return eval(input, starts[0], starts[1], starts[2], noises);
    }
    let mut total = 0.0;
    for corner_x in 0..2 {
        for corner_y in 0..2 {
            for corner_z in 0..2 {
                let weight = axes[0].weight(fractions[0], corner_x)
                    * axes[1].weight(fractions[1], corner_y)
                    * axes[2].weight(fractions[2], corner_z);
                if weight == 0.0 {
                    continue;
                }
                total += weight
                    * eval(
                        input,
                        starts[0] + f64::from(corner_x as u8) * axes[0].cell_size,
                        starts[1] + f64::from(corner_y as u8) * axes[1].cell_size,
                        starts[2] + f64::from(corner_z as u8) * axes[2].cell_size,
                        noises,
                    );
            }
        }
    }
    total
}

/// Where the density tree's noise values come from.
///
/// A tree is walked once per block, but the game does not sample its noises per block: it samples each noise on a
/// cell grid and interpolates between the corners. Keeping the lookup behind this trait is what lets the same tree
/// be evaluated either way - directly against the noise set, or against a per-chunk cell cache - without a second
/// copy of the tree walk that could drift from this one.
pub trait NoiseLookup {
    /// A noise field's value, by the index the tree was compiled with.
    fn noise_value(&self, index: usize, x: f64, y: f64, z: f64) -> f64;
    /// A noise node's value at a block position, given the node's own scaling and shift terms.
    ///
    /// The shift terms arrive as nodes rather than as values because a provider that samples the noise on a cell
    /// grid has to evaluate them at the corners too, and it cannot do that from a value taken at the block.
    // The arguments are the node's own terms: its index, the three shift nodes and the scale, which travel together.
    #[allow(clippy::too_many_arguments)]
    fn noise_node(
        &self,
        index: usize,
        xz_scale: f64,
        y_scale: f64,
        shift_x: &Node,
        shift_z: &Node,
        x: f64,
        y: f64,
        z: f64,
    ) -> f64 {
        let shift_x = eval(shift_x, x, y, z, self);
        let shift_z = eval(shift_z, x, y, z, self);
        self.noise_value(
            index,
            x * xz_scale + shift_x,
            y * y_scale,
            z * xz_scale + shift_z,
        )
    }
    /// The blended noise's value.
    fn blended(
        &self,
        parameters: ds_noise::blended::BlendParameters,
        x: f64,
        y: f64,
        z: f64,
    ) -> f64;
    /// The End's outer island field.
    fn end_islands(&self, x: f64, z: f64) -> f64;
    /// An upscale node's value at a block position.
    ///
    /// The default evaluates it exactly, which samples the input at the node's own cell corners. A provider that
    /// keeps a cell grid can answer from it instead, which is what the game does.
    fn upscale_node(
        &self,
        input: &Node,
        axes: [crate::density::UpscaleAxis; 3],
        x: f64,
        y: f64,
        z: f64,
    ) -> f64 {
        upscale_exact(input, axes, x, y, z, self)
    }
}

impl NoiseLookup for NoiseSet {
    fn noise_value(&self, index: usize, x: f64, y: f64, z: f64) -> f64 {
        self.field(index)
            .map_or(0.0, |noise| f64::from(noise.at(x, y, z)))
    }

    fn blended(
        &self,
        parameters: ds_noise::blended::BlendParameters,
        x: f64,
        y: f64,
        z: f64,
    ) -> f64 {
        f64::from(self.blended_value(parameters, x, y, z))
    }

    fn end_islands(&self, x: f64, z: f64) -> f64 {
        f64::from(self.end_island_value(x, z))
    }
}

// One arm per node kind, each two lines: the match is the compiler's shape, not a long story to split up.
#[allow(clippy::too_many_lines)]
pub fn eval<L: NoiseLookup + ?Sized>(node: &Node, x: f64, y: f64, z: f64, noises: &L) -> f64 {
    match node {
        Node::Constant(value) => *value,
        Node::Coordinate(axis) => match axis {
            Axis::X => x,
            Axis::Y => y,
            Axis::Z => z,
        },
        Node::Add(left, right) => eval(left, x, y, z, noises) + eval(right, x, y, z, noises),
        Node::Sub(left, right) => eval(left, x, y, z, noises) - eval(right, x, y, z, noises),
        Node::Mul(left, right) => eval(left, x, y, z, noises) * eval(right, x, y, z, noises),
        Node::Div(left, right) => eval(left, x, y, z, noises) / eval(right, x, y, z, noises),
        Node::Min(left, right) => eval(left, x, y, z, noises).min(eval(right, x, y, z, noises)),
        Node::Max(left, right) => eval(left, x, y, z, noises).max(eval(right, x, y, z, noises)),
        Node::Abs(inner) => eval(inner, x, y, z, noises).abs(),
        Node::Negate(inner) => -eval(inner, x, y, z, noises),
        Node::Square(inner) => {
            let value = eval(inner, x, y, z, noises);
            value * value
        }
        Node::Cube(inner) => {
            let value = eval(inner, x, y, z, noises);
            value * value * value
        }
        Node::HalfNegative(inner) => {
            let value = eval(inner, x, y, z, noises);
            if value > 0.0 { value } else { value * 0.5 }
        }
        Node::QuarterNegative(inner) => {
            let value = eval(inner, x, y, z, noises);
            if value > 0.0 { value } else { value * 0.25 }
        }
        Node::Squeeze(inner) => {
            let value = eval(inner, x, y, z, noises).clamp(-1.0, 1.0);
            value / 2.0 - value * value * value / 24.0
        }
        Node::Clamp { input, min, max } => eval(input, x, y, z, noises).clamp(*min, *max),
        Node::Gradient {
            axis,
            from_coordinate,
            to_coordinate,
            from_value,
            to_value,
        } => {
            let coordinate = match axis {
                Axis::X => x,
                Axis::Y => y,
                Axis::Z => z,
            };
            if coordinate <= *from_coordinate {
                *from_value
            } else if coordinate >= *to_coordinate {
                *to_value
            } else {
                let t = (coordinate - from_coordinate) / (to_coordinate - from_coordinate);
                from_value + t * (to_value - from_value)
            }
        }
        Node::Lerp {
            alpha,
            first,
            second,
        } => {
            let alpha = eval(alpha, x, y, z, noises);
            let first = eval(first, x, y, z, noises);
            let second = eval(second, x, y, z, noises);
            first + alpha * (second - first)
        }
        Node::RangeChoice {
            input,
            min,
            max,
            when_in_range,
            when_out_of_range,
        } => {
            let value = eval(input, x, y, z, noises);
            if value >= *min && value < *max {
                eval(when_in_range, x, y, z, noises)
            } else {
                eval(when_out_of_range, x, y, z, noises)
            }
        }
        Node::IntervalSelect {
            input,
            thresholds,
            functions,
        } => {
            let value = eval(input, x, y, z, noises);
            for (index, threshold) in thresholds.iter().enumerate() {
                if value < *threshold {
                    return eval(&functions[index], x, y, z, noises);
                }
            }
            eval(&functions[functions.len() - 1], x, y, z, noises)
        }
        Node::Slice {
            axis,
            coordinate,
            input,
        } => {
            // A slice projects its input onto a plane rather than masking it: the input is evaluated with the
            // named axis pinned to the coordinate, at every point.
            match axis {
                Axis::X => eval(input, *coordinate, y, z, noises),
                Axis::Y => eval(input, x, *coordinate, z, noises),
                Axis::Z => eval(input, x, y, *coordinate, noises),
            }
        }
        Node::Upscale { input, axes } => noises.upscale_node(input, *axes, x, y, z),
        Node::BlendedNoise(parameters) => noises.blended(*parameters, x, y, z),
        Node::EndOuterIslands => noises.end_islands(x, z),
        Node::DistanceToPoint { point, metric } => {
            let offset = [point[0] - x, point[1] - y, point[2] - z];
            match crate::density::distance(metric, offset) {
                Ok(value) => f64::from(value),
                Err(_) => 0.0,
            }
        }
        // Structures and features contribute this; a world without them has none, which is also the default
        // blend offset for a world generated whole.
        Node::Beardifier | Node::BlendOffset => 0.0,
        Node::BlendAlpha => 1.0,
        Node::BlendDensity(inner) => eval(inner, x, y, z, noises),
        Node::Noise {
            field,
            xz_scale,
            y_scale,
            shift_x,
            shift_z,
        } => noises.noise_node(*field, *xz_scale, *y_scale, shift_x, shift_z, x, y, z),
        Node::Shift { field, swap } => {
            if *swap {
                noises.noise_value(*field, z * 0.25, x * 0.25, 0.0) * 4.0
            } else {
                noises.noise_value(*field, x * 0.25, 0.0, z * 0.25) * 4.0
            }
        }
        Node::Spline { coordinate, points } => {
            let value = eval(coordinate, x, y, z, noises);
            if points.is_empty() {
                return 0.0;
            }
            if value <= points[0].location {
                return eval(&points[0].value, x, y, z, noises);
            }
            for pair in points.windows(2) {
                let (left, right) = (&pair[0], &pair[1]);
                if value < right.location {
                    let span = right.location - left.location;
                    let t = (value - left.location) / span;
                    let left_value = eval(&left.value, x, y, z, noises);
                    let right_value = eval(&right.value, x, y, z, noises);
                    let left_slope = left.derivative * span - (right_value - left_value);
                    let right_slope = -right.derivative * span + (right_value - left_value);
                    // A linear blend plus the cubic correction towards each end's derivative, the same as the
                    // interpreter: smoothing the blend as well double-counts the curve.
                    return left_value
                        + t * (right_value - left_value)
                        + t * (1.0 - t) * ((1.0 - t) * left_slope + t * right_slope);
                }
            }
            eval(&points[points.len() - 1].value, x, y, z, noises)
        }
        Node::FindTopSurface {
            density,
            cell_height,
            lower_bound,
            upper_bound,
        } => {
            // The game walks whole cells from the top down and answers with a multiple of the cell height:
            // the upper bound is rounded down to one first.
            let cell_height = eval(cell_height, x, y, z, noises).max(1.0);
            let lower = eval(lower_bound, x, y, z, noises).floor();
            let upper = eval(upper_bound, x, y, z, noises);
            let start = (upper / cell_height).floor() * cell_height;
            if start <= lower {
                return lower;
            }
            let mut probe = start;
            while probe >= lower {
                if eval(density, x, probe, z, noises) > 0.0 {
                    return probe;
                }
                probe -= cell_height;
            }
            lower
        }
    }
}
