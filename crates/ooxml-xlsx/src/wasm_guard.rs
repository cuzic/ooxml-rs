//! Guard: `Instant::now` and `SystemTime::now` panic on wasm32-unknown-unknown, so no library
//! code of this crate may name them (a call, a path such as `unwrap_or_else(Instant::now)`, or
//! a `use`d alias is not tracked: the import itself is a hit only through the full path).
//! Code inside a `#[cfg(test)]` item and test-only files are exempt; the two uses that predate
//! the phase timers are listed in `KNOWN`.

use std::fs;
use std::path::{Path, PathBuf};

/// The ADR-0040 gate for test-only library items.
const TEST_GATE: &str = "#[cfg(any(test, feature = \"test-support\"))]";
const NEEDLES: [&str; 2] = ["Instant::now", "SystemTime::now"];

/// Pre-existing library uses (clock-reading constructors), outside the phase timers:
/// (file, the trimmed line).
const KNOWN: [(&str, &str); 2] = [
    ("workbook.rs", "Self::new_at(std::time::SystemTime::now())"),
    ("comments/threads.rs", "let timestamp = crate::core_props::w3cdtf(self.timestamp.unwrap_or_else(SystemTime::now));"),
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// `line` without its `//` comment, string literals and char literals blanked (so braces and
/// needles inside them do not count).
fn code_of(line: &str) -> String {
    let mut out = String::new();
    let mut chars = line.chars().peekable();
    let mut in_str = false;
    while let Some(c) = chars.next() {
        if in_str {
            match c {
                '\\' => {
                    chars.next();
                }
                '"' => in_str = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '/' if chars.peek() == Some(&'/') => break,
            '\'' => {
                // a char literal ('{', '\'') or a lifetime
                let rest: String = chars.clone().take(3).collect();
                if rest.starts_with('\\') {
                    for _ in 0..3 {
                        chars.next();
                    }
                } else if rest.chars().nth(1) == Some('\'') {
                    chars.next();
                    chars.next();
                } else {
                    out.push(c);
                }
            }
            _ => out.push(c),
        }
    }
    out
}

/// The lines of `src` that lie outside every `#[cfg(test)]` item, as (line number, code).
/// An item runs from its attribute to the `;` or `,` at depth 0 (a statement, a field), the `}`
/// closing its body, or a `}`, `)` or `]` closing the enclosing block (a last field, element or
/// argument without `,`). Parentheses
/// and brackets count as depth too, so a `,` or `;` inside `(a, b)` or `[u8; 3]` does not end it.
fn library_lines(src: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut skipping: Option<i32> = None; // brace depth inside the skipped item; None = outside
    let mut opened = false;
    for (i, raw) in src.lines().enumerate() {
        let code = code_of(raw);
        let t = code.trim();
        if skipping.is_none() {
            if t.starts_with("#[cfg(test)]") || raw.trim().starts_with(TEST_GATE) || t == "#![cfg(test)]" {
                skipping = Some(0);
                opened = false;
            } else {
                out.push((i + 1, code));
                continue;
            }
        }
        let mut depth = skipping.unwrap();
        let mut done = false;
        for c in code.chars() {
            match c {
                '{' => {
                    depth += 1;
                    opened = true;
                }
                '(' | '[' => depth += 1,
                ')' | ']' => {
                    depth -= 1;
                    if depth < 0 {
                        done = true;
                    }
                }
                '}' => {
                    depth -= 1;
                    if (depth == 0 && opened) || depth < 0 {
                        done = true;
                    }
                }
                ';' | ',' if depth == 0 => done = true,
                _ => {}
            }
        }
        // `#[cfg(test)] fn f() {}` on one line, or an attribute line alone: keep going
        skipping = if done { None } else { Some(depth) };
    }
    out
}

/// Files only compiled under `cfg(test)`: `#[cfg(test)] mod x;` declarations, and `tests`
/// directories and `*tests.rs` files.
fn test_only(files: &[PathBuf], root: &Path) -> Vec<PathBuf> {
    let mut only = Vec::new();
    for f in files {
        let rel = f.strip_prefix(root).unwrap();
        let name = rel.file_name().unwrap().to_string_lossy();
        if name.ends_with("tests.rs") || rel.components().any(|c| c.as_os_str() == "tests") {
            only.push(f.clone());
        }
        let src = fs::read_to_string(f).unwrap();
        let lines: Vec<&str> = src.lines().collect();
        for (i, l) in lines.iter().enumerate() {
            if l.trim() != "#[cfg(test)]" && l.trim() != TEST_GATE {
                continue;
            }
            let Some(next) = lines[i + 1..].iter().map(|l| l.trim()).find(|l| !l.starts_with("#[")) else { continue };
            let decl = next.strip_prefix("pub(crate) ").or_else(|| next.strip_prefix("pub ")).unwrap_or(next);
            if let Some(m) = decl.strip_prefix("mod ").and_then(|m| m.strip_suffix(';')) {
                let dir = if matches!(name.as_ref(), "mod.rs" | "lib.rs") {
                    f.parent().unwrap().to_owned()
                } else {
                    f.with_extension("")
                };
                only.push(dir.join(format!("{m}.rs")));
                only.push(dir.join(m).join("mod.rs"));
            }
        }
    }
    only
}

fn hits(src: &str) -> Vec<(usize, String)> {
    library_lines(src).into_iter().filter(|(_, c)| NEEDLES.iter().any(|n| c.contains(n))).collect()
}

#[test]
fn no_clock_read_in_the_library_path() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    let skip = test_only(&files, &root);
    let mut bad = Vec::new();
    for f in &files {
        if skip.contains(f) {
            continue;
        }
        let rel = f.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        for (n, code) in hits(&fs::read_to_string(f).unwrap()) {
            if !KNOWN.iter().any(|(k, l)| *k == rel && code.trim() == *l) {
                bad.push(format!("{rel}:{n}: {}", code.trim()));
            }
        }
    }
    assert!(bad.is_empty(), "a clock read in the library path (a wasm32 panic): {bad:#?}");
}

#[test]
fn the_guard_sees_what_it_must() {
    // a call, a path, a full path, a cfg(test) statement followed by a bare call
    for src in [
        "fn f() { let t = Instant::now(); }",
        "fn f() { x.unwrap_or_else(Instant::now); }",
        "fn f() { std::time::SystemTime::now() }",
        "fn f() {\n    #[cfg(test)]\n    let a = 1;\n    let t = Instant::now();\n}",
        "#[cfg(test)]\nmod a { fn f() {} }\nfn g() { Instant::now(); }",
        // a cfg(test) field (575-m2): a struct, then a struct literal
        "struct S {\n    #[cfg(test)]\n    a: bool,\n    b: u8,\n}\nfn f() { let t = Instant::now(); }",
        "fn g() -> S {\n    S {\n        #[cfg(test)]\n        a: true,\n        b: 0,\n    }\n}\nfn f() { let t = Instant::now(); }",
        "struct S {\n    #[cfg(test)]\n    a: bool\n}\nfn f() { let t = Instant::now(); }",
        // the last cfg(test) tuple field, array element, argument (594-m1)
        "struct S(\n    #[cfg(test)] u8\n);\nfn g() {\n    let t = Instant::now();\n}",
        "fn g() {\n    let v = [\n        1,\n        #[cfg(test)]\n        2\n    ];\n    let t = Instant::now();\n}",
        "fn f(\n    #[cfg(test)] a: u8\n) {\n    let t = Instant::now();\n}",
    ] {
        assert_eq!(hits(src).len(), 1, "{src}");
    }
    // exempt: cfg(test) items of every shape, comments, strings
    for src in [
        "#[cfg(test)]\nfn tick() -> T {\n    std::time::Instant::now()\n}",
        "#[cfg(test)]\nmod t {\n    fn f() { let s = \"}\"; Instant::now(); }\n}",
        "fn f() {\n    #[cfg(test)]\n    let t = Instant::now();\n}",
        "#[cfg(test)]\n#[test]\nfn x() {\n    if a { b } else { c }\n    Instant::now();\n}",
        "// Instant::now()\nfn f() { let s = \"Instant::now\"; }",
        "#[cfg(test)]\nfn f(a: u8, b: [u8; 2]) {\n    Instant::now();\n}",
    ] {
        assert!(hits(src).is_empty(), "{src}: {:?}", hits(src));
    }
}
