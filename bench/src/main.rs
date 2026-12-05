// SPDX-License-Identifier: Apache-2.0

//! `cargo run --release -p grammr-bench -- [--claims 1000,10000] [--rounds 15] [--json FILE] [--cola-factors | --lexers | --grammr | --tables [--grammar FILE --text FILE]]`

use grammr_bench::factors;
use grammr_bench::generated;
use grammr_bench::lexers;
use grammr_bench::runner::{self, Options};
use grammr_bench::tables;
use std::process::ExitCode;

const USAGE: &str = "usage: grammr-bench [--claims N[,N...]] [--rounds N] [--json FILE] [--cola-factors | --lexers | --grammr | --tables [--grammar FILE --text FILE]]";

struct Args {
    options: Options,
    json: Option<String>,
    /// Run the cola cost-factor experiment in place of the main table.
    cola_factors: bool,
    /// Run grammr's generated lexers in place of the main table.
    lexers: bool,
    /// Run grammr's generated parsers in place of the main table.
    grammr: bool,
    /// Trace what a parse reads of the tables in place of the main
    /// table: of the ledgers' parsers, or of the parser of `grammar`
    /// on `text`.
    tables: bool,
    grammar: Option<String>,
    text: Option<String>,
}

fn args() -> Result<Args, String> {
    let mut options = Options::default();
    let mut json = None;
    let mut cola_factors = false;
    let mut lexers = false;
    let mut grammr = false;
    let mut tables = false;
    let mut grammar = None;
    let mut text = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value\n{USAGE}"));
        match arg.as_str() {
            "--claims" => {
                options.sizes = value()?
                    .split(',')
                    .map(|n| n.trim().parse().map_err(|_| format!("not a size: {n}")))
                    .collect::<Result<_, _>>()?;
            }
            "--rounds" => {
                options.rounds = value()?.parse().map_err(|_| "not a number of rounds")?;
            }
            "--json" => json = Some(value()?),
            "--cola-factors" => cola_factors = true,
            "--lexers" => lexers = true,
            "--grammr" => grammr = true,
            "--tables" => tables = true,
            "--grammar" => grammar = Some(value()?),
            "--text" => text = Some(value()?),
            "-h" | "--help" => return Err(USAGE.into()),
            _ => return Err(format!("unknown argument: {arg}\n{USAGE}")),
        }
    }
    if options.sizes.is_empty() || options.sizes.contains(&0) || options.rounds == 0 {
        return Err(format!("sizes and rounds must be positive\n{USAGE}"));
    }
    if [cola_factors, lexers, grammr, tables]
        .iter()
        .filter(|&&on| on)
        .count()
        > 1
    {
        return Err(format!("one experiment at a time\n{USAGE}"));
    }
    if (cola_factors || lexers || grammr || tables) && json.is_some() {
        return Err(format!("--json goes with the main table only\n{USAGE}"));
    }
    if grammar.is_some() != text.is_some() || (grammar.is_some() && !tables) {
        return Err(format!(
            "--grammar and --text go together, with --tables\n{USAGE}"
        ));
    }
    Ok(Args {
        options,
        json,
        cola_factors,
        lexers,
        grammr,
        tables,
        grammar,
        text,
    })
}

fn main() -> ExitCode {
    let Args {
        options,
        json,
        cola_factors,
        lexers,
        grammr,
        tables,
        grammar,
        text,
    } = match args() {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::FAILURE;
        }
    };
    if cfg!(debug_assertions) {
        eprintln!("warning: debug build; timings are not meaningful. Use --release.");
    }
    if tables {
        let rows = match (grammar, text) {
            (Some(grammar), Some(text)) => {
                let read =
                    |path: &str| std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"));
                read(&grammar).and_then(|source| {
                    let text = read(&text)?;
                    let row = tables::measure(&grammar, &source, &text, None, options.rounds)?;
                    Ok(vec![row])
                })
            }
            _ => tables::run(&options.sizes, options.rounds),
        };
        return match rows {
            Ok(rows) => {
                print!("{}", tables::table(&rows));
                ExitCode::SUCCESS
            }
            Err(message) => {
                eprintln!("{message}");
                ExitCode::FAILURE
            }
        };
    }
    if grammr {
        return match generated::run(&options.sizes, options.rounds) {
            Ok(rows) => {
                print!("{}", generated::table(&rows));
                ExitCode::SUCCESS
            }
            Err(message) => {
                eprintln!("{message}");
                ExitCode::FAILURE
            }
        };
    }
    if lexers {
        return match lexers::run(&options.sizes, options.rounds) {
            Ok(rows) => {
                print!("{}", lexers::table(&rows));
                ExitCode::SUCCESS
            }
            Err(message) => {
                eprintln!("{message}");
                ExitCode::FAILURE
            }
        };
    }
    if cola_factors {
        return match factors::run(&options) {
            Ok(rows) => {
                print!("{}", factors::table(&rows));
                ExitCode::SUCCESS
            }
            Err(message) => {
                eprintln!("{message}");
                ExitCode::FAILURE
            }
        };
    }
    let measurements = match runner::run(&options) {
        Ok(measurements) => measurements,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::FAILURE;
        }
    };
    print!("{}", runner::table(&measurements));
    if let Some(path) = json {
        if let Err(e) = std::fs::write(&path, runner::json(&options, &measurements) + "\n") {
            eprintln!("{path}: {e}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}
