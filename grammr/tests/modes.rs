// SPDX-License-Identifier: Apache-2.0

//! Lexer modes per parser state, and lexing a token once.

#![cfg(feature = "generator")]

use grammr::grammar::Grammar;
use grammr::lexer::{ModeSpec, ModeTables, Terminal};
use grammr::modes::{Lexer, Recognized, Rejected, disagreements};
use grammr::table::{Options, Table};

fn build(text: &str) -> (Grammar, Table, Lexer) {
    let grammar = Grammar::parse(text).unwrap_or_else(|e| panic!("{e}"));
    let table = Table::build(&grammar, &Options::default()).unwrap();
    let lexer = Lexer::build(&grammar, &table).unwrap();
    (grammar, table, lexer)
}

fn file(path: &str) -> (Grammar, Table, Lexer) {
    let path = format!("{}/{path}", env!("CARGO_MANIFEST_DIR"));
    build(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}")))
}

/// The terminals of each mode, by name.
fn modes(grammar: &Grammar, lexer: &Lexer) -> Vec<String> {
    let name = |&t: &usize| grammar.terminals[t].name.as_str();
    let mut out: Vec<String> = lexer
        .modes
        .iter()
        .map(|mode| {
            mode.terminals
                .iter()
                .map(name)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    out.sort();
    out
}

/// What one mode over all terminals cannot do: `let` is a keyword where
/// one is expected and a name where a name is.
#[test]
fn a_keyword_is_a_name_where_a_name_is_expected() {
    let text = "S: 'let' Name '=' Name;\nterminals Let: 'let'; Eq: '='; Name: /[a-z]+/;";
    let (grammar, table, lexer) = build(text);
    assert_eq!(modes(&grammar, &lexer), ["", "Eq", "Let", "Name"]);
    let recognize = |text| lexer.recognize(&grammar, &table, text);
    let accepted = Ok(Recognized {
        tokens: 4,
        relexed: 0,
    });
    assert_eq!(recognize("let x = y"), accepted);
    assert_eq!(recognize("let let = let"), accepted);
    // `letter` is a name too: the keyword is not even tried there.
    assert_eq!(recognize("let letter = let"), accepted);
    // Where only the keyword is expected, `letter` starts with it: it
    // is `let`, then the name `ter`, and the error is at `x`. rustemo
    // does the same; whether a keyword should need a boundary is the
    // lexer design's open question 5.
    let eq = grammar
        .terminals
        .iter()
        .position(|t| t.name == "Eq")
        .unwrap();
    assert_eq!(
        recognize("letter x = y"),
        Err(Rejected::Unexpected {
            at: 7,
            expected: vec![eq],
        })
    );

    // The same text with every terminal in one mode: `let` is always
    // the keyword, and the second one is a syntax error.
    let single = ModeTables::build(&grammar.lexer_mode().unwrap()).unwrap();
    let kinds = |text: &str| {
        let (mut pos, mut kinds) = (0, Vec::new());
        while let grammr::runtime::lexer::Lexed::Token(token) =
            single.mode().next(text.as_bytes(), pos)
        {
            kinds.push(token.kind as usize);
            pos = token.end;
        }
        kinds
    };
    assert!(table.recognize(&grammar, &kinds("let x = y")).is_ok());
    assert!(table.recognize(&grammar, &kinds("let let = let")).is_err());
}

#[test]
fn errors_say_where_and_what_was_expected() {
    let text = "S: 'let' Name '=' Name;\nterminals Let: 'let'; Eq: '='; Name: /[a-z]+/;";
    let (grammar, table, lexer) = build(text);
    let index = |name: &str| {
        grammar
            .terminals
            .iter()
            .position(|t| t.name == name)
            .unwrap()
    };
    let recognize = |text| lexer.recognize(&grammar, &table, text);
    // Nothing the state expects is there.
    assert_eq!(
        recognize("let x y"),
        Err(Rejected::Unexpected {
            at: 6,
            expected: vec![index("Eq")],
        })
    );
    // The text ends early: the end of input is what is not expected.
    assert_eq!(
        recognize("let x ="),
        Err(Rejected::Unexpected {
            at: 7,
            expected: vec![index("Name")],
        })
    );
    // More text where the end is expected: no terminal is expected.
    assert_eq!(
        recognize("let x = y z"),
        Err(Rejected::Unexpected {
            at: 10,
            expected: vec![],
        })
    );
}

/// The benchmark grammars: how many modes, and that no token is ever
/// lexed twice.
#[test]
fn cola_and_json() {
    let (grammar, table, lexer) = file("../bench/src/rustemo_cola/cola_layout.rustemo");
    assert_eq!(
        (lexer.modes.len(), lexer.relexed_entries(), lexer.reductions),
        (13, 0, 88)
    );
    assert_eq!(lexer.instabilities, []);
    // `plural` as a key: a name here, a keyword in the first line.
    let text = "claim plural claims:\n  // a note\n  plural:\n    ok: true,\n    n: 1.5;;";
    let recognized = lexer.recognize(&grammar, &table, text).unwrap();
    assert_eq!((recognized.tokens, recognized.relexed), (15, 0));
    assert!(matches!(
        lexer.recognize(&grammar, &table, "claim: ok: : true;"),
        Err(Rejected::Unexpected { at: 11, .. })
    ));

    let (grammar, table, lexer) = file("../bench/src/rustemo_json/json.rustemo");
    assert_eq!(
        (lexer.modes.len(), lexer.relexed_entries(), lexer.reductions),
        (11, 0, 50)
    );
    let recognized = lexer.recognize(&grammar, &table, r#"{"a": [1, true, null], "b": {}}"#);
    assert_eq!(recognized.map(|r| r.tokens), Ok(16));
}

/// The comparison of two modes, on modes made to disagree: the tables
/// built from a grammar give it nothing to find (see the module's
/// documentation), so this is where it is shown to find something.
#[test]
fn two_modes_are_compared_from_their_automata() {
    let terminals = vec![
        Terminal::regex("Id", r"[a-z]+"),
        Terminal::literal("If", "if"),
        Terminal::regex("Num", r"[0-9]+"),
        Terminal::regex("Hash", r"#"),
    ];
    let mode = |kinds: &[u16], layout: &[&str]| {
        let with_kinds: Vec<(u16, &Terminal)> =
            kinds.iter().map(|&k| (k, &terminals[k as usize])).collect();
        let layout: Vec<String> = layout.iter().map(|l| l.to_string()).collect();
        let names = terminals.iter().map(|t| t.name.clone()).collect();
        ModeTables::build_with_kinds(&with_kinds, &layout, 4, names, None).unwrap()
    };
    let (id, kw, hash) = (Some(0), Some(1), Some(3));
    let layout = [r"\s+"];
    let found = |from: &ModeTables, to: &ModeTables| -> Vec<_> {
        disagreements(from, to).into_iter().collect()
    };
    // A subset finds what the whole finds, whenever that is in it:
    // nothing about `Id`, `Num` or layout.
    let whole = mode(&[0, 1, 2], &layout);
    assert_eq!(found(&whole, &mode(&[0, 2], &layout)), [(kw, id)]);
    assert_eq!(found(&whole, &mode(&[0, 1, 2], &layout)), []);
    // A keyword added: an `Id` may be the keyword (`if`, `iffy`).
    assert_eq!(found(&mode(&[0, 2], &layout), &whole), [(id, kw)]);
    // A terminal added that nothing else can be: no disagreement on
    // what is in both.
    assert_eq!(found(&mode(&[0], &layout), &mode(&[0, 2], &layout)), []);
    // Nothing in common: all that the first finds, the second does not.
    assert_eq!(
        found(&mode(&[0], &layout), &mode(&[2], &layout)),
        [(id, None)]
    );
    // A terminal added that layout can be (`#` comments, and `#` a
    // terminal): what was skipped may be a token.
    let comments = [r"\s+", r"#[^\n]*"];
    assert_eq!(
        found(&mode(&[0], &comments), &mode(&[0, 3], &comments)),
        [(None, hash)]
    );
    // The same terminal, another end: with `If` gone, `Id` is longer.
    let spec = ModeSpec {
        terminals: terminals.clone(),
        layout: vec![],
    };
    let all = ModeTables::build(&spec).unwrap();
    assert!(found(&all, &mode(&[0, 2, 3], &[])).contains(&(kw, id)));
}

/// Text beyond ASCII. The automata run over bytes, and a pattern's
/// character classes are Unicode: `\w` is a letter in any script, a
/// character of several bytes is one character to `.` and to `[^"]`,
/// and string terminals are matched byte for byte.
#[test]
fn text_beyond_ascii() {
    // rustemo's Unicode test grammar and its input.
    let text = "File: Testing Colon Word+ Comma Word+ Dot;\n\
                terminals Testing: 'Тестирање'; Word: /\\w+/; Colon: ':'; Comma: ','; Dot: '.';";
    let (grammar, table, lexer) = build(text);
    let recognize = |text| lexer.recognize(&grammar, &table, text);
    let input = "Тестирање: čokančićem ћу те, чоканчићем ћеш ме.";
    assert_eq!(recognize(input).map(|r| r.tokens), Ok(10));
    assert_eq!(
        recognize("Тестирање: é ö, ñ ß 日本語.").map(|r| r.tokens),
        Ok(9)
    );

    // Names and strings with accents, and a position after them: an
    // error's offset is in bytes, and `é` and `ö` are two each.
    let text = "S: Pair+[Comma];\nPair: Name Eq Str;\n\
                terminals Name: /[\\p{L}_][\\p{L}\\p{N}_]*/; Eq: '='; Comma: ',';\n\
                Str: /\"[^\"]*\"/;";
    let (grammar, table, lexer) = build(text);
    let recognize = |text| lexer.recognize(&grammar, &table, text);
    assert_eq!(
        recognize("café = \"crème brûlée\", größe = \"Öl\"").map(|r| r.tokens),
        Ok(7)
    );
    let input = "é = \"ö\" ü";
    assert_eq!(&input[10..], "ü");
    assert!(matches!(
        recognize(input),
        Err(Rejected::Unexpected { at: 10, .. })
    ));
    // A character no terminal allows is an error where it starts.
    assert!(matches!(
        recognize("é = \"ö\", →"),
        Err(Rejected::Unexpected { at: 11, .. })
    ));
}
