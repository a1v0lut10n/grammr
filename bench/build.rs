// SPDX-License-Identifier: Apache-2.0

//! Generates the parsers and lexers under test from the grammars under
//! `src/`: the rustemo baseline parsers, and grammr's lexers for the same
//! terminals.
//!
//! rustemo's defaults throughout (LR, LALR with Pager-style merging, the
//! regex lexer, the default builder), with parser and actions in
//! `OUT_DIR`. The cola grammars are generated twice, with and without
//! location information on the AST, into `OUT_DIR/loc` and
//! `OUT_DIR/plain`.

use grammr_compiler::lexer::{ModeSpec, ModeTables, Terminal};
use rustemo_compiler::Settings;
use std::path::{Path, PathBuf};

/// The terminals of a rustemo grammar file whose `terminals` section has
/// one `Name: 'text';`, `Name: "text";` or `Name: /regex/;` per line.
/// That is all the grammars here need; it is not a reader of the grammar
/// language, which grammr does not have yet.
fn terminals(grammar: &Path) -> Vec<Terminal> {
    let text = std::fs::read_to_string(grammar).expect("readable grammar");
    let (_, section) = text.split_once("\nterminals").expect("a terminals section");
    let mut out = Vec::new();
    for line in section.lines().map(str::trim) {
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        let (name, rest) = line.split_once(':').expect("Name: recognizer;");
        let rest = rest
            .trim()
            .strip_suffix(';')
            .expect("a rule ends in `;`")
            .trim();
        let inner = &rest[1..rest.len() - 1];
        out.push(match rest.as_bytes()[0] {
            b'\'' | b'"' => Terminal::literal(name.trim(), inner),
            b'/' => Terminal::regex(name.trim(), &inner.replace("\\/", "/")),
            other => panic!("{line}: unexpected recognizer start {:?}", other as char),
        });
    }
    out
}

/// Generate a grammr lexer for the grammar's terminals, all in one mode.
/// A terminal named `WS` is the grammar's layout, as in colap's `Layout`
/// rule; a grammar without one gets rustemo's built-in whitespace skipping.
fn grammr_lexer(grammar: &Path, out: &Path) {
    let (layout, terminals): (Vec<_>, Vec<_>) =
        terminals(grammar).into_iter().partition(|t| t.name == "WS");
    let layout = match layout.as_slice() {
        [] => vec![r"\s+".to_string()],
        [ws] => match &ws.recognizer {
            grammr_compiler::lexer::Recognizer::Regex(pattern) => vec![pattern.clone()],
            _ => panic!("WS is not a regex"),
        },
        _ => panic!("more than one WS"),
    };
    let tables = ModeTables::build(&ModeSpec { terminals, layout })
        .unwrap_or_else(|e| panic!("{}: {e}", grammar.display()));
    std::fs::write(out, tables.emit()).expect("writable OUT_DIR");
}

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("set by cargo"));
    let settings = || Settings::new().root_dir(root.clone());

    let mut jobs = vec![(settings(), "src/rustemo_json/json.rustemo")];
    for (dir, loc_info) in [("loc", true), ("plain", false)] {
        for grammar in [
            "src/rustemo_cola/cola_layout.rustemo",
            "src/rustemo_cola/cola_ws.rustemo",
        ] {
            let settings = settings()
                .out_dir_root(out.join(dir))
                .out_dir_actions_root(out.join(dir))
                .builder_loc_info(loc_info);
            jobs.push((settings, grammar));
        }
    }
    grammr_lexer(
        &root.join("src/rustemo_cola/cola_layout.rustemo"),
        &out.join("grammr_cola_lexer.rs"),
    );
    grammr_lexer(
        &root.join("src/rustemo_json/json.rustemo"),
        &out.join("grammr_json_lexer.rs"),
    );
    for (settings, grammar) in jobs {
        println!("cargo:rerun-if-changed={grammar}");
        if let Err(e) = settings.process_grammar(&root.join(grammar)) {
            eprintln!("{grammar}: {e}");
            std::process::exit(1);
        }
    }
}
