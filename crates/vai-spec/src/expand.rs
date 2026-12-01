use crate::opt::{Leaf, Opt, Scalar};
use crate::style::{Assign, BoolStyle, Flag, ListStyle, Style};
use crate::{Error, path};

pub(crate) trait ToArgv<Context> {
    type Output;

    fn append_to(&self, context: Context, argv: &mut Vec<String>) -> Result<Self::Output, Error>;
}

impl ToArgv<(&str, &Style)> for Opt {
    // An emitting option reports whether it was a spread.
    type Output = Option<bool>;

    fn append_to(
        &self,
        (key, global): (&str, &Style),
        argv: &mut Vec<String>,
    ) -> Result<Self::Output, Error> {
        let path = path::child("opts", key);
        if matches!(key, "args" | "command") {
            return Err(Error::MisplacedKey {
                path,
                key: key.to_owned(),
            });
        }
        if key.is_empty() || key.starts_with('-') {
            return Err(Error::InvalidOption {
                path,
                message: "option keys cannot be empty or start with `-`".to_owned(),
            });
        }

        let (value, list, bool, assign, flag) = match self {
            Self::Bare(value) => (value, None, None, None, None),
            Self::Styled(opt) => (
                &opt.value,
                opt.list.as_ref(),
                opt.bool,
                opt.assign,
                opt.flag.as_ref(),
            ),
        };
        let derived;
        let flag = match flag {
            Some(flag) => flag,
            None => {
                derived = Flag::from_key(key).map_err(|error| Error::InvalidOption {
                    path: path.clone(),
                    message: error.to_string(),
                })?;
                &derived
            }
        };
        let assign = assign.or(global.assign).unwrap_or_default();
        let mut push_value = |value: String| match assign {
            Assign::Space => {
                argv.push(flag.as_str().to_owned());
                argv.push(value);
            }
            Assign::Equals => argv.push(format!("{}={value}", flag.as_str())),
        };

        match value {
            Leaf::Null => return Ok(None),
            Leaf::Scalar(Scalar::Bool(value)) => match bool.or(global.bool).unwrap_or_default() {
                BoolStyle::Flag if *value => argv.push(flag.as_str().to_owned()),
                BoolStyle::Flag => return Ok(None),
                BoolStyle::Negate => {
                    let negated = flag.negated().ok_or_else(|| Error::InvalidOption {
                        path,
                        message: format!(
                            "`negate` needs a flag starting with `--`, not `{}`",
                            flag.as_str()
                        ),
                    })?;
                    argv.push(if *value {
                        flag.as_str().to_owned()
                    } else {
                        negated
                    });
                }
                BoolStyle::Value => push_value(value.to_string()),
            },
            Leaf::List(values) if values.is_empty() => return Ok(None),
            Leaf::List(values) => {
                let values: Vec<_> = values.iter().map(ToString::to_string).collect();
                match list.or(global.list.as_ref()).unwrap_or(&ListStyle::Repeat) {
                    ListStyle::Repeat => values.into_iter().for_each(push_value),
                    ListStyle::Spread => {
                        argv.push(flag.as_str().to_owned());
                        argv.extend(values);
                        return Ok(Some(true));
                    }
                    ListStyle::Join(separator) => {
                        if let Some(index) =
                            values.iter().position(|value| value.contains(separator))
                        {
                            let path = match self {
                                Self::Bare(_) => path,
                                Self::Styled(_) => path::child(&path, "value"),
                            };
                            return Err(Error::JoinCollision {
                                path: path::index(&path, index),
                                separator: separator.to_owned(),
                            });
                        }
                        push_value(values.join(separator));
                    }
                }
            }
            Leaf::Scalar(value) => push_value(value.to_string()),
        }
        Ok(Some(false))
    }
}
