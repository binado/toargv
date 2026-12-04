//! Inline lists: `%{lit:{a,b}}`.
//!
//! A list body is literal text with `{x,y}` groups, expanded the way a shell
//! expands braces. It stays free of documents and of globset.

use crate::error::TemplateErrorKind;

/// A list body could not be expanded.
pub(crate) struct ListError {
    /// Byte offset in the body.
    pub(crate) offset: usize,
    pub(crate) kind: TemplateErrorKind,
}

/// The values of a list body, in order: each group multiplies the values
/// before it, the last group varying fastest.
pub(crate) fn expand_braces(body: &str) -> Result<Vec<String>, ListError> {
    let mut parser = Parser { body, position: 0 };
    parser.sequence(false)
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

    /// Text and groups up to the end, or, inside a group, up to the `,` or `}`
    /// that ends the alternative.
    fn sequence(&mut self, nested: bool) -> Result<Vec<String>, ListError> {
        let mut values = vec![String::new()];
        while let Some(c) = self.peek() {
            match c {
                ',' | '}' if nested => break,
                ',' => return Err(self.fail(TemplateErrorKind::ListCommaOutsideGroup)),
                '*' | '?' | '[' => return Err(self.fail(TemplateErrorKind::ListWildcard)),
                '{' => {
                    let start = self.position;
                    self.bump(c);
                    let alternatives = self.group()?;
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

    /// The alternatives of a group whose `{` was consumed, through its `}`.
    fn group(&mut self) -> Result<Vec<String>, ListError> {
        let mut alternatives = Vec::new();
        loop {
            alternatives.extend(self.sequence(true)?);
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
