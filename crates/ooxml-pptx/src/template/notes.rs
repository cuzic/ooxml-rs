use std::collections::{BTreeMap, BTreeSet};

use super::{Diagnostics, Occurrence, ProblemCode, Severity, parse};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hint {
    Text,
    Bool,
    List,
    Objects,
}

pub(super) struct Definition {
    pub value: String,
    pub hint: Option<Hint>,
    pub at: Occurrence,
}

#[derive(Default)]
pub(super) struct Definitions {
    pub layout: Option<Definition>,
    pub description: Option<String>,
    pub fields: BTreeMap<Vec<String>, Definition>,
}

fn space(c: char) -> bool {
    matches!(c, ' ' | '\u{3000}')
}

fn key_and_hint(prefix: &str) -> Option<(&str, Option<Hint>)> {
    let prefix = prefix.trim_end_matches(space);
    let Some(open) = prefix.find(['(', '（']) else {
        return Some((prefix, None));
    };
    let key = prefix[..open].trim_end_matches(space);
    let hint = prefix[open..]
        .strip_prefix(['(', '（'])?
        .strip_suffix([')', '）'])?;
    let hint = match hint {
        "text" => Hint::Text,
        "bool" => Hint::Bool,
        "list" => Hint::List,
        "objects" => Hint::Objects,
        _ => return None,
    };
    Some((key, Some(hint)))
}

// A complete directive consumes its paragraph. Returning true preserves its
// original paragraph index for removal before T3 inserts any values.
pub(super) fn read(
    text: &str,
    names: &BTreeSet<String>,
    at: &Occurrence,
    definitions: &mut Definitions,
    diag: &mut Diagnostics,
) -> bool {
    let Some(colon) = text.find([':', '：']) else {
        return false;
    };
    let prefix = &text[..colon];
    let value = text[colon + text[colon..].chars().next().expect("delimiter").len_utf8()..]
        .trim_matches(space);
    let known = |key: &str| {
        matches!(key, "layout" | "description")
            || key
                .split('.')
                .all(|piece| parse::is_name(piece) && names.contains(piece))
    };
    let Some((key, hint)) = key_and_hint(prefix).filter(|(key, _)| known(key) && !value.is_empty())
    else {
        let compact: String = prefix
            .chars()
            .filter(|c| !space(*c) && !matches!(c, '(' | ')' | '（' | '）'))
            .collect();
        if ["layout", "description"]
            .into_iter()
            .any(|name| compact.starts_with(name))
            || names.iter().any(|name| compact.starts_with(name))
        {
            diag.add(
                Severity::Warning,
                ProblemCode::DirectiveLike,
                Some(at),
                format!("malformed notes directive {prefix:?}"),
            );
        }
        return false;
    };
    if parse::tags(value).any(|(_, tag)| tag.is_ok()) {
        diag.error(
            ProblemCode::InvalidDirective,
            Some(at),
            "a directive value contains a template tag",
        );
    }
    let definition = Definition {
        value: value.to_owned(),
        hint,
        at: at.clone(),
    };
    match key {
        "layout" if hint.is_some() || !parse::is_name(value) => {
            diag.error(
                ProblemCode::InvalidDirective,
                Some(at),
                "layout requires a name and has no type hint",
            );
        }
        "layout" if definitions.layout.is_some() => {
            diag.error(
                ProblemCode::DuplicateLayout,
                Some(at),
                "this slide already declares a layout name",
            );
        }
        "layout" => definitions.layout = Some(definition),
        "description" if hint.is_some() => {
            diag.error(
                ProblemCode::InvalidDirective,
                Some(at),
                "description has no type hint",
            );
        }
        "description" => definitions.description = Some(definition.value),
        _ => {
            let path = key.split('.').map(str::to_owned).collect::<Vec<_>>();
            if let Some(previous) = definitions.fields.get(&path)
                && previous.hint.is_some()
                && hint.is_some()
                && previous.hint != hint
            {
                diag.error(
                    ProblemCode::ConflictingHint,
                    Some(at),
                    format!("conflicting hints for {key:?}"),
                );
            } else {
                let prior_hint = definitions.fields.get(&path).and_then(|prior| prior.hint);
                definitions.fields.insert(
                    path,
                    Definition {
                        hint: hint.or(prior_hint),
                        ..definition
                    },
                );
            }
        }
    }
    true
}
