//! Combines placeholder matches into expansions.
//!
//! Lookup finds the matches of one pattern. This module decides which
//! patterns vary and how several varying ones line up.

use std::borrow::Cow;
use std::collections::HashMap;

use serde_json::Value;

use crate::error::{Error, ExpandError};
use crate::expansion::Expansion;
use crate::lookup::{Match, Matcher, Named};
use crate::template::{Part, Placeholder, Selector, Template, Values};

/// How two or more varying patterns are combined.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Strategy {
    /// Pair patterns that match the same keys or indices.
    Loop,
    /// Cross the match lists. The last pattern varies fastest.
    Matrix,
}

/// Expands a [`Template`] into one [`Expansion`] per combination.
///
/// A placeholder with two or more values is a varying axis; one value is a
/// constant. Zero or one axis produce the expansions directly. With two or more,
/// the [strategy](Expander::strategy) selects [`Strategy::Loop`] or
/// [`Strategy::Matrix`]. A strategy set with fewer axes does not change the
/// result. Under [`Strategy::Loop`], the first varying `file:` pattern sets the
/// row order, other patterns pair with it by captured keys, and inline lists
/// pair by position.
///
/// # Examples
///
/// ```
/// use serde_json::json;
/// use vai_template::{Expander, Strategy, Template};
///
/// let value = json!({"target": {"zz": "wasm32", "aa": "x86_64"}});
/// let template = Template::parse(["cargo", "%{build,test}", "--target", "%{file:target/*}"])?;
/// let expansions = Expander::new(&template)
///     .source(&value)
///     .strategy(Strategy::Matrix)
///     .expand()?;
///
/// assert_eq!(expansions[0].words(), ["cargo", "build", "--target", "wasm32"]);
/// assert_eq!(expansions[3].words(), ["cargo", "test", "--target", "x86_64"]);
/// # Ok::<(), vai_template::Error>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Expander<'a> {
    template: &'a Template,
    source: Option<&'a Value>,
    strategy: Option<Strategy>,
}

impl<'a> Expander<'a> {
    /// Starts an expansion of `template` with no source and no strategy.
    #[must_use]
    pub fn new(template: &'a Template) -> Self {
        Self {
            template,
            source: None,
            strategy: None,
        }
    }

    /// Sets the document that `file:` placeholders select from.
    #[must_use]
    pub fn source(mut self, source: impl Into<Option<&'a Value>>) -> Self {
        self.source = source.into();
        self
    }

    /// Sets how two or more varying placeholders combine.
    #[must_use]
    pub fn strategy(mut self, strategy: impl Into<Option<Strategy>>) -> Self {
        self.strategy = strategy.into();
        self
    }

    /// Expands the template.
    ///
    /// # Errors
    ///
    /// Returns a lookup error when a placeholder matches nothing or matches
    /// something that is not a scalar or has a separator in a key, and an
    /// [`ExpandError`] when a `file:` placeholder has no source, the patterns
    /// are too large to match together, several varying placeholders cannot be
    /// combined, or there are too many expansions to hold in memory.
    pub fn expand(self) -> Result<Vec<Expansion>, Error> {
        expand(self.source, self.template, self.strategy)
    }
}

fn expand(
    value: Option<&Value>,
    template: &Template,
    strategy: Option<Strategy>,
) -> Result<Vec<Expansion>, Error> {
    let placeholders = template.placeholders();
    let mut found: Vec<Vec<Match>> = vec![Vec::new(); placeholders.len()];
    let mut slots = Vec::new();
    let mut named = Vec::new();
    for (slot, placeholder) in placeholders.iter().enumerate() {
        match &placeholder.values {
            Values::List(items) => {
                found[slot] = items
                    .iter()
                    .map(|item| Match {
                        captures: Vec::new(),
                        value: item.clone(),
                    })
                    .collect();
            }
            Values::Pattern(pattern) => {
                slots.push(slot);
                named.push(Named {
                    pattern,
                    written: placeholder.to_string(),
                });
            }
        }
    }
    if let Some(first) = named.first() {
        let Some(value) = value else {
            return Err(ExpandError::MissingSource {
                pattern: first.written.clone(),
            }
            .into());
        };
        let written: Vec<String> = named.iter().map(|named| named.written.clone()).collect();
        let matcher =
            Matcher::new(named).map_err(|_| ExpandError::PatternsTooLarge { patterns: written })?;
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

/// For each expansion, the match chosen in every varying slot as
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

fn render(template: &Template, slots: &[Slot], row: &Row) -> Expansion {
    let words = template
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
    Expansion::new(words, varying(slots, row))
}

/// The captures of the row's varying matches, or the value of a list, one
/// entry per axis in template order.
fn varying(slots: &[Slot], row: &Row) -> Vec<Vec<String>> {
    // Rows may list axes in any order; the entries follow template order.
    let mut ordered: Vec<(usize, usize)> = row.clone();
    ordered.sort_unstable();
    ordered
        .into_iter()
        .map(|(slot, index)| {
            let found = &slots[slot].matches[index];
            if slots[slot].is_list() {
                vec![found.value.clone()]
            } else {
                found
                    .captures
                    .iter()
                    .map(|capture| capture.join("/"))
                    .collect()
            }
        })
        .collect()
}
