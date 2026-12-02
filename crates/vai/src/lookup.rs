//! Resolves one placeholder path against one value.
//!
//! This module does not decide how several matches combine.

use serde_json::Value;

use crate::error::LookupError;
use crate::template::Path;

/// A path resolved to one scalar, or to one match per object key or array element.
pub(crate) enum Resolved {
    Scalar(String),
    Object(Vec<(String, String)>),
    Array(Vec<String>),
}

pub(crate) fn resolve(root: &Value, path: &Path) -> Result<Resolved, LookupError> {
    let segments = path.segments();
    match path.star() {
        None => render(descend(root, segments, String::new())?).map(Resolved::Scalar),
        Some(star) => resolve_star(
            descend(root, &segments[..star], String::new())?,
            &segments[star + 1..],
        ),
    }
}

fn resolve_star(
    (collection, location): (&Value, String),
    suffix: &[String],
) -> Result<Resolved, LookupError> {
    match collection {
        Value::Object(map) if map.is_empty() => Err(empty(location)),
        Value::Array(items) if items.is_empty() => Err(empty(location)),
        Value::Object(map) => {
            let mut rows = Vec::with_capacity(map.len());
            for (key, child) in map {
                let at = child_key(&location, key);
                rows.push((key.clone(), render(descend(child, suffix, at)?)?));
            }
            Ok(Resolved::Object(rows))
        }
        Value::Array(items) => {
            let mut values = Vec::with_capacity(items.len());
            for (index, child) in items.iter().enumerate() {
                let at = child_index(&location, index);
                values.push(render(descend(child, suffix, at)?)?);
            }
            Ok(Resolved::Array(values))
        }
        _ => Err(LookupError::new(location, "expected an object or array")),
    }
}

fn descend<'a>(
    mut value: &'a Value,
    keys: &[String],
    mut location: String,
) -> Result<(&'a Value, String), LookupError> {
    for key in keys {
        match value {
            Value::Object(map) => {
                location = child_key(&location, key);
                value = map
                    .get(key)
                    .ok_or_else(|| LookupError::new(location.clone(), "missing key"))?;
            }
            _ => return Err(LookupError::new(location, "expected an object")),
        }
    }
    Ok((value, location))
}

fn render((value, location): (&Value, String)) -> Result<String, LookupError> {
    match value {
        Value::String(text) => Ok(text.clone()),
        Value::Number(number) => Ok(number.to_string()),
        Value::Bool(boolean) => Ok(boolean.to_string()),
        Value::Null | Value::Array(_) | Value::Object(_) => Err(LookupError::new(
            location,
            "expected a string, number, or boolean",
        )),
    }
}

fn empty(location: String) -> LookupError {
    LookupError::new(location, "expected a non-empty object or array")
}

fn child_key(parent: &str, key: &str) -> String {
    let bare = !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    let key = if bare {
        key.to_owned()
    } else {
        format!("{key:?}")
    };
    if parent.is_empty() {
        key
    } else {
        format!("{parent}.{key}")
    }
}

fn child_index(parent: &str, index: usize) -> String {
    format!("{parent}[{index}]")
}
