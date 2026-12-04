//! Combines placeholder matches into commands.
//!
//! Lookup finds the matches of one pattern. This module decides which
//! patterns vary and how several varying ones line up.

use std::borrow::Cow;
use std::collections::HashMap;

use serde_json::Value;

use crate::command::Cmd;
use crate::error::{Error, ExpandError};
use crate::lookup::{Match, Matcher};
use crate::pattern::Pattern;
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
/// [`ExpandError`] when the patterns are too large to match together, several
/// varying patterns cannot be combined, or there are too many commands to hold
/// in memory.
///
/// # Examples
///
/// ```
/// use serde_json::json;
/// use vai::{Template, expand};
///
/// let value = json!({"target": {"zz": "wasm32", "aa": "x86_64"}});
/// let template = Template::parse(["cargo", "build", "--target", "%{target/*}"])?;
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
    let patterns = template.placeholders();
    let matcher = Matcher::new(patterns).map_err(|_| ExpandError::PatternsTooLarge {
        patterns: patterns.iter().map(ToString::to_string).collect(),
    })?;
    let slots: Vec<Slot> = patterns
        .iter()
        .zip(matcher.find_all(value)?)
        .map(|(pattern, matches)| Slot { pattern, matches })
        .collect();
    let rows = combine(&slots, strategy)?;
    Ok(rows
        .iter()
        .map(|row| render(template, &slots, row))
        .collect())
}

/// All matches of one pattern. A single match is a constant.
struct Slot<'a> {
    pattern: &'a Pattern,
    matches: Vec<Match>,
}

/// For each command, the match chosen in every varying slot as
/// `(slot, match index)`. A slot a row does not name is a constant, so it
/// uses its only match.
type Row = Vec<(usize, usize)>;

fn combine(slots: &[Slot], strategy: Option<Strategy>) -> Result<Vec<Row>, Error> {
    let axes: Vec<(usize, &Slot)> = slots
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.matches.len() > 1)
        .collect();

    match axes.as_slice() {
        [] => Ok(vec![Row::new()]),
        [(slot, axis)] => Ok((0..axis.matches.len())
            .map(|index| vec![(*slot, index)])
            .collect()),
        _ => match strategy {
            None => Err(ExpandError::StrategyRequired {
                patterns: patterns(&axes),
            }
            .into()),
            Some(Strategy::Loop) => Ok(loop_axes(&axes)?),
            Some(Strategy::Matrix) => Ok(matrix_axes(&axes)?),
        },
    }
}

fn patterns(axes: &[(usize, &Slot)]) -> Vec<String> {
    axes.iter()
        .map(|(_, axis)| axis.pattern.to_string())
        .collect()
}

fn loop_axes(axes: &[(usize, &Slot)]) -> Result<Vec<Row>, ExpandError> {
    let (first_slot, first) = axes[0];
    let mut others = Vec::with_capacity(axes.len() - 1);
    for &(slot, axis) in &axes[1..] {
        let by_captures: HashMap<&[Vec<String>], usize> = axis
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
            let mut row = vec![(first_slot, index)];
            for (slot, axis, by_captures) in &others {
                let paired = by_captures
                    .get(found.captures.as_slice())
                    .ok_or_else(|| mismatch(first, axis))?;
                row.push((*slot, *paired));
            }
            Ok(row)
        })
        .collect()
}

fn mismatch(first: &Slot, other: &Slot) -> ExpandError {
    ExpandError::LoopMismatch {
        first: first.pattern.to_string(),
        other: other.pattern.to_string(),
    }
}

fn matrix_axes(axes: &[(usize, &Slot)]) -> Result<Vec<Row>, ExpandError> {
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
        let mut row = Row::with_capacity(axes.len());
        for (slot, axis) in axes.iter().rev() {
            let len = axis.matches.len();
            row.push((*slot, n % len));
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
                        let chosen = row
                            .iter()
                            .find_map(|&(s, index)| (s == *slot).then_some(index))
                            .unwrap_or(0);
                        let found = &slots[*slot].matches[chosen];
                        match selector {
                            Selector::Value => Cow::Borrowed(found.value.as_str()),
                            Selector::Key => Cow::Owned(found.captures[0].join("/")),
                        }
                    }
                })
                .collect::<String>()
        })
        .collect();
    Cmd::from_argv(argv, label(slots, row))
}

/// The captures of the row's varying matches, one entry per axis, repeats dropped.
fn label(slots: &[Slot], row: &Row) -> Option<String> {
    // Rows may list axes in any order; the label follows template order.
    let mut ordered: Vec<(usize, usize)> = row.clone();
    ordered.sort_unstable();
    let mut parts: Vec<String> = Vec::with_capacity(row.len());
    for (slot, index) in ordered {
        let captures = &slots[slot].matches[index].captures;
        let part = captures
            .iter()
            .map(|capture| capture.join("/"))
            .collect::<Vec<_>>()
            .join("/");
        if !parts.contains(&part) {
            parts.push(part);
        }
    }
    let label = parts.join(",");
    (!label.is_empty()).then_some(label)
}
