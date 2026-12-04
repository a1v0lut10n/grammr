// SPDX-License-Identifier: Apache-2.0

//! Generates the rustemo baseline parsers from the grammars under `src/`.
//!
//! rustemo's defaults throughout (LR, LALR with Pager-style merging, the
//! regex lexer, the default builder), with parser and actions in
//! `OUT_DIR`. The cola grammars are generated twice, with and without
//! location information on the AST, into `OUT_DIR/loc` and
//! `OUT_DIR/plain`.

use rustemo_compiler::Settings;
use std::path::PathBuf;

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
    for (settings, grammar) in jobs {
        println!("cargo:rerun-if-changed={grammar}");
        if let Err(e) = settings.process_grammar(&root.join(grammar)) {
            eprintln!("{grammar}: {e}");
            std::process::exit(1);
        }
    }
}
