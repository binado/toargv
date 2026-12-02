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

    /// The configuration path has an unsupported extension.
    #[error("configuration file `{0}` must have a .toml or .json extension, or pass --format")]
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

    /// The configuration format cannot be inferred and was not given.
    #[error("cannot infer the format of `{0}`: pass --format toml or --format json")]
    MissingFormat(PathBuf),

    /// A child process could not be started.
    #[error("failed to execute `{program}`: {source}")]
    Execute {
        /// Display form of the requested program.
        program: String,
        /// Underlying process-spawn error.
        #[source]
        source: io::Error,
    },

    /// No default log directory exists on this system.
    #[error("cannot determine a log directory: pass --log-dir or set VAI_LOG_DIR")]
    NoLogDir,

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
    /// A `k:` pattern names a single key, so it has no segment to capture.
    /// Use `%{v:...}` or the literal key.
    #[error("`k:` needs a wildcard segment to capture; a literal path already names its key")]
    KeyPatternWithoutWildcard,
    /// A `k:` pattern has several segments that capture. Split it into one
    /// placeholder for each.
    #[error("`k:` needs exactly one wildcard segment, found several")]
    KeyPatternWithManyWildcards,
    /// A `k:` pattern contains `**`, which spans several keys.
    #[error("`k:` cannot use `**`, which spans several keys")]
    KeyPatternWithGlobStar,
}

/// A placeholder does not select a string, number, or boolean.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
#[non_exhaustive]
#[error("{}", lookup_message(pattern, location, kind))]
pub struct LookupError {
    /// The placeholder pattern, as written.
    pub pattern: String,
    /// Where in the document the walk failed.
    pub location: Location,
    /// Why the walk failed there.
    pub kind: LookupErrorKind,
}

/// Why a pattern does not select scalars.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum LookupErrorKind {
    /// A key the pattern names is absent.
    MissingKey,
    /// The pattern needs an object here.
    ExpectedObject,
    /// A `*` segment needs an object or an array here.
    ExpectedObjectOrArray,
    /// A wildcard segment met an object or array with no entries.
    EmptyCollection,
    /// The pattern ended on null, an object, or an array.
    NotScalar,
    /// Nothing in the document matches the pattern.
    NoMatch,
}

impl LookupErrorKind {
    fn describe(self) -> &'static str {
        match self {
            Self::MissingKey => "missing key",
            Self::ExpectedObject => "expected an object",
            Self::ExpectedObjectOrArray => "expected an object or array",
            Self::EmptyCollection => "expected a non-empty object or array",
            Self::NotScalar => "expected a string, number, or boolean",
            Self::NoMatch => "no match",
        }
    }
}

/// A position in a configuration document: keys and indices from the root.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Location(pub(crate) Vec<Step>);

/// One step of a [`Location`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Step {
    Key(String),
    Index(usize),
}

impl Location {
    /// Whether this is the document root.
    pub fn is_root(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (position, step) in self.0.iter().enumerate() {
            match step {
                Step::Key(key) => {
                    if position > 0 {
                        f.write_str(".")?;
                    }
                    if is_bare(key) {
                        f.write_str(key)?;
                    } else {
                        write!(f, "{key:?}")?;
                    }
                }
                Step::Index(index) => write!(f, "[{index}]")?,
            }
        }
        Ok(())
    }
}

fn is_bare(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn lookup_message(pattern: &str, location: &Location, kind: &LookupErrorKind) -> String {
    let kind = kind.describe();
    if location.is_root() {
        format!("invalid value for `%{{{pattern}}}`: {kind}")
    } else {
        format!("invalid value at `{location}` for `%{{{pattern}}}`: {kind}")
    }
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
