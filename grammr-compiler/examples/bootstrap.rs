// SPDX-License-Identifier: Apache-2.0

//! Regenerates the parser of grammr's grammar language,
//! `src/lang/parser.rs`, from `src/lang/grammr.rustemo`, with the
//! generator as it is: the one built on the parser that is checked in.
//!
//! ```bash
//! cargo run -p grammr-compiler --example bootstrap
//! ```
//!
//! Run it after changing the grammar of the language, or the generator
//! in a way that changes what it emits; `tests/bootstrap.rs` fails
//! until the file is what the generator makes.

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let lang = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lang");
    let text = std::fs::read_to_string(lang.join("grammr.rustemo")).expect("the grammar");
    match grammr_compiler::generate::generate(&text) {
        Ok(source) => {
            // The file is part of this repository: its licence line
            // first, as on every source file here.
            let source = format!("// SPDX-License-Identifier: Apache-2.0\n{source}");
            std::fs::write(lang.join("parser.rs"), source).expect("src/lang/parser.rs written");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("src/lang/grammr.rustemo: {error}");
            ExitCode::FAILURE
        }
    }
}
