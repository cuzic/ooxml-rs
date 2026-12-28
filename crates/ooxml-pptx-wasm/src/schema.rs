//! JSON Schema of the deck plan, generated from the plan types (ADR-0037 §1).
//!
//! Each plan object is defined once, in `plan.rs`, by `plan_struct`,
//! `plan_string_enum` or `plan_tagged_enum`: the macro emits both the serde
//! type and its `Schema` impl, so field names, types, wire names and required
//! lists cannot drift from the declarations. Scalar ranges flow from the
//! `Number` const generics and token enums from `EnumType::VALUES`. Scalar
//! format patterns mirror the same-file validation cited on each constant.
//! Checks that need the deck or relate several fields (placeholder
//! resolution, the color exactly-one rule) stay in validation and are not
//! encoded here.
//!
//! The committed `packages/pptx/test/plan.schema.json` is this schema; `cargo
//! xtask pptxgenjs-schema --check` fails when it drifts.

use ooxml_core::EnumType;
use serde_json::{Map, Value, json};

use crate::plan::{Created, Number, Plan, Rgb, Sha256, Token, Version, PLAN_VERSION};

/// JSON Schema fragment of one plan type.
pub trait Schema {
    fn schema() -> Value;
}

/// Shape of `timestamp` input: 20 characters, digits around fixed separators.
const CREATED_PATTERN: &str = "^\\d{4}-\\d{2}-\\d{2}T\\d{2}:\\d{2}:\\d{2}Z$";
/// `parse` requires 64 lowercase hex digits for the base fingerprint.
const SHA256_PATTERN: &str = "^[0-9a-f]{64}$";
/// `Color::spec` requires six hex digits.
const RGB_PATTERN: &str = "^[0-9A-Fa-f]{6}$";

/// A `deny_unknown_fields` struct: fixed properties, no extras.
pub(crate) fn object(properties: Vec<(&str, Value)>, required: &[&str]) -> Value {
    let mut props = Map::new();
    for (key, value) in properties {
        props.insert(key.to_owned(), value);
    }
    let mut map = Map::new();
    map.insert("type".to_owned(), json!("object"));
    map.insert("properties".to_owned(), Value::Object(props));
    if !required.is_empty() {
        map.insert("required".to_owned(), json!(required));
    }
    map.insert("additionalProperties".to_owned(), json!(false));
    Value::Object(map)
}

/// The schema of an `Option<T>` field: `T` or null. Serde accepts an explicit
/// null for every `Option` field and treats a missing one as `None`. A sibling
/// `enum` still constrains null in JSON Schema, so null joins it too.
pub(crate) fn opt(inner: Value) -> Value {
    let Value::Object(mut map) = inner else { unreachable!("plan schemas are objects") };
    match map.get_mut("anyOf") {
        Some(Value::Array(options)) => options.push(json!({"type": "null"})),
        _ => {
            let ty = map.remove("type").expect("plan schemas are typed");
            let mut types = match ty {
                Value::String(one) => vec![json!(one)],
                Value::Array(many) => many,
                _ => unreachable!("plan schemas are typed"),
            };
            types.push(json!("null"));
            map.insert("type".to_owned(), Value::Array(types));
            if let Some(Value::Array(values)) = map.get_mut("enum") {
                values.push(Value::Null);
            }
        }
    }
    Value::Object(map)
}

/// One branch of an externally tagged enum: an object with exactly one key.
pub(crate) fn variant(wire: &str, inner: Value) -> Value {
    object(vec![(wire, inner)], &[wire])
}

impl<const MIN: i64, const MAX: i64> Schema for Number<MIN, MAX> {
    fn schema() -> Value {
        json!({"type": "integer", "minimum": MIN, "maximum": MAX})
    }
}

impl<T: EnumType> Schema for Token<T> {
    fn schema() -> Value {
        json!({"type": "string", "enum": T::VALUES})
    }
}

impl Schema for bool {
    fn schema() -> Value {
        json!({"type": "boolean"})
    }
}

impl Schema for String {
    fn schema() -> Value {
        json!({"type": "string"})
    }
}

impl Schema for u32 {
    fn schema() -> Value {
        json!({"type": "integer", "minimum": 0, "maximum": u32::MAX})
    }
}

impl Schema for usize {
    fn schema() -> Value {
        json!({"type": "integer", "minimum": 0})
    }
}

impl<T: Schema> Schema for Vec<T> {
    fn schema() -> Value {
        json!({"type": "array", "items": T::schema()})
    }
}

impl<T: Schema, const N: usize> Schema for [T; N] {
    fn schema() -> Value {
        json!({"type": "array", "items": T::schema(), "minItems": N, "maxItems": N})
    }
}

impl Schema for Version {
    fn schema() -> Value {
        json!({"type": "integer", "const": PLAN_VERSION})
    }
}

impl Schema for Created {
    fn schema() -> Value {
        json!({"type": "string", "pattern": CREATED_PATTERN})
    }
}

impl Schema for Sha256 {
    fn schema() -> Value {
        json!({"type": "string", "pattern": SHA256_PATTERN})
    }
}

impl Schema for Rgb {
    fn schema() -> Value {
        json!({"type": "string", "pattern": RGB_PATTERN})
    }
}

/// The JSON Schema of the version 1 deck plan as a value.
pub fn plan_schema() -> Value {
    let Value::Object(mut root) = Plan::schema() else { unreachable!("plan schemas are objects") };
    root.insert("$schema".to_owned(), json!("https://json-schema.org/draft/2020-12/schema"));
    root.insert("title".to_owned(), json!("Deck plan v1 (ooxml-pptx-wasm)"));
    Value::Object(root)
}

/// The committed `plan.schema.json` bytes: pretty JSON with a trailing newline.
pub fn plan_schema_json() -> String {
    format!("{}\n", serde_json::to_string_pretty(&plan_schema()).expect("schema serializes"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{Fill, Fit, Wrap};

    #[test]
    fn top_level_shape() {
        let schema = plan_schema();
        assert_eq!(schema["$schema"], json!("https://json-schema.org/draft/2020-12/schema"));
        assert_eq!(schema["type"], json!("object"));
        assert_eq!(schema["additionalProperties"], json!(false));
        let required = schema["required"].as_array().unwrap();
        for key in ["version", "base", "created", "presentation", "slides"] {
            assert!(required.contains(&json!(key)), "{key}");
        }
        // `base` has no serde default: the key is required but may be null.
        assert!(schema["properties"]["base"]["type"].as_array().unwrap().contains(&json!("null")));
    }

    #[test]
    fn version_is_pinned() {
        assert_eq!(PLAN_VERSION, 1);
        assert_eq!(
            plan_schema()["properties"]["version"],
            json!({"type": "integer", "const": 1})
        );
    }

    #[test]
    fn token_enums_come_from_ooxml_vocabularies() {
        let schema = plan_schema();
        let at = |pointer: &str| schema.pointer(pointer).unwrap().as_array().unwrap().clone();
        let objects = "/properties/slides/items/properties/objects/items/properties";
        assert!(at(&format!("{objects}/geometry/properties/preset/enum")).contains(&json!("rect")));
        assert!(at(&format!("{objects}/geometry/properties/preset/enum")).contains(&json!("ellipse")));
        assert!(at(&format!("{objects}/placeholder/properties/type/enum")).contains(&json!("title")));
        assert!(at(&format!("{objects}/body/properties/anchor/enum")).contains(&json!("ctr")));
        let runs = format!("{objects}/paragraphs/items/properties/runs/items/properties");
        assert!(at(&format!("{objects}/paragraphs/items/properties/align/enum")).contains(&json!("l")));
        assert!(at(&format!("{runs}/u/enum")).contains(&json!("sng")));
        assert!(at(&format!("{runs}/color/properties/scheme/enum")).contains(&json!("accent1")));
        assert_eq!(
            at(&format!("{objects}/body/properties/wrap/enum")),
            [json!("square"), json!("none"), Value::Null]
        );
        assert_eq!(
            at(&format!("{objects}/body/properties/autofit/enum")),
            [json!("none"), json!("normal"), json!("shape"), Value::Null]
        );
    }

    #[test]
    fn manual_string_enums_deserialize() {
        let schema = plan_schema();
        let body = "/properties/slides/items/properties/objects/items/properties/body/properties";
        for value in schema.pointer(&format!("{body}/wrap/enum")).unwrap().as_array().unwrap() {
            serde_json::from_value::<Option<Wrap>>(value.clone()).unwrap();
        }
        for value in schema.pointer(&format!("{body}/autofit/enum")).unwrap().as_array().unwrap() {
            serde_json::from_value::<Option<Fit>>(value.clone()).unwrap();
        }
    }

    #[test]
    fn optional_enums_accept_explicit_null() {
        use ooxml_schema::dml;
        // Serde decodes an explicit null as `None` for every `Option` field,
        // whether the inner type is a hand-written string enum or a token enum.
        assert!(serde_json::from_value::<Option<Wrap>>(Value::Null).unwrap().is_none());
        assert!(
            serde_json::from_value::<Option<Token<dml::TextAnchoringTypeValues>>>(Value::Null)
                .unwrap()
                .is_none()
        );
        // `enum` still constrains null in JSON Schema, so `opt` adds it there.
        for schema in [Wrap::schema(), Token::<dml::TextAnchoringTypeValues>::schema()] {
            let field = opt(schema);
            assert!(field["type"].as_array().unwrap().contains(&json!("null")));
            assert!(field["enum"].as_array().unwrap().contains(&Value::Null));
        }
    }

    #[test]
    fn numeric_ranges_match_the_types() {
        let schema = plan_schema();
        let at = |pointer: &str| schema.pointer(pointer).unwrap().clone();
        let objects = "/properties/slides/items/properties/objects/items/properties";
        assert_eq!(
            at(&format!("{objects}/rect/properties/x")),
            json!({"type": "integer", "minimum": -27_273_042_329_600i64, "maximum": 27_273_042_316_900i64})
        );
        assert_eq!(
            at("/properties/presentation/properties/slideSize/properties/cx"),
            json!({"type": "integer", "minimum": 914400, "maximum": 51_206_400})
        );
        let runs = format!("{objects}/paragraphs/items/properties/runs/items/properties");
        assert_eq!(at(&format!("{runs}/sz/minimum")), json!(100));
        assert_eq!(at(&format!("{runs}/sz/maximum")), json!(400000));
        assert_eq!(at(&format!("{objects}/paragraphs/items/properties/level/maximum")), json!(8));
        assert_eq!(at(&format!("{objects}/line/properties/w/maximum")), json!(20_116_800));
        assert_eq!(at(&format!("{runs}/color/properties/alpha/maximum")), json!(100000));
        let insets = format!("{objects}/body/properties/insets");
        assert_eq!(at(&format!("{insets}/minItems")), json!(4));
        assert_eq!(at(&format!("{insets}/maxItems")), json!(4));
        assert_eq!(at(&format!("{insets}/items/maximum")), json!(2_147_483_647));
        assert_eq!(at(&format!("{objects}/placeholder/properties/idx/maximum")), json!(4_294_967_295u32));
    }

    #[test]
    fn fill_is_exactly_one_variant_or_null() {
        assert_eq!(Fill::schema()["anyOf"].as_array().unwrap().len(), 2);
        let field = plan_schema()
            .pointer("/properties/slides/items/properties/objects/items/properties/fill")
            .unwrap()
            .clone();
        assert_eq!(field["anyOf"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn serde_wire_names_match_the_schema() {
        // Every required key must be rejected when missing, and every optional
        // or defaulted key must be accepted when missing; both verdicts come
        // from the generated schema and from serde independently.
        let schema = plan_schema();
        let objects = "/properties/slides/items/properties/objects/items";
        let shape: serde_json::Value = serde_json::from_str(
            r#"{"kind":"shape","name":"S","rect":{"x":0,"y":0,"cx":1,"cy":1},
            "geometry":{"preset":"rect"},"textBox":false,"fill":{"none":true},
            "line":{"w":12700,"solid":{"rgb":"000000"}},
            "body":{"anchor":"ctr","insets":[1,2,3,4],"wrap":"square","autofit":"none"},
            "paragraphs":[{"align":"l","level":1,"runs":[{"text":"t"}]}]}"#,
        )
        .unwrap();
        let properties = schema.pointer(&format!("{objects}/properties")).unwrap().as_object().unwrap();
        let required = schema.pointer(&format!("{objects}/required")).unwrap().as_array().unwrap();
        for key in properties.keys() {
            let mut missing = shape.as_object().unwrap().clone();
            missing.remove(key);
            let value = serde_json::Value::Object(missing);
            let accepted = serde_json::from_value::<crate::plan::Shape>(value).is_ok();
            assert_eq!(accepted, !required.contains(&serde_json::Value::String(key.clone())), "{key}");
        }
    }
}
