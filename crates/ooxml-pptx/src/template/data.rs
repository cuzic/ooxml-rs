//! Template input and schema-independent validation.

use std::collections::HashSet;

use ooxml_core::value::first_invalid_xml_char;

use super::{Field, FieldType, Severity, Template};

/// Slides to render, in output order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Data {
    pub slides: Vec<SlideData>,
}

/// One output slide, with the exact template layout name and its field values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlideData {
    pub layout: String,
    pub values: Vec<(String, Value)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Text(String),
    Bool(bool),
    List(Vec<Value>),
    Object(Vec<(String, Value)>),
}

/// One validation error. The empty path refers to the input root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataError {
    pub path: String,
    pub code: DataErrorCode,
    pub message: String,
}

macro_rules! data_error_codes {
    ($($name:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[non_exhaustive]
        pub enum DataErrorCode { $($name),+ }

        impl DataErrorCode {
            /// The stable spelling of this error code.
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$name => stringify!($name)),+ }
            }
        }
    };
}

data_error_codes!(
    UnknownLayout,
    MissingKey,
    UnknownKey,
    WrongType,
    InvalidChar,
    LineBreakInSingleLine,
    EmptyListItem,
    NoSlides,
    TemplateProblem,
    InvalidJson,
    DuplicateKey,
);

impl DataError {
    pub(super) fn new(path: &str, code: DataErrorCode, message: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            code,
            message: message.into(),
        }
    }
}

pub(super) fn pointer(parent: &str, key: &str) -> String {
    format!("{parent}/{}", key.replace('~', "~0").replace('/', "~1"))
}

fn index(parent: &str, index: usize) -> String {
    format!("{parent}/{index}")
}

pub(super) fn duplicate_key(path: &str) -> DataError {
    DataError::new(
        path,
        DataErrorCode::DuplicateKey,
        "This key appears more than once.",
    )
}

pub(super) fn wrong_type(path: &str, expected: &str) -> DataError {
    DataError::new(
        path,
        DataErrorCode::WrongType,
        format!("Expected {expected}."),
    )
}

pub(super) fn missing_key(path: &str) -> DataError {
    DataError::new(path, DataErrorCode::MissingKey, "This key is required.")
}

pub(super) fn unknown_key(path: &str) -> DataError {
    DataError::new(path, DataErrorCode::UnknownKey, "This key is not defined.")
}

impl Template {
    /// Checks all slides and returns every error with its JSON Pointer.
    pub fn validate(&self, data: &Data) -> Vec<DataError> {
        let mut errors = Vec::new();
        self.validate_document(data.slides.is_empty(), &mut errors);
        for (i, slide) in data.slides.iter().enumerate() {
            let path = index("/slides", i);
            check_duplicates(&slide.values, &path, &mut errors);
            self.validate_slide(slide, &path, &mut errors);
        }
        errors
    }

    pub(super) fn validate_document(&self, empty_slides: bool, errors: &mut Vec<DataError>) {
        for p in self
            .problems()
            .iter()
            .filter(|p| p.severity == Severity::Error)
        {
            errors.push(DataError::new(
                "",
                DataErrorCode::TemplateProblem,
                format!(
                    "Template slide {} ({}): {}",
                    p.slide,
                    p.code.as_str(),
                    p.message
                ),
            ));
        }
        if empty_slides {
            errors.push(DataError::new(
                "/slides",
                DataErrorCode::NoSlides,
                "Provide at least one slide.",
            ));
        }
    }

    pub(super) fn validate_slide(
        &self,
        slide: &SlideData,
        path: &str,
        errors: &mut Vec<DataError>,
    ) {
        if let Some(layout) = self.layouts().iter().find(|l| l.name == slide.layout) {
            validate_object(&layout.fields, &slide.values, path, errors);
        } else {
            errors.push(DataError::new(
                &pointer(path, "layout"),
                DataErrorCode::UnknownLayout,
                format!("Unknown layout {:?}.", slide.layout),
            ));
        }
    }
}

fn check_duplicates(values: &[(String, Value)], path: &str, errors: &mut Vec<DataError>) {
    let mut seen = HashSet::new();
    for (key, value) in values {
        let child = pointer(path, key);
        if !seen.insert(key.as_str()) {
            errors.push(duplicate_key(&child));
        }
        check_nested_duplicates(value, &child, errors);
    }
}

fn check_nested_duplicates(value: &Value, path: &str, errors: &mut Vec<DataError>) {
    match value {
        Value::Object(values) => check_duplicates(values, path, errors),
        Value::List(items) => {
            for (i, item) in items.iter().enumerate() {
                check_nested_duplicates(item, &index(path, i), errors);
            }
        }
        Value::Text(_) | Value::Bool(_) => {}
    }
}

fn validate_object(
    fields: &[Field],
    values: &[(String, Value)],
    path: &str,
    errors: &mut Vec<DataError>,
) {
    for field in fields {
        if !values.iter().any(|(key, _)| *key == field.name) {
            errors.push(missing_key(&pointer(path, &field.name)));
        }
    }
    for (key, value) in values {
        let child = pointer(path, key);
        match fields.iter().find(|f| f.name == *key) {
            Some(field) => validate_field(field, value, &child, errors),
            None => errors.push(unknown_key(&child)),
        }
    }
}

fn validate_field(field: &Field, value: &Value, path: &str, errors: &mut Vec<DataError>) {
    match (&field.ty, value) {
        (FieldType::Text, Value::Text(text)) => {
            validate_text(text, field.single_line, path, errors)
        }
        (FieldType::Bool, Value::Bool(_)) => {}
        (FieldType::TextList, Value::List(items)) => {
            for (i, item) in items.iter().enumerate() {
                let child = index(path, i);
                match item {
                    Value::Text(text) if text.is_empty() => errors.push(DataError::new(
                        &child,
                        DataErrorCode::EmptyListItem,
                        "Provide a non-empty string.",
                    )),
                    Value::Text(text) => validate_text(text, field.single_line, &child, errors),
                    _ => errors.push(wrong_type(&child, "a string")),
                }
            }
        }
        (FieldType::ObjectList(fields), Value::List(items)) => {
            for (i, item) in items.iter().enumerate() {
                let child = index(path, i);
                match item {
                    Value::Object(values) => validate_object(fields, values, &child, errors),
                    _ => errors.push(wrong_type(&child, "an object")),
                }
            }
        }
        (FieldType::Text, _) => errors.push(wrong_type(path, "a string")),
        (FieldType::Bool, _) => errors.push(wrong_type(path, "a boolean")),
        (FieldType::TextList | FieldType::ObjectList(_), _) => {
            errors.push(wrong_type(path, "an array"))
        }
    }
}

fn validate_text(text: &str, single_line: bool, path: &str, errors: &mut Vec<DataError>) {
    if let Some((_, ch)) = first_invalid_xml_char(text) {
        errors.push(DataError::new(
            path,
            DataErrorCode::InvalidChar,
            format!("XML 1.0 cannot represent U+{:04X}.", u32::from(ch)),
        ));
    }
    // Both CRLF and standalone CR become LF during rendering.
    if single_line && text.contains(['\r', '\n']) {
        errors.push(DataError::new(
            path,
            DataErrorCode::LineBreakInSingleLine,
            "Provide a string without line breaks.",
        ));
    }
}
