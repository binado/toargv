//! Combines placeholder matches into commands.
//!
//! Lookup finds the matches of one pattern. This module decides which
//! placeholders vary and how several varying ones line up.

use std::borrow::Cow;
use std::collections::HashMap;

use serde_json::Value;

use crate::command::Cmd;
use crate::error::{Error, ExpandError};
use crate::lookup::{self, Capture, Match};
use crate::template::{Part, Selector, Template};

/// How two or more varying patterns are combined.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Strategy {
    /// Pair patterns that match the same keys or indices.
    Loop,
    /// Cross the match lists. The last pattern varies fastest.
    Matrix,
}

/// Expands `template` against `value` into one command per combination.
///
/// A pattern with two or more matches is a varying axis; one match is a
/// constant. Zero or one axis produce the commands directly. With two or more,
/// `strategy` selects [`Strategy::Loop`] or [`Strategy::Matrix`]. A strategy
/// passed with fewer axes does not change the result.
///
/// # Errors
///
/// Returns a lookup error when a placeholder does not select scalars, and an
/// [`ExpandError`] when several varying patterns cannot be combined or
/// there are too many commands to hold in memory.
///
/// # Examples
///
/// ```
/// use serde_json::json;
/// use vai::{Template, expand};
///
/// let value = json!({"target": {"zz": "wasm32", "aa": "x86_64"}});
/// let template = Template::parse(["cargo", "build", "--target", "%{target.*}"])?;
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
    let slots = template
        .placeholders()
        .iter()
        .map(|pattern| {
            lookup::find(value, pattern).map(|matches| Slot {
                pattern: pattern.to_string(),
                matches,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let rows = combine(&slots, strategy)?;
    Ok(rows
        .iter()
        .map(|row| render(template, &slots, row))
        .collect())
}

struct Slot {
    pattern: String,
    matches: Vec<Match>,
}

/// For each command, the match index chosen in every slot.
type Row = Vec<usize>;

fn combine(slots: &[Slot], strategy: Option<Strategy>) -> Result<Vec<Row>, Error> {
    let axes: Vec<(usize, &Slot)> = slots
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.matches.len() > 1)
        .collect();
    let blank = vec![0; slots.len()];

    match axes.as_slice() {
        [] => Ok(vec![blank]),
        [(slot, axis)] => Ok((0..axis.matches.len())
            .map(|index| row_with(&blank, [(*slot, index)]))
            .collect()),
        _ => match strategy {
            None => Err(ExpandError::StrategyRequired {
                patterns: patterns(&axes),
            }
            .into()),
            Some(Strategy::Loop) => Ok(loop_axes(&axes, &blank)?),
            Some(Strategy::Matrix) => Ok(matrix_axes(&axes, &blank)?),
        },
    }
}

fn row_with(blank: &Row, choices: impl IntoIterator<Item = (usize, usize)>) -> Row {
    let mut row = blank.clone();
    for (slot, index) in choices {
        row[slot] = index;
    }
    row
}

fn patterns(axes: &[(usize, &Slot)]) -> Vec<String> {
    axes.iter().map(|(_, axis)| axis.pattern.clone()).collect()
}

fn loop_axes(axes: &[(usize, &Slot)], blank: &Row) -> Result<Vec<Row>, ExpandError> {
    let (first_slot, first) = axes[0];
    let mut others = Vec::with_capacity(axes.len() - 1);
    for &(slot, axis) in &axes[1..] {
        let by_captures: HashMap<&[Capture], usize> = axis
            .matches
            .iter()
            .enumerate()
            .map(|(index, found)| (found.captures.as_slice(), index))
            .collect();
        if by_captures.len() != first.matches.len() {
            return Err(mismatch(first, axis));
        }
        others.push((slot, axis, by_captures));
    }

    first
        .matches
        .iter()
        .enumerate()
        .map(|(index, found)| {
            let mut row = row_with(blank, [(first_slot, index)]);
            for (slot, axis, by_captures) in &others {
                row[*slot] = *by_captures
                    .get(found.captures.as_slice())
                    .ok_or_else(|| mismatch(first, axis))?;
            }
            Ok(row)
        })
        .collect()
}

fn mismatch(first: &Slot, other: &Slot) -> ExpandError {
    ExpandError::LoopMismatch {
        first: first.pattern.clone(),
        other: other.pattern.clone(),
    }
}

fn matrix_axes(axes: &[(usize, &Slot)], blank: &Row) -> Result<Vec<Row>, ExpandError> {
    let too_large = || ExpandError::MatrixTooLarge {
        patterns: patterns(axes),
    };
    let total = axes
        .iter()
        .try_fold(1usize, |total, (_, axis)| {
            total.checked_mul(axis.matches.len())
        })
        .ok_or_else(too_large)?;
    let mut rows = Vec::new();
    rows.try_reserve_exact(total).map_err(|_| too_large())?;

    for mut n in 0..total {
        let mut row = blank.clone();
        for (slot, axis) in axes.iter().rev() {
            let len = axis.matches.len();
            row[*slot] = n % len;
            n /= len;
        }
        rows.push(row);
    }
    Ok(rows)
}

fn render(template: &Template, slots: &[Slot], row: &Row) -> Cmd {
    let argv = template
        .words()
        .iter()
        .map(|parts| {
            parts
                .iter()
                .map(|part| match part {
                    Part::Literal(text) => Cow::Borrowed(text.as_str()),
                    Part::Slot(slot, selector) => {
                        let found = &slots[*slot].matches[row[*slot]];
                        match selector {
                            Selector::Value => Cow::Borrowed(found.value.as_str()),
                            Selector::Key => match found.captures.as_slice() {
                                [Capture::Key(key)] => Cow::Borrowed(key.as_str()),
                                [Capture::Index(index)] => Cow::Owned(index.to_string()),
                                _ => unreachable!("key selector requires one key or index capture"),
                            },
                        }
                    }
                })
                .collect::<String>()
        })
        .collect();
    Cmd::from_argv(argv)
}
