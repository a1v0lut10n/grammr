// SPDX-License-Identifier: Apache-2.0

//! Spike for GRM-0005. Question: can one deterministic automaton per lexer
//! mode reproduce what rustemo's lexer chooses, including for patterns
//! with lazy quantifiers, whose meaning depends on leftmost-first matching?
//!
//! Method: build one leftmost-first DFA per terminal, take their product,
//! and compare the product's answer with a reference that does what
//! rustemo does (one regex at a time, in rustemo's order, with its
//! `finish` flags), at every position of real texts and of random ones.
//!
//! Usage: `lexer-modes-spike GRAMMAR.rustemo [CORPUS_FILE...]`
//! plus `--ledger cola|json` to add the benchmark ledger as a corpus and
//! time both lexers on it.

use regex_automata::dfa::{Automaton, StartKind, dense};
use regex_automata::util::primitives::StateID;
use regex_automata::util::start;
use regex_automata::{Anchored, MatchKind};
use std::collections::HashMap;
use std::time::Instant;

/// A terminal of the grammar, as far as lexing is concerned.
#[derive(Debug, Clone)]
struct Terminal {
    name: String,
    /// The regex; for a string terminal, the escaped literal.
    pattern: String,
    /// Length of the literal, for a string terminal.
    literal: Option<usize>,
    prio: u32,
}

/// The `terminals` section of a `.rustemo` file. Good enough for the
/// grammars at hand; not a parser of the grammar language.
fn terminals(grammar: &str) -> Vec<Terminal> {
    let section = grammar
        .split_once("\nterminals")
        .map(|(_, t)| t)
        .expect("a `terminals` section");
    // Strip `//` comments that start a line.
    let section: String = section
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    let rule = regex::Regex::new(
        r#"(?s)(\w+)\s*:\s*(?:'((?:[^'\\]|\\.)*)'|"((?:[^"\\]|\\.)*)"|/((?:[^/\\]|\\.)*)/)?\s*(?:\{([^}]*)\})?\s*;"#,
    )
    .unwrap();
    let mut out = Vec::new();
    for c in rule.captures_iter(&section) {
        let name = c[1].to_string();
        let prio = c
            .get(5)
            .and_then(|m| m.as_str().split(',').find_map(|x| x.trim().parse().ok()))
            .unwrap_or(10);
        let unescape = |s: &str, q: char| s.replace(&format!("\\{q}"), &q.to_string());
        let (pattern, literal) = if let Some(s) = c.get(2) {
            let s = unescape(s.as_str(), '\'').replace("\\\\", "\\");
            (regex_syntax::escape(&s), Some(s.len()))
        } else if let Some(s) = c.get(3) {
            let s = unescape(s.as_str(), '"').replace("\\\\", "\\");
            (regex_syntax::escape(&s), Some(s.len()))
        } else if let Some(r) = c.get(4) {
            // DFAs cannot do Unicode word boundaries; the ASCII one is what
            // a programming-language grammar means by `\b`.
            (unescape(r.as_str(), '/').replace("\\b", "(?-u:\\b)"), None)
        } else {
            continue; // no recognizer: a terminal for a custom lexer
        };
        out.push(Terminal {
            name,
            pattern,
            literal,
            prio,
        });
    }
    out
}

/// The texts of the grammar's string terminals.
fn grammar_literals(grammar: &str) -> Vec<String> {
    terminals(grammar)
        .iter()
        .filter(|t| t.literal.is_some())
        // Undo the escaping `terminals` applied.
        .map(|t| t.pattern.replace('\\', ""))
        .collect()
}

/// rustemo's order of trial (`sort_terminals` in its table builder):
/// priority first, then string terminals before regexes and longer strings
/// before shorter, grammar order otherwise. With each index, rustemo's
/// `finish` flag: stop trying further terminals once this one matched.
fn rustemo_order(terms: &[Terminal]) -> Vec<(usize, bool)> {
    let key = |t: &Terminal| t.prio * 1000 + t.literal.unwrap_or(0) as u32;
    let mut order: Vec<usize> = (0..terms.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(key(&terms[i]))); // stable
    let mut out: Vec<(usize, bool)> = Vec::new();
    let mut last_prio = None;
    for i in order {
        let boundary = last_prio.is_some_and(|p| p != terms[i].prio);
        last_prio = Some(terms[i].prio);
        if let Some(prev) = out.last_mut() {
            prev.1 |= boundary;
        }
        out.push((i, terms[i].literal.is_some()));
    }
    out
}

/// What rustemo's lexer does at one position: try the terminals in order,
/// collect matches until one with `finish` matched, take the longest, the
/// earliest on a tie. Returns (terminal, length).
struct Reference {
    order: Vec<(usize, bool)>,
    regexes: Vec<regex::Regex>,
}

impl Reference {
    fn new(terms: &[Terminal]) -> Self {
        Reference {
            order: rustemo_order(terms),
            regexes: terms
                .iter()
                // rustemo writes `^` + pattern without a group; the group
                // is what it means.
                .map(|t| regex::Regex::new(&format!("^(?:{})", t.pattern)).unwrap())
                .collect(),
        }
    }

    fn lex(&self, rest: &str) -> Option<(usize, usize)> {
        let mut best: Option<(usize, usize)> = None;
        for &(i, finish) in &self.order {
            if let Some(m) = self.regexes[i].find(rest) {
                if m.end() > 0 && best.is_none_or(|(_, len)| m.end() > len) {
                    best = Some((i, m.end()));
                }
                if finish {
                    break;
                }
            }
        }
        best
    }
}

/// The product of one leftmost-first DFA per terminal.
///
/// A terminal's rank is (priority, is-a-string): the reference lets a
/// matching string terminal end the search before any regex is tried, so
/// a string beats a longer regex of the same priority. The winner at a
/// position is the terminal of the highest rank that matched at all, at
/// its last match; within a rank, the longest; on a tie, rustemo's order.
struct Product {
    /// `trans[state * 256 + byte]`.
    trans: Vec<u32>,
    /// For the state reached *after* a byte: the best terminal that
    /// matched ending *before* that byte, as (rank, terminal).
    accept: Vec<Option<(u32, u32)>>,
    /// The same at end of input, per state.
    accept_eoi: Vec<Option<(u32, u32)>>,
    dead: Vec<bool>,
    /// Memory of the per-terminal automata, for comparison.
    component_bytes: usize,
    classes: usize,
}

const MAX_PRODUCT_STATES: usize = 500_000;

impl Product {
    fn build(terms: &[Terminal], match_kind: MatchKind) -> Result<Product, String> {
        let config = dense::Config::new()
            .match_kind(match_kind)
            .start_kind(StartKind::Anchored)
            .minimize(true);
        let mut dfas = Vec::new();
        for t in terms {
            let dfa = dense::Builder::new()
                .configure(config.clone())
                .build(&t.pattern)
                .map_err(|e| format!("{}: /{}/: {e}", t.name, t.pattern))?;
            dfas.push(dfa);
        }
        let component_bytes = dfas.iter().map(|d| d.memory_usage()).sum();
        // Position in rustemo's order, to break ties as rustemo does.
        let mut position = vec![0u32; terms.len()];
        for (pos, &(i, _)) in rustemo_order(terms).iter().enumerate() {
            position[i] = pos as u32;
        }
        let rank = |i: usize| terms[i].prio * 2 + terms[i].literal.is_some() as u32;
        // The best of the components in a match state: highest rank, then
        // earliest in rustemo's order (all match at the same position).
        let best = |tuple: &[StateID]| -> Option<(u32, u32)> {
            (0..tuple.len())
                .filter(|&i| dfas[i].is_match_state(tuple[i]))
                .max_by_key(|&i| (rank(i), std::cmp::Reverse(position[i])))
                .map(|i| (rank(i), i as u32))
        };

        let anchored = start::Config::new().anchored(Anchored::Yes);
        let start: Vec<StateID> = dfas
            .iter()
            .map(|d| d.start_state(&anchored).map_err(|e| e.to_string()))
            .collect::<Result<_, _>>()?;
        let mut ids: HashMap<Vec<StateID>, u32> = HashMap::new();
        let mut tuples = vec![start.clone()];
        ids.insert(start, 0);
        let mut product = Product {
            trans: Vec::new(),
            accept: vec![None],
            accept_eoi: Vec::new(),
            dead: vec![false],
            component_bytes,
            classes: 0,
        };
        let mut next = 0;
        while next < tuples.len() {
            let tuple = tuples[next].clone();
            next += 1;
            let eoi: Vec<StateID> = (0..tuple.len())
                .map(|i| dfas[i].next_eoi_state(tuple[i]))
                .collect();
            product.accept_eoi.push(best(&eoi));
            for byte in 0..=255u8 {
                let to: Vec<StateID> = (0..tuple.len())
                    .map(|i| dfas[i].next_state(tuple[i], byte))
                    .collect();
                let id = match ids.get(&to) {
                    Some(&id) => id,
                    None => {
                        let id = tuples.len() as u32;
                        if tuples.len() >= MAX_PRODUCT_STATES {
                            return Err(format!("more than {MAX_PRODUCT_STATES} product states"));
                        }
                        product.accept.push(best(&to));
                        product
                            .dead
                            .push((0..to.len()).all(|i| dfas[i].is_dead_state(to[i])));
                        ids.insert(to.clone(), id);
                        tuples.push(to);
                        id
                    }
                };
                product.trans.push(id);
            }
        }
        // Bytes that behave alike in every state form one class.
        let states = tuples.len();
        let mut columns: HashMap<Vec<u32>, ()> = HashMap::new();
        for byte in 0..256 {
            columns.insert(
                (0..states).map(|s| product.trans[s * 256 + byte]).collect(),
                (),
            );
        }
        product.classes = columns.len();
        Ok(product)
    }

    fn states(&self) -> usize {
        self.dead.len()
    }

    /// The winner at the start of `rest`, as (terminal, length).
    #[inline]
    fn lex(&self, rest: &[u8]) -> Option<(usize, usize)> {
        let mut state = 0usize;
        let mut best: Option<(u32, u32, usize)> = None;
        let mut consider = |accept: Option<(u32, u32)>, end: usize| {
            if let Some((rank, term)) = accept
                && end > 0
                && best.is_none_or(|(r, _, _)| rank >= r)
            {
                best = Some((rank, term, end));
            }
        };
        let mut i = 0;
        loop {
            if i == rest.len() {
                consider(self.accept_eoi[state], i);
                break;
            }
            state = self.trans[state * 256 + rest[i] as usize] as usize;
            consider(self.accept[state], i);
            if self.dead[state] {
                break;
            }
            i += 1;
        }
        best.map(|(_, term, end)| (term as usize, end))
    }
}

/// A small deterministic generator; the spike needs no crate for this.
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// Compare the two lexers at every character position of `text`.
fn compare(
    terms: &[Terminal],
    reference: &Reference,
    product: &Product,
    text: &str,
    shown: &mut usize,
    wins: &mut [usize],
) -> (usize, usize) {
    let (mut positions, mut mismatches) = (0, 0);
    for (pos, _) in text.char_indices() {
        let rest = &text[pos..];
        let (r, p) = (reference.lex(rest), product.lex(rest.as_bytes()));
        positions += 1;
        if let Some((i, _)) = r {
            wins[i] += 1;
        }
        if r != p {
            mismatches += 1;
            if *shown < 5 {
                *shown += 1;
                let name = |x: Option<(usize, usize)>| {
                    x.map(|(i, len)| format!("{} {:?}", terms[i].name, &rest[..len]))
                };
                let head: String = rest.chars().take(30).collect();
                println!(
                    "  MISMATCH at {head:?}: reference {:?}, product {:?}",
                    name(r),
                    name(p)
                );
            }
        }
    }
    (positions, mismatches)
}

/// Tokenise `text` from start to end, skipping a byte where nothing
/// matches. Returns (tokens, unmatched bytes, seconds).
fn tokenise(text: &str, mut lex: impl FnMut(usize) -> Option<usize>) -> (usize, usize, f64) {
    let start = Instant::now();
    let (mut pos, mut tokens, mut skipped) = (0, 0, 0);
    while pos < text.len() {
        match lex(pos) {
            Some(len) => {
                tokens += 1;
                pos += len;
            }
            None => {
                skipped += 1;
                pos += 1;
                while !text.is_char_boundary(pos) {
                    pos += 1;
                }
            }
        }
    }
    (tokens, skipped, start.elapsed().as_secs_f64())
}

fn main() {
    let mut args = std::env::args().skip(1);
    let grammar_path = args
        .next()
        .expect("usage: lexer-modes-spike GRAMMAR [CORPUS...] [--ledger cola|json]");
    let grammar = std::fs::read_to_string(&grammar_path).expect("readable grammar");
    let terms = terminals(&grammar);
    let mut corpora: Vec<(String, String)> = Vec::new();
    let mut ledger = None;
    // `--control`: build the automata without leftmost-first semantics. A
    // comparison that cannot tell the difference proves nothing, so this
    // run is expected to report mismatches on lazy patterns.
    let mut match_kind = MatchKind::LeftmostFirst;
    while let Some(arg) = args.next() {
        if arg == "--control" {
            match_kind = MatchKind::All;
            println!("CONTROL RUN: automata built with MatchKind::All");
        } else if arg == "--ledger" {
            use grammr_bench::ledger::{Format, write};
            let format = match args.next().as_deref() {
                Some("cola") => Format::Cola,
                Some("json") => Format::Json,
                other => panic!("--ledger cola|json, got {other:?}"),
            };
            ledger = Some(write(format, 10_000));
        } else {
            corpora.push((
                arg.clone(),
                std::fs::read_to_string(&arg).expect("readable corpus"),
            ));
        }
    }

    println!("grammar: {grammar_path}");
    println!(
        "terminals: {} ({} strings, {} regexes), priorities: {:?}",
        terms.len(),
        terms.iter().filter(|t| t.literal.is_some()).count(),
        terms.iter().filter(|t| t.literal.is_none()).count(),
        {
            let mut p: Vec<u32> = terms.iter().map(|t| t.prio).collect();
            p.sort();
            p.dedup();
            p
        }
    );
    let lazy: Vec<&str> = terms
        .iter()
        .filter(|t| t.literal.is_none() && ["*?", "+?", "??"].iter().any(|q| t.pattern.contains(q)))
        .map(|t| t.name.as_str())
        .collect();
    println!("terminals with lazy quantifiers: {lazy:?}");

    let built = Instant::now();
    let product = match Product::build(&terms, match_kind) {
        Ok(product) => product,
        Err(e) => {
            println!("NOT BUILT: {e}");
            return;
        }
    };
    println!(
        "product automaton, all terminals in one mode: {} states, {} byte classes, {} bytes as a u16 table (the per-terminal automata together: {} bytes), built in {:.0} ms",
        product.states(),
        product.classes,
        product.states() * product.classes * 2,
        product.component_bytes,
        built.elapsed().as_secs_f64() * 1e3,
    );
    let reference = Reference::new(&terms);

    // 1. Real texts, every position.
    let mut shown = 0;
    let mut wins = vec![0usize; terms.len()];
    if let Some(text) = &ledger {
        // The first part is enough for agreement; all of it is timed below.
        let mut end = text.len().min(300_000);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        corpora.push((
            "benchmark ledger (first 300 kB)".into(),
            text[..end].to_string(),
        ));
    }
    let (mut positions, mut mismatches) = (0, 0);
    for (_, text) in &corpora {
        let (p, m) = compare(&terms, &reference, &product, text, &mut shown, &mut wins);
        positions += p;
        mismatches += m;
    }
    println!(
        "real texts: {} files, {positions} positions, {mismatches} mismatches",
        corpora.len()
    );

    // 2. Random texts over the characters the patterns and corpora use,
    //    weighted towards delimiters, every position.
    let mut alphabet: Vec<char> = terms
        .iter()
        .flat_map(|t| t.pattern.chars())
        .chain("\"'\\/@.-_+eE0159azAZ \n\t*#%<>(){}[]:;,|=!~é".chars())
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect();
    alphabet.sort();
    alphabet.dedup();
    for c in ['"', '\'', '\\', '/', '*'] {
        alphabet.extend(std::iter::repeat_n(c, 6));
    }
    let mut rng = Rng(0x9E3779B97F4A7C15);
    let (mut positions, mut mismatches) = (0, 0);
    for _ in 0..200_000 {
        let len = 1 + rng.below(24);
        let text: String = (0..len)
            .map(|_| alphabet[rng.below(alphabet.len())])
            .collect();
        let (p, m) = compare(&terms, &reference, &product, &text, &mut shown, &mut wins);
        positions += p;
        mismatches += m;
    }
    println!("random texts: 200000 strings, {positions} positions, {mismatches} mismatches");
    // 2b. The same over a handful of delimiter characters only, so that
    //     quoted and block constructs, closed and unclosed, are dense.
    let small: Vec<char> = "\"\"\"\"''\\/*a \n".chars().collect();
    let before: Vec<usize> = wins.clone();
    let (mut positions, mut mismatches) = (0, 0);
    for _ in 0..200_000 {
        let len = 1 + rng.below(20);
        let text: String = (0..len).map(|_| small[rng.below(small.len())]).collect();
        let (p, m) = compare(&terms, &reference, &product, &text, &mut shown, &mut wins);
        positions += p;
        mismatches += m;
    }
    println!(
        "delimiter-heavy random texts: 200000 strings, {positions} positions, {mismatches} mismatches"
    );
    for name in &lazy {
        let i = terms.iter().position(|t| t.name == *name).unwrap();
        println!(
            "  lazy terminal {name} won at {} of those positions",
            wins[i] - before[i]
        );
    }
    // 2c. String terminals run together with identifier-like fragments:
    //     `trueish`, `plural_x`, `<=>`. This is where "a string terminal
    //     beats a longer regex match" and "the longer string wins" decide.
    let mut pieces: Vec<String> = grammar_literals(&grammar);
    pieces.extend(["a", "x1", "_", "ish", " ", "9", ".", "-"].map(String::from));
    let (mut positions, mut mismatches, mut literal_wins) = (0, 0, 0);
    let before: Vec<usize> = wins.clone();
    for _ in 0..200_000 {
        let n = 1 + rng.below(5);
        let text: String = (0..n)
            .map(|_| pieces[rng.below(pieces.len())].as_str())
            .collect();
        let (p, m) = compare(&terms, &reference, &product, &text, &mut shown, &mut wins);
        positions += p;
        mismatches += m;
    }
    for i in (0..terms.len()).filter(|&i| terms[i].literal.is_some()) {
        literal_wins += wins[i] - before[i];
    }
    println!(
        "keyword-adjacent random texts: 200000 strings, {positions} positions, {mismatches} mismatches (a string terminal won at {literal_wins})"
    );
    let never: Vec<&str> = (0..terms.len())
        .filter(|&i| wins[i] == 0)
        .map(|i| terms[i].name.as_str())
        .collect();
    println!("terminals that never won at any compared position: {never:?}");
    for name in &lazy {
        let i = terms.iter().position(|t| t.name == *name).unwrap();
        println!("  lazy terminal {name} won at {} positions", wins[i]);
    }

    // 3. Speed on the whole ledger, all terminals in one mode.
    if let Some(text) = &ledger {
        let bytes = text.as_bytes();
        let mut best = (f64::MAX, f64::MAX, 0, 0);
        for _ in 0..5 {
            let (tokens, skipped, r) =
                tokenise(text, |pos| reference.lex(&text[pos..]).map(|(_, l)| l));
            let (tokens_p, skipped_p, p) =
                tokenise(text, |pos| product.lex(&bytes[pos..]).map(|(_, l)| l));
            assert_eq!(
                (tokens, skipped),
                (tokens_p, skipped_p),
                "token streams differ"
            );
            best = (best.0.min(r), best.1.min(p), tokens, skipped);
        }
        let mb = text.len() as f64 / 1e6;
        println!(
            "ledger, {} bytes, {} tokens (layout included), {} unmatched bytes, best of 5:",
            text.len(),
            best.2,
            best.3
        );
        println!(
            "  one regex at a time: {:.1} ms, {:.0} MB/s, {:.0} ns/token",
            best.0 * 1e3,
            mb / best.0,
            best.0 * 1e9 / best.2 as f64
        );
        println!(
            "  product automaton:   {:.1} ms, {:.0} MB/s, {:.0} ns/token",
            best.1 * 1e3,
            mb / best.1,
            best.1 * 1e9 / best.2 as f64
        );
    }
}
