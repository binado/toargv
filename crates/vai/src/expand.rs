//! Combines placeholder matches into commands.
//!
//! Lookup finds the matches of one pattern. This module decides which
//! patterns vary and how several varying ones line up.

use std::borrow::Cow;
use std::collections::HashMap;

use serde_json::Value;

use crate::command::Cmd;
use crate::error::{Error, ExpandError};
use crate::lookup::{Match, Matcher, Named};
use crate::source::SourceName;
use crate::template::{Part, Placeholder, Selector, Template, Values};

/// How two or more varying patterns are combined.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Strategy {
    /// Pair patterns that match the same keys or indices.
    Loop,
    /// Cross the match lists. The last pattern varies fastest.
    Matrix,
}

/// Expands `template` against the documents of `sources` into one command
/// per combination.
///
/// A placeholder with two or more values is a varying axis; one value is a
/// constant. Zero or one axis produce the commands directly. With two or more,
/// `strategy` selects [`Strategy::Loop`] or [`Strategy::Matrix`]. A strategy
/// passed with fewer axes does not change the result.
///
/// Each source's patterns are matched in one walk of its document. Under
/// [`Strategy::Loop`], the first varying document pattern sets the row order,
/// other document patterns pair with it by captured keys, and inline lists
/// pair by position.
///
/// # Errors
///
/// Returns a lookup error when a placeholder does not select scalars, and an
/// [`ExpandError`] when a placeholder names a source missing from `sources`,
/// the patterns are too large to match together, several varying
/// placeholders cannot be combined, or there are too many commands to hold in
/// memory.
///
/// # Examples
///
/// ```
/// use serde_json::json;
/// use vai::{SourceName, Template, expand};
///
/// let file: SourceName = "file".parse()?;
/// let value = json!({"target": {"zz": "wasm32", "aa": "x86_64"}});
/// let template = Template::parse(
///     ["cargo", "%{lit:{build,test}}", "--target", "%{target/*}"],
///     std::slice::from_ref(&file),
/// )?;
/// let commands = expand(&[(file, value)], &template, Some(vai::Strategy::Matrix))?;
///
/// assert_eq!(commands[0].argv(), ["cargo", "build", "--target", "wasm32"]);
/// assert_eq!(commands[3].argv(), ["cargo", "test", "--target", "x86_64"]);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn expand(
    sources: &[(SourceName, Value)],
    template: &Template,
    strategy: Option<Strategy>,
) -> Result<Vec<Cmd>, Error> {
    let placeholders = template.placeholders();
    let mut found: Vec<Vec<Match>> = vec![Vec::new(); placeholders.len()];
    for (slot, placeholder) in placeholders.iter().enumerate() {
        if let Values::List(items) = &placeholder.values {
            found[slot] = items
                .iter()
                .map(|item| Match {
                    captures: Vec::new(),
                    value: item.clone(),
                })
                .collect();
        }
    }
    for name in referenced(placeholders) {
        let (slots, named): (Vec<usize>, Vec<Named>) = placeholders
            .iter()
            .enumerate()
            .filter_map(|(slot, placeholder)| match &placeholder.values {
                Values::Pattern { source, pattern } if source == name => Some((
                    slot,
                    Named {
                        pattern,
                        written: placeholder.to_string(),
                    },
                )),
                _ => None,
            })
            .unzip();
        let value = sources
            .iter()
            .find_map(|(source, value)| (source == name).then_some(value))
            .ok_or_else(|| ExpandError::UnknownSource(name.to_string()))?;
        let written: Vec<String> = named.iter().map(|named| named.written.clone()).collect();
        let matcher = Matcher::new(name.as_str(), named)
            .map_err(|_| ExpandError::PatternsTooLarge { patterns: written })?;
        for (slot, matches) in slots.into_iter().zip(matcher.find_all(value)?) {
            found[slot] = matches;
        }
    }
    let slots: Vec<Slot> = placeholders
        .iter()
        .zip(found)
        .map(|(placeholder, matches)| Slot {
            placeholder,
            matches,
        })
        .collect();
    let rows = combine(&slots, strategy)?;
    Ok(rows
        .iter()
        .map(|row| render(template, &slots, row))
        .collect())
}

/// The sources the template's patterns select from, in template order.
fn referenced(placeholders: &[Placeholder]) -> Vec<&SourceName> {
    let mut names: Vec<&SourceName> = Vec::new();
    for placeholder in placeholders {
        if let Values::Pattern { source, .. } = &placeholder.values
            && !names.contains(&source)
        {
            names.push(source);
        }
    }
    names
}

/// All values of one placeholder. A single value is a constant.
struct Slot<'a> {
    placeholder: &'a Placeholder,
    matches: Vec<Match>,
}

impl Slot<'_> {
    fn is_list(&self) -> bool {
        matches!(self.placeholder.values, Values::List(_))
    }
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
        .map(|(_, axis)| axis.placeholder.to_string())
        .collect()
}

/// How one axis lines up with the lead axis under `loop`.
enum Pairing<'a> {
    /// By the captures of the lead's match.
    Captures(HashMap<&'a [Vec<String>], usize>),
    /// By the lead's row number.
    Position,
}

fn loop_axes(axes: &[(usize, &Slot)]) -> Result<Vec<Row>, ExpandError> {
    let lead = axes
        .iter()
        .position(|(_, axis)| !axis.is_list())
        .unwrap_or(0);
    let (lead_slot, first) = axes[lead];
    let mut others = Vec::with_capacity(axes.len() - 1);
    for (position, &(slot, axis)) in axes.iter().enumerate() {
        if position == lead {
            continue;
        }
        let pairing = if axis.is_list() {
            if axis.matches.len() != first.matches.len() {
                return Err(mismatch(first, axis));
            }
            Pairing::Position
        } else {
            let by_captures: HashMap<&[Vec<String>], usize> = axis
                .matches
                .iter()
                .enumerate()
                .map(|(index, found)| (found.captures.as_slice(), index))
                .collect();
            if by_captures.len() != first.matches.len() {
                return Err(mismatch(first, axis));
            }
            Pairing::Captures(by_captures)
        };
        others.push((slot, axis, pairing));
    }

    first
        .matches
        .iter()
        .enumerate()
        .map(|(index, found)| {
            let mut row = vec![(lead_slot, index)];
            for (slot, axis, pairing) in &others {
                let paired = match pairing {
                    Pairing::Position => index,
                    Pairing::Captures(by_captures) => *by_captures
                        .get(found.captures.as_slice())
                        .ok_or_else(|| mismatch(first, axis))?,
                };
                row.push((*slot, paired));
            }
            Ok(row)
        })
        .collect()
}

fn mismatch(first: &Slot, other: &Slot) -> ExpandError {
    ExpandError::LoopMismatch {
        first: first.placeholder.to_string(),
        other: other.placeholder.to_string(),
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

/// The captures of the row's varying matches, or the value of a list, one
/// entry per axis, repeats dropped.
fn label(slots: &[Slot], row: &Row) -> Option<String> {
    // Rows may list axes in any order; the label follows template order.
    let mut ordered: Vec<(usize, usize)> = row.clone();
    ordered.sort_unstable();
    let mut parts: Vec<String> = Vec::with_capacity(row.len());
    for (slot, index) in ordered {
        let found = &slots[slot].matches[index];
        let part = if slots[slot].is_list() {
            found.value.clone()
        } else {
            found
                .captures
                .iter()
                .map(|capture| capture.join("/"))
                .collect::<Vec<_>>()
                .join("/")
        };
        if !parts.contains(&part) {
            parts.push(part);
        }
    }
    let label = parts.join(",");
    (!label.is_empty()).then_some(label)
}
