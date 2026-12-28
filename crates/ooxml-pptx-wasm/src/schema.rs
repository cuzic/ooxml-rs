//! JSON Schema of the deck plan, generated from the plan types (ADR-0037 §1).
//!
//! Scalar ranges flow from the `Number` const generics and token enums from
//! `EnumType::VALUES`, so a changed bound or vocabulary updates the schema
//! without further edits. Struct field lists and the `Wrap`/`Fit` string
//! enums are written out; the tests pin them against serde. Scalar format
//! patterns mirror the same-file validation cited on each constant. Checks
//! that need the deck or relate several fields (placeholder resolution, the
//! color exactly-one rule) stay in validation and are not encoded here.
//!
//! The committed `packages/pptx/test/plan.schema.json` is this schema; `cargo
//! xtask pptxgenjs-schema --check` fails when it drifts.

use ooxml_core::EnumType;
use serde_json::{Map, Value, json};

use crate::plan::{
    Alpha, Base, Body, BoxRect, Color, Coordinate, Existing, Extent, Fill, Fit, FontSize,
    Geometry, Inset, Layout, Line, LineWidth, Number, OutlineLevel, Paragraph, Placeholder, Plan,
    Props, Run, Settings, Shape, Size, Slide, SlideSize, Token, Wrap, PLAN_VERSION,
};
use ooxml_pptx::SchemeColor;
use ooxml_schema::{dml, pml};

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
fn object(properties: Vec<(&str, Value)>, required: &[&str]) -> Value {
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
/// null for every `Option` field and treats a missing one as `None`.
fn opt(inner: Value) -> Value {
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
        }
    }
    Value::Object(map)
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

impl Schema for Plan {
    fn schema() -> Value {
        object(
            vec![
                ("version", json!({"type": "integer", "const": PLAN_VERSION})),
                ("base", opt(Base::schema())),
                ("created", json!({"type": "string", "pattern": CREATED_PATTERN})),
                ("presentation", Settings::schema()),
                ("slides", Vec::<Slide>::schema()),
            ],
            &["version", "base", "created", "presentation", "slides"],
        )
    }
}

impl Schema for Base {
    fn schema() -> Value {
        object(
            vec![("sha256", json!({"type": "string", "pattern": SHA256_PATTERN}))],
            &["sha256"],
        )
    }
}

impl Schema for Settings {
    fn schema() -> Value {
        object(vec![("slideSize", opt(Size::schema())), ("props", Props::schema())], &[])
    }
}

impl Schema for Size {
    fn schema() -> Value {
        object(vec![("cx", SlideSize::schema()), ("cy", SlideSize::schema())], &["cx", "cy"])
    }
}

impl Schema for Props {
    fn schema() -> Value {
        object(
            vec![
                ("title", opt(String::schema())),
                ("subject", opt(String::schema())),
                ("author", opt(String::schema())),
                ("company", opt(String::schema())),
                ("revision", opt(String::schema())),
            ],
            &[],
        )
    }
}

impl Schema for Slide {
    fn schema() -> Value {
        object(
            vec![
                ("layout", Layout::schema()),
                ("hidden", bool::schema()),
                ("notes", opt(String::schema())),
                ("objects", Vec::<Shape>::schema()),
            ],
            &["layout", "hidden", "objects"],
        )
    }
}

impl Schema for Layout {
    fn schema() -> Value {
        object(vec![("existing", Existing::schema())], &["existing"])
    }
}

impl Schema for Existing {
    fn schema() -> Value {
        object(
            vec![
                ("master", usize::schema()),
                ("layout", usize::schema()),
                ("name", String::schema()),
                ("part", String::schema()),
            ],
            &["master", "layout", "name", "part"],
        )
    }
}

impl Schema for Shape {
    fn schema() -> Value {
        object(
            vec![
                ("kind", String::schema()),
                ("name", opt(String::schema())),
                ("rect", opt(BoxRect::schema())),
                ("geometry", opt(Geometry::schema())),
                ("textBox", opt(bool::schema())),
                ("placeholder", opt(Placeholder::schema())),
                ("fill", opt(Fill::schema())),
                ("line", opt(Line::schema())),
                ("body", Body::schema()),
                ("paragraphs", Vec::<Paragraph>::schema()),
            ],
            &["kind", "paragraphs"],
        )
    }
}

impl Schema for BoxRect {
    fn schema() -> Value {
        object(
            vec![
                ("x", Coordinate::schema()),
                ("y", Coordinate::schema()),
                ("cx", Extent::schema()),
                ("cy", Extent::schema()),
            ],
            &["x", "y", "cx", "cy"],
        )
    }
}

impl Schema for Geometry {
    fn schema() -> Value {
        object(vec![("preset", Token::<dml::ShapeTypeValues>::schema())], &["preset"])
    }
}

impl Schema for Placeholder {
    fn schema() -> Value {
        object(
            vec![
                ("type", opt(Token::<pml::PlaceholderValues>::schema())),
                ("idx", opt(u32::schema())),
            ],
            &[],
        )
    }
}

impl Schema for Fill {
    fn schema() -> Value {
        // Externally tagged, lowercase: exactly one key.
        json!({
            "anyOf": [
                {"type": "object", "properties": {"none": {"type": "boolean"}},
                 "required": ["none"], "additionalProperties": false},
                {"type": "object", "properties": {"solid": Color::schema()},
                 "required": ["solid"], "additionalProperties": false},
            ]
        })
    }
}

impl Schema for Line {
    fn schema() -> Value {
        object(vec![("w", LineWidth::schema()), ("solid", Color::schema())], &["w", "solid"])
    }
}

impl Schema for Color {
    fn schema() -> Value {
        object(
            vec![
                ("rgb", opt(json!({"type": "string", "pattern": RGB_PATTERN}))),
                ("scheme", opt(Token::<SchemeColor>::schema())),
                ("alpha", opt(Alpha::schema())),
            ],
            &[],
        )
    }
}

impl Schema for Body {
    fn schema() -> Value {
        object(
            vec![
                ("anchor", opt(Token::<dml::TextAnchoringTypeValues>::schema())),
                ("insets", opt(<[Inset; 4]>::schema())),
                ("wrap", opt(Wrap::schema())),
                ("autofit", opt(Fit::schema())),
            ],
            &[],
        )
    }
}

impl Schema for Wrap {
    fn schema() -> Value {
        // Fieldless enums serialize as strings; variants are rename_all lowercase.
        json!({"type": "string", "enum": ["square", "none"]})
    }
}

impl Schema for Fit {
    fn schema() -> Value {
        json!({"type": "string", "enum": ["none", "normal", "shape"]})
    }
}

impl Schema for Paragraph {
    fn schema() -> Value {
        object(
            vec![
                ("align", opt(Token::<dml::TextAlignmentTypeValues>::schema())),
                ("level", opt(OutlineLevel::schema())),
                ("runs", Vec::<Run>::schema()),
            ],
            &["runs"],
        )
    }
}

impl Schema for Run {
    fn schema() -> Value {
        object(
            vec![
                ("text", String::schema()),
                ("sz", opt(FontSize::schema())),
                ("b", opt(bool::schema())),
                ("i", opt(bool::schema())),
                ("u", opt(Token::<dml::TextUnderlineValues>::schema())),
                ("color", opt(Color::schema())),
                ("font", opt(String::schema())),
            ],
            &["text"],
        )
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
        assert_eq!(at(&format!("{objects}/body/properties/wrap/enum")), ["square", "none"]);
        assert_eq!(at(&format!("{objects}/body/properties/autofit/enum")), ["none", "normal", "shape"]);
    }

    #[test]
    fn manual_string_enums_deserialize() {
        let schema = plan_schema();
        let body = "/properties/slides/items/properties/objects/items/properties/body/properties";
        for value in schema.pointer(&format!("{body}/wrap/enum")).unwrap().as_array().unwrap() {
            serde_json::from_value::<Wrap>(value.clone()).unwrap();
        }
        for value in schema.pointer(&format!("{body}/autofit/enum")).unwrap().as_array().unwrap() {
            serde_json::from_value::<Fit>(value.clone()).unwrap();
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
}
