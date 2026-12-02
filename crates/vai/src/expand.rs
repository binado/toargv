//! Combines placeholder matches into commands.
//!
//! Lookup resolves one path. This module decides which of those matches vary
//! and how several varying paths line up.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::command::Cmd;
use crate::error::{Error, ExpandError};
use crate::lookup::{self, Resolved};
use crate::template::{Part, Path, Template};

/// How two or more varying placeholders are combined.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Strategy {
    /// Pair objects by key or arrays by index.
    Loop,
    /// Cross the value lists. The last placeholder varies fastest.
    Matrix,
}

/// Expands `template` against `value` into one command per combination.
///
/// A starred path with two or more matches is a varying axis. Zero or one of
/// those axes produce the commands directly. With two or more, `strategy`
/// selects [`Strategy::Loop`] or [`Strategy::Matrix`]. A strategy passed with
/// fewer axes does not change the result.
///
/// # Errors
///
/// Returns a lookup error when a path does not select scalars, and an
/// [`ExpandError`] when several varying paths cannot be combined.
///
/// # Examples
///
/// ```
/// use serde_json::json;
/// use vai::{Template, expand};
///
/// let value = json!({"target": {"zz": "wasm32", "aa": "x86_64"}});
/// let template = Template::parse(["cargo", "build", "--target", "{target.*}"])?;
/// let commands = expand(&value, &template, None)?;
///
/// assert_eq!(commands[0].argv(), ["cargo", "build", "--target", "wasm32"]);
/// assert_eq!(commands[1].argv(), ["cargo", "build", "--target", "x86_64"]);
/// # Ok::<(), vai::Error>(())
/// ```
pub fn expand(
    value: &Value,
    template: &Template,
    strategy: Option<Strategy>,
) -> Result<Vec<Cmd>, Error> {
    let (constants, axes) = resolve_axes(value, template)?;
    let rows = combine(&axes, strategy)?;
    Ok(rows
        .into_iter()
        .map(|row| render_command(template, &constants, &row))
        .collect())
}

struct Axis {
    path: Path,
    display: String,
    data: AxisData,
}

enum AxisData {
    Object(Vec<(String, String)>),
    Array(Vec<String>),
}

fn resolve_axes(
    value: &Value,
    template: &Template,
) -> Result<(HashMap<Path, String>, Vec<Axis>), Error> {
    let mut constants = HashMap::new();
    let mut axes = Vec::new();
    let mut seen = HashSet::new();

    for parts in template.arguments() {
        for part in parts {
            let Part::Placeholder(path) = part else {
                continue;
            };
            if !seen.insert(path.clone()) {
                continue;
            }
            match lookup::resolve(value, path)? {
                Resolved::Scalar(text) => {
                    constants.insert(path.clone(), text);
                }
                Resolved::Object(rows) if rows.len() == 1 => {
                    let text = only_object(rows);
                    constants.insert(path.clone(), text);
                }
                Resolved::Array(values) if values.len() == 1 => {
                    let text = only_array(values);
                    constants.insert(path.clone(), text);
                }
                Resolved::Object(rows) => axes.push(Axis::object(path.clone(), rows)),
                Resolved::Array(values) => axes.push(Axis::array(path.clone(), values)),
            }
        }
    }
    Ok((constants, axes))
}

fn only_object(mut rows: Vec<(String, String)>) -> String {
    rows.pop().expect("a single match").1
}

fn only_array(mut values: Vec<String>) -> String {
    values.pop().expect("a single match")
}

impl Axis {
    fn object(path: Path, rows: Vec<(String, String)>) -> Self {
        Self::new(path, AxisData::Object(rows))
    }

    fn array(path: Path, values: Vec<String>) -> Self {
        Self::new(path, AxisData::Array(values))
    }

    fn new(path: Path, data: AxisData) -> Self {
        let display = path.display();
        Self {
            path,
            display,
            data,
        }
    }

    fn len(&self) -> usize {
        match &self.data {
            AxisData::Object(rows) => rows.len(),
            AxisData::Array(values) => values.len(),
        }
    }

    fn text(&self, index: usize) -> &str {
        match &self.data {
            AxisData::Object(rows) => &rows[index].1,
            AxisData::Array(values) => &values[index],
        }
    }
}

fn combine(axes: &[Axis], strategy: Option<Strategy>) -> Result<Vec<HashMap<Path, String>>, Error> {
    if axes.len() <= 1 {
        return Ok(fanout(axes));
    }
    let Some(strategy) = strategy else {
        return Err(ExpandError::StrategyRequired {
            paths: axes.iter().map(|axis| axis.display.clone()).collect(),
        }
        .into());
    };
    match strategy {
        Strategy::Loop => loop_axes(axes).map_err(Error::from),
        Strategy::Matrix => matrix_axes(axes).map_err(Error::from),
    }
}

fn fanout(axes: &[Axis]) -> Vec<HashMap<Path, String>> {
    let Some(axis) = axes.first() else {
        return vec![HashMap::new()];
    };
    (0..axis.len())
        .map(|index| HashMap::from([(axis.path.clone(), axis.text(index).to_owned())]))
        .collect()
}

fn loop_axes(axes: &[Axis]) -> Result<Vec<HashMap<Path, String>>, ExpandError> {
    match &axes[0].data {
        AxisData::Object(rows) => loop_objects(axes, rows),
        AxisData::Array(values) => loop_arrays(axes, values.len()),
    }
}

fn loop_objects(
    axes: &[Axis],
    first_rows: &[(String, String)],
) -> Result<Vec<HashMap<Path, String>>, ExpandError> {
    let first_keys: HashSet<&str> = first_rows.iter().map(|(key, _)| key.as_str()).collect();
    let mut columns = Vec::with_capacity(axes.len());
    for axis in axes {
        match &axis.data {
            AxisData::Object(rows) => {
                let column: HashMap<&str, &str> = rows
                    .iter()
                    .map(|(key, text)| (key.as_str(), text.as_str()))
                    .collect();
                let same_keys = column.len() == first_keys.len()
                    && first_keys.iter().all(|key| column.contains_key(key));
                if !same_keys {
                    return Err(ExpandError::LoopKeys {
                        first: axes[0].display.clone(),
                        other: axis.display.clone(),
                    });
                }
                columns.push(column);
            }
            AxisData::Array(_) => {
                return Err(ExpandError::LoopKind {
                    object: axes[0].display.clone(),
                    array: axis.display.clone(),
                });
            }
        }
    }

    Ok(first_rows
        .iter()
        .map(|(key, _)| {
            axes.iter()
                .zip(&columns)
                .map(|(axis, column)| (axis.path.clone(), column[key.as_str()].to_owned()))
                .collect()
        })
        .collect())
}

fn loop_arrays(axes: &[Axis], len: usize) -> Result<Vec<HashMap<Path, String>>, ExpandError> {
    for axis in &axes[1..] {
        match &axis.data {
            AxisData::Array(values) if values.len() == len => {}
            AxisData::Array(values) => {
                return Err(ExpandError::LoopLength {
                    first: axes[0].display.clone(),
                    other: axis.display.clone(),
                    first_len: len,
                    other_len: values.len(),
                });
            }
            AxisData::Object(_) => {
                return Err(ExpandError::LoopKind {
                    object: axis.display.clone(),
                    array: axes[0].display.clone(),
                });
            }
        }
    }

    Ok((0..len)
        .map(|index| {
            axes.iter()
                .map(|axis| (axis.path.clone(), axis.text(index).to_owned()))
                .collect()
        })
        .collect())
}

fn matrix_axes(axes: &[Axis]) -> Result<Vec<HashMap<Path, String>>, ExpandError> {
    let mut total = 1usize;
    for axis in axes {
        total = total
            .checked_mul(axis.len())
            .ok_or_else(|| ExpandError::MatrixTooLarge {
                paths: axes.iter().map(|axis| axis.display.clone()).collect(),
            })?;
    }
    Ok((0..total)
        .map(|mut n| {
            let mut row = HashMap::new();
            for axis in axes.iter().rev() {
                let len = axis.len();
                let index = n % len;
                n /= len;
                row.insert(axis.path.clone(), axis.text(index).to_owned());
            }
            row
        })
        .collect())
}

fn render_command(
    template: &Template,
    constants: &HashMap<Path, String>,
    row: &HashMap<Path, String>,
) -> Cmd {
    let argv = template
        .arguments()
        .iter()
        .map(|parts| render_word(parts, constants, row))
        .collect();
    Cmd::from_argv(argv)
}

fn render_word(
    parts: &[Part],
    constants: &HashMap<Path, String>,
    row: &HashMap<Path, String>,
) -> String {
    let mut word = String::new();
    for part in parts {
        match part {
            Part::Literal(literal) => word.push_str(literal),
            Part::Placeholder(path) => {
                let text = constants
                    .get(path)
                    .or_else(|| row.get(path))
                    .expect("every placeholder was resolved");
                word.push_str(text);
            }
        }
    }
    word
}
