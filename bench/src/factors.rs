// SPDX-License-Identifier: Apache-2.0

//! What makes cola on rustemo slower than JSON on rustemo.
//!
//! Three things differ between colap's parser and the JSON baseline, and
//! this experiment switches each one separately:
//!
//! - **layout**: cola's grammar has a `Layout` rule, for which rustemo runs
//!   a nested parser between tokens; without one it skips whitespace itself;
//! - **locations**: colap asks rustemo to put a source span on every AST
//!   node; rustemo's default is not to;
//! - **text**: the cola ledger is indented, one field per line; the JSON
//!   one is compact.
//!
//! Every combination is a row: two generated parsers times two builder
//! settings times two texts.

use crate::ledger::{self, Format};
use crate::parsers::{Case, Reading, Summary};
use crate::runner::{Measurement, Options, measure};
use rustemo::Parser as _;
use std::fmt::Write as _;
use std::hint::black_box;
use std::time::Instant;

/// A timed, verified reading through one generated cola parser. The four
/// parsers have the same AST shape (with or without spans, which deref
/// away), so one body serves them all.
macro_rules! cola_reader {
    ($name:ident, $parser:path, $actions:path) => {
        fn $name(text: &str) -> Result<Reading, String> {
            use $actions::{Entity, FieldValue, Item, Scalar};
            use $parser as ColaParser;

            let parser = ColaParser::new();
            let start = Instant::now();
            let ast = black_box(parser.parse(black_box(text)));
            let elapsed = start.elapsed();
            let ast = ast.map_err(|e| e.to_string())?;

            let mut summary = Summary {
                claims: 0,
                fields: 0,
                weight_sum: Some(0),
            };
            let ledger = match ast.as_deref() {
                Some([Entity::PluralEntity(ledger)]) => ledger,
                _ => return Err("expected one plural entity".into()),
            };
            for item in ledger.entity_definition.iter().flatten() {
                let Item::Entity(claim) = item else {
                    return Err("field at ledger level".into());
                };
                let Entity::SingularEntity(claim) = claim.as_ref() else {
                    return Err("claim is not a singular entity".into());
                };
                summary.claims += 1;
                for item in claim.entity_definition.iter().flatten() {
                    let (Item::Field1(field) | Item::Field2(field)) = item else {
                        continue;
                    };
                    summary.fields += 1;
                    if field.identifier.as_str() == "weight" {
                        let FieldValue::Scalar(Scalar::Number(n)) = &field.field_value else {
                            return Err("weight is not a number".into());
                        };
                        let n: u64 = n.parse().map_err(|_| "weight is not an integer")?;
                        summary.weight_sum = summary.weight_sum.map(|s| s + n);
                    }
                }
            }
            Ok(Reading { elapsed, summary })
        }
    };
}

cola_reader!(
    layout_loc,
    crate::rustemo_cola::loc::cola_layout::ColaLayoutParser,
    crate::rustemo_cola::loc::cola_layout_actions
);
cola_reader!(
    layout_plain,
    crate::rustemo_cola::plain::cola_layout::ColaLayoutParser,
    crate::rustemo_cola::plain::cola_layout_actions
);
cola_reader!(
    ws_loc,
    crate::rustemo_cola::loc::cola_ws::ColaWsParser,
    crate::rustemo_cola::loc::cola_ws_actions
);
cola_reader!(
    ws_plain,
    crate::rustemo_cola::plain::cola_ws::ColaWsParser,
    crate::rustemo_cola::plain::cola_ws_actions
);

/// One combination of the three switches, measured.
#[derive(Debug, Clone)]
pub struct Row {
    /// `Layout` rule in the grammar (true) or built-in skipping (false).
    pub layout_rule: bool,
    /// Source spans on the AST nodes.
    pub locations: bool,
    /// One-line text (true) or indented (false).
    pub compact: bool,
    pub measurement: Measurement,
}

/// All eight combinations at each size, then the JSON reference rows.
pub fn run(options: &Options) -> Result<Vec<Row>, String> {
    type Read = fn(&str) -> Result<Reading, String>;
    let parsers: [(bool, bool, Read); 4] = [
        (true, true, layout_loc),
        (true, false, layout_plain),
        (false, true, ws_loc),
        (false, false, ws_plain),
    ];
    let mut rows = Vec::new();
    for &claims in &options.sizes {
        let texts = [
            (false, ledger::write(Format::Cola, claims)),
            (true, ledger::write_cola_compact(claims)),
        ];
        for (compact, text) in &texts {
            for &(layout_rule, locations, read) in &parsers {
                let case = Case {
                    format: Format::Cola,
                    parser: "rustemo 0.9.1 (cola)",
                    result: "AST",
                    read,
                };
                rows.push(Row {
                    layout_rule,
                    locations,
                    compact: *compact,
                    measurement: measure(&case, text, claims, options.rounds)?,
                });
            }
        }
    }
    Ok(rows)
}

pub fn table(rows: &[Row]) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{:>7}  {:<9} {:<9} {:<9} {:>9} {:>9} {:>9} {:>8} {:>9}",
        "claims",
        "text",
        "layout",
        "locations",
        "bytes",
        "best ms",
        "median ms",
        "MB/s",
        "us/claim"
    );
    for row in rows {
        let m = &row.measurement;
        let _ = writeln!(
            out,
            "{:>7}  {:<9} {:<9} {:<9} {:>9} {:>9.2} {:>9.2} {:>8.1} {:>9.2}",
            m.claims,
            if row.compact { "compact" } else { "indented" },
            if row.layout_rule { "rule" } else { "built-in" },
            if row.locations { "spans" } else { "none" },
            m.bytes,
            m.best.as_secs_f64() * 1e3,
            m.median.as_secs_f64() * 1e3,
            m.megabytes_per_second(),
            m.micros_per_claim(),
        );
    }
    out
}
