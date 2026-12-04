use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read};
use std::path::Path;

use serde_json::{Map, Number, Value};

use crate::Error;

/// A configuration file format.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Format {
    Toml,
    Json,
}

impl Format {
    /// The format named by the path's extension, or `None` for standard input
    /// and paths without an extension.
    fn from_extension(source: &Path) -> Result<Option<Self>, Error> {
        if is_stdin(source) {
            return Ok(None);
        }
        match source.extension().map(OsStr::to_str) {
            Some(Some("toml")) => Ok(Some(Self::Toml)),
            Some(Some("json")) => Ok(Some(Self::Json)),
            Some(_) => Err(Error::UnsupportedConfigFormat(source.to_owned())),
            None => Ok(None),
        }
    }
}

/// Loads a TOML or JSON configuration from a path, or from standard input if
/// `source` is `-`.
///
/// A `.toml` or `.json` extension names the format. Standard input and paths
/// without an extension, such as `/dev/fd/63` from process substitution, are
/// read by content: a document starting with `{` is JSON, one starting with `[`
/// is JSON when it parses as JSON and TOML otherwise, and anything else is TOML.
/// Key order is preserved, and TOML data is normalized into [`Value`], including
/// conversion of TOML datetimes to strings.
pub fn load_config(source: &Path) -> Result<Value, Error> {
    let format = Format::from_extension(source)?;
    let contents = read(source)?;
    match format {
        Some(Format::Json) => parse_json(&contents, source),
        Some(Format::Toml) => parse_toml(&contents, source),
        None => parse_by_content(&contents, source),
    }
}

fn parse_by_content(contents: &str, source: &Path) -> Result<Value, Error> {
    let trimmed = contents.trim_start();
    if trimmed.starts_with('{') {
        return parse_json(contents, source);
    }
    let Some(after_bracket) = trimmed.strip_prefix('[') else {
        return parse_toml(contents, source);
    };
    let json_error = match parse_json(contents, source) {
        Ok(value) => return Ok(value),
        Err(error) => error,
    };
    parse_toml(contents, source).map_err(|toml_error| {
        if looks_like_table_header(after_bracket) {
            toml_error
        } else {
            json_error
        }
    })
}

/// Whether text after an opening `[` reads as a TOML `[table]` or
/// `[[array]]` header rather than a JSON array.
fn looks_like_table_header(after_bracket: &str) -> bool {
    after_bracket
        .trim_start_matches(|c: char| c == '[' || c.is_whitespace())
        .starts_with(|c: char| c.is_alphabetic() || c == '_' || c == '-')
}

fn parse_json(contents: &str, source: &Path) -> Result<Value, Error> {
    serde_json::from_str(contents).map_err(|error| Error::ParseConfig {
        path: source.to_owned(),
        format: "JSON",
        message: error.to_string(),
    })
}

fn parse_toml(contents: &str, source: &Path) -> Result<Value, Error> {
    let value = toml::from_str(contents).map_err(|error| Error::ParseConfig {
        path: source.to_owned(),
        format: "TOML",
        message: error.to_string(),
    })?;
    toml_to_json(value, source)
}

fn is_stdin(source: &Path) -> bool {
    source.as_os_str() == "-"
}

fn read(source: &Path) -> Result<String, Error> {
    let contents = if is_stdin(source) {
        let mut contents = String::new();
        io::stdin().read_to_string(&mut contents).map(|_| contents)
    } else {
        fs::read_to_string(source)
    };
    contents.map_err(|error| Error::Read {
        path: source.to_owned(),
        source: error,
    })
}

fn toml_to_json(value: toml::Value, path: &Path) -> Result<Value, Error> {
    match value {
        toml::Value::String(value) => Ok(Value::String(value)),
        toml::Value::Integer(value) => Ok(Value::Number(Number::from(value))),
        toml::Value::Float(value) => {
            Number::from_f64(value)
                .map(Value::Number)
                .ok_or_else(|| Error::ParseConfig {
                    path: path.to_owned(),
                    format: "TOML",
                    message: "non-finite floats cannot be represented".to_owned(),
                })
        }
        toml::Value::Boolean(value) => Ok(Value::Bool(value)),
        toml::Value::Datetime(value) => Ok(Value::String(value.to_string())),
        toml::Value::Array(values) => values
            .into_iter()
            .map(|value| toml_to_json(value, path))
            .collect::<Result<_, _>>()
            .map(Value::Array),
        toml::Value::Table(values) => values
            .into_iter()
            .map(|(key, value)| toml_to_json(value, path).map(|value| (key, value)))
            .collect::<Result<Map<_, _>, _>>()
            .map(Value::Object),
    }
}
