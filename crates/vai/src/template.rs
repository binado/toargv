//! The placeholder grammar.
//!
//! Parsing reads template words and never the parameter file.

use std::fmt;

use crate::error::{TemplateError, TemplateErrorKind};
use crate::list::expand_braces;
use crate::pattern::{Pattern, Segment};
use crate::source::{LIST_PREFIX, SourceName, is_identifier};

/// A command shape: one group of parts for each template word.
///
/// Equal placeholders share one slot, so their key and value placeholders
/// resolve once and vary together.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Template {
    words: Vec<Vec<Part>>,
    placeholders: Vec<Placeholder>,
}

/// What a slot selects, and its text as first written for messages.
#[derive(Clone, Debug)]
pub(crate) struct Placeholder {
    pub(crate) values: Values,
    written: String,
}

/// Where a slot's values come from. Two placeholders share a slot when these
/// are equal: the same pattern against the same source, or the same ordered
/// list.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Values {
    /// The scalars a pattern selects in one source's document.
    Pattern {
        source: SourceName,
        pattern: Pattern,
    },
    /// The values of an inline list.
    List(Vec<String>),
}

impl PartialEq for Placeholder {
    fn eq(&self, other: &Self) -> bool {
        self.values == other.values
    }
}

impl Eq for Placeholder {}

impl fmt::Display for Placeholder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.written)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Part {
    Literal(String),
    /// An index into [`Template::placeholders`], and what to render from it.
    Slot(usize, Selector),
}

/// What a placeholder renders for the pattern's matches.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Selector {
    /// The matched scalar.
    Value,
    /// The key or index captured by the pattern's only wildcard. It shares the
    /// slot of the same pattern selected as a value.
    Key,
}

/// Why `pattern` cannot name a key, if it cannot.
fn key_pattern_error(pattern: &Pattern) -> Option<TemplateErrorKind> {
    let wildcards: Vec<Segment> = pattern.wildcards().collect();
    if wildcards.contains(&Segment::GlobStar) {
        return Some(TemplateErrorKind::KeyPatternWithGlobStar);
    }
    match wildcards.len() {
        0 => Some(TemplateErrorKind::KeyPatternWithoutWildcard),
        1 => None,
        _ => Some(TemplateErrorKind::KeyPatternWithManyWildcards),
    }
}

impl Template {
    /// Parses a command template from words that have already been split,
    /// given the names of the sources it may select from.
    ///
    /// Each word stays one argument. `%{name:pattern}` selects values from
    /// the source `name`, and `%{pattern}` from the only source; with zero or
    /// several sources a name is required. `%{lit:{a,b}}` is an inline list,
    /// expanded like shell braces. A `:` after anything other than a source
    /// name or `lit` is an error; `\:` is a literal `:`.
    /// `%{pattern|key}` selects the key or index matched by the pattern's
    /// single non-literal segment, which cannot be `**`; `\|` is a literal `|`. See [`Pattern`] for
    /// the pattern language. `%%{` is a literal `%{`. Every other character
    /// outside a placeholder, braces included, is literal.
    ///
    /// # Errors
    ///
    /// Returns a [`TemplateError`] whose argument index and byte offset locate
    /// the invalid span. An empty word list is an empty template, not an error.
    pub fn parse<I, S>(words: I, sources: &[SourceName]) -> Result<Self, TemplateError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut placeholders = Vec::new();
        let words = words
            .into_iter()
            .enumerate()
            .map(|(argument, word)| parse_word(argument, word.as_ref(), sources, &mut placeholders))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            words,
            placeholders,
        })
    }

    pub(crate) fn words(&self) -> &[Vec<Part>] {
        &self.words
    }

    pub(crate) fn placeholders(&self) -> &[Placeholder] {
        &self.placeholders
    }
}

fn parse_word(
    argument: usize,
    word: &str,
    sources: &[SourceName],
    placeholders: &mut Vec<Placeholder>,
) -> Result<Vec<Part>, TemplateError> {
    let mut parts = Vec::new();
    let mut literal = String::new();
    let mut index = 0;
    while index < word.len() {
        let rest = &word[index..];
        if rest.starts_with("%%{") {
            literal.push_str("%{");
            index += 3;
        } else if rest.starts_with("%{") {
            let body_start = index + 2;
            let Some(body_len) = body_length(&word[body_start..]) else {
                return Err(TemplateError {
                    argument,
                    offset: index,
                    kind: TemplateErrorKind::UnclosedPlaceholder,
                });
            };
            let body = &word[body_start..body_start + body_len];
            let fail = |offset, kind| TemplateError {
                argument,
                offset: body_start + offset,
                kind,
            };
            let (head, selector) = match find_top_level(body, '|') {
                None => (body, Selector::Value),
                Some(bar) => {
                    let modifier = &body[bar + 1..];
                    if modifier != "key" {
                        return Err(fail(
                            bar + 1,
                            TemplateErrorKind::UnknownModifier(modifier.to_owned()),
                        ));
                    }
                    (&body[..bar], Selector::Key)
                }
            };
            let values = parse_values(head, selector, sources)
                .map_err(|(offset, kind)| fail(offset, kind))?;
            let placeholder = Placeholder {
                values,
                written: head.to_owned(),
            };
            if !literal.is_empty() {
                parts.push(Part::Literal(std::mem::take(&mut literal)));
            }
            parts.push(Part::Slot(intern(placeholders, placeholder), selector));
            index = body_start + body_len + 1;
        } else {
            let c = rest.chars().next().expect("index is inside the word");
            literal.push(c);
            index += c.len_utf8();
        }
    }
    if !literal.is_empty() {
        parts.push(Part::Literal(literal));
    }
    Ok(parts)
}

/// Length of a placeholder body: the text before the `}` that closes it.
///
/// Braces nest for alternation. A backslash skips the next character, and a
/// `[...]` class may hold braces.
fn body_length(text: &str) -> Option<usize> {
    let mut depth = 1usize;
    let mut chars = text.char_indices();
    while let Some((index, c)) = chars.next() {
        match c {
            '\\' => {
                chars.next()?;
            }
            '[' => skip_class(&mut chars)?,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

/// Byte offset of the first `target` in `text` outside escapes, `[...]`
/// classes and `{...}` groups.
fn find_top_level(text: &str, target: char) -> Option<usize> {
    let mut depth = 0usize;
    let mut chars = text.char_indices();
    while let Some((index, c)) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '[' => skip_class(&mut chars)?,
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ if c == target && depth == 0 => return Some(index),
            _ => {}
        }
    }
    None
}

fn skip_class(chars: &mut std::str::CharIndices<'_>) -> Option<()> {
    loop {
        match chars.next()?.1 {
            '\\' => {
                chars.next()?;
            }
            ']' => return Some(()),
            _ => {}
        }
    }
}

/// What a placeholder body without its modifier selects, or the offset in the
/// body and kind of its error.
fn parse_values(
    head: &str,
    selector: Selector,
    sources: &[SourceName],
) -> Result<Values, (usize, TemplateErrorKind)> {
    let (source, pattern_start) = match find_top_level(head, ':') {
        Some(colon) => {
            let prefix = &head[..colon];
            if prefix == LIST_PREFIX {
                if selector == Selector::Key {
                    return Err((0, TemplateErrorKind::KeyOnList));
                }
                let start = colon + 1;
                return expand_braces(&head[start..])
                    .map(Values::List)
                    .map_err(|error| (start + error.offset, error.kind));
            }
            let Some(source) = sources.iter().find(|name| name.as_str() == prefix) else {
                let kind = if is_identifier(prefix) {
                    TemplateErrorKind::UnknownSource(prefix.to_owned())
                } else {
                    TemplateErrorKind::InvalidSourceName(prefix.to_owned())
                };
                return Err((0, kind));
            };
            (source.clone(), colon + 1)
        }
        None => match sources {
            [only] => (only.clone(), 0),
            _ => {
                return Err((
                    0,
                    TemplateErrorKind::MissingSource {
                        declared: sources.len(),
                    },
                ));
            }
        },
    };
    let pattern = Pattern::parse(&head[pattern_start..]).map_err(|error| {
        (
            pattern_start + error.offset,
            TemplateErrorKind::Pattern(error.kind),
        )
    })?;
    if selector == Selector::Key
        && let Some(kind) = key_pattern_error(&pattern)
    {
        return Err((pattern_start, kind));
    }
    Ok(Values::Pattern { source, pattern })
}

fn intern(placeholders: &mut Vec<Placeholder>, placeholder: Placeholder) -> usize {
    match placeholders.iter().position(|known| known == &placeholder) {
        Some(slot) => slot,
        None => {
            placeholders.push(placeholder);
            placeholders.len() - 1
        }
    }
}
