//! The placeholder grammar.
//!
//! Parsing reads template words and never the parameter file.

use crate::error::{TemplateError, TemplateErrorKind};
use crate::pattern::Pattern;

/// A command shape: one group of parts for each template word.
///
/// Equal placeholders in different words share one slot, so they resolve once
/// and vary together.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Template {
    words: Vec<Vec<Part>>,
    placeholders: Vec<Pattern>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Part {
    Literal(String),
    /// An index into [`Template::placeholders`].
    Slot(usize),
}

impl Template {
    /// Parses a command template from words that have already been split.
    ///
    /// Each word stays one argument. A placeholder is `%{pattern}`; see
    /// [`Pattern`] for the pattern language. `%%{` is a literal `%{`. Every
    /// other character outside a placeholder, braces included, is literal.
    ///
    /// # Errors
    ///
    /// Returns a [`TemplateError`] whose argument index and byte offset locate
    /// the invalid span. An empty word list is an empty template, not an error.
    pub fn parse<I, S>(words: I) -> Result<Self, TemplateError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut placeholders = Vec::new();
        let words = words
            .into_iter()
            .enumerate()
            .map(|(argument, word)| parse_word(argument, word.as_ref(), &mut placeholders))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            words,
            placeholders,
        })
    }

    pub(crate) fn words(&self) -> &[Vec<Part>] {
        &self.words
    }

    pub(crate) fn placeholders(&self) -> &[Pattern] {
        &self.placeholders
    }
}

fn parse_word(
    argument: usize,
    word: &str,
    placeholders: &mut Vec<Pattern>,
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
            let pattern = Pattern::parse(body).map_err(|error| TemplateError {
                argument,
                offset: body_start + error.offset,
                kind: TemplateErrorKind::Pattern(error.kind),
            })?;
            if !literal.is_empty() {
                parts.push(Part::Literal(std::mem::take(&mut literal)));
            }
            parts.push(Part::Slot(intern(placeholders, pattern)));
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

fn intern(placeholders: &mut Vec<Pattern>, pattern: Pattern) -> usize {
    match placeholders.iter().position(|known| known == &pattern) {
        Some(slot) => slot,
        None => {
            placeholders.push(pattern);
            placeholders.len() - 1
        }
    }
}
