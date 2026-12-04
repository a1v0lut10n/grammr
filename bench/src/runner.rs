// SPDX-License-Identifier: Apache-2.0

//! Runs the cases over ledgers of several sizes and reports.

use crate::ledger::{self, Expected, Format};
use crate::parsers::{Case, Summary, cases};
use std::fmt::Write as _;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Options {
    /// Ledger sizes, in claims.
    pub sizes: Vec<usize>,
    /// Timed readings per case and size, after one untimed warm-up.
    pub rounds: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            sizes: vec![1_000, 10_000],
            rounds: 15,
        }
    }
}

/// One case at one ledger size.
#[derive(Debug, Clone)]
pub struct Measurement {
    pub format: Format,
    pub parser: &'static str,
    pub result: &'static str,
    pub claims: usize,
    pub bytes: usize,
    pub best: Duration,
    pub median: Duration,
}

impl Measurement {
    pub fn micros_per_claim(&self) -> f64 {
        self.best.as_secs_f64() * 1e6 / self.claims as f64
    }

    pub fn megabytes_per_second(&self) -> f64 {
        self.bytes as f64 / 1e6 / self.best.as_secs_f64()
    }
}

fn check(summary: Summary, expected: Expected) -> Result<(), String> {
    if summary.claims != expected.claims {
        return Err(format!(
            "{} claims read, {} written",
            summary.claims, expected.claims
        ));
    }
    if summary.fields != expected.fields {
        return Err(format!(
            "{} fields read, {} written",
            summary.fields, expected.fields
        ));
    }
    match summary.weight_sum {
        Some(sum) if sum != expected.weight_sum => Err(format!(
            "weights add up to {sum}, written {}",
            expected.weight_sum
        )),
        _ => Ok(()),
    }
}

pub(crate) fn measure(
    case: &Case,
    text: &str,
    claims: usize,
    rounds: usize,
) -> Result<Measurement, String> {
    let expected = ledger::expected(claims);
    let fail = |message: String| {
        format!(
            "{} / {} at {claims} claims: {message}",
            case.format.name(),
            case.parser
        )
    };
    // Warm-up: caches, lazily built regexes, the allocator.
    check((case.read)(text).map_err(fail)?.summary, expected).map_err(fail)?;
    let mut times = Vec::with_capacity(rounds);
    for _ in 0..rounds.max(1) {
        let reading = (case.read)(text).map_err(fail)?;
        check(reading.summary, expected).map_err(fail)?;
        times.push(reading.elapsed);
    }
    times.sort();
    Ok(Measurement {
        format: case.format,
        parser: case.parser,
        result: case.result,
        claims,
        bytes: text.len(),
        best: times[0],
        median: times[times.len() / 2],
    })
}

/// Every case at every size. Fails on the first wrong reading: a timing
/// of a parse that returned the wrong data is not a result.
pub fn run(options: &Options) -> Result<Vec<Measurement>, String> {
    let cases = cases();
    let mut out = Vec::new();
    for &claims in &options.sizes {
        for format in Format::ALL {
            // Generated once per format, before any clock starts.
            let text = ledger::write(format, claims);
            for case in cases.iter().filter(|c| c.format == format) {
                out.push(measure(case, &text, claims, options.rounds)?);
            }
        }
    }
    Ok(out)
}

/// The reference a size's ratios are taken against: JSON read by serde_json.
fn reference(measurements: &[Measurement], claims: usize) -> Option<&Measurement> {
    measurements
        .iter()
        .find(|m| m.claims == claims && m.format == Format::Json && m.parser == "serde_json")
}

pub fn table(measurements: &[Measurement]) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{:>7}  {:<5} {:<28} {:<12} {:>9} {:>9} {:>9} {:>8} {:>9} {:>7}",
        "claims",
        "fmt",
        "parser",
        "builds",
        "bytes",
        "best ms",
        "median ms",
        "MB/s",
        "us/claim",
        "x json"
    );
    for m in measurements {
        let ratio = reference(measurements, m.claims)
            .map(|r| m.best.as_secs_f64() / r.best.as_secs_f64())
            .map_or(String::from("-"), |r| format!("{r:.1}"));
        let _ = writeln!(
            out,
            "{:>7}  {:<5} {:<28} {:<12} {:>9} {:>9.2} {:>9.2} {:>8.1} {:>9.2} {:>7}",
            m.claims,
            m.format.name(),
            m.parser,
            m.result,
            m.bytes,
            m.best.as_secs_f64() * 1e3,
            m.median.as_secs_f64() * 1e3,
            m.megabytes_per_second(),
            m.micros_per_claim(),
            ratio,
        );
    }
    out
}

/// The measurements as a JSON document, for keeping runs side by side.
pub fn json(options: &Options, measurements: &[Measurement]) -> String {
    let rows: Vec<serde_json::Value> = measurements
        .iter()
        .map(|m| {
            serde_json::json!({
                "format": m.format.name(),
                "parser": m.parser,
                "builds": m.result,
                "claims": m.claims,
                "bytes": m.bytes,
                "best_ns": m.best.as_nanos() as u64,
                "median_ns": m.median.as_nanos() as u64,
            })
        })
        .collect();
    let doc = serde_json::json!({
        "harness": env!("CARGO_PKG_NAME"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "debug_assertions": cfg!(debug_assertions),
        "rounds": options.rounds,
        "measurements": rows,
    });
    serde_json::to_string_pretty(&doc).expect("a JSON value serialises")
}
