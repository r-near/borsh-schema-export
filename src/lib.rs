//! Export `BorshSchemaContainer` as JSON for cross-language code generation.
//!
//! JSON format is compatible with the `near-abi` crate's serialization of
//! `BorshSchemaContainer`, so output from either can be consumed interchangeably.
//!
//! # Usage
//!
//! ```rust
//! use borsh::BorshSchema;
//! use borsh_schema_export::to_json;
//!
//! #[derive(BorshSchema)]
//! struct Player {
//!     name: String,
//!     level: u8,
//! }
//!
//! let json = to_json::<Player>();
//! println!("{json}");
//! ```

use borsh::schema::{
    BorshSchemaContainer, Declaration, Definition, DiscriminantValue, Fields, VariantName,
};
use serde::ser::SerializeMap;
use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;

/// Serialize a `BorshSchemaContainer` to a JSON string.
pub fn container_to_json(container: &BorshSchemaContainer) -> String {
    let wrapper = ContainerWrapper(container);
    serde_json::to_string_pretty(&wrapper).expect("BorshSchemaContainer serialization cannot fail")
}

/// Serialize multiple `BorshSchemaContainer`s to a JSON array string.
pub fn containers_to_json(containers: &[BorshSchemaContainer]) -> String {
    let wrappers: Vec<ContainerWrapper> = containers.iter().map(ContainerWrapper).collect();
    serde_json::to_string_pretty(&wrappers).expect("BorshSchemaContainer serialization cannot fail")
}

/// Deserialize a `BorshSchemaContainer` from a JSON string.
pub fn container_from_json(json: &str) -> Result<BorshSchemaContainer, serde_json::Error> {
    serde_json::from_str::<OwnedContainerWrapper>(json).map(|w| w.into())
}

/// Deserialize multiple `BorshSchemaContainer`s from a JSON array string.
pub fn containers_from_json(json: &str) -> Result<Vec<BorshSchemaContainer>, serde_json::Error> {
    let wrappers: Vec<OwnedContainerWrapper> = serde_json::from_str(json)?;
    Ok(wrappers.into_iter().map(Into::into).collect())
}

/// Convenience: generate JSON for a single type that implements `BorshSchema`.
pub fn to_json<T: borsh::BorshSchema>() -> String {
    let container = borsh::schema::BorshSchemaContainer::for_type::<T>();
    container_to_json(&container)
}

/// Convenience: generate JSON for multiple types and return as a JSON array.
pub fn to_json_multi(containers: &[BorshSchemaContainer]) -> String {
    containers_to_json(containers)
}

// --- Serde wrappers (compatible with near-abi's JSON format) ---

struct ContainerWrapper<'a>(&'a BorshSchemaContainer);

impl<'a> Serialize for ContainerWrapper<'a> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut s = serializer.serialize_struct("BorshSchemaContainer", 2)?;
        s.serialize_field("declaration", self.0.declaration())?;
        s.serialize_field("definitions", &DefinitionsWrapper(self.0))?;
        s.end()
    }
}

struct DefinitionsWrapper<'a>(&'a BorshSchemaContainer);

impl<'a> Serialize for DefinitionsWrapper<'a> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let defs: BTreeMap<&Declaration, &Definition> = self.0.definitions().collect();
        let mut map = serializer.serialize_map(Some(defs.len()))?;
        for (k, v) in defs {
            map.serialize_entry(k, &DefinitionWrapper(v))?;
        }
        map.end()
    }
}

struct DefinitionWrapper<'a>(&'a Definition);

impl<'a> Serialize for DefinitionWrapper<'a> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct SequenceFields<'a> {
            length_width: u8,
            length_range: RangeWrapper,
            elements: &'a str,
        }

        #[derive(Serialize)]
        struct EnumFields<'a> {
            tag_width: u8,
            variants: &'a Vec<(DiscriminantValue, VariantName, Declaration)>,
        }

        #[derive(Serialize)]
        struct RangeWrapper {
            start: u64,
            end: u64,
        }

        match self.0 {
            Definition::Primitive(size) => {
                use serde::ser::SerializeMap;
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry("Primitive", size)?;
                map.end()
            }
            Definition::Sequence {
                length_width,
                length_range,
                elements,
            } => {
                use serde::ser::SerializeMap;
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry(
                    "Sequence",
                    &SequenceFields {
                        length_width: *length_width,
                        length_range: RangeWrapper {
                            start: *length_range.start(),
                            end: *length_range.end(),
                        },
                        elements,
                    },
                )?;
                map.end()
            }
            Definition::Tuple { elements } => {
                use serde::ser::SerializeMap;
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry("Tuple", elements)?;
                map.end()
            }
            Definition::Enum {
                tag_width,
                variants,
            } => {
                use serde::ser::SerializeMap;
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry(
                    "Enum",
                    &EnumFields {
                        tag_width: *tag_width,
                        variants,
                    },
                )?;
                map.end()
            }
            Definition::Struct { fields } => {
                use serde::ser::SerializeMap;
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry("Struct", &FieldsWrapper(fields))?;
                map.end()
            }
        }
    }
}

struct FieldsWrapper<'a>(&'a Fields);

impl<'a> Serialize for FieldsWrapper<'a> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            Fields::NamedFields(fields) => fields.serialize(serializer),
            Fields::UnnamedFields(fields) => fields.serialize(serializer),
            Fields::Empty => serializer.serialize_none(),
        }
    }
}

// --- Deserialization ---

#[derive(Deserialize)]
struct OwnedContainerWrapper {
    declaration: String,
    #[serde(deserialize_with = "deserialize_definitions")]
    definitions: BTreeMap<Declaration, Definition>,
}

impl From<OwnedContainerWrapper> for BorshSchemaContainer {
    fn from(w: OwnedContainerWrapper) -> Self {
        BorshSchemaContainer::new(w.declaration, w.definitions)
    }
}

fn deserialize_definitions<'de, D>(
    deserializer: D,
) -> Result<BTreeMap<Declaration, Definition>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw: BTreeMap<Declaration, DefinitionJson> = BTreeMap::deserialize(deserializer)?;
    raw.into_iter()
        .map(|(k, v)| {
            v.try_into_definition()
                .map(|d| (k, d))
                .map_err(de::Error::custom)
        })
        .collect()
}

#[derive(Deserialize)]
enum DefinitionJson {
    Primitive(u8),
    Sequence {
        length_width: u8,
        length_range: RangeJson,
        elements: Declaration,
    },
    Tuple(Vec<Declaration>),
    Enum {
        tag_width: u8,
        variants: Vec<(DiscriminantValue, VariantName, Declaration)>,
    },
    Struct(FieldsJson),
}

#[derive(Deserialize)]
struct RangeJson {
    start: u64,
    end: u64,
}

impl DefinitionJson {
    fn try_into_definition(self) -> Result<Definition, String> {
        Ok(match self {
            Self::Primitive(size) => Definition::Primitive(size),
            Self::Sequence {
                length_width,
                length_range,
                elements,
            } => Definition::Sequence {
                length_width,
                length_range: length_range.start..=length_range.end,
                elements,
            },
            Self::Tuple(elements) => Definition::Tuple { elements },
            Self::Enum {
                tag_width,
                variants,
            } => Definition::Enum {
                tag_width,
                variants,
            },
            Self::Struct(fields) => Definition::Struct {
                fields: fields.into_fields(),
            },
        })
    }
}

/// Untagged deserialization for Fields — matches near-abi's format:
/// - Named: `[["name", "type"], ...]`
/// - Unnamed: `["type", ...]`
/// - Empty: `null`
#[derive(Deserialize)]
#[serde(untagged)]
enum FieldsJson {
    Named(Vec<(String, String)>),
    Unnamed(Vec<String>),
    Empty,
}

impl FieldsJson {
    fn into_fields(self) -> Fields {
        match self {
            // Distinguish named vs unnamed by checking if we got tuples or strings.
            // serde tries Named first (Vec<(String,String)>), then Unnamed (Vec<String>).
            Self::Named(fields) if fields.is_empty() => Fields::Empty,
            Self::Named(fields) => Fields::NamedFields(fields),
            Self::Unnamed(fields) if fields.is_empty() => Fields::Empty,
            Self::Unnamed(fields) => Fields::UnnamedFields(fields),
            Self::Empty => Fields::Empty,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use borsh::BorshSchema;

    #[derive(BorshSchema)]
    struct Pair {
        first: u32,
        second: u32,
    }

    #[derive(BorshSchema)]
    struct TuplePair(u32, u32);

    #[derive(BorshSchema)]
    struct Unit;

    #[derive(BorshSchema)]
    enum Either {
        Left(u32),
        Right(u32),
    }

    #[derive(BorshSchema)]
    struct Player {
        name: String,
        level: u8,
        scores: Vec<u32>,
        position: Option<(f64, f64)>,
        inventory: std::collections::HashMap<String, u32>,
    }

    #[test]
    fn test_named_struct() {
        let json = to_json::<Pair>();
        insta::assert_snapshot!(json);

        let roundtrip = container_from_json(&json).unwrap();
        assert_eq!(roundtrip.declaration(), "Pair");
    }

    #[test]
    fn test_unnamed_struct() {
        let json = to_json::<TuplePair>();
        insta::assert_snapshot!(json);

        let roundtrip = container_from_json(&json).unwrap();
        assert_eq!(roundtrip.declaration(), "TuplePair");
    }

    #[test]
    fn test_unit_struct() {
        let json = to_json::<Unit>();
        insta::assert_snapshot!(json);

        let roundtrip = container_from_json(&json).unwrap();
        assert_eq!(roundtrip.declaration(), "Unit");
    }

    #[test]
    fn test_enum() {
        let json = to_json::<Either>();
        insta::assert_snapshot!(json);

        let roundtrip = container_from_json(&json).unwrap();
        assert_eq!(roundtrip.declaration(), "Either");
    }

    #[test]
    fn test_complex_type() {
        let json = to_json::<Player>();
        insta::assert_snapshot!(json);

        let roundtrip = container_from_json(&json).unwrap();
        assert_eq!(roundtrip.declaration(), "Player");
    }

    #[test]
    fn test_array_type() {
        let json = to_json::<[u32; 5]>();
        insta::assert_snapshot!(json);

        let roundtrip = container_from_json(&json).unwrap();
        assert_eq!(roundtrip.declaration(), "[u32; 5]");
    }

    #[test]
    fn test_tuple_type() {
        let json = to_json::<(u32, String)>();
        insta::assert_snapshot!(json);
    }

    #[test]
    fn test_multi() {
        let containers = vec![
            BorshSchemaContainer::for_type::<Pair>(),
            BorshSchemaContainer::for_type::<Either>(),
        ];
        let json = to_json_multi(&containers);
        let roundtrip = containers_from_json(&json).unwrap();
        assert_eq!(roundtrip.len(), 2);
        assert_eq!(roundtrip[0].declaration(), "Pair");
        assert_eq!(roundtrip[1].declaration(), "Either");
    }
}
