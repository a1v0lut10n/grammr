// SPDX-License-Identifier: Apache-2.0

//! Generates the rustemo baseline parsers from the grammars under `src/`.

fn main() {
    println!("cargo:rerun-if-changed=src/rustemo_json/json.rustemo");
    // rustemo's defaults throughout: LR, LALR with Pager-style merging,
    // the regex lexer, the default builder, parser and actions in OUT_DIR.
    if let Err(e) = rustemo_compiler::Settings::new().process_dir() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
