// SPDX-License-Identifier: Apache-2.0

//! Read grammar files and report what grammr makes of each: the size of
//! the grammar, of the lexer mode built from all its terminals, of its LR
//! table, and of the lexer modes of the table's states. With
//! `--instabilities`, also which tokens must be lexed again and why.
//!
//! `cargo run -p grammr-compiler --example check -- [--instabilities] FILE.rustemo...`

use grammr_compiler::grammar::Grammar;
use grammr_compiler::lexer::ModeTables;
use grammr_compiler::modes::Lexer;
use grammr_compiler::table::{Options, Table};
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut failed = false;
    let verbose = std::env::args().any(|a| a == "--instabilities");
    for path in std::env::args().skip(1).filter(|a| a != "--instabilities") {
        let report = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| check(&text, verbose));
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

fn check(text: &str, verbose: bool) -> Result<String, String> {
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
            tables.bytes(!tables.fits_u16())
        )),
        Err(message) => report.push_str(&format!("; no lexer: {message}")),
    }
    match Table::build(&grammar, &Options::default()) {
        Ok(table) => {
            report.push_str(&format!(
                "; table: {} states, {} conflicts",
                table.states.len(),
                table.conflicts().len()
            ));
            match Lexer::build(&grammar, &table) {
                Ok(lexer) => {
                    let wide = !lexer.modes.iter().all(|m| m.tables.fits_u16());
                    let bytes: usize = lexer.modes.iter().map(|m| m.tables.bytes(wide)).sum();
                    report.push_str(&format!(
                        "; modes: {}, {bytes} bytes, relex after {} of {} reducing entries",
                        lexer.modes.len(),
                        lexer.relexed_entries(),
                        lexer.reductions,
                    ));
                    if verbose {
                        for instability in &lexer.instabilities {
                            report.push_str(&format!(
                                "\n    {}",
                                lexer.describe(&grammar, instability)
                            ));
                        }
                    }
                }
                Err(error) => report.push_str(&format!("; no modes: {error}")),
            }
        }
        Err(error) => report.push_str(&format!("; no table: {error}")),
    }
    // What a GLR parser's right-nulled table leaves to the driver,
    // and its lexer: terminals that match the same text.
    if let Ok(table) = Table::build(&grammar, &Options::glr()) {
        if let Ok(parser) = grammr_compiler::generate::Parser::glr(&grammar) {
            let glr = parser.glr.as_ref().expect("a GLR parser");
            report.push_str(&format!(
                "; GLR: {} entries of several actions",
                glr.conflicts
            ));
        }
        if let Ok(lexer) = Lexer::build_for(&grammar, &table, true) {
            let name = |&t: &u16| grammar.terminals[t as usize].name.as_str();
            let ties = lexer.ties.iter();
            let ties: Vec<String> = ties
                .map(|tie| tie.iter().map(name).collect::<Vec<_>>().join(" = "))
                .collect();
            if !ties.is_empty() {
                report.push_str(&format!(", {} ties ({})", ties.len(), ties.join("; ")));
            }
        }
    }
    Ok(report)
}
