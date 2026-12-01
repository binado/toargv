use std::fmt;
use std::marker::PhantomData;

use serde::de::value::{MapAccessDeserializer, SeqAccessDeserializer};
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::Number;

use crate::style::{Assign, BoolStyle, Flag, ListStyle};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Opt {
    Bare(Leaf),
    Styled(Styled),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Styled {
    pub(crate) value: Leaf,
    pub(crate) list: Option<ListStyle>,
    pub(crate) bool: Option<BoolStyle>,
    pub(crate) assign: Option<Assign>,
    pub(crate) flag: Option<Flag>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Leaf {
    Null,
    Scalar(Scalar),
    List(Vec<Scalar>),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(untagged)]
pub(crate) enum Scalar {
    Text(Positional),
    Bool(bool),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(untagged)]
pub(crate) enum Positional {
    String(String),
    Number(Number),
}

impl fmt::Display for Scalar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(value) => value.fmt(f),
            Self::Bool(value) => value.fmt(f),
        }
    }
}

impl fmt::Display for Positional {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::String(value) => value.fmt(f),
            Self::Number(value) => value.fmt(f),
        }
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
        Err(de::Error::custom("expected a scalar or flat list"))
    }
}

struct LeafVisitor<T>(PhantomData<T>);

impl<'de, T: ReadLeaf> Visitor<'de> for LeafVisitor<T> {
    type Value = T;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an option value")
    }

    fn visit_unit<E: de::Error>(self) -> Result<T, E> {
        Ok(Leaf::Null.into())
    }

    fn visit_bool<E: de::Error>(self, value: bool) -> Result<T, E> {
        Ok(Leaf::Scalar(Scalar::Bool(value)).into())
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<T, E> {
        Ok(Leaf::Scalar(Scalar::Text(Positional::String(value.to_owned()))).into())
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> Result<T, E> {
        self.number(value.into())
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<T, E> {
        self.number(value.into())
    }

    fn visit_f64<E: de::Error>(self, value: f64) -> Result<T, E> {
        self.number(Number::from_f64(value).ok_or_else(|| E::custom("expected a finite number"))?)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<T, A::Error> {
        Vec::deserialize(SeqAccessDeserializer::new(seq)).map(|list| Leaf::List(list).into())
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
        T::read_map(map)
    }
}

impl<T: ReadLeaf> LeafVisitor<T> {
    fn number<E: de::Error>(self, value: Number) -> Result<T, E> {
        Ok(Leaf::Scalar(Scalar::Text(Positional::Number(value))).into())
    }
}
