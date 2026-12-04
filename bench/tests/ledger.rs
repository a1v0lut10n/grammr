// SPDX-License-Identifier: Apache-2.0

//! The comparison is only worth anything if every format carries the same
//! data and every parser reads all of it.

use colap::config_model::ConfigValue;
use grammr_bench::factors;
use grammr_bench::ledger::{self, Claim, Format};
use grammr_bench::runner::{self, Options};

/// Every case reads every claim, field and weight of a small ledger.
#[test]
fn every_parser_reads_the_whole_ledger() {
    let options = Options {
        sizes: vec![1, 250],
        rounds: 1,
    };
    let measurements = runner::run(&options).expect("all cases read the ledger");
    // Two cola cases, two JSON cases, one each for YAML and TOML, at two
    // sizes.
    assert_eq!(measurements.len(), 12);
}

/// JSON, YAML and TOML hold the same values, claim by claim, and those
/// are the values the generator meant.
#[test]
fn formats_carry_the_same_data() {
    let claims = 120;
    let json: serde_json::Value =
        serde_json::from_str(&ledger::write(Format::Json, claims)).unwrap();
    let yaml: serde_json::Value =
        serde_yaml::from_str(&ledger::write(Format::Yaml, claims)).unwrap();
    let toml: serde_json::Value = toml::from_str(&ledger::write(Format::Toml, claims)).unwrap();
    assert_eq!(json, yaml, "JSON and YAML differ");
    assert_eq!(json, toml, "JSON and TOML differ");

    for i in 0..claims {
        let c = Claim::new(i);
        let read = &json["claims"][&c.key];
        assert_eq!(read["title"], c.title);
        assert_eq!(read["confidence"].as_f64(), c.confidence.parse().ok());
        assert_eq!(read["ratio"].as_f64(), c.ratio.parse().ok());
        assert_eq!(read["weight"], c.weight);
        assert_eq!(read["verified"], c.verified);
        assert_eq!(read["note"], c.note);
        assert_eq!(read["provenance"]["batch"], c.batch);
    }
}

/// The cola text holds the same values, read back through colap's model.
#[test]
fn cola_carries_the_same_data() {
    let claims = 120;
    let model = colap::parse_cola_str(&ledger::write(Format::Cola, claims), None)
        .expect("the cola ledger parses")
        .model;
    for i in 0..claims {
        let c = Claim::new(i);
        let id = model
            .find_entity_by_path(&format!("claims/{}", c.key))
            .unwrap_or_else(|| panic!("no claim {}", c.key));
        let value = |field: &str| {
            model
                .get_field_value(id, field)
                .unwrap_or_else(|| panic!("{}: no field {field}", c.key))
        };
        assert_eq!(value("title"), ConfigValue::String(c.title.clone()));
        assert_eq!(value("note"), ConfigValue::String(c.note.clone()));
        assert_eq!(value("verified"), ConfigValue::Boolean(c.verified));
        // Numbers are exact decimals in colap; their text is the literal.
        assert_eq!(value("confidence").to_string(), c.confidence);
        assert_eq!(value("weight").to_string(), c.weight.to_string());
    }
}

/// A ledger is the same text every time.
#[test]
fn ledgers_are_deterministic() {
    for format in Format::ALL {
        assert_eq!(ledger::write(format, 50), ledger::write(format, 50));
    }
}

/// All four generated cola parsers read both cola texts in full, so the
/// compact text holds the same claims as the indented one.
#[test]
fn every_cola_variant_reads_both_texts() {
    let options = Options {
        sizes: vec![1, 250],
        rounds: 1,
    };
    let rows = factors::run(&options).expect("all variants read the ledger");
    // Two texts, two grammars, two builder settings, at two sizes.
    assert_eq!(rows.len(), 16);
}

/// grammr's generated lexers find exactly the tokens the ledgers hold.
/// (`run` fails on any other count, or on a position with no token.)
#[test]
fn grammr_lexers_find_every_token() {
    let rows = grammr_bench::lexers::run(&[1, 250], 1).expect("both ledgers lex");
    assert_eq!(rows.len(), 4);
}

/// grammr's lexer and LR tables together accept the ledgers: the tokens
/// of the generated lexers, run through the tables built from the same
/// grammar files. There is no grammr parser yet; this is a recognizer.
#[test]
fn grammr_tables_accept_the_ledgers() {
    use grammr::lexer::{Lexed, Mode};
    use grammr_bench::ledger::{self, Format};
    use grammr_bench::lexers;
    use grammr_compiler::grammar::Grammar;
    use grammr_compiler::table::{Options, Table};

    let cases: [(Format, &str, &Mode<'static>); 2] = [
        (
            Format::Cola,
            "src/rustemo_cola/cola_layout.rustemo",
            &lexers::cola::MODE,
        ),
        (
            Format::Json,
            "src/rustemo_json/json.rustemo",
            &lexers::json::MODE,
        ),
    ];
    for (format, path, mode) in cases {
        let path = format!("{}/{path}", env!("CARGO_MANIFEST_DIR"));
        let grammar = Grammar::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let table = Table::build(&grammar, &Options::default()).unwrap();
        assert!(table.conflicts().is_empty(), "{}", format.name());
        // A token's kind is its index among the terminals the start rule
        // reaches; the table numbers all of the grammar's terminals.
        let terminals = grammar.terminals_of(grammar.start.unwrap());
        let text = ledger::write(format, 250);
        let (mut pos, mut tokens) = (0, Vec::new());
        loop {
            match mode.next(text.as_bytes(), pos) {
                Lexed::Token(token) => {
                    tokens.push(terminals[token.kind as usize]);
                    pos = token.end;
                }
                Lexed::End => break,
                Lexed::Error { at } => panic!("{}: no token at {at}", format.name()),
            }
        }
        assert_eq!(
            table.recognize(&grammar, &tokens),
            Ok(()),
            "{}",
            format.name()
        );
        // And not just anything: without its last token the ledger is cut short.
        tokens.pop();
        assert!(
            table.recognize(&grammar, &tokens).is_err(),
            "{}",
            format.name()
        );
    }
}

/// The same with the lexer the parser will have: a mode per parser
/// state, each token lexed in the mode of the state that needs it and
/// kept across reductions. The recognizer lexes every kept token again
/// to check that keeping it was right, and counts the tokens.
#[test]
fn grammr_modes_and_tables_accept_the_ledgers() {
    use grammr_bench::ledger::{self, Format};
    use grammr_bench::lexers::{cola_tokens, json_tokens};
    use grammr_compiler::grammar::Grammar;
    use grammr_compiler::modes::{Lexer, Recognized};
    use grammr_compiler::table::{Options, Table};

    /// How many tokens a ledger of a given size holds.
    type Expected = fn(usize) -> usize;
    let cases: [(Format, &str, Expected); 2] = [
        (
            Format::Cola,
            "src/rustemo_cola/cola_layout.rustemo",
            cola_tokens,
        ),
        (Format::Json, "src/rustemo_json/json.rustemo", json_tokens),
    ];
    for (format, path, tokens) in cases {
        let path = format!("{}/{path}", env!("CARGO_MANIFEST_DIR"));
        let grammar = Grammar::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let table = Table::build(&grammar, &Options::default()).unwrap();
        let lexer = Lexer::build(&grammar, &table).unwrap();
        let recognized = lexer.recognize(&grammar, &table, &ledger::write(format, 250));
        let expected = Recognized {
            tokens: tokens(250),
            relexed: 0,
        };
        assert_eq!(recognized, Ok(expected), "{}", format.name());
    }
}

/// grammr's generated parsers parse the ledgers; their trees hold
/// exactly the tokens the ledgers hold, and their typed ASTs the
/// claims, fields and weights. (`run` fails otherwise.)
#[test]
fn grammr_parsers_parse_the_ledgers() {
    let rows = grammr_bench::generated::run(&[1, 250], 1).expect("both ledgers parse");
    assert_eq!(rows.len(), 20);
}
