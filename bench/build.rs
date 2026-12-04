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

use grammr_compiler::grammar::Grammar;
use grammr_compiler::lexer::ModeTables;
use rustemo_compiler::Settings;
use std::path::{Path, PathBuf};

/// Generate a grammr lexer for the grammar: every terminal its start rule
/// can reach in one mode, and its `Layout` rule (or, without one,
/// whitespace) as the lexer's layout.
fn grammr_lexer(grammar: &Path, out: &Path) {
    let fail = |message: String| -> ! { panic!("{}: {message}", grammar.display()) };
    let text = std::fs::read_to_string(grammar).unwrap_or_else(|e| fail(e.to_string()));
    let spec = Grammar::parse(&text)
        .and_then(|grammar| grammar.lexer_mode())
        .unwrap_or_else(|e| fail(e.to_string()));
    let tables = ModeTables::build(&spec).unwrap_or_else(|e| fail(e.to_string()));
    std::fs::write(out, tables.emit()).expect("writable OUT_DIR");
}

/// Generate a grammr parser for the grammar: one self-contained source
/// file, tables and runtime.
fn grammr_parser(grammar: &Path, out: &Path) {
    let text = std::fs::read_to_string(grammar).expect("readable grammar");
    let source = grammr_compiler::generate::generate(&text)
        .unwrap_or_else(|e| panic!("{}: {e}", grammar.display()));
    std::fs::write(out, source).expect("writable OUT_DIR");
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
    grammr_parser(
        &root.join("src/rustemo_cola/cola_layout.rustemo"),
        &out.join("grammr_cola_parser.rs"),
    );
    grammr_parser(
        &root.join("src/rustemo_json/json.rustemo"),
        &out.join("grammr_json_parser.rs"),
    );
    for (settings, grammar) in jobs {
        println!("cargo:rerun-if-changed={grammar}");
        if let Err(e) = settings.process_grammar(&root.join(grammar)) {
            eprintln!("{grammar}: {e}");
            std::process::exit(1);
        }
    }
}
