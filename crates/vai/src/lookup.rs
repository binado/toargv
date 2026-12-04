//! Matches the placeholder patterns of one source against its value.
//!
//! This module does not decide how several matches combine.

use globset::{Candidate, GlobSet, GlobSetBuilder};
use serde_json::Value;

use crate::error::{Found, Location, LookupError, LookupErrorKind};
use crate::pattern::Pattern;

/// One scalar a pattern selected, with the keys and indices that selected it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Match {
    /// The path segments matched by each capturing segment of the pattern.
    pub(crate) captures: Vec<Vec<String>>,
    pub(crate) value: String,
}

/// One pattern to match, with the text that names it in errors.
pub(crate) struct Named<'a> {
    pub(crate) pattern: &'a Pattern,
    pub(crate) written: String,
}

/// The patterns of one source compiled into one [`GlobSet`], so each path is
/// tested against all of them in one pass.
pub(crate) struct Matcher<'a> {
    source: &'a str,
    patterns: Vec<Named<'a>>,
    set: GlobSet,
}

impl<'a> Matcher<'a> {
    /// Fails when the combined regex exceeds globset's size limit, which only
    /// patterns hundreds of kilobytes long reach.
    pub(crate) fn new(source: &'a str, patterns: Vec<Named<'a>>) -> Result<Self, globset::Error> {
        let mut builder = GlobSetBuilder::new();
        for named in &patterns {
            builder.add(named.pattern.glob().clone());
        }
        Ok(Self {
            source,
            set: builder.build()?,
            patterns,
        })
    }

    /// For each pattern, every scalar it selects in `root`, in file order. Each
    /// list is non-empty.
    ///
    /// Every node below the root is a candidate path: its keys and decimal array
    /// indices joined by `/`. A node that matches must be a scalar, and no key
    /// on its path may contain a path separator.
    pub(crate) fn find_all(&self, root: &Value) -> Result<Vec<Vec<Match>>, LookupError> {
        let mut walk = Walk {
            matcher: self,
            hits: Vec::new(),
            path: Vec::new(),
            matches: vec![Vec::new(); self.patterns.len()],
        };
        walk.children(root)?;
        let Walk { matches, .. } = walk;
        if let Some(empty) = matches.iter().position(Vec::is_empty) {
            return Err(self.error(empty, Vec::new(), LookupErrorKind::NoMatch));
        }
        Ok(matches)
    }
}

struct Walk<'a> {
    matcher: &'a Matcher<'a>,
    hits: Vec<usize>,
    path: Vec<String>,
    matches: Vec<Vec<Match>>,
}

impl Walk<'_> {
    fn children(&mut self, node: &Value) -> Result<(), LookupError> {
        match node {
            Value::Object(map) => {
                for (key, child) in map {
                    self.visit(key.clone(), child)?;
                }
            }
            Value::Array(items) => {
                for (index, child) in items.iter().enumerate() {
                    self.visit(index.to_string(), child)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn visit(&mut self, step: String, node: &Value) -> Result<(), LookupError> {
        self.path.push(step);
        let result = self.test(node).and_then(|()| self.children(node));
        self.path.pop();
        result
    }

    fn test(&mut self, node: &Value) -> Result<(), LookupError> {
        let joined = self.path.join("/");
        self.matcher
            .set
            .matches_candidate_into(&Candidate::from_bytes(&joined), &mut self.hits);
        for &slot in &self.hits {
            let pattern = self.matcher.patterns[slot].pattern;
            let fail = |kind| Err(self.matcher.error(slot, self.path.clone(), kind));
            if self
                .path
                .iter()
                .any(|key| key.chars().any(std::path::is_separator))
            {
                return fail(LookupErrorKind::SeparatorInKey);
            }
            let value = match node {
                Value::String(text) => text.clone(),
                Value::Number(number) => number.to_string(),
                Value::Bool(boolean) => boolean.to_string(),
                Value::Null => return fail(LookupErrorKind::NotScalar(Found::Null)),
                Value::Array(items) => {
                    return fail(LookupErrorKind::NotScalar(Found::Array {
                        len: items.len(),
                    }));
                }
                Value::Object(map) => {
                    return fail(LookupErrorKind::NotScalar(Found::Object {
                        len: map.len(),
                        first_key: map.keys().next().cloned(),
                    }));
                }
            };
            self.matches[slot].push(Match {
                captures: pattern.captures(&self.path),
                value,
            });
        }
        Ok(())
    }
}

impl Matcher<'_> {
    fn error(&self, slot: usize, path: Vec<String>, kind: LookupErrorKind) -> LookupError {
        LookupError {
            source_name: self.source.to_owned(),
            pattern: self.patterns[slot].written.clone(),
            location: Location(path),
            kind,
        }
    }
}
