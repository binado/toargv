use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read};
use std::path::Path;

use clap::ValueEnum;
use serde_json::{Map, Number, Value};

use crate::Error;

/// A configuration file format.
#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum Format {
    /// TOML.
    Toml,
    /// JSON.
    Json,
}

impl Format {
    fn infer(source: &Path) -> Result<Self, Error> {
        if is_stdin(source) {
            return Err(Error::MissingFormat(source.to_owned()));
        }
        match source.extension().map(OsStr::to_str) {
            Some(Some("toml")) => Ok(Self::Toml),
            Some(Some("json")) => Ok(Self::Json),
            Some(_) => Err(Error::UnsupportedConfigFormat(source.to_owned())),
            None => Err(Error::MissingFormat(source.to_owned())),
        }
    }
}

/// Loads a TOML or JSON configuration from a path, or from standard input if
/// `source` is `-`.
///
/// The format defaults to the one named by the path's extension. Key order is
/// preserved, and TOML data is normalized into [`Value`], including conversion
/// of TOML datetimes to strings.
pub fn load_config(source: &Path, format: Option<Format>) -> Result<Value, Error> {
    let format = format.map_or_else(|| Format::infer(source), Ok)?;
    let contents = read(source)?;
    match format {
        Format::Json => serde_json::from_str(&contents).map_err(|error| Error::ParseConfig {
            path: source.to_owned(),
            format: "JSON",
            message: error.to_string(),
        }),
        Format::Toml => {
            let value = toml::from_str(&contents).map_err(|error| Error::ParseConfig {
                path: source.to_owned(),
                format: "TOML",
                message: error.to_string(),
            })?;
            toml_to_json(value, source)
        }
    }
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
