//! Shared item scopes and field inference (ADR-0028 §2.2).

use std::collections::{BTreeMap, BTreeSet};

use super::notes::{Definition, Definitions, Hint};
use super::{Body, Diagnostics, Field, FieldType, Kind, LocatedTag, ProblemCode};

type Path = Vec<String>;
type Direct = BTreeMap<Path, BTreeSet<String>>;

struct Resolved<'a> {
    tag: &'a LocatedTag,
    /// Positive section item scopes on the tag's lexical path, outermost first.
    chain: Vec<Path>,
    field: Path,
}

fn resolve<'a>(
    bodies: &'a [Body],
    definitions: &Definitions,
    direct: &Direct,
) -> (Direct, Vec<Resolved<'a>>) {
    let mut next = Direct::new();
    let mut resolved = Vec::new();
    for body in bodies {
        let mut children: Vec<Vec<Path>> = Vec::with_capacity(body.tags.len());
        for tag in &body.tags {
            let chain = tag
                .parent
                .map_or_else(|| vec![Vec::new()], |p| children[p].clone());
            let owner = chain.last().expect("root scope");
            let mut inside = chain.clone();
            if !matches!(tag.kind, Kind::Close) {
                let field = if matches!(tag.kind, Kind::Current) {
                    owner.clone()
                } else {
                    next.entry(owner.clone())
                        .or_default()
                        .insert(tag.name.clone());
                    let scope = chain
                        .iter()
                        .find(|scope| {
                            direct
                                .get(*scope)
                                .is_some_and(|names| names.contains(&tag.name))
                        })
                        .unwrap_or(owner);
                    let mut field = scope.clone();
                    field.push(tag.name.clone());
                    field
                };
                if matches!(tag.kind, Kind::Open { inverted: false })
                    && hint(definitions, &field) != Some(Hint::Bool)
                    && !chain.contains(&field)
                    && tag.pair.is_some()
                {
                    inside.push(field.clone());
                }
                resolved.push(Resolved { tag, chain, field });
            }
            children.push(inside);
        }
    }
    (next, resolved)
}

fn hint(definitions: &Definitions, path: &[String]) -> Option<Hint> {
    definitions.fields.get(path).and_then(|d| d.hint)
}

#[derive(Default)]
struct Uses<'a> {
    first: usize,
    value: Vec<&'a LocatedTag>,
    positive: Vec<&'a LocatedTag>,
    inverted: Vec<&'a LocatedTag>,
    current: Vec<&'a LocatedTag>,
}

impl<'a> Uses<'a> {
    fn tags(&self) -> impl Iterator<Item = &'a LocatedTag> + '_ {
        self.value
            .iter()
            .chain(&self.positive)
            .chain(&self.inverted)
            .chain(&self.current)
            .copied()
    }
}

pub(super) fn fields(
    bodies: &[Body],
    definitions: &Definitions,
    diag: &mut Diagnostics,
) -> Vec<Field> {
    // A change to an outer resolution may merge two scopes, which can in
    // turn change how a deeper tag resolves. Publish direct uses for all
    // occurrences together on each pass to avoid source-order dependence.
    let mut direct = Direct::new();
    let mut passes = bodies.iter().map(|body| body.tags.len()).sum::<usize>() + 1;
    let resolved = loop {
        let (next, resolved) = resolve(bodies, definitions, &direct);
        if next == direct {
            break resolved;
        }
        passes -= 1;
        if passes == 0 {
            diag.error(
                ProblemCode::RecursiveSection,
                resolved.first().map(|r| &r.tag.occurrence),
                "section scopes could not be resolved",
            );
            break resolved;
        }
        direct = next;
    };

    let mut uses = BTreeMap::<Path, Uses<'_>>::new();
    for (index, r) in resolved.iter().enumerate() {
        let at = Some(&r.tag.occurrence);
        if matches!(r.tag.kind, Kind::Current) && r.field.is_empty() {
            diag.error(
                ProblemCode::CurrentItemOutsideList,
                at,
                "there is no enclosing list for {{.}}",
            );
            continue;
        }
        if r.field.len() == 1 && r.field[0] == "layout" {
            diag.error(
                ProblemCode::ReservedName,
                at,
                "layout is reserved at the top level",
            );
        }
        let field = uses.entry(r.field.clone()).or_insert_with(|| Uses {
            first: index,
            ..Uses::default()
        });
        match r.tag.kind {
            Kind::Value => field.value.push(r.tag),
            Kind::Open { inverted: false } => field.positive.push(r.tag),
            Kind::Open { inverted: true } => field.inverted.push(r.tag),
            Kind::Current => field.current.push(r.tag),
            Kind::Close => unreachable!("closing tags have no field"),
        }
    }

    let mut properties = BTreeMap::<Path, Vec<(usize, Field)>>::new();
    let mut objects = BTreeSet::<Path>::new();
    let mut visited = BTreeSet::new();
    // A path sorts before all its descendants. Build the item fields first.
    for (mut path, uses) in uses.into_iter().rev() {
        let children = ordered(properties.remove(&path).unwrap_or_default());
        let definition = definitions.fields.get(&path);
        visited.insert(path.clone());
        let ty = field_type(&uses, definition, children, diag);
        if matches!(ty, FieldType::ObjectList(_)) {
            objects.insert(path.clone());
        }
        let name = path.pop().expect("a field has a name");
        properties.entry(path).or_default().push((
            uses.first,
            Field {
                name,
                ty,
                description: definition.map(|d| d.value.clone()),
                single_line: uses
                    .value
                    .iter()
                    .chain(&uses.current)
                    .any(|tag| tag.single_line),
                occurrences: uses.tags().map(|tag| tag.occurrence.clone()).collect(),
            },
        ));
    }
    for (path, definition) in &definitions.fields {
        if !visited.contains(path) || (1..path.len()).any(|n| !objects.contains(&path[..n])) {
            diag.error(
                ProblemCode::UnresolvedDirective,
                Some(&definition.at),
                format!("no field at {:?}", path.join(".")),
            );
        }
    }

    for r in resolved {
        if matches!(r.tag.kind, Kind::Current) {
            continue;
        }
        // docxtemplater searches the runtime ObjectList scopes from inside out.
        for scope in r.chain.iter().rev() {
            if r.field[..r.field.len() - 1] == *scope {
                break;
            }
            if objects.contains(scope) {
                let mut property = scope.clone();
                property.push(r.tag.name.clone());
                if visited.contains(&property) {
                    shadow_problem(&r, scope, diag);
                    break;
                }
            }
        }
    }
    ordered(properties.remove(&Vec::new()).unwrap_or_default())
}

fn shadow_problem(r: &Resolved<'_>, scope: &[String], diag: &mut Diagnostics) {
    diag.error(
        ProblemCode::ShadowedName,
        Some(&r.tag.occurrence),
        format!(
            "{:?} is also a property of {:?} here; rename one",
            r.tag.name,
            scope.last().expect("item scope")
        ),
    );
}

fn ordered(mut fields: Vec<(usize, Field)>) -> Vec<Field> {
    fields.sort_unstable_by_key(|(index, _)| *index);
    fields.into_iter().map(|(_, field)| field).collect()
}

fn field_type(
    uses: &Uses<'_>,
    definition: Option<&Definition>,
    children: Vec<Field>,
    diag: &mut Diagnostics,
) -> FieldType {
    let first = uses.tags().next().expect("used field");
    let at = Some(&first.occurrence);
    let hint = definition.and_then(|d| d.hint);
    let hint_at = definition.map(|d| &d.at);
    let section = !uses.positive.is_empty() || !uses.inverted.is_empty();
    let dot = !uses.current.is_empty();
    let properties = !children.is_empty();
    if !uses.value.is_empty() {
        if section {
            diag.error(
                ProblemCode::ValueSectionConflict,
                at,
                format!("{:?} is used as a value and as a section", first.name),
            );
        }
        if hint.is_some_and(|h| h != Hint::Text) {
            diag.error(
                ProblemCode::ConflictingHint,
                hint_at,
                format!("value tag {:?} requires text", first.name),
            );
        }
        return FieldType::Text;
    }
    if dot && properties {
        diag.error(
            ProblemCode::ListTypeConflict,
            at,
            "a list cannot use both {{.}} and item properties",
        );
    }
    match hint {
        Some(Hint::Text) | Some(Hint::List) if properties => {
            diag.error(
                ProblemCode::ConflictingHint,
                hint_at,
                "the type hint conflicts with item properties",
            );
        }
        Some(Hint::Text) => {
            diag.error(
                ProblemCode::ConflictingHint,
                hint_at,
                "a section cannot have a text hint",
            );
        }
        Some(Hint::Objects) if dot => {
            diag.error(
                ProblemCode::ConflictingHint,
                hint_at,
                "an object list cannot use {{.}}",
            );
        }
        _ => {}
    }
    if properties || hint == Some(Hint::Objects) {
        FieldType::ObjectList(children)
    } else if dot || hint == Some(Hint::List) {
        FieldType::TextList
    } else {
        FieldType::Bool
    }
}
