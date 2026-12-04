//! Inline lists: `%{a,b}`.
//!
//! A list body reads like the inside of a shell brace group: `,` separates
//! alternatives, and `{x,y}` groups nest. It stays free of documents and of
//! globset.

use crate::error::TemplateErrorKind;

/// A list body could not be expanded.
pub(crate) struct ListError {
    /// Byte offset in the body.
    pub(crate) offset: usize,
    pub(crate) kind: TemplateErrorKind,
}

/// The values of a list body, in order: alternatives in order, and within one,
/// each group multiplies the values before it, the last group varying fastest.
///
/// A list must have two or more values, and no glob wildcard: either is more
/// likely a pattern missing `file:` than a list.
pub(crate) fn expand_braces(body: &str) -> Result<Vec<String>, ListError> {
    let mut parser = Parser { body, position: 0 };
    let values = parser.alternatives()?;
    if values.len() < 2 {
        return Err(ListError {
            offset: 0,
            kind: TemplateErrorKind::ListSingleValue,
        });
    }
    Ok(values)
}

struct Parser<'a> {
    body: &'a str,
    position: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.body[self.position..].chars().next()
    }

    fn bump(&mut self, c: char) {
        self.position += c.len_utf8();
    }

    fn fail(&self, kind: TemplateErrorKind) -> ListError {
        ListError {
            offset: self.position,
            kind,
        }
    }

    /// Text and groups up to the `,` or `}` that ends the alternative, or the
    /// end of the body.
    fn sequence(&mut self) -> Result<Vec<String>, ListError> {
        let mut values = vec![String::new()];
        while let Some(c) = self.peek() {
            match c {
                ',' | '}' => break,
                '*' | '?' | '[' => return Err(self.fail(TemplateErrorKind::ListWildcard)),
                '{' => {
                    let start = self.position;
                    self.bump(c);
                    let alternatives = self.alternatives()?;
                    values = product(&values, &alternatives).ok_or(ListError {
                        offset: start,
                        kind: TemplateErrorKind::ListTooLarge,
                    })?;
                }
                '\\' => {
                    self.bump(c);
                    let literal = self.peek().unwrap_or('\\');
                    self.bump(literal);
                    push(&mut values, literal);
                }
                _ => {
                    self.bump(c);
                    push(&mut values, c);
                }
            }
        }
        Ok(values)
    }

    /// The alternatives up to the end of the body, or of a group whose `{` was
    /// consumed, through its `}`.
    fn alternatives(&mut self) -> Result<Vec<String>, ListError> {
        let mut alternatives = Vec::new();
        loop {
            alternatives.extend(self.sequence()?);
            match self.peek() {
                Some(c @ ',') => self.bump(c),
                Some(c @ '}') => {
                    self.bump(c);
                    return Ok(alternatives);
                }
                _ => return Ok(alternatives),
            }
        }
    }
}

fn push(values: &mut [String], c: char) {
    for value in values {
        value.push(c);
    }
}

/// Every value followed by every alternative, or `None` when that many do not
/// fit in memory.
fn product(values: &[String], alternatives: &[String]) -> Option<Vec<String>> {
    let total = values.len().checked_mul(alternatives.len())?;
    let mut combined = Vec::new();
    combined.try_reserve_exact(total).ok()?;
    for value in values {
        for alternative in alternatives {
            combined.push(format!("{value}{alternative}"));
        }
    }
    Some(combined)
}
