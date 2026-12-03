//! Matches placeholder patterns against one value.
//!
//! This module does not decide how several matches combine.

use globset::{Candidate, GlobMatcher, GlobSet, GlobSetBuilder};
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
    find_with(root, patterns, Matchers::new(patterns))
}

fn find_with(
    root: &Value,
    patterns: &[Pattern],
    matchers: Matchers,
) -> Result<Vec<Vec<Match>>, LookupError> {
    let mut walk = Walk {
        patterns,
        matchers,
        hits: Vec::new(),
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

/// Tests a path against every pattern at once.
#[derive(Debug)]
enum Matchers {
    /// One regex pass for all patterns.
    Set(GlobSet),
    /// One matcher per pattern, for when the combined regex exceeds globset's
    /// size limit although each glob compiled on its own.
    Each(Vec<GlobMatcher>),
}

impl Matchers {
    fn new(patterns: &[Pattern]) -> Self {
        Self::set(patterns).unwrap_or_else(|_| Self::each(patterns))
    }

    fn set(patterns: &[Pattern]) -> Result<Self, globset::Error> {
        let mut builder = GlobSetBuilder::new();
        for pattern in patterns {
            builder.add(pattern.glob().clone());
        }
        builder.build().map(Self::Set)
    }

    fn each(patterns: &[Pattern]) -> Self {
        Self::Each(
            patterns
                .iter()
                .map(|pattern| pattern.glob().compile_matcher())
                .collect(),
        )
    }

    /// Replaces `hits` with the indices of the matching patterns, ascending.
    fn matches_into(&self, candidate: &Candidate<'_>, hits: &mut Vec<usize>) {
        match self {
            Self::Set(set) => set.matches_candidate_into(candidate, hits),
            Self::Each(matchers) => {
                hits.clear();
                hits.extend(
                    matchers
                        .iter()
                        .enumerate()
                        .filter(|(_, matcher)| matcher.is_match_candidate(candidate))
                        .map(|(slot, _)| slot),
                );
            }
        }
    }
}

struct Walk<'a> {
    patterns: &'a [Pattern],
    matchers: Matchers,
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
        self.matchers
            .matches_into(&Candidate::from_bytes(&joined), &mut self.hits);
        for &slot in &self.hits {
            let pattern = &self.patterns[slot];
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn patterns(sources: &[&str]) -> Vec<Pattern> {
        sources
            .iter()
            .map(|source| Pattern::parse(source).unwrap())
            .collect()
    }

    #[test]
    fn an_ordinary_template_uses_one_set() {
        let patterns = patterns(&["a/*", "**/b", "{x,y}/[0-9]"]);
        assert!(matches!(Matchers::new(&patterns), Matchers::Set(_)));
    }

    #[test]
    fn the_set_and_each_matcher_find_the_same_matches_and_errors() {
        let document = json!({
            "zz": {"t": "z", "p": "zp", "n": {"t": "nested"}},
            "aa": {"t": "a", "p": "ap"},
            "items": ["i0", "i1", {"t": "it"}],
            "python3.11": {"t": "py"},
            "x": {"1": "x1", "q": "xq"},
            "nul": null,
            "files": {"src/main.rs": "s"}
        });
        let cases: &[&[&str]] = &[
            &["zz/t"],
            &["*/t", "*/p"],
            &["**/t", "*/p"],
            &["zz/**/t", "items/*"],
            &["items/[01]", "x/?", "{zz,aa}/t"],
            &["python3.11/t", "x/[!q]"],
            &["missing", "*/t"],
            &["nul"],
            &["files/*", "files/*/*"],
            &["*/t", "files/**/*"],
        ];
        for sources in cases {
            let patterns = patterns(sources);
            let set = Matchers::set(&patterns).unwrap();
            assert_eq!(
                find_with(&document, &patterns, set),
                find_with(&document, &patterns, Matchers::each(&patterns)),
                "{sources:?}"
            );
        }
    }
}
