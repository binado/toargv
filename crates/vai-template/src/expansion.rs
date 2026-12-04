//! One expanded template: its words.

/// The result of expanding a template once.
///
/// The words are the template's words with every placeholder replaced. How
/// many there are never depends on the values: a template word is one word in
/// every expansion.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Expansion {
    words: Vec<String>,
}

impl Expansion {
    pub(crate) fn new(words: Vec<String>) -> Self {
        Self { words }
    }

    /// Returns the expanded words, which is none for an empty template.
    pub fn words(&self) -> &[String] {
        &self.words
    }
}
