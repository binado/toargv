//! Matches placeholder patterns against one value.
//!
//! This module does not decide how several matches combine.

use globset::{Candidate, GlobMatcher};
use serde_json::Value;

use crate::error::{Location, LookupError, LookupErrorKind};
use crate::pattern::Pattern;

/// One scalar a pattern selected, with the keys and indices that selected it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Match {
    /// The path segments matched by each capturing segment of the pattern.
    pub(crate) captures: Vec<Vec<String>>,
    pub(crate) value: String,
}

/// For each pattern, every scalar it selects in `root`, in file order. Each
/// list is non-empty.
///
/// Every node below the root is a candidate path: its keys and decimal array
/// indices joined by `/`. A node that matches must be a scalar, and no key on
/// its path may contain a path separator.
pub(crate) fn find_all(root: &Value, patterns: &[Pattern]) -> Result<Vec<Vec<Match>>, LookupError> {
    let mut walk = Walk {
        patterns,
        matchers: patterns
            .iter()
            .map(|pattern| pattern.glob().compile_matcher())
            .collect(),
        path: Vec::new(),
        matches: vec![Vec::new(); patterns.len()],
    };
    walk.children(root)?;
    let Walk { matches, .. } = walk;
    if let Some(empty) = matches.iter().position(Vec::is_empty) {
        return Err(error(
            &patterns[empty],
            Vec::new(),
            LookupErrorKind::NoMatch,
        ));
    }
    Ok(matches)
}

struct Walk<'a> {
    patterns: &'a [Pattern],
    /// One matcher per pattern, so each path is tested once per pattern. If
    /// lookup is ever too slow, try a `globset::GlobSet`, which tests every
    /// pattern in one pass. Its build can fail on globset's size limit even
    /// when each glob compiled, so it needs a fallback to these matchers.
    matchers: Vec<GlobMatcher>,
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
        let candidate = Candidate::from_bytes(&joined);
        for (slot, pattern) in self.patterns.iter().enumerate() {
            if !self.matchers[slot].is_match_candidate(&candidate) {
                continue;
            }
            let fail = |kind| Err(error(pattern, self.path.clone(), kind));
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
                Value::Null | Value::Array(_) | Value::Object(_) => {
                    return fail(LookupErrorKind::NotScalar);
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

fn error(pattern: &Pattern, path: Vec<String>, kind: LookupErrorKind) -> LookupError {
    LookupError {
        pattern: pattern.to_string(),
        location: Location(path),
        kind,
    }
}
