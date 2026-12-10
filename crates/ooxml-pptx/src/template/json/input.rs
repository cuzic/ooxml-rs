//! Decodes ordered JSON objects without collapsing duplicate keys.

use std::collections::{HashMap, HashSet};
use std::fmt;

use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};

use super::super::data::{duplicate_key, missing_key, pointer, unknown_key, wrong_type};
use super::super::{Data, DataError, DataErrorCode, SlideData, Template, Value};

enum Json {
    Text(String),
    Bool(bool),
    Array(Vec<Self>),
    Object(Vec<(String, Self)>),
    Unsupported,
}

impl<'de> Deserialize<'de> for Json {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(JsonVisitor)
    }
}

struct JsonVisitor;

impl<'de> Visitor<'de> for JsonVisitor {
    type Value = Json;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Json, E> {
        Ok(Json::Unsupported)
    }

    fn visit_i64<E: de::Error>(self, _: i64) -> Result<Json, E> {
        Ok(Json::Unsupported)
    }

    fn visit_u64<E: de::Error>(self, _: u64) -> Result<Json, E> {
        Ok(Json::Unsupported)
    }

    fn visit_f64<E: de::Error>(self, _: f64) -> Result<Json, E> {
        Ok(Json::Unsupported)
    }

    fn visit_bool<E: de::Error>(self, value: bool) -> Result<Json, E> {
        Ok(Json::Bool(value))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Json, E> {
        Ok(Json::Text(value.into()))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Json, A::Error> {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element()? {
            items.push(item);
        }
        Ok(Json::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Json, A::Error> {
        let mut entries = Vec::new();
        while let Some(entry) = map.next_entry()? {
            entries.push(entry);
        }
        Ok(Json::Object(entries))
    }
}

impl Data {
    /// Parses template data from JSON, preserving field order and reporting
    /// syntax errors or all shape errors with their JSON Pointers.
    pub fn from_json(s: &str) -> Result<Self, Vec<DataError>> {
        let (input, errors) = decode(s).map_err(|error| vec![error])?;
        if errors.entries.is_empty() {
            Ok(Self {
                slides: input.slides.into_iter().map(|(_, slide)| slide).collect(),
            })
        } else {
            Err(errors.entries)
        }
    }
}

impl Template {
    /// Checks JSON shape and template fields together. Invalid JSON yields a
    /// single syntax error.
    pub fn validate_json(&self, s: &str) -> Vec<DataError> {
        let (input, shape) = match decode(s) {
            Ok(decoded) => decoded,
            Err(error) => return vec![error],
        };
        let mut errors = Vec::new();
        self.validate_document(input.empty_slides, &mut errors);
        for (i, slide) in input.slides {
            self.validate_slide(&slide, &format!("/slides/{i}"), &mut errors);
        }
        merge_errors(shape, errors)
    }
}

#[derive(Default)]
struct ShapeErrors {
    entries: Vec<DataError>,
    // These WrongType errors mark values replaced with placeholders.
    unsupported: HashSet<usize>,
}

fn merge_errors(shape: ShapeErrors, template: Vec<DataError>) -> Vec<DataError> {
    let unknown_keys: HashSet<_> = template
        .iter()
        .filter(|error| error.code == DataErrorCode::UnknownKey)
        .map(|error| error.path.as_str())
        .collect();
    let mut duplicate_keys = HashSet::new();
    let mut unsupported_positions = HashMap::new();
    let mut errors = Vec::new();
    for (i, error) in shape.entries.into_iter().enumerate() {
        if shape.unsupported.contains(&i) {
            if error
                .path
                .rmatch_indices('/')
                .any(|(end, _)| unknown_keys.contains(&error.path[..end]))
            {
                continue;
            }
            if unsupported_positions.contains_key(&error.path) {
                continue;
            }
            let position = (!duplicate_keys.contains(&error.path)).then_some(errors.len());
            unsupported_positions.insert(error.path.clone(), position);
            if position.is_none() {
                continue;
            }
        } else if error.code == DataErrorCode::DuplicateKey {
            duplicate_keys.insert(error.path.clone());
        }
        errors.push(error);
    }

    for error in template {
        if let Some(position) = unsupported_positions.get(&error.path) {
            match error.code {
                DataErrorCode::WrongType => continue,
                DataErrorCode::UnknownKey | DataErrorCode::MissingKey => {
                    if let Some(position) = position {
                        errors[*position] = error;
                    }
                    continue;
                }
                _ => {}
            }
        }
        errors.push(error);
    }
    errors
}

#[derive(Default)]
struct DecodedInput {
    // Keep the original indices when some entries cannot be read.
    slides: Vec<(usize, SlideData)>,
    empty_slides: bool,
}

fn decode(s: &str) -> Result<(DecodedInput, ShapeErrors), DataError> {
    let input: Json = serde_json::from_str(s)
        .map_err(|error| DataError::new("", DataErrorCode::InvalidJson, error.to_string()))?;
    let mut errors = ShapeErrors::default();
    input.check_duplicates("", &mut errors.entries);
    let input = read_data(input, &mut errors);
    Ok((input, errors))
}

impl Json {
    fn check_duplicates(&self, path: &str, errors: &mut Vec<DataError>) {
        match self {
            Self::Object(entries) => {
                let mut seen = HashSet::new();
                for (key, value) in entries {
                    let child = pointer(path, key);
                    if !seen.insert(key.as_str()) {
                        errors.push(duplicate_key(&child));
                    }
                    value.check_duplicates(&child, errors);
                }
            }
            Self::Array(items) => {
                for (i, item) in items.iter().enumerate() {
                    item.check_duplicates(&format!("{path}/{i}"), errors);
                }
            }
            _ => {}
        }
    }
}

fn read_data(input: Json, errors: &mut ShapeErrors) -> DecodedInput {
    let Json::Object(entries) = input else {
        errors.entries.push(wrong_type("", "an object"));
        return DecodedInput::default();
    };
    let mut seen_slides = false;
    let mut input = DecodedInput::default();
    for (key, value) in entries {
        if key != "slides" {
            errors.entries.push(unknown_key(&pointer("", &key)));
            continue;
        }
        seen_slides = true;
        match value {
            Json::Array(items) => {
                input.empty_slides = items.is_empty();
                input
                    .slides
                    .extend(items.into_iter().enumerate().filter_map(|(i, item)| {
                        read_slide(item, &format!("/slides/{i}"), errors).map(|slide| (i, slide))
                    }));
            }
            _ => errors.entries.push(wrong_type("/slides", "an array")),
        }
    }
    if !seen_slides {
        errors.entries.push(missing_key("/slides"));
    }
    input
}

fn read_slide(input: Json, path: &str, errors: &mut ShapeErrors) -> Option<SlideData> {
    let Json::Object(entries) = input else {
        errors.entries.push(wrong_type(path, "an object"));
        return None;
    };
    let mut seen_layout = false;
    let mut invalid_layout = false;
    let mut layout = None;
    let mut values = Vec::new();
    for (key, value) in entries {
        let child = pointer(path, &key);
        if key == "layout" {
            seen_layout = true;
            match value {
                Json::Text(name) => layout = Some(name),
                _ => {
                    invalid_layout = true;
                    errors.entries.push(wrong_type(&child, "a string"));
                }
            }
        } else {
            values.push((key, read_value(value, &child, errors)));
        }
    }
    if !seen_layout {
        errors.entries.push(missing_key(&pointer(path, "layout")));
    }
    layout
        .filter(|_| !invalid_layout)
        .map(|layout| SlideData { layout, values })
}

fn read_value(input: Json, path: &str, errors: &mut ShapeErrors) -> Value {
    match input {
        Json::Text(value) => Value::Text(value),
        Json::Bool(value) => Value::Bool(value),
        Json::Array(items) => Value::List(
            items
                .into_iter()
                .enumerate()
                .map(|(i, item)| read_value(item, &format!("{path}/{i}"), errors))
                .collect(),
        ),
        Json::Object(entries) => Value::Object(
            entries
                .into_iter()
                .map(|(key, value)| {
                    let value = read_value(value, &pointer(path, &key), errors);
                    (key, value)
                })
                .collect(),
        ),
        Json::Unsupported => {
            errors.unsupported.insert(errors.entries.len());
            errors
                .entries
                .push(wrong_type(path, "a string, boolean, array, or object"));
            // Keep the key or list index for template validation. The recorded
            // shape error takes precedence over any type error for this value.
            Value::Bool(false)
        }
    }
}
