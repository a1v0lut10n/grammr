// SPDX-License-Identifier: Apache-2.0

//! The editor's lexer (`grammr::highlight`) against the generator's
//! reading of the same grammars.

#![cfg(feature = "generator")]

use grammr::grammar::{Grammar, Origin};
use grammr::highlight::{LineState, TokenKind, line_tokens};

/// Grammars of some size, the language's own among them.
const GRAMMARS: [&str; 3] = [
    "src/lang/grammr.grammr",
    "../bench/src/rustemo_cola/cola_layout.rustemo",
    "../bench/src/rustemo_json/json.rustemo",
];

/// A grammar that ends in constraints: claimr's language from the
/// keyword on, with a line of each kind of clause.
const CONSTRAINED: &str = "Expr: Expr '+' Expr {Add} | Expr '*' Expr {Mul} | Number;
terminals
Plus: '+'; Star: '*'; Number: /\\d+/;
constraints % claimr from here
{ prio(Mul) > prio(Add), prio(Add) >= 1.5 }.
assoc(P, left) :- production(P, Expr), \\+ odd(P) ; { P != 'Expr#3' }.
odd(\"a string\") :- { 1 = 1 }.
";

#[test]
fn the_highlighter_agrees_with_the_generator() {
    let files = GRAMMARS.map(|path| {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
        (path, std::fs::read_to_string(file).unwrap())
    });
    let constrained = ("a grammar with constraints", CONSTRAINED.to_string());
    for (path, text) in files.into_iter().chain([constrained]) {
        let grammar = Grammar::parse(&text).unwrap();
        let mut state = LineState::default();
        let mut defined = Vec::new();
        for (number, line) in text.split('\n').enumerate() {
            let (tokens, next) = line_tokens(line, state);
            state = next;
            // Every character that is not white space is of a token,
            // and the tokens follow each other.
            let mut at = 0;
            for token in &tokens {
                assert!(token.range.start >= at && token.range.end > token.range.start);
                let between = &line[at..token.range.start];
                assert!(
                    between.trim().is_empty(),
                    "{path}:{}: {between:?}",
                    number + 1
                );
                at = token.range.end;
            }
            assert!(
                line[at..].trim().is_empty(),
                "{path}:{}: {:?}",
                number + 1,
                &line[at..]
            );
            let names = tokens.iter().filter(|t| t.kind == TokenKind::Definition);
            defined.extend(names.map(|t| line[t.range.clone()].to_string()));
        }
        // Nothing left open, and what it calls a definition is what the
        // generator read as the grammar's rules and terminals, in order.
        // The constraints go to the end: they are never left.
        if grammar.constraints.is_none() {
            assert_eq!(state, LineState::default(), "{path}");
        } else {
            assert_ne!(state, LineState::default(), "{path}");
        }
        let rules = grammar.nonterminals.iter();
        let rules = rules.filter(|n| n.origin == Origin::Rule).map(|n| &n.name);
        let names: Vec<&String> = rules
            .chain(grammar.terminals.iter().map(|t| &t.name))
            .collect();
        assert_eq!(defined.iter().collect::<Vec<_>>(), names, "{path}");
    }
}
