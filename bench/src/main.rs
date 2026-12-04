// SPDX-License-Identifier: Apache-2.0

//! `cargo run --release -p grammr-bench -- [--claims 1000,10000] [--rounds 15] [--json FILE]`

use grammr_bench::runner::{self, Options};
use std::process::ExitCode;

const USAGE: &str = "usage: grammr-bench [--claims N[,N...]] [--rounds N] [--json FILE]";

fn options() -> Result<(Options, Option<String>), String> {
    let mut options = Options::default();
    let mut json = None;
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
            "-h" | "--help" => return Err(USAGE.into()),
            _ => return Err(format!("unknown argument: {arg}\n{USAGE}")),
        }
    }
    if options.sizes.is_empty() || options.sizes.contains(&0) || options.rounds == 0 {
        return Err(format!("sizes and rounds must be positive\n{USAGE}"));
    }
    Ok((options, json))
}

fn main() -> ExitCode {
    let (options, json) = match options() {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::FAILURE;
        }
    };
    if cfg!(debug_assertions) {
        eprintln!("warning: debug build; timings are not meaningful. Use --release.");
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
