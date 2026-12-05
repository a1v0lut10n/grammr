// SPDX-License-Identifier: Apache-2.0

//! The command-line tool, run as a program.

#![cfg(feature = "generator")]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const CALC: &str = "E: E '+' E {left, 1} | Num;\nterminals Num: /\\d+/; Plus: '+';";
const AMBIGUOUS: &str = "E: E '+' E | Num;\nterminals Num: /\\d+/; Plus: '+';";

/// A directory of this test's own, empty.
fn directory(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("cli")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn grammr(dir: &Path, args: &[&str]) -> (Option<i32>, String, String) {
    let run = Command::new(env!("CARGO_BIN_EXE_grammr"));
    let Output {
        status,
        stdout,
        stderr,
    } = { run }.current_dir(dir).args(args).output().unwrap();
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
    (status.code(), text(stdout), text(stderr))
}

#[test]
fn a_parser_goes_beside_its_grammar() {
    let dir = directory("beside");
    std::fs::write(dir.join("calc.grammr"), CALC).unwrap();
    assert_eq!(
        grammr(&dir, &["calc.grammr"]),
        (Some(0), String::new(), String::new())
    );
    let parser = std::fs::read_to_string(dir.join("calc.rs")).unwrap();
    assert_eq!(parser, grammr::generate::generate(CALC).unwrap());

    // Made again, it is written over; a file of someone's own is not.
    std::fs::write(dir.join("calc.grammr"), CALC.replace("Num", "Number")).unwrap();
    assert_eq!(grammr(&dir, &["calc.grammr"]).0, Some(0));
    assert_ne!(
        std::fs::read_to_string(dir.join("calc.rs")).unwrap(),
        parser
    );
    std::fs::write(dir.join("calc.rs"), "fn mine() {}\n").unwrap();
    let (code, _, errors) = grammr(&dir, &["calc.grammr"]);
    assert_eq!(code, Some(1));
    assert_eq!(
        errors,
        "calc.grammr: error: calc.rs exists and grammr did not generate it: not overwritten\n"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("calc.rs")).unwrap(),
        "fn mine() {}\n"
    );
}

#[test]
fn where_the_parser_goes_can_be_said() {
    let dir = directory("output");
    std::fs::write(dir.join("calc.grammr"), CALC).unwrap();
    let parser = grammr::generate::generate(CALC).unwrap();
    assert_eq!(
        grammr(&dir, &["-o", "-", "calc.grammr"]),
        (Some(0), parser.clone(), String::new())
    );
    assert_eq!(grammr(&dir, &["--output=p.rs", "calc.grammr"]).0, Some(0));
    assert_eq!(
        grammr(&dir, &["--out-dir", "gen/deep", "calc.grammr"]).0,
        Some(0)
    );
    for file in ["p.rs", "gen/deep/calc.rs"] {
        assert_eq!(
            std::fs::read_to_string(dir.join(file)).unwrap(),
            parser,
            "{file}"
        );
    }
    assert!(!dir.join("calc.rs").exists());
    // Never over the grammar.
    let (code, _, errors) = grammr(&dir, &["-o", "calc.grammr", "calc.grammr"]);
    assert_eq!(code, Some(1));
    assert!(errors.contains("over the grammar"), "{errors}");
    assert_eq!(
        std::fs::read_to_string(dir.join("calc.grammr")).unwrap(),
        CALC
    );
}

#[test]
fn a_directory_is_searched_for_grammars() {
    let dir = directory("search");
    for sub in ["b/deeper", "target", ".hidden"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    for file in [
        "a.grammr",
        "b/deeper/c.grammr",
        "target/t.grammr",
        ".hidden/h.grammr",
    ] {
        std::fs::write(dir.join(file), CALC).unwrap();
    }
    // Not a grammar by its name: passed over, though it would not read.
    std::fs::write(dir.join("b/notes.txt"), "not a grammar").unwrap();
    assert_eq!(
        grammr(&dir, &["."]),
        (Some(0), String::new(), String::new())
    );
    assert!(dir.join("a.rs").exists() && dir.join("b/deeper/c.rs").exists());
    assert!(!dir.join("target/t.rs").exists() && !dir.join(".hidden/h.rs").exists());
    // A file that is named is read, whatever its name.
    std::fs::write(dir.join("old.rustemo"), CALC).unwrap();
    assert_eq!(grammr(&dir, &["old.rustemo"]).0, Some(0));
    assert!(dir.join("old.rs").exists());
    // One parser cannot be the parser of several grammars.
    let (code, _, errors) = grammr(&dir, &["-o", "p.rs", "."]);
    assert_eq!(code, Some(2));
    assert!(errors.contains("--out-dir"), "{errors}");
    // A directory that is named is searched, whatever its name; one
    // without a grammar is an error.
    assert_eq!(grammr(&dir, &[".hidden"]).0, Some(0));
    assert!(dir.join(".hidden/h.rs").exists());
    std::fs::create_dir(dir.join("empty")).unwrap();
    let (code, _, errors) = grammr(&dir, &["empty"]);
    assert_eq!(code, Some(1));
    assert_eq!(errors, "empty: error: no *.grammr file in it\n");
}

#[test]
fn errors_say_where() {
    let dir = directory("errors");
    std::fs::write(dir.join("bad.grammr"), "S: X ;;\nterminals X: 'x';").unwrap();
    std::fs::write(dir.join("good.grammr"), CALC).unwrap();
    // The others are still generated.
    let (code, out, errors) = grammr(&dir, &["bad.grammr", "good.grammr", "none.grammr"]);
    assert_eq!((code, out.as_str()), (Some(1), ""));
    let mut lines = errors.lines();
    assert_eq!(
        lines.next(),
        Some(
            "bad.grammr:1:7: error: syntax error: `;`, expected Terminals, Constraints, Name, Annotation or end of input"
        )
    );
    assert!(
        lines.next().unwrap().starts_with("none.grammr: error: "),
        "{errors}"
    );
    assert!(dir.join("good.rs").exists() && !dir.join("bad.rs").exists());
}

#[test]
fn a_grammar_with_conflicts_wants_a_glr_parser() {
    let dir = directory("glr");
    std::fs::write(dir.join("amb.grammr"), AMBIGUOUS).unwrap();
    let (code, _, errors) = grammr(&dir, &["amb.grammr"]);
    assert_eq!(code, Some(1));
    assert!(
        errors.starts_with("amb.grammr: error: 1 conflicts:\n  state "),
        "{errors}"
    );
    assert!(errors.contains("(--glr)"), "{errors}");
    assert!(!dir.join("amb.rs").exists());
    assert_eq!(
        grammr(&dir, &["--glr", "amb.grammr"]),
        (Some(0), String::new(), String::new())
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("amb.rs")).unwrap(),
        grammr::generate::generate_glr(AMBIGUOUS).unwrap()
    );
}

#[test]
fn check_reports_and_generates_nothing() {
    let dir = directory("check");
    std::fs::write(dir.join("amb.grammr"), AMBIGUOUS).unwrap();
    let (code, out, errors) = grammr(&dir, &["--check", "amb.grammr"]);
    assert_eq!((code, errors.as_str()), (Some(0), ""));
    assert_eq!(
        out,
        "amb.grammr: 2 terminals, 1 nonterminals, 2 productions; \
         lexer: 72 states, 72 classes, 10912 bytes; table: 5 states, 1 conflicts; \
         modes: 2, 11308 bytes, relex after 0 of 4 reducing entries; \
         GLR: 1 entries of several actions\n"
    );
    assert!(!dir.join("amb.rs").exists());
}

#[test]
fn the_arguments_are_checked() {
    let dir = directory("arguments");
    let usage = |args: &[&str], what: &str| {
        let (code, out, errors) = grammr(&dir, args);
        assert_eq!((code, out.as_str()), (Some(2), ""), "{args:?}");
        assert!(
            errors.starts_with(&format!("grammr: {what}")),
            "{args:?}: {errors}"
        );
    };
    usage(&[], "no grammar given");
    usage(&["--nope", "a.grammr"], "unknown option `--nope`");
    usage(&["a.grammr", "-o"], "--output needs a value");
    usage(
        &["-o", "a", "--out-dir", "b", "a.grammr"],
        "--output and --out-dir together",
    );
    usage(
        &["--check", "-o", "a", "a.grammr"],
        "--check generates nothing",
    );
    usage(
        &["--instabilities", "a.grammr"],
        "--instabilities goes with --check",
    );
    let (code, out, _) = grammr(&dir, &["--help"]);
    assert!(
        code == Some(0) && out.starts_with("Generate a parser"),
        "{out}"
    );
    let (code, out, _) = grammr(&dir, &["--version"]);
    assert_eq!(
        (code, out.as_str()),
        (Some(0), concat!("grammr ", env!("CARGO_PKG_VERSION"), "\n"))
    );
    // After `--`, everything is a path.
    let (code, _, errors) = grammr(&dir, &["--", "--glr"]);
    assert_eq!(code, Some(1));
    assert!(errors.starts_with("--glr: error: "), "{errors}");
}
