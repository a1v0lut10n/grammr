// SPDX-License-Identifier: Apache-2.0

//! Makes the parser that is checked in, `src/lang/stage0.rs`, again:
//! what the generator as it is makes of `src/lang/grammr.grammr`.
//!
//! ```bash
//! cargo run -p grammr-compiler --example bootstrap
//! ```
//!
//! It is seldom needed. The build generates the parser the generator
//! runs on (`build.rs`); the one checked in only has to read the
//! grammar of the language, and needs making again when that grammar
//! is to use notation it does not read yet.

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let lang = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lang");
    let text = std::fs::read_to_string(lang.join("grammr.grammr")).expect("the grammar");
    match grammr_compiler::generate::generate(&text) {
        Ok(source) => {
            // The file is part of this repository: its licence line
            // first, as on every source file here.
            let source = format!("// SPDX-License-Identifier: Apache-2.0\n{source}");
            std::fs::write(lang.join("stage0.rs"), source).expect("src/lang/stage0.rs written");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("src/lang/grammr.grammr: {error}");
            ExitCode::FAILURE
        }
    }
}
