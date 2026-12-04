//! One expanded template: its words and what distinguishes it from its siblings.

/// The result of expanding a template once.
///
/// The words are the template's words with every placeholder replaced. How
/// many there are never depends on the values: a template word is one word in
/// every expansion.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Expansion {
    words: Vec<String>,
    varying: Vec<Vec<String>>,
}

impl Expansion {
    pub(crate) fn new(words: Vec<String>, varying: Vec<Vec<String>>) -> Self {
        Self { words, varying }
    }

    /// Returns the expanded words, which is none for an empty template.
    pub fn words(&self) -> &[String] {
        &self.words
    }

    /// Returns what distinguishes this expansion from the others: one entry
    /// for each varying placeholder, in template order.
    ///
    /// An entry for a `file:` placeholder holds what each of its wildcard
    /// segments captured, as a path such as `gnu` or `a/b`; an entry for an
    /// inline list holds that list's value alone. It is empty when no
    /// placeholder varies.
    pub fn varying(&self) -> &[Vec<String>] {
        &self.varying
    }
}
