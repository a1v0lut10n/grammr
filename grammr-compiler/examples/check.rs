// SPDX-License-Identifier: Apache-2.0

//! Read grammar files and report what grammr makes of each: the size of
//! the grammar, of the lexer mode built from its terminals, and of its LR
//! table.
//!
//! `cargo run -p grammr-compiler --example check -- FILE.rustemo...`

use grammr_compiler::grammar::Grammar;
use grammr_compiler::lexer::ModeTables;
use grammr_compiler::table::{Options, Table};
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut failed = false;
    for path in std::env::args().skip(1) {
        let report = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| check(&text));
        match report {
            Ok(report) => println!("{path}: {report}"),
            Err(message) => {
                failed = true;
                println!("{path}: error: {message}");
            }
        }
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn check(text: &str) -> Result<String, String> {
    let grammar = Grammar::parse(text).map_err(|e| e.to_string())?;
    let rules = grammar.nonterminals.len();
    let mut report = format!(
        "{} terminals, {rules} nonterminals, {} productions",
        grammar.terminals.len(),
        grammar.productions.len(),
    );
    let lexer = grammar
        .lexer_mode()
        .map_err(|e| e.to_string())
        .and_then(|spec| ModeTables::build(&spec).map_err(|e| e.to_string()));
    match lexer {
        Ok(tables) => report.push_str(&format!(
            "; lexer: {} states, {} classes, {} bytes",
            tables.states(),
            tables.class_count,
            tables.transitions.len() * 2
        )),
        Err(message) => report.push_str(&format!("; no lexer: {message}")),
    }
    match Table::build(&grammar, &Options::default()) {
        Ok(table) => report.push_str(&format!(
            "; table: {} states, {} conflicts",
            table.states.len(),
            table.conflicts().len()
        )),
        Err(error) => report.push_str(&format!("; no table: {error}")),
    }
    Ok(report)
}
