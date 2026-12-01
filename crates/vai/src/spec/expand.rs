use super::config::{Leaf, Opt, Scalar};
use super::style::{Assign, BoolStyle, Flag, ListStyle, Style};
use super::{SemanticError, path};

/// The arguments one option emits.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Group {
    /// Arguments whose end is evident, whatever follows them.
    Fixed(Vec<String>),
    /// A flag and a list that would also take in the arguments after it.
    Spread { key: String, tokens: Vec<String> },
}

impl Group {
    pub(crate) fn tokens(&self) -> &[String] {
        match self {
            Self::Fixed(tokens) | Self::Spread { tokens, .. } => tokens,
        }
    }
}

/// Validates an option and expands it under the file-wide style. An option that
/// emits nothing is validated all the same.
pub(crate) fn expand(key: &str, opt: &Opt, global: &Style) -> Result<Option<Group>, SemanticError> {
    let path = path::child("opts", key);
    if matches!(key, "args" | "command") {
        return Err(SemanticError::MisplacedKey {
            path,
            key: key.to_owned(),
        });
    }
    if key.is_empty() || key.starts_with('-') {
        return Err(SemanticError::InvalidOption {
            path,
            message: "option keys cannot be empty or start with `-`".to_owned(),
        });
    }

    let (value, list, bool, assign, flag) = match opt {
        Opt::Bare(value) => (value, None, None, None, None),
        Opt::Styled(opt) => (
            &opt.value,
            opt.list.as_ref(),
            opt.bool,
            opt.assign,
            opt.flag.as_ref(),
        ),
    };
    let flag = match flag {
        Some(flag) => Flag::try_from(flag.clone()).map_err(|error| {
            SemanticError::invalid(path::child(&path, "flag"), error.to_string())
        })?,
        None => Flag::from_key(key).map_err(|error| SemanticError::InvalidOption {
            path: path.clone(),
            message: error.to_string(),
        })?,
    };
    if let Some(list) = list {
        list.validate(&path::child(&path, "list"))?;
    }

    let assign = assign.or(global.assign).unwrap_or_default();
    let assigned = |value: String| match assign {
        Assign::Space => vec![flag.as_str().to_owned(), value],
        Assign::Equals => vec![format!("{}={value}", flag.as_str())],
    };

    let tokens = match value {
        Leaf::Null => return Ok(None),
        Leaf::Scalar(Scalar::Bool(value)) => match bool.or(global.bool).unwrap_or_default() {
            BoolStyle::Flag if *value => vec![flag.as_str().to_owned()],
            BoolStyle::Flag => return Ok(None),
            BoolStyle::Negate => {
                let negated = flag.negated().ok_or_else(|| SemanticError::InvalidOption {
                    path,
                    message: format!(
                        "`negate` needs a flag starting with `--`, not `{}`",
                        flag.as_str()
                    ),
                })?;
                vec![if *value {
                    flag.as_str().to_owned()
                } else {
                    negated
                }]
            }
            BoolStyle::Value => assigned(value.to_string()),
        },
        Leaf::Scalar(value @ (Scalar::String(_) | Scalar::Number(_))) => {
            assigned(value.to_string())
        }
        Leaf::List(values) if values.is_empty() => return Ok(None),
        Leaf::List(values) => {
            let values = values.iter().map(ToString::to_string);
            match list.or(global.list.as_ref()).unwrap_or(&ListStyle::Repeat) {
                ListStyle::Repeat => values.flat_map(assigned).collect(),
                ListStyle::Spread => {
                    let tokens = [flag.as_str().to_owned()]
                        .into_iter()
                        .chain(values)
                        .collect();
                    let key = key.to_owned();
                    return Ok(Some(Group::Spread { key, tokens }));
                }
                ListStyle::Join(separator) => {
                    let values: Vec<_> = values.collect();
                    if let Some(index) = values.iter().position(|value| value.contains(separator)) {
                        let path = match opt {
                            Opt::Bare(_) => path,
                            Opt::Styled(_) => path::child(&path, "value"),
                        };
                        return Err(SemanticError::JoinCollision {
                            path: path::index(&path, index),
                            separator: separator.to_owned(),
                        });
                    }
                    assigned(values.join(separator))
                }
            }
        }
    };
    Ok(Some(Group::Fixed(tokens)))
}
