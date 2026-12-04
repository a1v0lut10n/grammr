// SPDX-License-Identifier: Apache-2.0

//! Generated parsers: the driver on the generated tables, and the
//! generated source compiled on its own.

use grammr::parser::{ParseError, Tree, parse, parse_tree};
use grammr_compiler::generate::{GenerateError, Parser, generate};
use grammr_compiler::grammar::Grammar;
use grammr_compiler::modes::Lexer;
use grammr_compiler::table::{Options, Table};
use std::process::Command;

const CALC: &str = "E: E '+' E {1, left} | E '*' E {2, left} | '(' E ')' | Num | EMPTY {Nothing};\n\
                    terminals Plus: '+'; Times: '*'; Open: '('; Close: ')'; Num: /\\d+/;";

fn parser(text: &str) -> Parser {
    let grammar = Grammar::parse(text).unwrap_or_else(|e| panic!("{e}"));
    Parser::new(&grammar, &Options::default()).unwrap_or_else(|e| panic!("{e}"))
}

fn file(path: &str) -> String {
    let path = format!("{}/{path}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// A tree as text: tokens as their text, productions as `(Lhs ...)`.
fn show(parser: &Parser, tree: &Tree, input: &str, id: u32) -> String {
    let node = tree.node(id);
    if node.is_token {
        return tree.text(id, input).to_string();
    }
    let lhs = parser.production_lhs[node.symbol as usize] as usize;
    let mut out = format!("({}", parser.nonterminal_names[lhs]);
    for &child in tree.children(id) {
        out.push(' ');
        out.push_str(&show(parser, tree, input, child));
    }
    out + ")"
}

#[test]
fn the_driver_builds_the_tree_the_grammar_says() {
    let parser = parser(CALC);
    let modes = parser.modes();
    let tables = parser.tables(&modes);
    let tree = |input: &str| {
        let tree = parse_tree(&tables, input).unwrap_or_else(|e| panic!("{input}: {e:?}"));
        show(&parser, &tree, input, tree.root)
    };
    // Priority and associativity, as shapes.
    assert_eq!(tree("1 + 2 * 3"), "(E (E 1) + (E (E 2) * (E 3)))");
    assert_eq!(tree("1 * 2 + 3"), "(E (E (E 1) * (E 2)) + (E 3))");
    assert_eq!(tree("1 + 2 + 3"), "(E (E (E 1) + (E 2)) + (E 3))");
    assert_eq!(tree("(1 + 2) * 3"), "(E (E ( (E (E 1) + (E 2)) )) * (E 3))");
    // The empty production.
    assert_eq!(tree(""), "(E)");
    assert_eq!(tree("()"), "(E ( (E) ))");

    // Spans cover the text, layout around it excluded.
    let input = "  12 +\n 3  ";
    let tree = parse_tree(&tables, input).unwrap();
    let root = tree.node(tree.root);
    assert_eq!((root.start, root.end), (2, 9));
    assert_eq!(tree.text(tree.root, input), "12 +\n 3");
    // An empty production's span is empty, at the token after it.
    let input = "( )";
    let tree = parse_tree(&tables, input).unwrap();
    let inner = tree.node(tree.children(tree.root)[1]);
    assert_eq!((inner.is_token, inner.start, inner.end), (false, 2, 2));
}

#[test]
fn errors_say_where_what_and_what_instead() {
    let parser = parser(CALC);
    let modes = parser.modes();
    let tables = parser.tables(&modes);
    let error = |input: &str| -> (ParseError, Vec<&str>) {
        let error = parse(&tables, input, &mut ()).expect_err("an error");
        let name = |kind: u16| {
            parser
                .terminal_names
                .get(kind as usize)
                .map_or("end", |n| n.as_str())
        };
        (error, error.expected(&tables).map(name).collect())
    };
    let kind = |name: &str| {
        parser
            .terminal_names
            .iter()
            .position(|n| n == name)
            .map(|k| k as u16)
    };
    // A token the state has no action for.
    let (e, expected) = error("1 + )");
    assert_eq!((e.at, e.found), (4, kind("Close")));
    assert_eq!(expected, ["Plus", "Times", "end"]);
    // The end of input, where more is needed.
    let (e, expected) = error("(1 + 2");
    assert_eq!((e.at, e.found), (6, Some(parser.terminals as u16)));
    assert_eq!(expected, ["Plus", "Times", "Close"]);
    // Nothing the state expects.
    let (e, _) = error("1 + x");
    assert_eq!((e.at, e.found), (4, None));
}

/// The driver and the checking recognizer of the generator agree: the
/// same texts accepted, the same number of tokens.
#[test]
fn the_driver_agrees_with_the_checking_recognizer() {
    let cases = [
        (
            "../bench/src/rustemo_json/json.rustemo",
            r#"{"a": [1, true, null, {"b": "ç"}], "d": -2.5}"#,
        ),
        (
            "../bench/src/rustemo_json/json.rustemo",
            r#"{"a": [1, true,, null]}"#,
        ),
        (
            "../bench/src/rustemo_cola/cola_layout.rustemo",
            "claim plural claims:\n  // a note\n  plural:\n    ok: true,\n    tags: [a, \"b\"];;",
        ),
        (
            "../bench/src/rustemo_cola/cola_layout.rustemo",
            "claim: ok: : true;",
        ),
    ];
    for (path, input) in cases {
        let grammar = Grammar::parse(&file(path)).unwrap();
        let table = Table::build(&grammar, &Options::default()).unwrap();
        let checked = Lexer::build(&grammar, &table)
            .unwrap()
            .recognize(&grammar, &table, input);
        let parser = Parser::new(&grammar, &Options::default()).unwrap();
        let modes = parser.modes();
        let tree = parse_tree(&parser.tables(&modes), input);
        match (checked, tree) {
            (Ok(recognized), Ok(tree)) => {
                let tokens = tree.nodes.iter().filter(|n| n.is_token).count();
                assert_eq!(tokens, recognized.tokens, "{input}");
            }
            (Err(_), Err(_)) => {}
            (checked, tree) => panic!(
                "{input}: {checked:?} against {:?}",
                tree.map(|t| t.nodes.len())
            ),
        }
    }
}

#[test]
fn a_grammar_with_conflicts_is_refused_with_the_conflicts() {
    let grammar = Grammar::parse("E: E '+' E | Num;\nterminals Plus: '+'; Num: /\\d+/;").unwrap();
    let Err(GenerateError::Conflicts(conflicts)) = Parser::new(&grammar, &Options::default())
    else {
        panic!("conflicts expected")
    };
    assert_eq!(conflicts.len(), 1);
    assert!(
        conflicts[0].contains("reduce `E: E Plus E`"),
        "{}",
        conflicts[0]
    );
}

/// The generated source is self-contained: compiled by `rustc` alone,
/// with no crate to link but `std`, with warnings as errors and unsafe
/// code forbidden, it parses.
#[test]
fn a_generated_parser_compiles_and_runs_on_its_own() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("self_contained");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("calc.rs"), generate(CALC).unwrap()).unwrap();
    std::fs::write(
        dir.join("json.rs"),
        generate(&file("../bench/src/rustemo_json/json.rustemo")).unwrap(),
    )
    .unwrap();
    // A grammar whose lexer tables need `u32` entries: `\w` in every script.
    let unicode = "File: Testing Colon Word+ Comma Word+ Dot;\n\
                   terminals Testing: 'Тестирање'; Word: /\\w+/; Colon: ':'; Comma: ','; Dot: '.';";
    let unicode = Parser::new(&Grammar::parse(unicode).unwrap(), &Options::default()).unwrap();
    assert!(unicode.wide());
    std::fs::write(dir.join("unicode.rs"), unicode.emit()).unwrap();
    let main = r##"
#![forbid(unsafe_code)]
#![deny(warnings)]
mod calc;
mod json;
mod unicode;

/// Evaluates while parsing: the values are numbers.
struct Eval;
impl<'i> calc::Actions<'i> for Eval {
    type Value = i64;
    fn token(&mut self, token: calc::Token, text: &'i str) -> i64 {
        if token.kind == calc::kind::NUM { text.parse().unwrap() } else { 0 }
    }
    fn reduce(&mut self, production: u16, _: u32, _: u32, children: std::vec::Drain<'_, i64>) -> i64 {
        let v: Vec<i64> = children.collect();
        match calc::PRODUCTIONS[production as usize] {
            "E: E Plus E" => v[0] + v[2],
            "E: E Times E" => v[0] * v[2],
            "E: Open E Close" => v[1],
            "E: Num" => v[0],
            _ => 0,
        }
    }
}

fn main() {
    println!("{:?}", calc::parse("2 + 3 * (4 + 1)", &mut Eval));
    let error = calc::recognize("(2 + 3").unwrap_err();
    println!("{} {:?} {:?}", error.at, error.found == Some(calc::kind::END_OF_INPUT), calc::expected(&error));
    let input = r#"{"é": [1, 2.5, "ö"], "n": null}"#;
    let tree = json::parse_tree(input).unwrap();
    let tokens = tree.nodes.iter().filter(|n| n.is_token).count();
    println!("{tokens} {}", json::PRODUCTIONS[tree.node(tree.root).symbol as usize]);
    println!("{}", json::recognize("[1, 2").is_err());
    let tree = unicode::parse_tree("Тестирање: čokančićem ћу те, é ö.").unwrap();
    println!("{}", tree.nodes.iter().filter(|n| n.is_token).count());
}
"##;
    std::fs::write(dir.join("main.rs"), main).unwrap();
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let compiled = Command::new(rustc)
        .args([
            "--edition",
            "2024",
            "-O",
            "--crate-name",
            "self_contained",
            "main.rs",
            "-o",
            "main",
        ])
        .current_dir(&dir)
        .output()
        .expect("rustc runs");
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    let ran = Command::new(dir.join("main"))
        .output()
        .expect("the parser runs");
    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "Ok(17)\n6 true [\"Plus\", \"Times\", \"Close\"]\n15 Value: Object\ntrue\n9\n"
    );
}
