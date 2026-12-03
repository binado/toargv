//! The glob language inside a placeholder.
//!
//! A pattern is a `/`-separated path of globs, parsed and matched by
//! [`globset`]. This module only adds what globset does not know: which
//! segments capture, and the rules that keep captures positional.

use std::fmt;
use std::hash::{Hash, Hasher};

use globset::{Glob, GlobBuilder};
use thiserror::Error;

/// A parsed pattern: `/`-separated segments that match keys of a document.
///
/// Inside a segment, `*` matches any run of characters, `?` one character,
/// `[abc]`, `[a-z]` and `[!abc]` one character from, or outside, a set, and
/// `{x,y}` any of several alternatives. `\c` matches `c` literally. No piece
/// ever matches `/`.
///
/// A segment that is exactly `**` spans zero or more levels of the document. A
/// pattern holds at most one, and it is never the last segment.
///
/// Two patterns are equal when they compile to the same matcher, whatever their
/// source text: `a` and `\a` are the same pattern. The source is kept only for
/// display.
#[derive(Clone, Debug)]
pub struct Pattern {
    source: String,
    glob: Glob,
    segments: Vec<Segment>,
}

impl PartialEq for Pattern {
    fn eq(&self, other: &Self) -> bool {
        self.glob.regex() == other.glob.regex()
    }
}

impl Eq for Pattern {}

impl Hash for Pattern {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.glob.regex().hash(state);
    }
}

/// What one `/`-separated segment does.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Segment {
    /// Text with no wildcard, which names one key.
    Literal,
    /// A glob within one level, which captures the key it matched.
    Wildcard,
    /// Exactly `**`, which captures the levels it spanned.
    GlobStar,
}

/// A pattern could not be parsed.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
#[non_exhaustive]
#[error("invalid pattern at byte {offset}: {kind}")]
pub struct PatternError {
    /// Byte offset of the invalid segment in the pattern.
    pub offset: usize,
    /// What is wrong with the pattern.
    pub kind: PatternErrorKind,
}

/// Why a pattern could not be parsed.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
#[non_exhaustive]
pub enum PatternErrorKind {
    /// The pattern has no segments.
    #[error("expected a path")]
    EmptyPattern,
    /// Two slashes in a row, or a slash at either end.
    #[error("empty path segment")]
    EmptySegment,
    /// A second `**` segment.
    #[error("a pattern can hold only one `**`")]
    ManyGlobStars,
    /// A `**` segment with nothing after it.
    #[error("`**` must be followed by another segment")]
    TrailingGlobStar,
    /// The segment is not a valid glob. A `/` inside `[...]` or `{...}` always
    /// separates segments, so it leaves an unclosed piece here.
    #[error("{0}")]
    Glob(String),
}

impl Pattern {
    /// Parses a standalone pattern. Placeholder selectors are parsed by
    /// [`crate::Template::parse`].
    ///
    /// # Errors
    ///
    /// Returns a [`PatternError`] whose offset locates the invalid segment.
    pub fn parse(source: &str) -> Result<Self, PatternError> {
        if source.is_empty() {
            return Err(PatternError {
                offset: 0,
                kind: PatternErrorKind::EmptyPattern,
            });
        }
        let mut segments = Vec::new();
        let mut offset = 0;
        for text in source.split('/') {
            let error = |kind| PatternError { offset, kind };
            if text.is_empty() {
                return Err(error(PatternErrorKind::EmptySegment));
            }
            compile(text).map_err(error)?;
            let segment = classify(text);
            if segment == Segment::GlobStar && segments.contains(&Segment::GlobStar) {
                return Err(error(PatternErrorKind::ManyGlobStars));
            }
            segments.push(segment);
            offset += text.len() + 1;
        }
        if segments.last() == Some(&Segment::GlobStar) {
            return Err(PatternError {
                offset: source.len() - 2,
                kind: PatternErrorKind::TrailingGlobStar,
            });
        }
        let glob = compile(source).map_err(|kind| PatternError { offset: 0, kind })?;
        Ok(Self {
            source: source.to_owned(),
            glob,
            segments,
        })
    }

    pub(crate) fn glob(&self) -> &Glob {
        &self.glob
    }

    /// The segments that capture what they matched, in order. A match carries
    /// one capture for each.
    pub(crate) fn wildcards(&self) -> impl Iterator<Item = Segment> {
        self.segments
            .iter()
            .copied()
            .filter(|segment| *segment != Segment::Literal)
    }

    /// The path segments each capturing segment matched in `path`, a path this
    /// pattern matches: one for a wildcard, and the levels it spanned for `**`.
    pub(crate) fn captures(&self, path: &[String]) -> Vec<Vec<String>> {
        let spanned = (path.len() + 1).saturating_sub(self.segments.len());
        let mut captures = Vec::new();
        let mut level = 0;
        for segment in &self.segments {
            let width = match segment {
                Segment::GlobStar => spanned,
                Segment::Literal | Segment::Wildcard => 1,
            };
            if *segment != Segment::Literal {
                captures.push(path[level..level + width].to_vec());
            }
            level += width;
        }
        captures
    }
}

impl fmt::Display for Pattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.source)
    }
}

fn compile(source: &str) -> Result<Glob, PatternErrorKind> {
    GlobBuilder::new(source)
        .literal_separator(true)
        .backslash_escape(true)
        .build()
        .map_err(|error| PatternErrorKind::Glob(error.kind().to_string()))
}

fn classify(text: &str) -> Segment {
    if text == "**" {
        return Segment::GlobStar;
    }
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '*' | '?' | '[' | '{' => return Segment::Wildcard,
            _ => {}
        }
    }
    Segment::Literal
}
