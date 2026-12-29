//! Evaluate a density function graph.
//!
//! The router is data, so it can be interpreted instead of compiled: this walks a node, evaluates its
//! arguments and returns the value at a position. Only the nodes that need no noise are implemented so far.
//! The noise leaves are the next piece of work, and until they exist a graph that reaches one says so
//! instead of returning a plausible number, because a plausible number in a terrain generator is worse than
//! an error.
//!
//! The formulas follow the format's own definitions. They are not yet checked against the game: the only
//! oracle for that is a world the game generated, and that comparison is a later step. Until then this is an
//! interpreter for the specification, not a proven copy of the game's arithmetic.

use ds_json::Value;

use crate::DensityFunctions;

/// Where a density function is being evaluated.
#[derive(Debug)]
pub struct Context<'a> {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub functions: &'a DensityFunctions,
}

/// Why an evaluation could not produce a number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EvalError {
    /// The node is one this interpreter does not implement yet, by type name.
    Unsupported(String),
    /// A reference names a function the pack does not define.
    Missing(String),
    /// A node is missing an argument the format requires.
    MissingArgument(&'static str),
    /// An argument is the wrong kind of value.
    BadArgument(&'static str),
}

impl std::fmt::Display for EvalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EvalError::Unsupported(kind) => write!(f, "{kind} is not implemented yet"),
            EvalError::Missing(id) => write!(f, "the pack does not define {id}"),
            EvalError::MissingArgument(name) => write!(f, "the node has no {name}"),
            EvalError::BadArgument(name) => write!(f, "{name} is the wrong kind of value"),
        }
    }
}

impl std::error::Error for EvalError {}

fn number(value: &Value, name: &'static str) -> Result<f64, EvalError> {
    value.as_f64().ok_or(EvalError::BadArgument(name))
}

fn argument<'a>(node: &'a Value, name: &'static str) -> Result<&'a Value, EvalError> {
    node.get(name).ok_or(EvalError::MissingArgument(name))
}

fn lerp(from: f64, to: f64, t: f64) -> f64 {
    from + t * (to - from)
}

/// Evaluate one node at a position.
pub fn evaluate(node: &Value, context: &Context<'_>) -> Result<f64, EvalError> {
    // A bare string is either a reference to another function or one of the format's built-ins.
    if let Some(name) = node.as_str() {
        return match name {
            // `y` and `interpolate_linear` both stand for the plain vertical coordinate: the second is the
            // marker the format uses for a value that is interpolated vertically.
            "y" | "interpolate_linear" => Ok(context.y),
            _ => match context.functions.get(name) {
                Some(document) => evaluate(document, context),
                None => Err(EvalError::Missing(name.to_owned())),
            },
        };
    }
    if let Some(value) = node.as_f64() {
        return Ok(value);
    }
    let kind = node
        .get("type")
        .and_then(Value::as_str)
        .ok_or(EvalError::MissingArgument("type"))?;
    let argument1 = || argument(node, "argument1");
    let argument2 = || argument(node, "argument2");
    match kind {
        "minecraft:constant" => number(argument(node, "argument")?, "argument"),
        "minecraft:add" => Ok(evaluate(argument1()?, context)? + evaluate(argument2()?, context)?),
        "minecraft:mul" => Ok(evaluate(argument1()?, context)? * evaluate(argument2()?, context)?),
        "minecraft:min" => {
            Ok(evaluate(argument1()?, context)?.min(evaluate(argument2()?, context)?))
        }
        "minecraft:max" => {
            Ok(evaluate(argument1()?, context)?.max(evaluate(argument2()?, context)?))
        }
        "minecraft:abs" => Ok(evaluate(argument(node, "argument")?, context)?.abs()),
        "minecraft:square" => {
            let value = evaluate(argument(node, "argument")?, context)?;
            Ok(value * value)
        }
        "minecraft:cube" => {
            let value = evaluate(argument(node, "argument")?, context)?;
            Ok(value * value * value)
        }
        "minecraft:half_negative" => {
            let value = evaluate(argument(node, "argument")?, context)?;
            Ok(if value > 0.0 { value } else { value * 0.5 })
        }
        "minecraft:quarter_negative" => {
            let value = evaluate(argument(node, "argument")?, context)?;
            Ok(if value > 0.0 { value } else { value * 0.25 })
        }
        "minecraft:squeeze" => {
            let value = evaluate(argument(node, "argument")?, context)?.clamp(-1.0, 1.0);
            Ok(value / 2.0 - value * value * value / 24.0)
        }
        "minecraft:clamp" => {
            let value = evaluate(argument(node, "input")?, context)?;
            let min = number(argument(node, "min")?, "min")?;
            let max = number(argument(node, "max")?, "max")?;
            Ok(value.clamp(min, max))
        }
        "minecraft:y_clamped_gradient" => {
            let from_y = number(argument(node, "from_y")?, "from_y")?;
            let to_y = number(argument(node, "to_y")?, "to_y")?;
            let from_value = number(argument(node, "from_value")?, "from_value")?;
            let to_value = number(argument(node, "to_value")?, "to_value")?;
            if context.y <= from_y {
                Ok(from_value)
            } else if context.y >= to_y {
                Ok(to_value)
            } else {
                Ok(lerp(
                    from_value,
                    to_value,
                    (context.y - from_y) / (to_y - from_y),
                ))
            }
        }
        "minecraft:range_choice" => {
            let input = evaluate(argument(node, "input")?, context)?;
            let min = number(argument(node, "min_inclusive")?, "min_inclusive")?;
            let max = number(argument(node, "max_exclusive")?, "max_exclusive")?;
            let branch = if input >= min && input < max {
                argument(node, "when_in_range")?
            } else {
                argument(node, "when_out_of_range")?
            };
            evaluate(branch, context)
        }
        other => Err(EvalError::Unsupported(other.to_owned())),
    }
}
