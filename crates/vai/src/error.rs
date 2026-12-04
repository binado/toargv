use std::fmt;
use std::io;
use std::path::PathBuf;

use thiserror::Error;

use crate::pattern::PatternErrorKind;

/// A configuration, template, expansion, rendering, or execution failure.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum Error {
    /// A configuration file could not be read.
    #[error("failed to read `{path}`: {source}")]
    Read {
        /// Path that could not be read.
        path: PathBuf,
        /// Underlying filesystem error.
        #[source]
        source: io::Error,
    },

    /// The configuration path has an extension other than `.toml` or `.json`.
    #[error("configuration file `{0}` must have a .toml or .json extension, or none")]
    UnsupportedConfigFormat(PathBuf),

    /// A TOML or JSON configuration could not be parsed.
    #[error("failed to parse {format} configuration `{path}`: {message}")]
    ParseConfig {
        /// Path to the invalid configuration.
        path: PathBuf,
        /// Human-readable configuration format.
        format: &'static str,
        /// Parser error message.
        message: String,
    },

    /// A template word could not be parsed.
    #[error(transparent)]
    Template(#[from] TemplateError),

    /// A placeholder does not resolve to a usable value.
    #[error(transparent)]
    Lookup(#[from] LookupError),

    /// Placeholders could not be combined into commands.
    #[error(transparent)]
    Expand(#[from] ExpandError),

    /// A child process could not be started.
    #[error("failed to execute `{program}`: {source}")]
    Execute {
        /// Display form of the requested program.
        program: String,
        /// Underlying process-spawn error.
        #[source]
        source: io::Error,
    },

    /// A log file or directory for `--jobs` could not be written.
    #[error("failed to write log `{path}`: {source}")]
    Log {
        /// Path that could not be written.
        path: PathBuf,
        /// Underlying filesystem error.
        #[source]
        source: io::Error,
    },

    /// Process execution was requested and the template names no program.
    #[error(transparent)]
    MissingCommand(#[from] MissingCommand),

    /// Two `--file` options give the same source name.
    #[error("source `{0}` is given more than once; name each file with `-f NAME=PATH`")]
    DuplicateSource(String),

    /// Standard input is given as more than one source.
    #[error("standard input can be read only once, but `-` is given more than once")]
    StdinTwice,

    /// An argument cannot be represented as safe shell syntax.
    #[error("argument cannot be represented in shell syntax: {0:?}")]
    Unquotable(String),
}

/// A template word is not a valid mix of literals and placeholders.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
#[non_exhaustive]
#[error("invalid template argument {argument} at byte {offset}: {kind}")]
pub struct TemplateError {
    /// Index of the template word, starting at zero.
    pub argument: usize,
    /// Byte offset of the invalid span in that word.
    pub offset: usize,
    /// Why the word could not be parsed.
    pub kind: TemplateErrorKind,
}

/// Why a template word could not be parsed.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
#[non_exhaustive]
pub enum TemplateErrorKind {
    /// A `%{` with no matching `}`.
    #[error("unclosed placeholder")]
    UnclosedPlaceholder,
    /// The placeholder body is not a valid pattern.
    #[error("{0}")]
    Pattern(PatternErrorKind),
    /// A `name:` prefix names no declared source.
    #[error("unknown source `{0}`; declare it with `-f {0}=PATH`, or write a literal `:` as `\\:`")]
    UnknownSource(String),
    /// The text before an unescaped `:` is not a source name.
    #[error("`{0}` is not a source name; write a literal `:` as `\\:`")]
    InvalidSourceName(String),
    /// A placeholder names no source, and there is not exactly one to default to.
    #[error("{}", missing_source(*declared))]
    MissingSource {
        /// How many sources were declared.
        declared: usize,
    },
    /// An inline list contains a glob wildcard, which has nothing to match.
    #[error("an inline list cannot use `*`, `?` or `[`; escape it with `\\` or name a source")]
    ListWildcard,
    /// An inline list has a `,` outside a `{...}` group.
    #[error("inline list alternatives go inside braces, as in `%{{lit:{{a,b}}}}`")]
    ListCommaOutsideGroup,
    /// An inline list expands to more values than fit in memory.
    #[error("inline list is too large to expand")]
    ListTooLarge,
    /// `|key` on an inline list, whose values have no keys.
    #[error("`|key` needs a document pattern; inline list values have no keys")]
    KeyOnList,
    /// The text after an unescaped `|` is not `key`.
    #[error("unknown modifier `|{0}`: the only modifier is `|key`; write a literal `|` as `\\|`")]
    UnknownModifier(String),
    /// A `|key` pattern names a single key, so it has no segment to capture.
    /// Drop `|key` or write the literal key.
    #[error("`|key` needs a wildcard segment to capture; a literal path already names its key")]
    KeyPatternWithoutWildcard,
    /// A `|key` pattern has several segments that capture. Split it into one
    /// placeholder for each.
    #[error("`|key` needs exactly one wildcard segment, found several")]
    KeyPatternWithManyWildcards,
    /// A `|key` pattern contains `**`, which spans several keys.
    #[error("`|key` cannot use `**`, which spans several keys")]
    KeyPatternWithGlobStar,
}

fn missing_source(declared: usize) -> String {
    if declared == 0 {
        "no source to select from: pass `-f PATH`, or use `%{lit:{a,b}}` for inline values"
            .to_owned()
    } else {
        format!("{declared} sources are declared: name one, as in `%{{name:pattern}}`")
    }
}

/// A source name given to `--file` is not usable.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
#[non_exhaustive]
pub enum SourceNameError {
    /// The name is not an ASCII letter or `_` followed by letters, digits, `_` or `-`.
    #[error(
        "`{0}` is not a source name: use letters, digits, `_` and `-`, starting with a letter or `_`"
    )]
    Invalid(String),
    /// The name is `lit`, which selects inline lists.
    #[error("`lit` is reserved for inline lists")]
    Reserved,
}

/// A placeholder does not select a string, number, or boolean.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
#[non_exhaustive]
#[error("{}", lookup_message(source_name, pattern, location, kind))]
pub struct LookupError {
    /// The source whose document was searched.
    pub source_name: String,
    /// The placeholder pattern, as written.
    pub pattern: String,
    /// Where in the document the walk failed.
    pub location: Location,
    /// Why the walk failed there.
    pub kind: LookupErrorKind,
}

/// Why a pattern does not select scalars.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum LookupErrorKind {
    /// The pattern matched null, an object, or an array.
    NotScalar(Found),
    /// The pattern matched a path with a key that contains a path separator,
    /// which a pattern cannot tell apart from two keys.
    SeparatorInKey,
    /// Nothing in the document matches the pattern.
    NoMatch,
}

/// The non-scalar node a pattern matched.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Found {
    /// A null value.
    Null,
    /// An array.
    Array {
        /// Number of elements.
        len: usize,
    },
    /// An object or table.
    Object {
        /// Number of keys.
        len: usize,
        /// The first key in file order, if any.
        first_key: Option<String>,
    },
}

impl Found {
    fn describe(&self) -> String {
        match self {
            Self::Null => "null".to_owned(),
            Self::Array { len } => format!("an array of {len} {}", plural(*len, "element")),
            Self::Object { len, .. } => format!("an object with {len} {}", plural(*len, "key")),
        }
    }

    /// How to select the elements or values instead; none when empty.
    fn help(&self, pattern: &str) -> Option<String> {
        match self {
            Self::Null | Self::Array { len: 0 } | Self::Object { len: 0, .. } => None,
            Self::Array { .. } => Some(format!(
                "use `%{{{pattern}/*}}` for each element, or `%{{{pattern}/0}}` for the first"
            )),
            Self::Object { first_key, .. } => {
                let each = format!("use `%{{{pattern}/*}}` for each value");
                // A key with glob syntax would not select itself, so it is not suggested.
                Some(match first_key.as_deref().filter(|key| is_bare(key)) {
                    Some(key) => format!("{each}, or `%{{{pattern}/{key}}}` for the first"),
                    None => each,
                })
            }
        }
    }
}

fn plural(count: usize, noun: &str) -> String {
    if count == 1 {
        noun.to_owned()
    } else {
        format!("{noun}s")
    }
}

impl LookupErrorKind {
    fn describe(&self) -> String {
        match self {
            Self::NotScalar(found) => {
                format!(
                    "found {}, expected a string, number, or boolean",
                    found.describe()
                )
            }
            Self::SeparatorInKey => "a key on this path contains a path separator".to_owned(),
            Self::NoMatch => "no match".to_owned(),
        }
    }
}

/// A position in a configuration document: keys and decimal array indices
/// from the root.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Location(pub(crate) Vec<String>);

impl Location {
    /// Whether this is the document root.
    pub fn is_root(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (position, key) in self.0.iter().enumerate() {
            if position > 0 {
                f.write_str("/")?;
            }
            if is_bare(key) {
                f.write_str(key)?;
            } else {
                write!(f, "{key:?}")?;
            }
        }
        Ok(())
    }
}

fn is_bare(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

fn lookup_message(
    source: &str,
    pattern: &str,
    location: &Location,
    kind: &LookupErrorKind,
) -> String {
    let described = kind.describe();
    let mut message = if location.is_root() {
        format!("invalid value for `%{{{pattern}}}` in `{source}`: {described}")
    } else {
        format!("invalid value at `{source}:{location}` for `%{{{pattern}}}`: {described}")
    };
    if let LookupErrorKind::NotScalar(found) = kind
        && let Some(help) = found.help(pattern)
    {
        message.push_str("\n  help: ");
        message.push_str(&help);
    }
    message
}

/// Varying patterns could not be combined.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
#[non_exhaustive]
pub enum ExpandError {
    /// Two or more varying patterns were given no strategy.
    #[error("{}", strategy_required(patterns))]
    StrategyRequired {
        /// Patterns, in template order.
        patterns: Vec<String>,
    },

    /// `loop` was asked to pair axes that do not match the same captures.
    #[error(
        "`loop` cannot pair `{first}` and `{other}`: they do not match the same keys or indices"
    )]
    LoopMismatch {
        /// The first axis, which sets the row order.
        first: String,
        /// The axis whose captures differ.
        other: String,
    },

    /// The patterns are too large to compile into one matcher. The message
    /// gives only their count, since each may be very long.
    #[error("the template's {} patterns are too large to match together", patterns.len())]
    PatternsTooLarge {
        /// Patterns, in template order.
        patterns: Vec<String>,
    },

    /// A placeholder selects a source that was not passed to `expand`.
    #[error("no document for source `{0}`")]
    UnknownSource(String),

    /// The command count of a `matrix` does not fit in memory.
    #[error("`matrix` of {} is too large to expand", pattern_list(patterns))]
    MatrixTooLarge {
        /// Patterns, in template order.
        patterns: Vec<String>,
    },
}

fn strategy_required(patterns: &[String]) -> String {
    format!(
        "two or more varying placeholders require `-s loop` or `-s matrix`: {}",
        pattern_list(patterns)
    )
}

fn pattern_list(patterns: &[String]) -> String {
    patterns
        .iter()
        .map(|pattern| format!("`%{{{pattern}}}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Process execution was requested for a command with no program.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Error)]
#[error("no command to run: the template is empty")]
pub struct MissingCommand;
