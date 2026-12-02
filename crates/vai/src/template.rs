//! The placeholder grammar.
//!
//! Parsing reads template words and never the parameter file.

use crate::error::TemplateError;

/// A command shape: one group of parts for each template word.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Template {
    arguments: Vec<Vec<Part>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Part {
    Literal(String),
    Placeholder(Path),
}

/// A dotted path. A segment equal to `*` is the star, and there is at most one.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub(crate) struct Path {
    segments: Vec<String>,
}

impl Template {
    /// Parses a command template from words that have already been split.
    ///
    /// Each word stays one argument. `{{` and `}}` are literal braces. A
    /// `{...}` body is a dotted path whose segments are keys or a single `*`.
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
        let arguments = words
            .into_iter()
            .enumerate()
            .map(|(argument, word)| parse_word(argument, word.as_ref()))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self { arguments })
    }

    pub(crate) fn arguments(&self) -> &[Vec<Part>] {
        &self.arguments
    }
}

impl Path {
    pub(crate) fn segments(&self) -> &[String] {
        &self.segments
    }

    /// Index of the `*` segment, if this path has one.
    pub(crate) fn star(&self) -> Option<usize> {
        self.segments.iter().position(|segment| segment == "*")
    }

    pub(crate) fn display(&self) -> String {
        self.segments.join(".")
    }
}

fn parse_word(argument: usize, word: &str) -> Result<Vec<Part>, TemplateError> {
    let mut parts = Vec::new();
    let mut literal = String::new();
    let mut rest = word;
    let mut index = 0;
    while !rest.is_empty() {
        if let Some(stripped) = rest.strip_prefix("{{") {
            literal.push('{');
            rest = stripped;
            index += 2;
        } else if let Some(stripped) = rest.strip_prefix("}}") {
            literal.push('}');
            rest = stripped;
            index += 2;
        } else if rest.starts_with('{') {
            push_literal(&mut parts, &mut literal);
            let (path, consumed) = parse_placeholder(argument, rest, index)?;
            parts.push(Part::Placeholder(path));
            rest = &rest[consumed..];
            index += consumed;
        } else if rest.starts_with('}') {
            return Err(TemplateError::new(argument, index, "unexpected `}`"));
        } else {
            let ch = rest.chars().next().expect("rest is not empty");
            literal.push(ch);
            let len = ch.len_utf8();
            rest = &rest[len..];
            index += len;
        }
    }
    push_literal(&mut parts, &mut literal);
    Ok(parts)
}

fn parse_placeholder(
    argument: usize,
    word: &str,
    open: usize,
) -> Result<(Path, usize), TemplateError> {
    let Some(relative) = word[1..].find('}') else {
        return Err(TemplateError::new(argument, open, "unclosed placeholder"));
    };
    let end = relative + 1;
    let path = parse_path(argument, open, open + 1, &word[1..end])?;
    Ok((path, end + 1))
}

fn parse_path(
    argument: usize,
    open: usize,
    body_start: usize,
    body: &str,
) -> Result<Path, TemplateError> {
    if body.is_empty() {
        return Err(TemplateError::new(argument, open, "expected a path"));
    }

    let mut segments = Vec::new();
    let mut saw_star = false;
    let mut offset = body_start;
    for segment in body.split('.') {
        if segment.is_empty() {
            return Err(TemplateError::new(argument, offset, "empty path segment"));
        }
        if segment == "*" {
            if saw_star {
                return Err(TemplateError::new(
                    argument,
                    offset,
                    "a placeholder can contain only one `*`",
                ));
            }
            saw_star = true;
        } else if segment.contains('*') {
            return Err(TemplateError::new(
                argument,
                offset,
                "a `*` must be its own segment",
            ));
        }
        segments.push(segment.to_owned());
        offset += segment.len() + 1;
    }
    Ok(Path { segments })
}

fn push_literal(parts: &mut Vec<Part>, literal: &mut String) {
    if !literal.is_empty() {
        parts.push(Part::Literal(std::mem::take(literal)));
    }
}
