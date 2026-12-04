// SPDX-License-Identifier: Apache-2.0

//! Bootstrap: rustemo generates the parser of grammr's grammar language.
//!
//! Parser and default actions go to `OUT_DIR`; nothing generated is
//! checked in. This build script and the rustemo dependencies go away
//! when grammr generates its own parser (see `src/lang/mod.rs`).

use std::path::PathBuf;

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let grammar = "src/lang/grammr.rustemo";
    println!("cargo:rerun-if-changed={grammar}");
    println!("cargo:rerun-if-changed=build.rs");
    let settings = rustemo_compiler::Settings::new()
        .root_dir(root.clone())
        // Spans on AST nodes, for diagnostics that point into the grammar.
        .builder_loc_info(true);
    if let Err(e) = settings.process_grammar(&root.join(grammar)) {
        eprintln!("{grammar}: {e}");
        std::process::exit(1);
    }
}
