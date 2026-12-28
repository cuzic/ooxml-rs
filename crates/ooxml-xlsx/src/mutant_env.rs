//! `OOXML_MUTANT=<Enum>::<Variant>`: switches one named mutant on for every test of the lib
//! test binary (#753; `tools/mutation-parity.sh`). Test-only: the module is `cfg(test)`, so
//! no production build contains any of it. A test that sets a mutant itself overrides the
//! default; one that cannot meaningfully run with another mutant on calls [`own`].

use std::sync::LazyLock;

/// A named-mutant enum and the full list of its variants (checked against the source by a test).
pub(crate) trait Named: Copy + std::fmt::Debug + 'static {
    const NAME: &'static str;
    const ALL: &'static [Self];
}

static REQUESTED: LazyLock<Option<String>> = LazyLock::new(|| std::env::var("OOXML_MUTANT").ok().filter(|s| !s.is_empty()));

/// The variant of `E` that `OOXML_MUTANT` names, if it names one.
pub(crate) fn default<E: Named>() -> Option<E> {
    let (e, v) = REQUESTED.as_deref()?.split_once("::")?;
    if e != E::NAME {
        return None;
    }
    E::ALL.iter().copied().find(|x| format!("{x:?}") == v)
}

/// Whether `OOXML_MUTANT` is set at all.
pub(crate) fn active() -> bool {
    REQUESTED.is_some()
}

/// Marker in the panic message of a test that sets its own mutant ("kills mutant X" tests):
/// the script does not count such a failure as a kill. Libtest has no runtime skip, so this
/// is the nearest thing.
pub(crate) const SKIP: &str = "OOXML_MUTANT_SKIP";

/// Called where a test switches a mutant on itself: skips the test under `OOXML_MUTANT`.
pub(crate) fn own() {
    if active() {
        // The script reads this list to tell a skipping test from a killed one while the run is on.
        if let (Ok(log), Some(name)) = (std::env::var("OOXML_MUTANT_SKIPLOG"), std::thread::current().name()) {
            use std::io::Write;
            let _ = std::fs::OpenOptions::new().create(true).append(true).open(log).and_then(|mut f| writeln!(f, "{name}"));
        }
        panic!("{SKIP}: the test sets its own mutant");
    }
}

/// `named_mutant!(Enum, "file.rs", [A, B])` after the enum's definition (`"file.rs"` is the file
/// holding it; `None` variants are not mutants and stay out of the list).
macro_rules! named_mutant {
    ($e:ident, $src:literal, [$($v:ident),* $(,)?]) => {
        impl $crate::mutant_env::Named for $e {
            const NAME: &'static str = stringify!($e);
            const ALL: &'static [Self] = &[$(Self::$v),*];
        }
        mod named_mutant_tests {
            #[test]
            fn all_variants_are_listed() {
                let src = include_str!($src);
                let start = src.find(concat!("enum ", stringify!($e), " {")).expect("enum in its file");
                let body = &src[start..];
                let body = &body[..body.find("\n}").or_else(|| body.find("\n    }")).unwrap()];
                let mut found: Vec<&str> = body
                    .lines()
                    .skip(1)
                    .map(str::trim)
                    .filter(|l| !l.is_empty() && !l.starts_with("//") && !l.starts_with("#["))
                    .map(|l| l.trim_end_matches(','))
                    .filter(|v| *v != "None")
                    .collect();
                let mut listed: Vec<String> = <super::$e as $crate::mutant_env::Named>::ALL.iter().map(|v| format!("{v:?}")).collect();
                found.sort_unstable();
                listed.sort_unstable();
                assert_eq!(found, listed, "{}: a variant is missing from (or extra in) the named_mutant! list", stringify!($e));
            }

            /// `tools/mutation-parity.sh` reads the list from here.
            #[test]
            #[ignore = "prints the list for tools/mutation-parity.sh"]
            fn print_list() {
                for v in <super::$e as $crate::mutant_env::Named>::ALL {
                    println!("MUTANT {}::{v:?}", stringify!($e));
                }
            }
        }
    };
}
pub(crate) use named_mutant;
