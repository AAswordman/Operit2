//! Direct Serde conversion matching the Link MessagePack data model.
use crate::CoreValue;
use serde::de::{self, IntoDeserializer, Visitor};
use serde::ser::{self, SerializeMap, SerializeSeq};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;

type Error = de::value::Error;
pub(crate) fn to_value(value: impl Serialize) -> Result<CoreValue, Error> {
    crate::codec::captureLinkBuffers(|| owned(&value)).0
}
pub(crate) fn from_value<T: de::DeserializeOwned>(value: CoreValue) -> Result<T, Error> {
    match value {
        CoreValue::Snapshot(snapshot) => crate::codec::decodeLinkOwned(snapshot.payload()
            .map_err(|error| de::Error::custom(error.to_string()))?)
            .map_err(|error| de::Error::custom(error.to_string())),
        value => T::deserialize(value),
    }
}
fn error(message: &str) -> Error {
    de::Error::custom(message)
}

/// Encodes a standalone subtree without a comparison base.
fn owned<T: ?Sized + Serialize>(value: &T) -> Result<CoreValue, Error> {
    value
        .serialize(ValueSerializer(None))?
        .ok_or_else(|| error("missing Link value"))
}

/// Tracks borrowed field names until a changed path actually needs encoding.
enum Segment {
    Field(&'static str),
    Index(usize),
}

#[derive(Default)]
struct Changes {
    path: Vec<Segment>,
    visited: Vec<&'static str>,
    operations: Vec<CoreValue>,
}

impl Changes {
    /// Allocates wire path segments only for changed values.
    fn path(&self) -> Vec<CoreValue> {
        self.path
            .iter()
            .map(|item| match item {
                Segment::Field(key) => CoreValue::String((*key).to_owned()),
                Segment::Index(i) => CoreValue::Unsigned(*i as u64),
            })
            .collect()
    }

    /// Compares an existing subtree or emits one complete insertion.
    fn visit<T: ?Sized + Serialize>(
        &mut self,
        base: Option<&CoreValue>,
        value: &T,
    ) -> Result<(), Error> {
        if let Some(base) = base {
            if let Some(next) = value.serialize(ValueSerializer(Some((base, self))))? {
                if base != &next {
                    let mut path = self.path();
                    crate::protocol::collectCoreValueDelta(
                        base,
                        &next,
                        &mut path,
                        &mut self.operations,
                    );
                }
            }
        } else {
            let next = owned(value)?;
            self.operation("set", &self.path(), Some(&next));
        }
        Ok(())
    }

    /// Records a structural edit using the shared Link operation format.
    fn operation(&mut self, name: &str, path: &[CoreValue], value: Option<&CoreValue>) {
        crate::protocol::appendCoreDeltaOperation(&mut self.operations, name, path, value);
    }
}

/// Leaves the retained base untouched until the complete serialization succeeds.
pub(crate) fn changes(base: &CoreValue, value: impl Serialize) -> Result<Vec<CoreValue>, Error> {
    let mut changes = Changes::default();
    crate::codec::captureLinkBuffers(|| changes.visit(Some(base), &value)).0?;
    Ok(changes.operations)
}

/// None as output means the subtree was compared directly against its retained base.
struct ValueSerializer<'a>(Option<(&'a CoreValue, &'a mut Changes)>);
impl<'a> Serializer for ValueSerializer<'a> {
    type Ok = Option<CoreValue>;
    type Error = Error;
    type SerializeSeq = Sequence<'a>;
    type SerializeTuple = Sequence<'a>;
    type SerializeTupleStruct = Sequence<'a>;
    type SerializeTupleVariant = Sequence<'a>;
    type SerializeMap = Mapping<'a>;
    type SerializeStruct = Mapping<'a>;
    type SerializeStructVariant = Mapping<'a>;
    fn is_human_readable(&self) -> bool {
        false
    }
    fn serialize_bool(self, v: bool) -> Result<Self::Ok, Error> {
        Ok(Some(CoreValue::Bool(v)))
    }
    fn serialize_i64(self, v: i64) -> Result<Self::Ok, Error> {
        Ok(Some(if v >= 0 {
            CoreValue::Unsigned(v as u64)
        } else {
            CoreValue::Signed(v)
        }))
    }
    fn serialize_u64(self, v: u64) -> Result<Self::Ok, Error> {
        Ok(Some(CoreValue::Unsigned(v)))
    }
    fn serialize_f64(self, v: f64) -> Result<Self::Ok, Error> {
        Ok(Some(CoreValue::Float(v)))
    }
    fn serialize_f32(self, v: f32) -> Result<Self::Ok, Error> {
        self.serialize_f64(v as f64)
    }
    fn serialize_str(self, v: &str) -> Result<Self::Ok, Error> {
        if matches!(self.0, Some((CoreValue::String(old), _)) if old == v) {
            return Ok(None);
        }
        Ok(Some(CoreValue::String(v.to_owned())))
    }
    fn serialize_char(self, v: char) -> Result<Self::Ok, Error> {
        self.serialize_str(v.encode_utf8(&mut [0; 4]))
    }
    fn serialize_bytes(self, v: &[u8]) -> Result<Self::Ok, Error> {
        if matches!(self.0, Some((CoreValue::Bytes(old), _)) if old.as_ref() == v) {
            return Ok(None);
        }
        Ok(Some(CoreValue::Bytes(crate::CoreBytes::copy_from_slice(v))))
    }
    fn serialize_i128(self, v: i128) -> Result<Self::Ok, Error> {
        self.serialize_bytes(&v.to_be_bytes())
    }
    fn serialize_u128(self, v: u128) -> Result<Self::Ok, Error> {
        self.serialize_bytes(&v.to_be_bytes())
    }
    fn serialize_none(self) -> Result<Self::Ok, Error> {
        Ok(Some(CoreValue::Null))
    }
    fn serialize_some<T: ?Sized + Serialize>(self, v: &T) -> Result<Self::Ok, Error> {
        v.serialize(self)
    }
    fn serialize_unit(self) -> Result<Self::Ok, Error> {
        Ok(Some(CoreValue::Null))
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<Self::Ok, Error> {
        Ok(Some(CoreValue::List(vec![])))
    }
    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
    ) -> Result<Self::Ok, Error> {
        self.serialize_str(variant)
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        name: &'static str,
        v: &T,
    ) -> Result<Self::Ok, Error> {
        if name == "_ExtStruct" {
            let CoreValue::List(parts) = owned(v)? else {
                return Err(error("Invalid shared buffer extension"));
            };
            let [tag, CoreValue::Bytes(reference)] = parts.as_slice() else {
                return Err(error("Invalid shared buffer extension"));
            };
            if !matches!(
                tag,
                CoreValue::Signed(0x42 | 0x43) | CoreValue::Unsigned(0x42 | 0x43)
            ) || reference.len() != 24
            {
                return Err(error("Invalid shared buffer extension"));
            }
            let number = |offset| {
                usize::try_from(u64::from_be_bytes(
                    reference[offset..offset + 8].try_into().unwrap(),
                ))
                .map_err(|_| error("Shared buffer address overflow"))
            };
            let bytes = crate::codec::retain_encoded_buffer(number(0)?, number(8)?, number(16)?)
                .map_err(error)?;
            return if matches!(tag, CoreValue::Signed(0x43) | CoreValue::Unsigned(0x43)) {
                crate::CoreLinkSnapshot::new(bytes)
                    .map(|snapshot| Some(CoreValue::Snapshot(snapshot)))
                    .map_err(|e| error(&e.to_string()))
            } else {
                Ok(Some(CoreValue::Bytes(bytes)))
            };
        }
        v.serialize(self)
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        v: &T,
    ) -> Result<Self::Ok, Error> {
        Ok(Some(wrap(Some(variant), owned(v)?)))
    }
    fn serialize_seq(self, len: Option<usize>) -> Result<Sequence<'a>, Error> {
        let comparing = match self.0 {
            Some((CoreValue::List(items), changes)) => Some((items.as_slice(), changes)),
            _ => None,
        };
        Ok(Sequence {
            values: if comparing.is_some() {
                Vec::new()
            } else {
                Vec::with_capacity(len.unwrap_or(0))
            },
            comparing,
            index: 0,
            variant: None,
        })
    }
    fn serialize_tuple(self, len: usize) -> Result<Sequence<'a>, Error> {
        self.serialize_seq(Some(len))
    }
    fn serialize_tuple_struct(self, _: &'static str, len: usize) -> Result<Sequence<'a>, Error> {
        self.serialize_seq(Some(len))
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<Sequence<'a>, Error> {
        Ok(Sequence {
            values: Vec::with_capacity(len),
            comparing: None,
            index: 0,
            variant: Some(variant),
        })
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Mapping<'a>, Error> {
        Ok(Mapping {
            values: BTreeMap::new(),
            comparing: None,
            key: None,
            variant: None,
        })
    }
    fn serialize_struct(self, _: &'static str, len: usize) -> Result<Mapping<'a>, Error> {
        let mut map = ValueSerializer(None).serialize_map(Some(len))?;
        if let Some((CoreValue::Map(fields), changes)) = self.0 {
            let start = changes.visited.len();
            map.comparing = Some(StructComparison {
                fields,
                changes,
                start,
            });
        }
        Ok(map)
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        _: usize,
    ) -> Result<Mapping<'a>, Error> {
        Ok(Mapping {
            values: BTreeMap::new(),
            comparing: None,
            key: None,
            variant: Some(variant),
        })
    }
    fn serialize_i8(self, v: i8) -> Result<Self::Ok, Error> {
        self.serialize_i64(v as i64)
    }
    fn serialize_i16(self, v: i16) -> Result<Self::Ok, Error> {
        self.serialize_i64(v as i64)
    }
    fn serialize_i32(self, v: i32) -> Result<Self::Ok, Error> {
        self.serialize_i64(v as i64)
    }
    fn serialize_u8(self, v: u8) -> Result<Self::Ok, Error> {
        self.serialize_u64(v as u64)
    }
    fn serialize_u16(self, v: u16) -> Result<Self::Ok, Error> {
        self.serialize_u64(v as u64)
    }
    fn serialize_u32(self, v: u32) -> Result<Self::Ok, Error> {
        self.serialize_u64(v as u64)
    }
}
fn wrap(variant: Option<&str>, value: CoreValue) -> CoreValue {
    match variant {
        None => value,
        Some(name) => CoreValue::Map(BTreeMap::from([(name.to_owned(), value)])),
    }
}
struct Sequence<'a> {
    comparing: Option<(&'a [CoreValue], &'a mut Changes)>,
    index: usize,
    values: Vec<CoreValue>,
    variant: Option<&'static str>,
}
impl SerializeSeq for Sequence<'_> {
    type Ok = Option<CoreValue>;
    type Error = Error;
    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Error> {
        if let Some((items, changes)) = &mut self.comparing {
            changes.path.push(Segment::Index(self.index));
            changes.visit(items.get(self.index), value)?;
            changes.path.pop();
            self.index += 1;
        } else {
            self.values.push(owned(value)?);
        }
        Ok(())
    }
    fn end(self) -> Result<Self::Ok, Error> {
        if let Some((items, changes)) = self.comparing {
            for index in (self.index..items.len()).rev() {
                changes.path.push(Segment::Index(index));
                changes.operation("remove", &changes.path(), None);
                changes.path.pop();
            }
            return Ok(None);
        }
        Ok(Some(wrap(self.variant, CoreValue::List(self.values))))
    }
}
impl ser::SerializeTuple for Sequence<'_> {
    type Ok = Option<CoreValue>;
    type Error = Error;
    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Error> {
        SerializeSeq::serialize_element(self, value)
    }
    fn end(self) -> Result<Self::Ok, Error> {
        SerializeSeq::end(self)
    }
}
impl ser::SerializeTupleStruct for Sequence<'_> {
    type Ok = Option<CoreValue>;
    type Error = Error;
    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Error> {
        SerializeSeq::serialize_element(self, value)
    }
    fn end(self) -> Result<Self::Ok, Error> {
        SerializeSeq::end(self)
    }
}
impl ser::SerializeTupleVariant for Sequence<'_> {
    type Ok = Option<CoreValue>;
    type Error = Error;
    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Error> {
        SerializeSeq::serialize_element(self, value)
    }
    fn end(self) -> Result<Self::Ok, Error> {
        SerializeSeq::end(self)
    }
}
/// Shares a scratch stack across sibling structs, including optional fields.
struct StructComparison<'a> {
    fields: &'a BTreeMap<String, CoreValue>,
    changes: &'a mut Changes,
    start: usize,
}

struct Mapping<'a> {
    comparing: Option<StructComparison<'a>>,
    values: BTreeMap<String, CoreValue>,
    key: Option<String>,
    variant: Option<&'static str>,
}
impl SerializeMap for Mapping<'_> {
    type Ok = Option<CoreValue>;
    type Error = Error;
    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), Error> {
        match owned(key)? {
            CoreValue::String(key) => {
                self.key = Some(key);
                Ok(())
            }
            _ => Err(error("Link map keys must be strings")),
        }
    }
    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Error> {
        let key = self.key.take().ok_or_else(|| error("missing map key"))?;
        self.values.insert(key, owned(value)?);
        Ok(())
    }
    fn end(self) -> Result<Self::Ok, Error> {
        if let Some(StructComparison {
            fields,
            changes,
            start,
        }) = self.comparing
        {
            let visited = &changes.visited[start..];
            for key in fields.keys().filter(|key| !visited.contains(&key.as_str())) {
                let mut path = changes.path();
                path.push(CoreValue::String(key.clone()));
                crate::protocol::appendCoreDeltaOperation(
                    &mut changes.operations,
                    "remove",
                    &path,
                    None,
                );
            }
            changes.visited.truncate(start);
            return Ok(None);
        }
        Ok(Some(wrap(self.variant, CoreValue::Map(self.values))))
    }
}
impl ser::SerializeStruct for Mapping<'_> {
    type Ok = Option<CoreValue>;
    type Error = Error;
    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Error> {
        if let Some(StructComparison {
            fields, changes, ..
        }) = &mut self.comparing
        {
            changes.visited.push(key);
            changes.path.push(Segment::Field(key));
            changes.visit(fields.get(key), value)?;
            changes.path.pop();
        } else {
            self.values.insert(key.to_owned(), owned(value)?);
        }
        Ok(())
    }
    fn end(self) -> Result<Self::Ok, Error> {
        SerializeMap::end(self)
    }
}
impl ser::SerializeStructVariant for Mapping<'_> {
    type Ok = Option<CoreValue>;
    type Error = Error;
    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Error> {
        self.values.insert(key.to_owned(), owned(value)?);
        Ok(())
    }
    fn end(self) -> Result<Self::Ok, Error> {
        SerializeMap::end(self)
    }
}

impl<'de> IntoDeserializer<'de, Error> for CoreValue {
    type Deserializer = Self;
    fn into_deserializer(self) -> Self {
        self
    }
}
#[cfg(not(feature = "compact-codec"))]
impl<'de> Deserializer<'de> for CoreValue {
    type Error = Error;
    fn is_human_readable(&self) -> bool {
        false
    }
    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self {
            CoreValue::Snapshot(snapshot) => snapshot
                .materialize()
                .map_err(|error| de::Error::custom(error.to_string()))?
                .deserialize_any(visitor),
            CoreValue::Null => visitor.visit_unit(),
            CoreValue::Bool(v) => visitor.visit_bool(v),
            CoreValue::Signed(v) if v >= 0 => visitor.visit_u64(v as u64),
            CoreValue::Signed(v) => visitor.visit_i64(v),
            CoreValue::Unsigned(v) => visitor.visit_u64(v),
            CoreValue::Float(v) => visitor.visit_f64(v),
            CoreValue::String(v) => visitor.visit_string(v),
            CoreValue::Bytes(v) => visitor.visit_bytes(&v),
            CoreValue::List(v) => {
                let mut seq = de::value::SeqDeserializer::new(v.into_iter());
                let result = visitor.visit_seq(&mut seq)?;
                seq.end()?;
                Ok(result)
            }
            CoreValue::Map(v) => {
                let mut map = de::value::MapDeserializer::new(v.into_iter());
                let result = visitor.visit_map(&mut map)?;
                map.end()?;
                Ok(result)
            }
        }
    }
    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self
            .materialize()
            .map_err(|error| de::Error::custom(error.to_string()))?
        {
            CoreValue::Null => visitor.visit_none(),
            v => visitor.visit_some(v),
        }
    }
    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        visitor: V,
    ) -> Result<V::Value, Error> {
        visitor.visit_newtype_struct(self)
    }
    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        visitor: V,
    ) -> Result<V::Value, Error> {
        match self
            .materialize()
            .map_err(|error| de::Error::custom(error.to_string()))?
        {
            CoreValue::List(v) if v.is_empty() => visitor.visit_unit(),
            v => v.deserialize_any(visitor),
        }
    }
    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _: &'static str,
        _: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        match self
            .materialize()
            .map_err(|error| de::Error::custom(error.to_string()))?
        {
            CoreValue::String(name) => {
                visitor.visit_enum(de::value::StringDeserializer::<Error>::new(name))
            }
            CoreValue::Map(v) if v.len() == 1 => {
                let (name, value) = v.into_iter().next().unwrap();
                visitor.visit_enum(ValueEnum(name, value))
            }
            _ => Err(error("expected enum string or single-entry map")),
        }
    }
    fn deserialize_i128<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self
            .materialize()
            .map_err(|error| de::Error::custom(error.to_string()))?
        {
            CoreValue::Signed(v) => visitor.visit_i128(v as i128),
            CoreValue::Unsigned(v) => visitor.visit_i128(v as i128),
            CoreValue::Bytes(v) => visitor.visit_i128(i128::from_be_bytes(
                v.as_ref()
                    .try_into()
                    .map_err(|_| error("expected 16 bytes"))?,
            )),
            _ => Err(error("expected binary i128")),
        }
    }
    fn deserialize_u128<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self
            .materialize()
            .map_err(|error| de::Error::custom(error.to_string()))?
        {
            CoreValue::Signed(v) => visitor.visit_u128(v as i128 as u128),
            CoreValue::Unsigned(v) => visitor.visit_u128(v as u128),
            CoreValue::Bytes(v) => visitor.visit_u128(u128::from_be_bytes(
                v.as_ref()
                    .try_into()
                    .map_err(|_| error("expected 16 bytes"))?,
            )),
            _ => Err(error("expected binary u128")),
        }
    }
    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self {
            CoreValue::Bytes(v) => {
                let mut seq = de::value::SeqDeserializer::new(v.iter().copied());
                let result = visitor.visit_seq(&mut seq)?;
                seq.end()?;
                Ok(result)
            }
            v => v.deserialize_any(visitor),
        }
    }
    fn deserialize_tuple<V: Visitor<'de>>(self, _: usize, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_seq(visitor)
    }
    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        _: usize,
        visitor: V,
    ) -> Result<V::Value, Error> {
        self.deserialize_seq(visitor)
    }
    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        _: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        self.deserialize_seq(visitor)
    }
    serde::forward_to_deserialize_any! { bool i8 i16 i32 i64 u8 u16 u32 u64 f32 f64 char str string bytes byte_buf unit map identifier ignored_any }
}
struct ValueEnum(String, CoreValue);
impl<'de> de::EnumAccess<'de> for ValueEnum {
    type Error = Error;
    type Variant = CoreValue;
    fn variant_seed<V: de::DeserializeSeed<'de>>(
        self,
        seed: V,
    ) -> Result<(V::Value, CoreValue), Error> {
        Ok((
            seed.deserialize(de::value::StringDeserializer::<Error>::new(self.0))?,
            self.1,
        ))
    }
}
impl<'de> de::VariantAccess<'de> for CoreValue {
    type Error = Error;
    fn unit_variant(self) -> Result<(), Error> {
        Deserialize::deserialize(self)
    }
    fn newtype_variant_seed<T: de::DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value, Error> {
        seed.deserialize(self)
    }
    fn tuple_variant<V: Visitor<'de>>(self, len: usize, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_tuple(len, visitor)
    }
    fn struct_variant<V: Visitor<'de>>(
        self,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        self.deserialize_struct("", fields, visitor)
    }
}

#[cfg(feature = "compact-codec")]
#[path = "compact_value_codec.rs"]
mod compact;
