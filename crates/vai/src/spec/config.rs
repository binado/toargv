//! The shape of a configuration document. What its values mean is checked when
//! it is expanded.

use std::fmt;
use std::marker::PhantomData;

use indexmap::IndexMap;
use serde::de::value::{MapAccessDeserializer, SeqAccessDeserializer};
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::{Number, Value};
use serde_path_to_error::Segment;

use super::style::{Assign, BoolStyle, ListStyle, Style};
use super::{SchemaError, path};

/// A configuration document that fits the schema: the command, its options,
/// its positional arguments, and the file-wide style.
///
/// Nothing about the values is checked yet, other than their types. See
/// [`CmdConfig::expand`].
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CmdConfig {
    pub(super) command: Option<Array<String>>,
    pub(super) opts: Option<IndexMap<String, Opt>>,
    pub(super) args: Option<Array<Scalar>>,
    pub(super) style: Option<Table<Style>>,
}

impl CmdConfig {
    /// Reads a document, checking its shape and the type of every value.
    pub fn from_value(value: &Value) -> Result<Self, SchemaError> {
        serde_path_to_error::deserialize(value)
            .map(|Table(config)| config)
            .map_err(|error| {
                let mut location = String::new();
                for segment in error.path() {
                    location = match segment {
                        Segment::Map { key } => path::child(&location, key),
                        Segment::Seq { index } => path::index(&location, *index),
                        Segment::Enum { .. } | Segment::Unknown => location,
                    };
                }
                SchemaError {
                    path: location,
                    message: error.into_inner().to_string(),
                }
            })
    }
}

/// A value that must be written as a table. A derived struct would also accept
/// an array, reading its elements as fields in declaration order.
#[derive(Debug, Default)]
pub(crate) struct Table<T>(pub(crate) T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Table<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct TableVisitor<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for TableVisitor<T> {
            type Value = Table<T>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a table")
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(Table)
            }
        }

        deserializer.deserialize_map(TableVisitor(PhantomData))
    }
}

/// An array, named as such in error messages.
#[derive(Debug, Default)]
pub(crate) struct Array<T>(pub(crate) Vec<T>);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Array<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ArrayVisitor<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for ArrayVisitor<T> {
            type Value = Array<T>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an array")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Self::Value, A::Error> {
                Vec::deserialize(SeqAccessDeserializer::new(seq)).map(Array)
            }
        }

        deserializer.deserialize_seq(ArrayVisitor(PhantomData))
    }
}

#[derive(Debug)]
pub(crate) enum Opt {
    Bare(Leaf),
    Styled(Styled),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Styled {
    // Not an `Option`: serde would then accept a table without it.
    pub(crate) value: Leaf,
    pub(crate) list: Option<ListStyle>,
    pub(crate) bool: Option<BoolStyle>,
    pub(crate) assign: Option<Assign>,
    pub(crate) flag: Option<String>,
}

#[derive(Debug)]
pub(crate) enum Leaf {
    Null,
    Scalar(Scalar),
    List(Vec<Scalar>),
}

#[derive(Debug)]
pub(crate) enum Scalar {
    String(String),
    Number(Number),
    Bool(bool),
}

impl fmt::Display for Scalar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::String(value) => value.fmt(f),
            Self::Number(value) => value.fmt(f),
            Self::Bool(value) => value.fmt(f),
        }
    }
}

impl<'de> Deserialize<'de> for Scalar {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ScalarVisitor;

        impl Visitor<'_> for ScalarVisitor {
            type Value = Scalar;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a string, number, or boolean")
            }

            fn visit_bool<E: de::Error>(self, value: bool) -> Result<Scalar, E> {
                Ok(Scalar::Bool(value))
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<Scalar, E> {
                Ok(Scalar::String(value.to_owned()))
            }

            fn visit_i64<E: de::Error>(self, value: i64) -> Result<Scalar, E> {
                Ok(Scalar::Number(value.into()))
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Scalar, E> {
                Ok(Scalar::Number(value.into()))
            }

            fn visit_f64<E: de::Error>(self, value: f64) -> Result<Scalar, E> {
                Number::from_f64(value)
                    .map(Scalar::Number)
                    .ok_or_else(|| E::custom("expected a finite number"))
            }
        }

        deserializer.deserialize_any(ScalarVisitor)
    }
}

impl<'de> Deserialize<'de> for Opt {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(LeafVisitor(PhantomData))
    }
}

impl<'de> Deserialize<'de> for Leaf {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(LeafVisitor(PhantomData))
    }
}

impl From<Leaf> for Opt {
    fn from(value: Leaf) -> Self {
        Self::Bare(value)
    }
}

/// What a table means where a leaf is also accepted.
trait ReadLeaf: From<Leaf> {
    fn read_map<'de, A: MapAccess<'de>>(map: A) -> Result<Self, A::Error>;
}

impl ReadLeaf for Opt {
    fn read_map<'de, A: MapAccess<'de>>(map: A) -> Result<Self, A::Error> {
        Styled::deserialize(MapAccessDeserializer::new(map)).map(Self::Styled)
    }
}

impl ReadLeaf for Leaf {
    fn read_map<'de, A: MapAccess<'de>>(_map: A) -> Result<Self, A::Error> {
        Err(de::Error::custom("expected a scalar or flat array"))
    }
}

struct LeafVisitor<T>(PhantomData<T>);

impl<'de, T: ReadLeaf> Visitor<'de> for LeafVisitor<T> {
    type Value = T;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("null, a string, number, or boolean, or a flat array of them")
    }

    fn visit_unit<E: de::Error>(self) -> Result<T, E> {
        Ok(Leaf::Null.into())
    }

    fn visit_bool<E: de::Error>(self, value: bool) -> Result<T, E> {
        Self::scalar(Scalar::Bool(value))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<T, E> {
        Self::scalar(Scalar::String(value.to_owned()))
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> Result<T, E> {
        Self::scalar(Scalar::Number(value.into()))
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<T, E> {
        Self::scalar(Scalar::Number(value.into()))
    }

    fn visit_f64<E: de::Error>(self, value: f64) -> Result<T, E> {
        let number =
            Number::from_f64(value).ok_or_else(|| E::custom("expected a finite number"))?;
        Self::scalar(Scalar::Number(number))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<T, A::Error> {
        Vec::deserialize(SeqAccessDeserializer::new(seq)).map(|list| Leaf::List(list).into())
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
        T::read_map(map)
    }
}

impl<T: ReadLeaf> LeafVisitor<T> {
    fn scalar<E>(value: Scalar) -> Result<T, E> {
        Ok(Leaf::Scalar(value).into())
    }
}
