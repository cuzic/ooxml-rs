//! The closed-world scan (ADR-0009 §6): before a rename or a delete, every
//! XML part outside the operation's closed set is scanned for the sheet's
//! name in sheet-prefix form. A hit must lie in a location this version
//! rewrites (or leaves on purpose), or in a known non-reference; any other
//! hit refuses the operation.
//!
use quick_xml::events::Event;
use quick_xml::name::ResolveResult;
use quick_xml::{NsReader, XmlVersion};

use super::names::{PrefixEdit, mentions_prefix, rewrite_formula};
use crate::error::{Error, Result};
use crate::formula::lexer::{Prefix, TokKind, lex};
use crate::locations::{self, PartKind, Rule, Syntax};

const SML: &str = crate::SML_NS;
/// One open element: namespace URI and local name.
type El = (String, String);

fn is(e: Option<&El>, ns: &str, local: &str) -> bool {
    e.is_some_and(|(n, l)| n == ns && l == local)
}

/// Is a hit in the text of the innermost element of `stack` (or in its
/// attribute `attribute`) at a place this version rewrites or ignores?
fn allowed(kind: PartKind, stack: &[El], attribute: Option<&str>, uri: Option<&str>) -> bool {
    let at = |k: usize| stack.len().checked_sub(k + 1).and_then(|i| stack.get(i));
    if locations::find(kind, stack, attribute, uri).is_some_and(locations::Location::accepts_sheet_prefix) {
        return true;
    }
    match (kind, attribute) {
        (PartKind::NonReference, _) => true,
        // cached cell values and inline-string text are not references
        (PartKind::Worksheet, None) if is(at(0), SML, "v") => is(at(1), SML, "c") && is(at(2), SML, "row"),
        (PartKind::Worksheet, None) if is(at(0), SML, "t") => {
            (is(at(1), SML, "is") && is(at(2), SML, "c")) || (is(at(1), SML, "r") && is(at(2), SML, "is") && is(at(3), SML, "c"))
        }
        _ => false,
    }
}

fn describe(stack: &[El], attribute: Option<&str>) -> String {
    let el = stack.last().map_or("", |(_, l)| l.as_str());
    match attribute {
        Some(a) => format!("<{el}> attribute {a}"),
        None => format!("<{el}> text"),
    }
}

/// Scans one part. `Err(UnrewritableReference)` on a hit outside the
/// allowed places. A part that does not parse as XML is scanned as text
/// (UTF-8, and UTF-16LE if it has that BOM), and any hit refuses
/// (review R2-m3).
pub(crate) fn scan_part(part: &str, bytes: &[u8], kind: PartKind, name: &str, edit: Option<&PrefixEdit<'_>>) -> Result<()> {
    scan(part, bytes, kind, name, edit, false, edit.is_none())
}

pub(super) fn scan_grid_part(part: &str, bytes: &[u8], kind: PartKind, name: &str, own: bool) -> Result<()> {
    // UTF-16 and character references can spell a delimiter without a
    // literal ASCII exclamation mark at the position being checked.
    let utf8 = !matches!(bytes, [0xff, 0xfe, ..] | [0xfe, 0xff, ..]);
    if utf8 && !bytes.contains(&b'!') && !bytes.windows(2).any(|w| w == b"&#")
        && !(own && bytes.windows(3).any(|w| w == b"ext"))
    {
        return Ok(());
    }
    scan(part, bytes, kind, name, None, true, own)
}

fn scan(part: &str, bytes: &[u8], kind: PartKind, name: &str, edit: Option<&PrefixEdit<'_>>, grid: bool, check_positions: bool) -> Result<()> {
    let refuse = |location: String| Err(Error::UnrewritableReference { part: part.to_owned(), location });
    let check = |value: &str, stack: &[El], attribute: Option<&str>, uri: Option<&str>, supported_target: bool| {
        if guid_shaped(value) {
            return Ok(());
        }
        let field = attribute.or_else(|| stack.last().map(|(_, local)| local.as_str()));
        let position = check_positions && uri.is_some()
            && field.is_some_and(|field| matches!(field, "f" | "sqref" | "ref" | "r"))
            && lex(value).is_ok_and(|tokens| tokens.iter().any(|token| {
                matches!(&token.kind, TokKind::Ref(reference) if reference.prefix == Prefix::None)
            }));
        let unknown_position = position && !(supported_target && locations::find(kind, stack, attribute, uri).is_some());
        let mut unknown_prefix = false;
        if let Some(edit) = edit && mentions_prefix(value, name) {
            unknown_prefix = !(supported_target && allowed(kind, stack, attribute, uri));
            if supported_target && let Some(row) = locations::find(kind, stack, attribute, uri)
                && row.syntax == Syntax::Formula
                && row.sheet_rule(matches!(edit, PrefixEdit::Delete { .. })) == Rule::Refuse
            {
                unknown_prefix = !matches!(rewrite_formula(value, edit, &|text| mentions_prefix(text, name)), Ok(None));
            }
        }
        if grid && value.contains('!') && mentions_prefix(value, name) {
            unknown_prefix = !supported_target || !(locations::find(kind, stack, attribute, uri).is_some()
                || allowed(kind, stack, attribute, uri));
        }
        if unknown_position || unknown_prefix {
            let location = describe(stack, attribute);
            return refuse(uri.map_or_else(|| location.clone(), |uri| format!("{uri} {location}")));
        }
        Ok(())
    };
    let decode = |s: &str| crate::escape::decode(s).into_owned();
    let as_text = || -> String {
        match bytes {
            [0xFF, 0xFE, rest @ ..] => {
                let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
                String::from_utf16_lossy(&units)
            }
            _ => String::from_utf8_lossy(bytes).into_owned(),
        }
    };
    let mut reader = NsReader::from_reader(bytes);
    let mut stack: Vec<El> = Vec::new();
    let mut extensions = Vec::<(usize, String)>::new();
    // Text arrives in pieces (entity references are separate events): it is
    // collected per element and checked when the element's content ends.
    let mut buf = String::new();
    let flush = |buf: &mut String, stack: &[El], uri: Option<&str>| -> Result<()> {
        if !buf.is_empty() {
            check(&decode(buf), stack, None, uri, true)?;
            buf.clear();
        }
        Ok(())
    };
    loop {
        let (ns, ev) = match reader.read_resolved_event() {
            Ok(x) => x,
            Err(_) => return scan_text(part, &as_text(), name),
        };
        let ns = match ns {
            ResolveResult::Bound(n) => n.into_inner().to_owned(),
            _ => String::new(),
        };
        match ev {
            Event::Start(ref e) | Event::Empty(ref e) => {
                flush(&mut buf, &stack, extensions.last().map(|(_, uri)| uri.as_str()))?;
                let local = e.local_name().into_inner().to_owned();
                stack.push((ns, local));
                if is(stack.last(), SML, "ext") {
                    let uri = e.attributes().flatten().find(|a| a.key.0 == "uri")
                        .and_then(|a| a.normalized_value(XmlVersion::Implicit1_0).ok().map(|v| v.into_owned()))
                        .unwrap_or_default();
                    extensions.push((stack.len(), uri));
                }
                // an External `#Sheet!…` target names this workbook, but only
                // Internal targets are retargeted (review R2-m1)
                let external = kind == PartKind::Relationships
                    && e.attributes().flatten().any(|a| a.key.local_name().into_inner() == "TargetMode" && a.normalized_value(XmlVersion::Implicit1_0).is_ok_and(|v| v.trim() == "External"));
                for a in e.attributes().with_checks(true) {
                    let Ok(a) = a else { return scan_text(part, &as_text(), name) };
                    let Ok(v) = a.normalized_value(XmlVersion::Implicit1_0) else { return scan_text(part, &as_text(), name) };
                    let attr = a.key.0;
                    let supported_target = a.key.prefix().is_none() && !(external && v.trim_start().starts_with('#'));
                    check(&decode(&v), &stack, Some(attr), extensions.last().map(|(_, uri)| uri.as_str()), supported_target)?;
                }
                if matches!(ev, Event::Empty(_)) {
                    if extensions.last().is_some_and(|(depth, _)| *depth == stack.len()) { extensions.pop(); }
                    stack.pop();
                }
            }
            Event::End(_) => {
                flush(&mut buf, &stack, extensions.last().map(|(_, uri)| uri.as_str()))?;
                if extensions.last().is_some_and(|(depth, _)| *depth == stack.len()) { extensions.pop(); }
                stack.pop();
            }
            Event::Text(t) => buf.push_str(&t.xml_content(XmlVersion::Implicit1_0)),
            Event::CData(t) => buf.push_str(&t.xml_content(XmlVersion::Implicit1_0)),
            Event::GeneralRef(r) => match r.resolve_char_ref() {
                Ok(Some(c)) => buf.push(c),
                _ => buf.push_str(match &*r {
                    "lt" => "<",
                    "gt" => ">",
                    "amp" => "&",
                    "apos" => "'",
                    "quot" => "\"",
                    _ => "\u{fffd}",
                }),
            },
            Event::DocType(_) => return scan_text(part, &as_text(), name),
            Event::Eof => return flush(&mut buf, &stack, extensions.last().map(|(_, uri)| uri.as_str())),
            _ => {}
        }
    }
}

/// Can the scan of this part (with an edit, so only sheet-prefix hits refuse)
/// be skipped because no text or attribute value in it can satisfy
/// [`mentions_prefix`]`(value, name)`? `false` means "scan it": the answer is
/// conservative, a `true` is a proof.
///
/// `mentions_prefix` finds `fold(name)` (or its quote-doubled form) inside
/// `fold(value)`. Let `R` be a maximal run of `perchar(name)` between
/// delimiters that no entity, normalization or escape can spell or change:
/// ASCII whitespace (attribute values and line ends are normalized), `'` `"`
/// `&` `<` `>` (named entities), and U+FFFD (an unknown entity decodes to it).
/// Both patterns contain `R` whole (the quoted form only doubles `'`, a
/// delimiter). So a hit needs `R` inside the decoded value, and the decoded
/// value's characters in `R` are literal characters of the raw part, in
/// order, unless something other than literal text feeds the value:
/// - a child element: an element's text joins its direct text children
///   (`RawNode::text()`), so `<f>Q<x/>ux</f>` reads `Qux`. `R` can straddle
///   two text children only if the first ends in a character of `R` (not a
///   delimiter) and the child's start tag follows it: a non-delimiter
///   character right before `<` and a name (not `</`, `<?`, `<!`) makes this
///   return `false` (PR #581 M1);
/// - a numeric character reference (`&#`), a comment, CDATA, a DOCTYPE or a PI
///   (`<!`, `<?` past the start of the part): then this returns `false`;
/// - an `_xHHHH_` escape (`escape::decode`): `false` if the part has one;
/// - UTF-16 or bytes that are not UTF-8: `false` (the scan reads them as text).
///
/// The scan's fall-back for a part that does not parse (`scan_text`) calls
/// `mentions_prefix` on the raw text, which contains `R` too when it hits.
/// Folding is compared per character (`perchar`: upper then lower case of each
/// character). `fold(s)` is `perchar(s)` with a final `σ` written `ς`, the one
/// context rule of the string fold, and `perchar` never writes `ς`: so
/// `fold(name)` inside `fold(value)` means `perchar(name)` inside
/// `perchar(value)`, whatever the neighbours of a value in the raw part are
/// (`fold` of one character is `perchar` of it, up to `ς`: tested for every
/// character). The raw text can only contain more than any one value.
#[cfg(test)]
pub(super) fn cannot_mention(bytes: &[u8], name: &str) -> bool {
    Needle::new(name).part_cannot_mention(bytes)
}

/// What a text or part must contain, folded, to mention the sheet `name`
/// (see [`cannot_mention`]): the longest run of `perchar(name)` without a
/// delimiter. `None`: nothing to search for, nothing is skipped.
pub(super) struct Needle {
    run: Option<String>,
    #[cfg(test)]
    name: String,
}

impl Needle {
    pub(super) fn new(name: &str) -> Self {
        let folded: String = name.chars().flat_map(perchar).collect();
        let run = folded
            .split(DELIMITERS)
            .filter(|run| !run.is_empty())
            .fold(None::<&str>, |best, run| match best {
                Some(b) if b.len() >= run.len() => Some(b),
                _ => Some(run),
            })
            .map(str::to_owned);
        Needle {
            run,
            #[cfg(test)]
            name: name.to_owned(),
        }
    }

    /// `true` only if no text or attribute value of this raw part can satisfy
    /// `mentions_prefix(value, name)`.
    pub(super) fn part_cannot_mention(&self, bytes: &[u8]) -> bool {
        #[cfg(test)]
        if let Some(answer) = prefilter_mode::answer(bytes, &self.name) {
            return answer;
        }
        let Some(run) = &self.run else { return false };
        if matches!(bytes, [0xff, 0xfe, ..] | [0xfe, 0xff, ..]) {
            return false;
        }
        let Ok(text) = std::str::from_utf8(bytes) else { return false };
        #[cfg(test)]
        let hazards = prefilter_mode::MODE.get() != prefilter_mode::Mode::IgnoresHazards;
        #[cfg(not(test))]
        let hazards = true;
        if hazards && has_markup_hazard(text) {
            return false;
        }
        #[cfg(test)]
        let split = prefilter_mode::MODE.get() != prefilter_mode::Mode::IgnoresSplitText;
        #[cfg(not(test))]
        let split = true;
        if split && has_text_before_a_child(text) {
            return false;
        }
        !contains_folded(text, run)
    }

    /// `true` only if this decoded text (a formula, a location, a name's
    /// text) cannot satisfy `mentions_prefix(text, name)`, nor name the sheet
    /// in a prefix `rewrite_formula` or `rewrite_location` would rewrite
    /// (such a prefix is `fold(a) == fold(name)`, `a` the prefix text with its
    /// quotes undone: it holds every run of `perchar(name)`).
    pub(super) fn text_cannot_mention(&self, text: &str) -> bool {
        #[cfg(test)]
        if let Some(answer) = prefilter_mode::answer(text.as_bytes(), &self.name) {
            return answer;
        }
        self.run.as_ref().is_some_and(|run| !contains_folded(text, run))
    }
}

/// Is `run` (already folded per character) inside the per-character fold of `text`?
fn contains_folded(text: &str, run: &str) -> bool {
    if text.is_ascii() {
        // ASCII letters fold to their lower case, nothing else changes
        if run.is_ascii() {
            let (hay, needle) = (text.as_bytes(), run.as_bytes());
            if hay.len() < 4096 {
                return hay.windows(needle.len()).any(|w| w.eq_ignore_ascii_case(needle));
            }
            return text.to_ascii_lowercase().contains(run);
        }
        return false;
    }
    // ASCII stretches are lower-cased in bulk, any other character folds alone
    let mut out: Vec<u8> = Vec::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let n = rest.bytes().position(|b| !b.is_ascii()).unwrap_or(rest.len());
        let start = out.len();
        out.extend_from_slice(&rest.as_bytes()[..n]);
        out[start..].make_ascii_lowercase();
        rest = &rest[n..];
        if let Some(c) = rest.chars().next() {
            let mut buf = [0; 4];
            for f in perchar(c) {
                out.extend_from_slice(f.encode_utf8(&mut buf).as_bytes());
            }
            rest = &rest[c.len_utf8()..];
        }
    }
    String::from_utf8(out).is_ok_and(|folded| folded.contains(run))
}

/// What no entity, normalization or escape can spell or change: [`Needle`]'s
/// runs lie between these.
const DELIMITERS: [char; 10] = [' ', '\t', '\n', '\r', '\'', '"', '&', '<', '>', '\u{fffd}'];

/// Does a start tag follow a character that is not a delimiter (`Q<x/>ux`)?
/// Only then can an element's joined text hold a run its raw bytes split
/// (`</f><v>` and indented XML do not count).
fn has_text_before_a_child(text: &str) -> bool {
    text.match_indices('<').any(|(at, _)| {
        !matches!(text.as_bytes().get(at + 1), Some(b'/' | b'?' | b'!'))
            && text[..at].chars().next_back().is_some_and(|c| !DELIMITERS.contains(&c))
    })
}

/// `upper` then `lower` case of one character (what `fold` does to a string,
/// without the string-level final-sigma rule).
fn perchar(c: char) -> impl Iterator<Item = char> {
    c.to_uppercase().flat_map(char::to_lowercase)
}

/// Something other than literal text can feed a value: see [`cannot_mention`].
fn has_markup_hazard(text: &str) -> bool {
    if text.contains("&#") || text.contains("<!") {
        return true;
    }
    // a PI other than the one at the very start (the declaration): that one is
    // before the root element, so it is in no element's text
    if text.match_indices("<?").any(|(at, _)| at != 0 && !(at == '\u{feff}'.len_utf8() && text.starts_with('\u{feff}'))) {
        return true;
    }
    // `_xHHHH_`, the escape `escape::decode` reads (`_xlfn.` is not one)
    let bytes = text.as_bytes();
    text.match_indices("_x").any(|(at, _)| {
        bytes.get(at + 2..at + 7).is_some_and(|e| e[..4].iter().all(u8::is_ascii_hexdigit) && e[4] == b'_')
    })
}

/// `true` only if parsing this part cannot find any of `markers` in an
/// element's local name, a text or an attribute value: the delete's
/// `check_tables_and_pivots` prefilter (ADR-0009 §5 note). Each marker is
/// one character (`[`) or a name: a name is spelled literally in its start
/// tag, and a single character of a decoded value is a literal character of
/// the raw part unless a numeric reference, a DOCTYPE entity, CDATA or a
/// comment feeds it, so no split by a child element can hide it. The hazards
/// are the rename's ([`has_markup_hazard`]) as they are: a PI or an
/// `_xHHHH_` escape supplies no value this check reads, so testing them here
/// is only conservative. The parse falls back to the raw text (lossy UTF-8)
/// when it fails; that holds the literal marker too. A part that is not UTF-8
/// (a UTF-16 BOM included: 0xFE and 0xFF never occur in UTF-8) is parsed.
pub(super) fn part_lacks_markers(bytes: &[u8], markers: &[&str]) -> bool {
    #[cfg(test)]
    if prefilter_mode::MARKERS_OFF.get() {
        return false;
    }
    let Ok(text) = std::str::from_utf8(bytes) else { return false };
    !has_markup_hazard(text) && !markers.iter().any(|m| text.contains(m))
}

/// `true` only if parsing this worksheet cannot find a `tabSelected` attribute:
/// `select_tab`'s prefilter. An attribute name is literal in its start tag; a DOCTYPE (which
/// the parse refuses) and invalid UTF-8 are among [`part_lacks_markers`]'s hazards, so such a
/// part is still parsed (and refused).
pub(super) fn lacks_tab_selected(bytes: &[u8]) -> bool {
    #[cfg(test)]
    if prefilter_mode::TAB_OFF.get() {
        return false;
    }
    let lacks = part_lacks_markers(bytes, &["tabSelected"]);
    #[cfg(test)]
    prefilter_mode::TAB_SKIPS.set(prefilter_mode::TAB_SKIPS.get() + u32::from(lacks));
    lacks
}

/// Test switches for the prefilter: off (the reference), and two mutants that
/// look for fewer spellings than `mentions_prefix` accepts.
#[cfg(test)]
pub(crate) mod prefilter_mode {
    use std::cell::Cell;

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub(crate) enum Mode {
        On,
        /// never skip: every part is scanned (what main does)
        Off,
        /// mutant: only `name!` is looked for, so `'name'!` (quoted) is missed
        MissesQuoted,
        /// mutant: `name!` and `'name'!`, so a 3-D endpoint `name:X!` is missed
        MissesEndpoints,
        /// mutant: entities, comments, CDATA and `_xHHHH_` escapes are not treated as hiding a name
        IgnoresHazards,
        /// mutant: a start tag right after text (`Q<x/>ux`, a name split by a child element) is not a hazard
        IgnoresSplitText,
    }

    thread_local! {
        pub(crate) static MODE: Cell<Mode> = const { Cell::new(Mode::On) };
        /// the delete's table/pivot prefilter off (`part_lacks_markers` never skips): main's path
        pub(crate) static MARKERS_OFF: Cell<bool> = const { Cell::new(false) };
        /// `select_tab`'s prefilter off (every worksheet without a staged or parsed tree is parsed): main's path
        pub(crate) static TAB_OFF: Cell<bool> = const { Cell::new(false) };
        /// worksheets `select_tab` did not parse, on this thread
        pub(crate) static TAB_SKIPS: Cell<u32> = const { Cell::new(0) };
    }

    pub(super) fn answer(bytes: &[u8], name: &str) -> Option<bool> {
        // decided before the text is lowered, so `On` costs nothing in a measurement
        match MODE.get() {
            Mode::On | Mode::IgnoresHazards | Mode::IgnoresSplitText => return None,
            Mode::Off => return Some(false),
            Mode::MissesQuoted | Mode::MissesEndpoints => {}
        }
        let text = String::from_utf8_lossy(bytes).to_lowercase();
        let name = name.to_lowercase();
        let any = |forms: &[String]| forms.iter().any(|f| text.contains(f.as_str()));
        match MODE.get() {
            Mode::On | Mode::IgnoresHazards | Mode::IgnoresSplitText | Mode::Off => None,
            Mode::MissesQuoted => Some(!any(&[format!("{name}!")])),
            Mode::MissesEndpoints => Some(!any(&[format!("{name}!"), format!("{name}'!")])),
        }
    }
}

fn scan_text(part: &str, text: &str, name: &str) -> Result<()> {
    if mentions_prefix(text, name) {
        return Err(Error::UnrewritableReference { part: part.to_owned(), location: "a part that is not well-formed XML".into() });
    }
    Ok(())
}

fn guid_shaped(value: &str) -> bool {
    let value = value.trim();
    let value = value.strip_circumfix('{', '}').unwrap_or(value);
    value.len() == 36 && value.bytes().enumerate().all(|(index, byte)| {
        if matches!(index, 8 | 13 | 18 | 23) { byte == b'-' } else { byte.is_ascii_hexdigit() }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structural_scan_checks_ignored_errors_uri() {
        let scan = |uri| {
            let xml = format!(
                r#"<worksheet xmlns="{SML}" xmlns:x14="{}" xmlns:xm="{}">
                    <extLst><ext uri="{uri}"><x14:ignoredErrors><x14:ignoredError>
                        <xm:sqref>A1:B2 C3</xm:sqref>
                    </x14:ignoredError></x14:ignoredErrors></ext></extLst>
                </worksheet>"#,
                crate::x14::NS_X14, crate::x14::NS_XM
            );
            scan_part("sheet.xml", xml.as_bytes(), PartKind::Worksheet, "", None)
        };
        scan("{01252117-D84E-4E92-8308-4BE1C098FCBB}").unwrap();
        std::assert_matches!(scan("{FC87AEE6-9EDD-4A0A-B7FB-166176984837}"), Err(Error::UnrewritableReference { .. }));
    }

    #[test]
    fn structural_scan_checks_the_sort_state_extension_path() {
        let scan = |uri| {
            let xml = format!(r#"<worksheet xmlns="{SML}">
                <autoFilter ref="A1:A5"><sortState ref="A1:A5"><extLst>
                    <ext uri="{uri}"><rd:richSortCondition
                        xmlns:rd="http://schemas.microsoft.com/office/spreadsheetml/2017/richdata2" ref="A2:A5"/>
                    </ext>
                </extLst></sortState></autoFilter>
            </worksheet>"#);
            scan_part("sheet.xml", xml.as_bytes(), PartKind::Worksheet, "", None)
        };
        scan("{0FC57C36-975A-43D2-8416-536B9B585D1B}").unwrap();
        std::assert_matches!(scan("{68452572-C921-441B-96FD-77FB3E787301}"), Err(Error::UnrewritableReference { .. }));
    }

    #[test]
    fn adr_0009_legacy_scan_places_still_accept_sheet_prefixes() {
        let worksheet = |body| format!(r#"<worksheet xmlns="{SML}">{body}</worksheet>"#);
        let cases = [
            (PartKind::Worksheet, worksheet("<sheetData><row><c><f>Data!A1</f><v>Data!A1</v><is><t>Data!A1</t><r><t>Data!A1</t></r></is></c></row></sheetData>")),
            (PartKind::Worksheet, worksheet(r#"<hyperlinks><hyperlink location="Data!A1"/></hyperlinks>"#)),
            (PartKind::Workbook, format!(r#"<workbook xmlns="{SML}"><definedNames><definedName>Data!A1</definedName></definedNames></workbook>"#)),
            (PartKind::Chart, format!(r#"<chart xmlns="{}"><f>Data!A1</f></chart>"#, locations::CHART_NS)),
            (PartKind::Chart, format!(r#"<chart xmlns="{}"><f>Data!A1</f></chart>"#, locations::C15_NS)),
            (PartKind::Relationships, r##"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Target="#Data!A1"/></Relationships>"##.into()),
            (PartKind::NonReference, "<t>Data!A1</t>".into()),
        ];
        let edit = PrefixEdit::Rename { old: "data".into(), new: "New" };
        for (kind, xml) in cases {
            scan_part("part.xml", xml.as_bytes(), kind, "Data", Some(&edit)).unwrap();
        }
    }

    #[test]
    fn extension_guid_in_reference_field_is_not_a_position() {
        let guid = "DEADBEEF-A123-B123-C123-DEADBEEFDEAD";
        let xml = format!(r#"<worksheet xmlns="{SML}"><extLst><ext uri="unknown">
            <unknown ref="{guid}"/><unknown ref="{{{guid}}}"/>
        </ext></extLst></worksheet>"#);
        assert!(lex(guid).unwrap().iter().any(|token| matches!(&token.kind, TokKind::Ref(_))));
        scan_part("sheet.xml", xml.as_bytes(), PartKind::Worksheet, "", None).unwrap();
        assert!(!guid_shaped("{01252117-D84E-4E92-8308-4BE1C098FCBG}"));
    }
}
