// SPDX-License-Identifier: Apache-2.0

//! What a parse reads of a generated parser's tables.
//!
//! The tables of a parser are larger than what a parse of one text
//! reads of them, and whether their size costs anything is a question
//! of that part: the lines of the cache it reads, and how often it
//! comes back to each. This experiment runs the LR driver and the
//! lexer loop again, on the tables in memory, and notes every read of
//! a table by the line of the cache it falls in. From that it reports
//!
//! - how much of the tables is read at all, and in how much of them
//!   most of the reads fall;
//! - the misses of a cache of a given size that held nothing but lines
//!   of the tables, the line read longest ago going first. A real
//!   cache also holds the input, the stacks and what is built, so
//!   these are a floor;
//! - the time of the real driver, recognising only, with the lexer's
//!   rows as they are emitted (`u16`) and with the same rows in twice
//!   the bytes (`u32`): what a larger footprint costs on this machine.
//!
//! No counter of the processor is read: the misses are of a model.

use crate::ledger::{self, Format};
use crate::lexers::{cola_tokens, json_tokens};
use grammr::generate::Parser;
use grammr::grammar::Grammar;
use grammr::runtime::lexer::Mode;
use grammr::runtime::parser::{ACCEPT, SHIFT, Tables, parse};
use grammr::table::Options;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::hint::black_box;
use std::time::{Duration, Instant};

/// The bytes of a line of the cache: 128 on Apple's processors, 64
/// elsewhere.
pub const LINE: usize = if cfg!(all(target_arch = "aarch64", target_vendor = "apple")) {
    128
} else {
    64
};

/// The sizes of cache the misses are counted for, in KiB.
pub const CACHES: [usize; 5] = [4, 8, 16, 32, 64];

/// The shares of the reads whose lines are counted.
pub const SHARES: [f64; 3] = [0.90, 0.99, 0.999];

/// The reads of a parse, by line.
#[derive(Default)]
struct Trace {
    /// The lines read, the one read last first.
    recent: Vec<u32>,
    /// How many reads found their line at each place of `recent`: with
    /// so many other lines read since it was.
    distance: Vec<u64>,
    /// The reads of a line not read before.
    first: u64,
    reads: u64,
    by_line: HashMap<u32, u64>,
}

impl Trace {
    fn read(&mut self, address: usize) {
        let line = (address / LINE) as u32;
        self.reads += 1;
        *self.by_line.entry(line).or_default() += 1;
        match self.recent.iter().position(|&l| l == line) {
            Some(at) => {
                if self.distance.len() <= at {
                    self.distance.resize(at + 1, 0);
                }
                self.distance[at] += 1;
                self.recent[..=at].rotate_right(1);
            }
            None => {
                self.first += 1;
                self.recent.insert(0, line);
            }
        }
    }

    /// The misses of a cache of so many lines.
    fn misses(&self, lines: usize) -> u64 {
        self.first + self.distance.iter().skip(lines).sum::<u64>()
    }

    /// In how many lines, the most read first, a share of the reads
    /// falls.
    fn lines_of(&self, share: f64) -> usize {
        let mut counts: Vec<u64> = self.by_line.values().copied().collect();
        counts.sort_unstable_by(|a, b| b.cmp(a));
        let (mut sum, mut lines) = (0u64, 0usize);
        for count in counts {
            if sum as f64 >= share * self.reads as f64 {
                break;
            }
            sum += count;
            lines += 1;
        }
        lines
    }
}

/// Where each table starts when they lie one after the other, as the
/// statics of a generated parser do.
struct Layout {
    classes: Vec<usize>,
    rows: Vec<usize>,
    /// The bytes of an entry of a lexer row.
    entry: usize,
    lr: usize,
    lhs: usize,
    relex: usize,
    end: usize,
}

impl Layout {
    fn of(parser: &Parser) -> Layout {
        let entry = if parser.wide() { 4 } else { 2 };
        let mut at = 0usize;
        let mut take = |bytes: usize| {
            let start = at;
            at += bytes.next_multiple_of(4);
            start
        };
        let (mut classes, mut rows) = (Vec::new(), Vec::new());
        for mode in &parser.lexer.modes {
            classes.push(take(256));
            rows.push(take(mode.tables.rows.len() * entry));
        }
        let lr = take(parser.rows.len() * 4);
        let lhs = take(parser.production_lhs.len() * 2);
        let relex = take(parser.relex.len());
        Layout {
            classes,
            rows,
            entry,
            lr,
            lhs,
            relex,
            end: at,
        }
    }
}

/// The LR driver and the lexer loop of `grammr::runtime`, reading what
/// they read and building nothing: the tokens shifted. `lexed` counts
/// the bytes each mode read.
fn trace(
    tables: &Tables<'_, u32>,
    input: &str,
    layout: &Layout,
    trace: &mut Trace,
    lexed: &mut [u64],
) -> Result<usize, String> {
    let bytes = input.as_bytes();
    let rows = tables.rows;
    let goto_base = 2 + tables.terminals;
    let mut states: Vec<u32> = vec![0];
    let mut state = 0usize;
    let mut pos = 0usize;
    let mut tokens = 0usize;
    loop {
        trace.read(layout.lr + state * 4);
        let m = rows[state] as usize;
        let mode = &tables.modes[m];
        if mode.nested.is_some() {
            return Err("layout that nests is not traced".into());
        }
        let (classes_at, rows_at) = (layout.classes[m], layout.rows[m]);
        // The next token, layout skipped: its kind and where it ends.
        let mut from = pos;
        let (kind, end) = loop {
            if from >= bytes.len() {
                break (tables.terminals, from);
            }
            let mut row = mode.start;
            let (mut accepted, mut end) = (0u32, from);
            let mut dead = false;
            for (at, &byte) in (from..).zip(&bytes[from..]) {
                lexed[m] += 1;
                trace.read(classes_at + byte as usize);
                let column = row + 2 + mode.classes[byte as usize] as usize;
                trace.read(rows_at + column * layout.entry);
                row = mode.rows[column] as usize;
                trace.read(rows_at + row * layout.entry);
                if mode.rows[row] != 0 {
                    (accepted, end) = (mode.rows[row], at);
                }
                if row == 0 {
                    dead = true;
                    break;
                }
            }
            if !dead {
                trace.read(rows_at + (row + 1) * layout.entry);
                if mode.rows[row + 1] != 0 {
                    (accepted, end) = (mode.rows[row + 1], bytes.len());
                }
            }
            let Some(kind) = accepted.checked_sub(1) else {
                return Err(format!("no token at byte {from}"));
            };
            if kind < u32::from(mode.first_layout_kind) {
                break (kind as usize, end);
            }
            from = end;
        };
        // Reduce while the token says so, then shift it.
        loop {
            trace.read(layout.lr + (state + 1 + kind) * 4);
            let action = rows[state + 1 + kind];
            if action < SHIFT {
                if action == ACCEPT {
                    return Ok(tokens);
                }
                return Err(format!("syntax error at byte {from}"));
            }
            if action & 1 == 0 {
                state = (action >> 2) as usize;
                states.push(state as u32);
                tokens += 1;
                pos = end;
                break;
            }
            let production = ((action >> 2) & 0xFFFF) as usize;
            states.truncate(states.len() - (action >> 18) as usize);
            trace.read(layout.lhs + production * 2);
            let lhs = tables.production_lhs[production] as usize;
            let reduced_in = state / tables.width();
            let under = states[states.len() - 1] as usize;
            trace.read(layout.lr + (under + goto_base + lhs) * 4);
            state = rows[under + goto_base + lhs] as usize;
            states.push(state as u32);
            if !tables.relex.is_empty() {
                let entry = reduced_in * (tables.terminals + 1) + kind;
                trace.read(layout.relex + entry);
                if tables.relex[entry] {
                    break;
                }
            }
        }
    }
}

/// What the parse of one text read of one parser's tables.
#[derive(Debug, Clone)]
pub struct Row {
    pub name: String,
    pub bytes: usize,
    pub tokens: usize,
    /// The bytes of all tables as they lie, and the lexer modes.
    pub table_bytes: usize,
    pub modes: usize,
    /// The modes that lexed a byte.
    pub modes_used: usize,
    pub reads: u64,
    /// The lines read at all.
    pub lines: usize,
    /// The lines each share of [`SHARES`] falls in.
    pub lines_of: Vec<usize>,
    /// The misses of each cache of [`CACHES`].
    pub misses: Vec<u64>,
    /// The best time of the real driver, recognising, with the rows as
    /// emitted; `None` if they are `u32` as emitted, and then `wide`
    /// is all there is.
    pub narrow: Option<Duration>,
    /// The same with every lexer row in `u32`.
    pub wide: Duration,
}

/// Trace and time one parser on one text. `expected` is the number of
/// tokens the text is known to hold, if it is.
pub fn measure(
    name: &str,
    grammar: &str,
    text: &str,
    expected: Option<usize>,
    rounds: usize,
) -> Result<Row, String> {
    let fail = |e: &dyn std::fmt::Display| format!("{name}: {e}");
    let grammar = Grammar::parse(grammar).map_err(|e| fail(&e))?;
    let parser = Parser::new(&grammar, &Options::default()).map_err(|e| fail(&e))?;
    let modes = parser.modes();
    let tables = parser.tables(&modes);
    let layout = Layout::of(&parser);
    let mut reads = Trace::default();
    let mut lexed = vec![0u64; modes.len()];
    let tokens = trace(&tables, text, &layout, &mut reads, &mut lexed).map_err(|e| fail(&e))?;
    if expected.is_some_and(|expected| expected != tokens) {
        return Err(fail(&format!("{tokens} tokens found, not the ledger's")));
    }

    // The real driver. The first round of each is a warm-up.
    let time = |run: &dyn Fn() -> bool| -> Result<Duration, String> {
        let mut best = Duration::MAX;
        for round in 0..=rounds.max(1) {
            let start = Instant::now();
            let parsed = run();
            let elapsed = start.elapsed();
            if !parsed {
                return Err(fail(&"the driver does not parse what the trace parsed"));
            }
            if round > 0 {
                best = best.min(elapsed);
            }
        }
        Ok(best)
    };
    let wide = time(&|| black_box(parse(&tables, black_box(text), &mut ())).is_ok())?;
    let narrow = if parser.wide() {
        None
    } else {
        let narrow: Vec<Vec<u16>> = modes
            .iter()
            .map(|mode| mode.rows.iter().map(|&entry| entry as u16).collect())
            .collect();
        let modes: Vec<Mode<'_, u16>> = modes
            .iter()
            .zip(&narrow)
            .map(|(mode, rows)| Mode {
                classes: mode.classes,
                rows,
                start: mode.start,
                first_layout_kind: mode.first_layout_kind,
                nested: None,
            })
            .collect();
        let tables = Tables {
            modes: &modes,
            rows: tables.rows,
            terminals: tables.terminals,
            nonterminals: tables.nonterminals,
            production_lhs: tables.production_lhs,
            relex: tables.relex,
        };
        Some(time(&|| {
            black_box(parse(&tables, black_box(text), &mut ())).is_ok()
        })?)
    };

    Ok(Row {
        name: name.into(),
        bytes: text.len(),
        tokens,
        table_bytes: layout.end,
        modes: modes.len(),
        modes_used: lexed.iter().filter(|&&bytes| bytes > 0).count(),
        reads: reads.reads,
        lines: reads.by_line.len(),
        lines_of: SHARES.iter().map(|&share| reads.lines_of(share)).collect(),
        misses: CACHES
            .iter()
            .map(|kib| reads.misses(kib * 1024 / LINE))
            .collect(),
        narrow,
        wide,
    })
}

/// The two ledgers, at each size.
pub fn run(sizes: &[usize], rounds: usize) -> Result<Vec<Row>, String> {
    /// How many tokens a ledger of a given size holds.
    type Expected = fn(usize) -> usize;
    let ledgers: [(Format, &str, Expected); 2] = [
        (
            Format::Cola,
            include_str!("rustemo_cola/cola_layout.rustemo"),
            cola_tokens,
        ),
        (
            Format::Json,
            include_str!("rustemo_json/json.rustemo"),
            json_tokens,
        ),
    ];
    let mut rows = Vec::new();
    for &claims in sizes {
        for (format, grammar, tokens) in ledgers {
            let name = format!("{}, {claims} claims", format.name());
            let text = ledger::write(format, claims);
            rows.push(measure(
                &name,
                grammar,
                &text,
                Some(tokens(claims)),
                rounds,
            )?);
        }
    }
    Ok(rows)
}

pub fn table(rows: &[Row]) -> String {
    let kib = |lines: usize| (lines * LINE) as f64 / 1024.0;
    let mut out = String::new();
    for row in rows {
        let tokens = row.tokens as f64;
        let _ = writeln!(
            out,
            "{}: {} bytes, {} tokens",
            row.name, row.bytes, row.tokens
        );
        let _ = writeln!(
            out,
            "  tables             {:.1} KiB, {} modes; read at all: {:.1} KiB, {} modes",
            row.table_bytes as f64 / 1024.0,
            row.modes,
            kib(row.lines),
            row.modes_used,
        );
        let shares: Vec<String> = SHARES
            .iter()
            .zip(&row.lines_of)
            .map(|(share, &lines)| format!("{}% in {:.1} KiB", share * 100.0, kib(lines)))
            .collect();
        let _ = writeln!(
            out,
            "  reads              {:.1} per token; {}",
            row.reads as f64 / tokens,
            shares.join(", ")
        );
        let misses: Vec<String> = CACHES
            .iter()
            .zip(&row.misses)
            .map(|(kib, &misses)| format!("{kib} KiB {:.4}", misses as f64 / tokens))
            .collect();
        let _ = writeln!(out, "  misses per token   {}", misses.join(", "));
        let per_token = |time: Duration| time.as_secs_f64() * 1e9 / tokens;
        let _ = match row.narrow {
            Some(narrow) => writeln!(
                out,
                "  recognising        {:.1} ns/token; lexer rows in twice the bytes: {:.1} ({:+.1}%)",
                per_token(narrow),
                per_token(row.wide),
                (row.wide.as_secs_f64() / narrow.as_secs_f64() - 1.0) * 100.0,
            ),
            None => writeln!(
                out,
                "  recognising        {:.1} ns/token (rows of u32 as emitted)",
                per_token(row.wide),
            ),
        };
    }
    let _ = writeln!(
        out,
        "lines of {LINE} bytes; misses are of a cache holding only lines of the tables"
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The trace follows the driver: it finds the ledgers' tokens, a
    /// larger cache misses no more than a smaller, and none misses
    /// less than once per line read.
    #[test]
    fn the_trace_reads_the_ledgers() {
        let rows = run(&[1, 40], 1).expect("both ledgers parse");
        assert_eq!(rows.len(), 4);
        for row in &rows {
            assert!(row.misses.windows(2).all(|pair| pair[0] >= pair[1]));
            assert!(row.misses.iter().all(|&misses| misses >= row.lines as u64));
            assert!(row.lines * LINE <= row.table_bytes + LINE);
            assert!(row.lines_of.windows(2).all(|pair| pair[0] <= pair[1]));
            assert!(row.modes_used <= row.modes);
        }
    }

    #[test]
    fn a_text_that_does_not_parse_is_refused() {
        let grammar = include_str!("rustemo_json/json.rustemo");
        assert!(measure("json", grammar, "{ 1 }", None, 1).is_err());
    }
}
