// SPDX-License-Identifier: Apache-2.0

//! The LR table builder: automaton size, conflict resolution, and what
//! the tables accept.

#![cfg(feature = "generator")]

use grammr::grammar::Grammar;
use grammr::lexer::ModeTables;
use grammr::runtime::lexer::Lexed;
use grammr::table::{Action, Merge, Options, Rejection, Table};

fn table(text: &str, options: &Options) -> (Grammar, Table) {
    let grammar = Grammar::parse(text).unwrap_or_else(|e| panic!("{e}"));
    let table = Table::build(&grammar, options).unwrap();
    (grammar, table)
}

/// The terminals named, as the recognizer takes them.
fn tokens(grammar: &Grammar, names: &str) -> Vec<usize> {
    let index = |name: &str| grammar.terminals.iter().position(|t| t.name == name);
    names
        .split_whitespace()
        .map(|name| index(name).unwrap_or_else(|| panic!("no terminal {name}")))
        .collect()
}

/// What the state reached after shifting and reducing `names` does on
/// the terminal `on`.
fn actions_after(grammar: &Grammar, table: &Table, kernel: &str, on: &str) -> Vec<String> {
    let state = table
        .states
        .iter()
        .position(|state| {
            let items: Vec<String> = state
                .kernel
                .iter()
                .filter(|&&(p, _)| p != table.augmented)
                .map(|&(p, dot)| format!("{} @{dot}", grammar.production_text(p)))
                .collect();
            items.iter().any(|item| item == kernel)
        })
        .unwrap_or_else(|| panic!("no state with {kernel}"));
    let terminal = grammar.terminals.iter().position(|t| t.name == on);
    table.states[state].actions[terminal.unwrap_or(table.end)]
        .iter()
        .map(|action| match *action {
            Action::Shift(_) => "shift".to_string(),
            Action::Reduce(p) => format!("reduce {}", grammar.production_text(p)),
            Action::ReduceNulled { production, length } => {
                format!(
                    "reduce {} after {length}",
                    grammar.production_text(production)
                )
            }
            Action::Accept => "accept".to_string(),
        })
        .collect()
}

const TERMINALS: &str = "terminals Plus: '+'; Times: '*'; Power: '^'; Num: /\\d+/;";

#[test]
fn priorities_and_associativity_resolve_an_expression_grammar() {
    let text = format!(
        "E: E '+' E {{1, left}} | E '*' E {{2, left}} | E '^' E {{3, right}} | Num;\n{TERMINALS}"
    );
    let (grammar, table) = table(&text, &Options::default());
    assert_eq!(table.conflicts(), []);
    // One state per item set of the textbook automaton.
    assert_eq!(table.states.len(), 9);
    let after = |kernel, on| actions_after(&grammar, &table, kernel, on);
    // After `E + E`: `+` is left associative, `*` binds tighter.
    assert_eq!(after("E: E Plus E @3", "Plus"), ["reduce E: E Plus E"]);
    assert_eq!(after("E: E Plus E @3", "Times"), ["shift"]);
    assert_eq!(after("E: E Plus E @3", "end"), ["reduce E: E Plus E"]);
    // After `E * E`: `+` binds looser, `^` tighter.
    assert_eq!(after("E: E Times E @3", "Plus"), ["reduce E: E Times E"]);
    assert_eq!(after("E: E Times E @3", "Power"), ["shift"]);
    // `^` is right associative.
    assert_eq!(after("E: E Power E @3", "Power"), ["shift"]);
    assert_eq!(after("E: E Power E @3", "Times"), ["reduce E: E Power E"]);

    assert_eq!(
        table.recognize(&grammar, &tokens(&grammar, "Num Plus Num Times Num")),
        Ok(())
    );
    assert_eq!(
        table.recognize(&grammar, &tokens(&grammar, "Num Plus Times")),
        Err(Rejection::Unexpected {
            at: 2,
            expected: tokens(&grammar, "Num"),
        })
    );
    // At the end of input, the end is what is unexpected.
    assert_eq!(
        table.recognize(&grammar, &tokens(&grammar, "Num Plus")),
        Err(Rejection::Unexpected {
            at: 2,
            expected: tokens(&grammar, "Num"),
        })
    );
}

/// A terminal's associativity decides before the production's, and the
/// words mean the same on both: `left`/`reduce` reduces, `right`/`shift`
/// shifts. (rustemo 0.9.1 has it the other way round for terminals.)
#[test]
fn a_terminals_associativity_means_what_a_productions_does() {
    let resolved = |production: &str, terminal: &str| {
        let text = format!(
            "E: E '+' E {{{production}}} | Num;\nterminals Plus: '+' {{{terminal}}}; Num: /\\d+/;"
        );
        let (grammar, table) = table(&text, &Options::default());
        actions_after(&grammar, &table, "E: E Plus E @3", "Plus")
    };
    let reduce = ["reduce E: E Plus E"];
    assert_eq!(resolved("left", "10"), reduce);
    assert_eq!(resolved("right", "10"), ["shift"]);
    assert_eq!(resolved("10", "left"), reduce);
    assert_eq!(resolved("10", "reduce"), reduce);
    assert_eq!(resolved("10", "right"), ["shift"]);
    assert_eq!(resolved("10", "shift"), ["shift"]);
    // The terminal's wins where the two disagree.
    assert_eq!(resolved("left", "right"), ["shift"]);
    assert_eq!(resolved("right", "left"), reduce);
}

/// The dangling `else`, decided on the terminal: rustemo's documentation
/// example (`if_then_else_shift.rustemo`), where `{shift}` is meant to
/// shift.
#[test]
fn shift_on_else_shifts() {
    let text = "S: 'if' S | 'if' S 'else' S | 'x';\n\
                terminals If: 'if'; Else: 'else' {shift}; X: 'x';";
    let (grammar, table) = table(text, &Options::default());
    assert_eq!(table.conflicts(), []);
    assert_eq!(
        actions_after(&grammar, &table, "S: If S @2", "Else"),
        ["shift"]
    );
    // `if if x else x`: the `else` belongs to the inner `if`, and the
    // input is accepted either way; what differs is the action above.
    assert_eq!(
        table.recognize(&grammar, &tokens(&grammar, "If If X Else X")),
        Ok(())
    );
}

#[test]
fn what_nothing_decides_is_reported() {
    let text = format!("E: E '+' E | E '*' E | Num;\n{TERMINALS}");
    let (grammar, table) = table(&text, &Options::default());
    let conflicts = table.conflicts();
    // Two states (after `E + E`, after `E * E`), two operators each.
    assert_eq!(conflicts.len(), 4);
    assert_eq!(
        table.describe(&grammar, &conflicts[0]),
        format!(
            "state {} on Plus: shift to 3; reduce `E: E Plus E`; \
             in [E: E . Plus E] [E: E Plus E .] [E: E . Times E]",
            conflicts[0].state
        )
    );
    let ambiguous = table.recognize(&grammar, &tokens(&grammar, "Num Plus Num Plus Num"));
    assert!(
        matches!(ambiguous, Err(Rejection::Conflict { .. })),
        "{ambiguous:?}"
    );
    // No conflict is on the way of an input that is not ambiguous.
    assert_eq!(
        table.recognize(&grammar, &tokens(&grammar, "Num Plus Num")),
        Ok(())
    );
}

#[test]
fn prefer_shifts_is_an_option() {
    let text = "S: 'if' S | 'if' S 'else' S | 'x';\nterminals If: 'if'; Else: 'else'; X: 'x';";
    let (_, by_default) = table(text, &Options::default());
    assert_eq!(by_default.conflicts().len(), 1);
    let options = Options {
        prefer_shifts: true,
        ..Options::default()
    };
    let (grammar, preferring) = table(text, &options);
    assert_eq!(preferring.conflicts(), []);
    assert_eq!(
        actions_after(&grammar, &preferring, "S: If S @2", "Else"),
        ["shift"]
    );
    // `nops` on the production takes it out of the option.
    let nops =
        "S: 'if' S {nops} | 'if' S 'else' S | 'x';\nterminals If: 'if'; Else: 'else'; X: 'x';";
    assert_eq!(table(nops, &options).1.conflicts().len(), 1);
}

#[test]
fn shifting_is_preferred_over_an_empty_reduction_by_default() {
    // After `A`, on `b`: reduce the empty `B` or shift `b` into it?
    let text = "S: A B Bs; B: 'b' | EMPTY; Bs: 'b'*;\nterminals A: 'a'; Bt: 'b';";
    let (grammar, by_default) = table(text, &Options::default());
    assert_eq!(by_default.conflicts(), []);
    assert_eq!(
        by_default.recognize(&grammar, &tokens(&grammar, "A Bt Bt")),
        Ok(())
    );
    assert_eq!(
        by_default.recognize(&grammar, &tokens(&grammar, "A")),
        Ok(())
    );
    let options = Options {
        prefer_shifts_over_empty: false,
        ..Options::default()
    };
    assert!(!table(text, &options).1.conflicts().is_empty());
}

/// LR(1) but not LALR(1): merging the two states after `e` by their
/// items alone makes a reduce/reduce conflict.
#[test]
fn pager_merging_keeps_the_power_of_lr1() {
    let text = "S: 'a' E 'c' | 'a' F 'd' | 'b' F 'c' | 'b' E 'd';\nE: 'e';\nF: 'e';\n\
                terminals A: 'a'; B: 'b'; C: 'c'; D: 'd'; Et: 'e';";
    let with = |merge| {
        let options = Options {
            merge,
            ..Options::default()
        };
        table(text, &options)
    };
    let (grammar, pager) = with(Merge::Pager);
    let (_, lalr) = with(Merge::Lalr);
    let (_, canonical) = with(Merge::Canonical);
    assert_eq!(lalr.conflicts().len(), 2);
    assert_eq!(pager.conflicts(), []);
    assert_eq!(canonical.conflicts(), []);
    assert_eq!(
        (
            lalr.states.len(),
            pager.states.len(),
            canonical.states.len()
        ),
        (13, 14, 14)
    );
    for input in ["A Et C", "A Et D", "B Et C", "B Et D"] {
        assert_eq!(
            pager.recognize(&grammar, &tokens(&grammar, input)),
            Ok(()),
            "{input}"
        );
    }
    assert!(
        pager
            .recognize(&grammar, &tokens(&grammar, "A Et Et"))
            .is_err()
    );
}

/// The grammar of figure 4 in Denny and Malloy's IELR(1) paper (also
/// rustemo's `denny.rustemo`). It is not LR(1): after `a a`, on `a`,
/// both `A` and `B` can be reduced. That one conflict is the grammar's;
/// LALR(1) adds one, and so does Pager's test as he stated it. The
/// per-terminal test adds none.
#[test]
fn merging_adds_no_conflict_to_a_grammar_that_has_one() {
    let text = "S: 'a' A 'a' | 'a' A 'b' | 'a' B 'a' | 'b' A 'a' | 'b' B 'b';\nA: 'a';\nB: 'a';\n\
                terminals Ta: 'a'; Tb: 'b';";
    let conflicts = |merge| {
        let options = Options {
            merge,
            ..Options::default()
        };
        table(text, &options).1.conflicts().len()
    };
    assert_eq!(conflicts(Merge::Canonical), 1);
    assert_eq!(conflicts(Merge::Pager), 1);
    assert_eq!(conflicts(Merge::Lalr), 2);
}

/// Where merging is harmless, Pager merges: an expression grammar has
/// far fewer states than canonical LR(1), and as many as LALR(1).
#[test]
fn pager_merging_is_close_to_lalr_in_size() {
    let text = "E: E '+' T | T; T: T '*' F | F; F: '(' E ')' | Num;\n\
                terminals Plus: '+'; Times: '*'; Open: '('; Close: ')'; Num: /\\d+/;";
    let states = |merge| {
        let options = Options {
            merge,
            ..Options::default()
        };
        let (_, table) = table(text, &options);
        assert_eq!(table.conflicts(), []);
        table.states.len()
    };
    assert_eq!(
        (
            states(Merge::Lalr),
            states(Merge::Pager),
            states(Merge::Canonical)
        ),
        (12, 12, 22)
    );
}

fn file(path: &str) -> Grammar {
    let path = format!("{}/{path}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    Grammar::parse(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// Lexer and table together: lex `text` with the grammar's one mode and
/// run the tokens through the table. An error is the byte offset of the
/// token that was not expected.
fn accepts(grammar: &Grammar, table: &Table, text: &str) -> Result<(), usize> {
    let spec = grammar.lexer_mode().unwrap();
    let tables = ModeTables::build(&spec).unwrap();
    // A token's kind is its index among the terminals the start rule
    // reaches; the table numbers all of the grammar's terminals.
    let terminals = grammar.terminals_of(grammar.start.unwrap());
    let (mut pos, mut tokens, mut starts) = (0, Vec::new(), Vec::new());
    loop {
        match tables.mode().next(text.as_bytes(), pos) {
            Lexed::Token(token) => {
                tokens.push(terminals[token.kind as usize]);
                starts.push(token.start as usize);
                pos = token.end;
            }
            Lexed::End => break,
            Lexed::Error { at } => return Err(at as usize),
        }
    }
    match table.recognize(grammar, &tokens) {
        Ok(()) => Ok(()),
        Err(Rejection::Unexpected { at, .. }) => Err(starts.get(at).copied().unwrap_or(text.len())),
        Err(conflict) => panic!("{conflict:?}"),
    }
}

/// The automata of the benchmark grammars have rustemo's size: 26 states
/// for JSON; for cola 46, which is rustemo's 51 less the 5 states of the
/// `Layout` rule, which grammr's lexer recognises.
#[test]
fn json_and_cola() {
    let json = file("../bench/src/rustemo_json/json.rustemo");
    let table = Table::build(&json, &Options::default()).unwrap();
    assert_eq!((table.states.len(), table.conflicts().len()), (26, 0));
    assert_eq!(
        accepts(
            &json,
            &table,
            r#"{"a": [1, true, null, {"b": "c"}], "d": -2.5}"#
        ),
        Ok(())
    );
    assert_eq!(accepts(&json, &table, "[]"), Ok(()));
    assert_eq!(
        accepts(&json, &table, r#"{"a": [1, true,, null]}"#),
        Err(15)
    );
    assert_eq!(accepts(&json, &table, r#"{"a": 1"#), Err(7));

    let cola = file("../bench/src/rustemo_cola/cola_layout.rustemo");
    let table = Table::build(&cola, &Options::default()).unwrap();
    assert_eq!((table.states.len(), table.conflicts().len()), (46, 0));
    let text = "claim plural claims:\n  // a note\n  c1:\n    ok: true,\n    n: 1.5,\n    \
                tags: [a, \"b\"],\n    nested:\n      deep: @c1/ok;;;";
    assert_eq!(accepts(&cola, &table, text), Ok(()));
    assert_eq!(accepts(&cola, &table, "claim: ok: : true;"), Err(11));
    assert_eq!(accepts(&cola, &table, "claim: ok: [true;"), Err(16));
}

/// The grammar of the grammar language: 135 states, the 126 of
/// rustemo's language (its 145 less its layout states) and 9 for the
/// `constraints` section. No conflicts.
#[test]
fn the_grammar_of_the_grammar_language() {
    let grammar = file("src/lang/grammr.grammr");
    let table = Table::build(&grammar, &Options::default()).unwrap();
    assert_eq!((table.states.len(), table.conflicts().len()), (135, 0));
    // A grammar, as the terminals of the grammar language.
    let rule = "Name Colon Name StrConst ZeroOrMore OBrace Left Comma IntConst CBrace \
                Choice Name Equals Name SemiColon";
    let terminal = "Terminals Name Colon RegexTerm SemiColon";
    let input = tokens(&grammar, &format!("{rule} {terminal}"));
    assert_eq!(table.recognize(&grammar, &input), Ok(()));
    assert!(
        table
            .recognize(&grammar, &tokens(&grammar, "Name Colon SemiColon"))
            .is_err()
    );
}
