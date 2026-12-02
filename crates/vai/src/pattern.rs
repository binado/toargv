//! The glob language inside a placeholder.
//!
//! A pattern is a dotted path whose segments are globs over object keys. It
//! never looks at a document; the lookup layer matches it against one.

use std::fmt;
use std::hash::{Hash, Hasher};

use thiserror::Error;

/// A parsed pattern: dotted segments that match keys of a document.
///
/// Segments are separated by `.`. Inside a segment:
///
/// - `*` matches any run of characters, including none;
/// - `?` matches one character;
/// - `[abc]`, `[a-z]` and `[!abc]` match one character from, or outside, a set;
/// - `{x,y}` matches any of several alternatives, which may nest;
/// - `\c` matches the character `c` literally.
///
/// A segment that is exactly `**` spans zero or more levels of the document. It
/// must be followed by another segment.
///
/// Two patterns are equal when they parse to the same segments, whatever their
/// source text: `a` and `\a` are the same pattern. The source is kept only for
/// display.
#[derive(Clone, Debug)]
pub struct Pattern {
    source: String,
    segments: Vec<Segment>,
}

impl PartialEq for Pattern {
    fn eq(&self, other: &Self) -> bool {
        self.segments == other.segments
    }
}

impl Eq for Pattern {}

impl Hash for Pattern {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.segments.hash(state);
    }
}

/// One dot-separated segment. Each segment has exactly one variant, chosen by
/// [`Segment::from_pieces`].
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub(crate) enum Segment {
    /// Text with no wildcard, which names one key. An escaped `\*` is a literal.
    Literal(String),
    /// Exactly `*`, the only glob that applies to arrays.
    Star,
    /// Exactly `**`, which spans zero or more levels.
    GlobStar,
    /// Any other glob.
    Glob(Vec<Piece>),
}

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub(crate) enum Piece {
    Lit(String),
    Any,
    One,
    Class(Class),
    Alt(Vec<Vec<Piece>>),
}

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub(crate) struct Class {
    negated: bool,
    ranges: Vec<(char, char)>,
}

/// A pattern could not be parsed.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
#[non_exhaustive]
#[error("invalid pattern at byte {offset}: {kind}")]
pub struct PatternError {
    /// Byte offset of the invalid span in the pattern.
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
    /// Two dots in a row, or a dot at either end.
    #[error("empty path segment")]
    EmptySegment,
    /// A `.` inside `{...}`, where alternatives stay within one segment.
    #[error("`.` cannot appear inside `{{...}}`; escape it as `\\.`")]
    DotInAlternation,
    /// A `{` with no matching `}`.
    #[error("unclosed `{{`")]
    UnclosedAlternation,
    /// A `}` with no matching `{`.
    #[error("unmatched `}}`")]
    UnmatchedBrace,
    /// A `[` with no matching `]`.
    #[error("unclosed `[`")]
    UnclosedClass,
    /// A class with no characters, such as `[]` or `[!]`.
    #[error("a character class cannot be empty")]
    EmptyClass,
    /// A range whose end is before its start.
    #[error("a character range must not run backwards")]
    ReversedRange,
    /// A backslash at the end of the pattern.
    #[error("`\\` must be followed by a character")]
    DanglingEscape,
    /// A `**` segment with nothing after it.
    #[error("`**` must be followed by another segment")]
    TrailingGlobStar,
    /// Two `**` segments in a row.
    #[error("`**` cannot be followed directly by `**`")]
    AdjacentGlobStar,
}

impl Pattern {
    /// Parses a standalone pattern. Placeholder selectors are parsed by
    /// [`crate::Template::parse`].
    ///
    /// # Errors
    ///
    /// Returns a [`PatternError`] whose offset locates the invalid span.
    pub fn parse(source: &str) -> Result<Self, PatternError> {
        if source.is_empty() {
            return Err(PatternError {
                offset: 0,
                kind: PatternErrorKind::EmptyPattern,
            });
        }
        let mut parser = Parser {
            source,
            position: 0,
        };
        let segments = parser.segments()?;
        Ok(Self {
            source: source.to_owned(),
            segments,
        })
    }

    pub(crate) fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// The segments that capture what they matched, in order. A match carries
    /// one capture for each.
    pub(crate) fn wildcards(&self) -> impl Iterator<Item = &Segment> {
        self.segments
            .iter()
            .filter(|segment| segment.literal().is_none())
    }
}

impl fmt::Display for Pattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.source)
    }
}

impl Segment {
    /// The one place that picks a segment's variant from its parsed pieces.
    fn from_pieces(mut pieces: Vec<Piece>) -> Self {
        match pieces.as_slice() {
            [Piece::Lit(_)] => match pieces.pop() {
                Some(Piece::Lit(text)) => Segment::Literal(text),
                Some(other) => Segment::Glob(vec![other]),
                None => Segment::Glob(pieces),
            },
            [Piece::Any] => Segment::Star,
            [Piece::Any, Piece::Any] => Segment::GlobStar,
            _ => Segment::Glob(pieces),
        }
    }

    /// The text of a segment with no wildcard, which names one key.
    pub(crate) fn literal(&self) -> Option<&str> {
        match self {
            Segment::Literal(text) => Some(text),
            Segment::Star | Segment::GlobStar | Segment::Glob(_) => None,
        }
    }

    /// Whether this segment is exactly `*`, the only glob that applies to arrays.
    pub(crate) fn is_star(&self) -> bool {
        matches!(self, Segment::Star)
    }

    pub(crate) fn is_glob_star(&self) -> bool {
        matches!(self, Segment::GlobStar)
    }

    /// Whether `key` matches this segment. `**` matches no single key.
    pub(crate) fn is_match(&self, key: &str) -> bool {
        match self {
            Segment::Literal(text) => text == key,
            Segment::Star => true,
            Segment::Glob(pieces) => match_pieces(pieces, key, &|rest| rest.is_empty()),
            Segment::GlobStar => false,
        }
    }
}

impl Class {
    fn contains(&self, c: char) -> bool {
        self.ranges.iter().any(|&(low, high)| low <= c && c <= high) != self.negated
    }
}

/// Matches `pieces` against a prefix of `text`, then asks `rest` about the
/// remainder. Passing the continuation lets alternation backtrack.
fn match_pieces(pieces: &[Piece], text: &str, rest: &dyn Fn(&str) -> bool) -> bool {
    let Some((first, tail)) = pieces.split_first() else {
        return rest(text);
    };
    match first {
        Piece::Lit(literal) => text
            .strip_prefix(literal.as_str())
            .is_some_and(|remaining| match_pieces(tail, remaining, rest)),
        Piece::One => {
            let mut chars = text.chars();
            chars.next().is_some() && match_pieces(tail, chars.as_str(), rest)
        }
        Piece::Class(class) => {
            let mut chars = text.chars();
            chars.next().is_some_and(|c| class.contains(c))
                && match_pieces(tail, chars.as_str(), rest)
        }
        Piece::Any => text
            .char_indices()
            .map(|(index, _)| index)
            .chain(std::iter::once(text.len()))
            .any(|index| match_pieces(tail, &text[index..], rest)),
        Piece::Alt(branches) => branches.iter().any(|branch| {
            match_pieces(branch, text, &|remaining| {
                match_pieces(tail, remaining, rest)
            })
        }),
    }
}

struct Parser<'a> {
    source: &'a str,
    position: usize,
}

/// Where a run of pieces ends.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Context {
    Segment,
    Alternative,
}

impl Parser<'_> {
    fn error(&self, offset: usize, kind: PatternErrorKind) -> PatternError {
        PatternError { offset, kind }
    }

    fn peek(&self) -> Option<char> {
        self.source[self.position..].chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.position += c.len_utf8();
        Some(c)
    }

    fn segments(&mut self) -> Result<Vec<Segment>, PatternError> {
        let mut segments: Vec<Segment> = Vec::new();
        loop {
            let start = self.position;
            let pieces = self.pieces(Context::Segment)?;
            if pieces.is_empty() {
                return Err(self.error(start, PatternErrorKind::EmptySegment));
            }
            let segment = Segment::from_pieces(pieces);
            if segment.is_glob_star() && matches!(segments.last(), Some(Segment::GlobStar)) {
                return Err(self.error(start, PatternErrorKind::AdjacentGlobStar));
            }
            segments.push(segment);
            if self.peek() == Some('.') {
                self.position += 1;
            } else {
                break;
            }
        }
        if matches!(segments.last(), Some(Segment::GlobStar)) {
            let offset = self.source.len() - 2;
            return Err(self.error(offset, PatternErrorKind::TrailingGlobStar));
        }
        Ok(segments)
    }

    /// Parses pieces up to the end of the segment or alternative, leaving the
    /// terminator unread.
    fn pieces(&mut self, context: Context) -> Result<Vec<Piece>, PatternError> {
        let mut pieces = Vec::new();
        while let Some(c) = self.peek() {
            let start = self.position;
            match (c, context) {
                ('.', Context::Segment) | (',' | '}', Context::Alternative) => break,
                ('.', Context::Alternative) => {
                    return Err(self.error(start, PatternErrorKind::DotInAlternation));
                }
                ('}', Context::Segment) => {
                    return Err(self.error(start, PatternErrorKind::UnmatchedBrace));
                }
                ('*', _) => {
                    self.bump();
                    pieces.push(Piece::Any);
                }
                ('?', _) => {
                    self.bump();
                    pieces.push(Piece::One);
                }
                ('[', _) => pieces.push(self.class()?),
                ('{', _) => pieces.push(self.alternation()?),
                ('\\', _) => {
                    self.bump();
                    let Some(escaped) = self.bump() else {
                        return Err(self.error(start, PatternErrorKind::DanglingEscape));
                    };
                    push_literal(&mut pieces, escaped);
                }
                _ => {
                    self.bump();
                    push_literal(&mut pieces, c);
                }
            }
        }
        Ok(pieces)
    }

    fn alternation(&mut self) -> Result<Piece, PatternError> {
        let open = self.position;
        self.bump();
        let mut branches = Vec::new();
        loop {
            branches.push(self.pieces(Context::Alternative)?);
            match self.bump() {
                Some(',') => {}
                Some('}') => return Ok(Piece::Alt(branches)),
                _ => return Err(self.error(open, PatternErrorKind::UnclosedAlternation)),
            }
        }
    }

    fn class(&mut self) -> Result<Piece, PatternError> {
        let open = self.position;
        self.bump();
        let negated = self.peek() == Some('!');
        if negated {
            self.bump();
        }
        let mut ranges = Vec::new();
        loop {
            let start = self.position;
            let Some(c) = self.bump() else {
                return Err(self.error(open, PatternErrorKind::UnclosedClass));
            };
            if c == ']' {
                break;
            }
            let low = self.class_char(c, open)?;
            let is_range = self.peek() == Some('-')
                && self.source[self.position + 1..]
                    .chars()
                    .next()
                    .is_some_and(|next| next != ']');
            if is_range {
                self.bump();
                let Some(next) = self.bump() else {
                    return Err(self.error(open, PatternErrorKind::UnclosedClass));
                };
                let high = self.class_char(next, open)?;
                if high < low {
                    return Err(self.error(start, PatternErrorKind::ReversedRange));
                }
                ranges.push((low, high));
            } else {
                ranges.push((low, low));
            }
        }
        if ranges.is_empty() {
            return Err(self.error(open, PatternErrorKind::EmptyClass));
        }
        Ok(Piece::Class(Class { negated, ranges }))
    }

    fn class_char(&mut self, c: char, open: usize) -> Result<char, PatternError> {
        if c != '\\' {
            return Ok(c);
        }
        self.bump()
            .ok_or_else(|| self.error(open, PatternErrorKind::UnclosedClass))
    }
}

fn push_literal(pieces: &mut Vec<Piece>, c: char) {
    if let Some(Piece::Lit(text)) = pieces.last_mut() {
        text.push(c);
    } else {
        pieces.push(Piece::Lit(c.to_string()));
    }
}
