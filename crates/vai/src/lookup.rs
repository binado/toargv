//! Matches one placeholder pattern against one value.
//!
//! This module does not decide how several matches combine.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::error::{Location, LookupError, LookupErrorKind, Step};
use crate::pattern::{Pattern, Segment};

/// One scalar a pattern selected, with the keys and indices that selected it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Match {
    pub(crate) captures: Vec<Capture>,
    pub(crate) value: String,
}

/// What one wildcard segment matched.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub(crate) enum Capture {
    Key(String),
    Index(usize),
    /// The segments a `**` spanned.
    Span(Vec<Capture>),
}

impl Capture {
    /// The text a key placeholder renders: the key, the decimal index, or the
    /// spanned segments joined by `.`.
    pub(crate) fn label(&self) -> Cow<'_, str> {
        match self {
            Capture::Key(key) => Cow::Borrowed(key),
            Capture::Index(index) => Cow::Owned(index.to_string()),
            Capture::Span(spanned) => Cow::Owned(
                spanned
                    .iter()
                    .map(|capture| capture.label())
                    .collect::<Vec<_>>()
                    .join("."),
            ),
        }
    }
}

/// Every scalar `pattern` selects in `root`, in file order. Never empty.
///
/// Before the first `**`, a missing key, a wrong container, or an empty
/// collection is an error. After it, those are ordinary non-matches. A match
/// must end on a scalar.
pub(crate) fn find(root: &Value, pattern: &Pattern) -> Result<Vec<Match>, LookupError> {
    let mut walk = Walk {
        pattern,
        location: Vec::new(),
        captures: Vec::new(),
        matches: Vec::new(),
        seen: HashSet::new(),
        nodes: Vec::new(),
        deepest: None,
    };
    walk.step(root, pattern.segments(), true)?;
    if walk.matches.is_empty() {
        let location = walk.deepest.take().unwrap_or_default();
        return Err(walk.error_at(location, LookupErrorKind::NoMatch));
    }
    if pattern.segments().iter().any(Segment::is_glob_star) {
        return Ok(in_document_order(root, walk.matches, &walk.nodes));
    }
    Ok(walk.matches)
}

/// A `**` tries the rest of the pattern at a node before its descendants, which
/// can emit a shallow match ahead of a nested one that precedes it in the file.
/// Sorting by pre-order position restores file order.
fn in_document_order(root: &Value, matches: Vec<Match>, nodes: &[*const Value]) -> Vec<Match> {
    fn number(node: &Value, ranks: &mut HashMap<*const Value, usize>) {
        ranks.insert(std::ptr::from_ref(node), ranks.len());
        match node {
            Value::Object(map) => map.values().for_each(|child| number(child, ranks)),
            Value::Array(items) => items.iter().for_each(|child| number(child, ranks)),
            _ => {}
        }
    }
    let mut ranks = HashMap::new();
    number(root, &mut ranks);
    let mut ranked: Vec<(usize, Match)> =
        nodes.iter().map(|node| ranks[node]).zip(matches).collect();
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked.into_iter().map(|(_, found)| found).collect()
}

struct Walk<'a> {
    pattern: &'a Pattern,
    location: Vec<Step>,
    captures: Vec<Capture>,
    matches: Vec<Match>,
    /// Terminal nodes already emitted, so overlapping `**` cannot repeat one.
    seen: HashSet<*const Value>,
    /// The node of each entry in `matches`.
    nodes: Vec<*const Value>,
    /// The deepest place a lenient mismatch happened, for `NoMatch`.
    deepest: Option<Vec<Step>>,
}

impl Walk<'_> {
    fn step(
        &mut self,
        node: &Value,
        segments: &[Segment],
        strict: bool,
    ) -> Result<(), LookupError> {
        let Some((segment, rest)) = segments.split_first() else {
            return self.emit(node);
        };
        if segment.is_glob_star() {
            return self.glob_star(node, rest, &mut Vec::new());
        }
        match node {
            Value::Object(map) => match segment.literal() {
                Some(key) => {
                    self.location.push(Step::Key(key.to_owned()));
                    let result = match map.get(key) {
                        Some(child) => self.step(child, rest, strict),
                        None => self.mismatch(LookupErrorKind::MissingKey, strict),
                    };
                    self.location.pop();
                    result
                }
                None if map.is_empty() => self.mismatch(LookupErrorKind::EmptyCollection, strict),
                None => {
                    let mut matched = false;
                    for (key, child) in map {
                        if segment.is_match(key) {
                            matched = true;
                            self.descend(
                                Step::Key(key.clone()),
                                Capture::Key(key.clone()),
                                child,
                                rest,
                                strict,
                            )?;
                        }
                    }
                    if !matched {
                        self.note();
                    }
                    Ok(())
                }
            },
            Value::Array(items) if segment.is_star() => {
                if items.is_empty() {
                    return self.mismatch(LookupErrorKind::EmptyCollection, strict);
                }
                for (index, child) in items.iter().enumerate() {
                    self.descend(
                        Step::Index(index),
                        Capture::Index(index),
                        child,
                        rest,
                        strict,
                    )?;
                }
                Ok(())
            }
            Value::Array(_) => self.mismatch(LookupErrorKind::ExpectedObject, strict),
            _ if segment.is_star() => self.mismatch(LookupErrorKind::ExpectedObjectOrArray, strict),
            _ => self.mismatch(LookupErrorKind::ExpectedObject, strict),
        }
    }

    fn descend(
        &mut self,
        step: Step,
        capture: Capture,
        child: &Value,
        rest: &[Segment],
        strict: bool,
    ) -> Result<(), LookupError> {
        self.location.push(step);
        self.captures.push(capture);
        let result = self.step(child, rest, strict);
        self.captures.pop();
        self.location.pop();
        result
    }

    /// Tries `rest` at `node` and at every descendant. `span` holds the
    /// segments crossed so far. Everything after a `**` is lenient.
    fn glob_star(
        &mut self,
        node: &Value,
        rest: &[Segment],
        span: &mut Vec<Capture>,
    ) -> Result<(), LookupError> {
        self.captures.push(Capture::Span(span.clone()));
        let result = self.step(node, rest, false);
        self.captures.pop();
        result?;

        let children: Vec<(Step, Capture, &Value)> = match node {
            Value::Object(map) => map
                .iter()
                .map(|(key, child)| (Step::Key(key.clone()), Capture::Key(key.clone()), child))
                .collect(),
            Value::Array(items) => items
                .iter()
                .enumerate()
                .map(|(index, child)| (Step::Index(index), Capture::Index(index), child))
                .collect(),
            _ => Vec::new(),
        };
        for (step, capture, child) in children {
            self.location.push(step);
            span.push(capture);
            let result = self.glob_star(child, rest, span);
            span.pop();
            self.location.pop();
            result?;
        }
        Ok(())
    }

    fn emit(&mut self, node: &Value) -> Result<(), LookupError> {
        let value = match node {
            Value::String(text) => text.clone(),
            Value::Number(number) => number.to_string(),
            Value::Bool(boolean) => boolean.to_string(),
            Value::Null | Value::Array(_) | Value::Object(_) => {
                return Err(self.error_at(self.location.clone(), LookupErrorKind::NotScalar));
            }
        };
        if self.seen.insert(std::ptr::from_ref(node)) {
            self.nodes.push(std::ptr::from_ref(node));
            self.matches.push(Match {
                captures: self.captures.clone(),
                value,
            });
        }
        Ok(())
    }

    /// A strict mismatch is an error. A lenient one only records how far the
    /// walk got.
    fn mismatch(&mut self, kind: LookupErrorKind, strict: bool) -> Result<(), LookupError> {
        if strict {
            Err(self.error_at(self.location.clone(), kind))
        } else {
            self.note();
            Ok(())
        }
    }

    fn note(&mut self) {
        let deeper = self
            .deepest
            .as_ref()
            .is_none_or(|deepest| self.location.len() > deepest.len());
        if deeper {
            self.deepest = Some(self.location.clone());
        }
    }

    fn error_at(&self, location: Vec<Step>, kind: LookupErrorKind) -> LookupError {
        LookupError {
            pattern: self.pattern.to_string(),
            location: Location(location),
            kind,
        }
    }
}
