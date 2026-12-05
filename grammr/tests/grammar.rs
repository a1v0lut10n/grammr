// SPDX-License-Identifier: Apache-2.0

//! The grammar front end: what a grammar's text is read as.

#![cfg(feature = "generator")]

use grammr::grammar::{Associativity, Grammar, Origin, Symbol, Value};
use grammr::lexer::{ModeTables, Recognizer};
use grammr::runtime::lexer::Lexed;

/// Every production of the grammar, as text, in order.
fn productions(grammar: &Grammar) -> Vec<String> {
    (0..grammar.productions.len())
        .map(|p| grammar.production_text(p))
        .collect()
}

fn error(text: &str) -> String {
    Grammar::parse(text).expect_err("an error").to_string()
}

const CALC: &str = r#"
Expr: Expr '+' Expr {Add, 1, left}
    | Expr '*' Expr {Mul, 2, left}
    | '-' operand=Expr {Neg, 3, nops, weight: 2.5}
    | Number;

terminals
Plus: '+';
Times: '*';
Minus: '-';
Number: /\d+(\.\d+)?/ {15, prefer, note: 'a \'quoted\' note'};
Unused: /[a-z]+\// {nofinish};
"#;

#[test]
fn rules_terminals_and_metadata() {
    let grammar = Grammar::parse(CALC).unwrap();
    assert_eq!(
        productions(&grammar),
        [
            "Expr: Expr Plus Expr",
            "Expr: Expr Times Expr",
            "Expr: Minus Expr",
            "Expr: Number"
        ]
    );
    assert_eq!((grammar.start, grammar.layout), (Some(0), None));

    let [add, mul, neg, number] = &grammar.productions[..] else {
        panic!("four productions")
    };
    assert_eq!((add.kind.as_deref(), add.priority), (Some("Add"), 1));
    assert_eq!(add.associativity, Associativity::Left);
    assert_eq!((mul.kind.as_deref(), mul.priority), (Some("Mul"), 2));
    assert!(neg.nops && !neg.nopse && !neg.dynamic);
    assert_eq!(neg.user["weight"], Value::Float(2.5));
    assert_eq!(neg.rhs[1].name.as_deref(), Some("operand"));
    assert_eq!((number.kind.as_deref(), number.priority), (None, 10));

    let number = &grammar.terminals[3];
    assert_eq!(
        number.recognizer,
        Some(Recognizer::Regex(r"\d+(\.\d+)?".into()))
    );
    assert_eq!(
        (number.priority, number.prefer, number.finish),
        (15, true, None)
    );
    assert_eq!(number.user["note"], Value::Str("a 'quoted' note".into()));
    // `\/` in a regex is a slash; the span is of the name.
    let unused = &grammar.terminals[4];
    assert_eq!(unused.recognizer, Some(Recognizer::Regex("[a-z]+/".into())));
    assert_eq!(unused.finish, Some(false));
    let span = unused.span;
    assert_eq!(&CALC[span.start as usize..span.end as usize], "Unused");
    // Reachable from the start rule: all but `Unused`.
    assert_eq!(grammar.terminals_of(0), [0, 1, 2, 3]);
}

#[test]
fn the_notation_is_resolved_into_plain_productions() {
    let grammar = Grammar::parse(
        "List {5}: '[' Item*[Comma] ']' Tail? | Item+ | flag?=Comma (Item | Comma Comma)+ | EMPTY;
         Item: Word;
         Tail: Item+[Comma];
         terminals Open: '['; Close: ']'; Comma: ','; Word: /\\w+/;",
    )
    .unwrap();
    assert_eq!(
        productions(&grammar),
        [
            // `Item*[Comma]`: one or more, separated; then zero or more.
            "Item1Comma: Item1Comma Comma Item",
            "Item1Comma: Item",
            "Item0Comma: Item1Comma",
            "Item0Comma:",
            "TailOpt: Tail",
            "TailOpt:",
            "List: Open Item0Comma Close TailOpt",
            // Not the separated list: a different nonterminal.
            "Item1: Item1 Item",
            "Item1: Item",
            "List: Item1",
            "ListG1: Item",
            "ListG1: Comma Comma",
            "ListG11: ListG11 ListG1",
            "ListG11: ListG1",
            "List: Comma ListG11",
            "List:",
            "Item: Word",
            // The same notation again is the same nonterminal.
            "Tail: Item1Comma",
        ]
    );
    let nonterminal = |name: &str| {
        let index = grammar.nonterminals.iter().position(|n| n.name == name);
        index.unwrap_or_else(|| panic!("no nonterminal {name}"))
    };
    let (list, item, comma) = (
        nonterminal("List"),
        nonterminal("Item"),
        Symbol::Terminal(2),
    );
    assert_eq!(
        grammar.nonterminals[nonterminal("Item1Comma")].origin,
        Origin::OneOrMore {
            item: Symbol::NonTerminal(item),
            separator: Some(comma),
        }
    );
    assert_eq!(
        grammar.nonterminals[nonterminal("Item0Comma")].origin,
        Origin::ZeroOrMore {
            one: nonterminal("Item1Comma")
        }
    );
    assert_eq!(
        grammar.nonterminals[nonterminal("ListG1")].origin,
        Origin::Group { rule: list }
    );
    // The rule's braces are the default of its productions, not of the
    // productions the notation makes.
    let priorities: Vec<u32> = grammar.nonterminals[list]
        .productions
        .iter()
        .map(|&p| grammar.productions[p].priority)
        .collect();
    assert_eq!(priorities, [5, 5, 5, 5]);
    assert!(grammar.productions[0].priority == 10);
    // `flag?=Comma`.
    let flagged = &grammar.productions[grammar.nonterminals[list].productions[2]].rhs[0];
    assert_eq!(
        (flagged.name.as_deref(), flagged.boolean),
        (Some("flag"), true)
    );
}

#[test]
fn errors_say_where() {
    assert_eq!(
        error("A: B;\nB: 'x' C;\nterminals X: 'x';"),
        "2:8: `C` is neither a rule nor a terminal"
    );
    assert_eq!(
        error("A: 'x' 'y';\nterminals X: 'x';"),
        "1:8: no terminal in the `terminals` section recognises 'y'"
    );
    assert_eq!(
        error("A: X;\nA: X;\nterminals X: 'x';"),
        "2:1: rule `A` is defined more than once"
    );
    assert_eq!(
        error("X: X;\nterminals X: 'x';"),
        "1:1: rule `X` is defined more than once"
    );
    assert_eq!(
        error("A: X;\nterminals X: 'x'; Y: 'x';"),
        "2:19: terminals `X` and `Y` recognise the same text \"x\""
    );
    assert_eq!(
        error("A: X+[Y];\nterminals X: 'x';"),
        "1:7: separator `Y` is neither a rule nor a terminal"
    );
    assert_eq!(
        error("A: X*!;\nterminals X: 'x';"),
        "1:5: the greedy operators (`*!`, `+!`, `?!`) are not supported"
    );
    assert_eq!(
        error("import 'other.rustemo'\nA: X;\nterminals X: 'x';"),
        "1:8: `import` is not supported yet"
    );
    assert_eq!(
        error("X1: X;\nA: X+;\nterminals X: 'x';"),
        "2:4: the notation here needs the name `X1`, which the grammar defines"
    );
    let syntax = error("A: X\nB: X;\nterminals X: 'x';");
    assert!(syntax.starts_with("2:2: syntax error: "), "{syntax}");
}

/// The files grammr-bench generates its parsers from, and the grammar of
/// the grammar language itself.
fn file(path: &str) -> Grammar {
    let path = format!("{}/{path}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    Grammar::parse(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// Lex `text` with the grammar's one mode: the terminals' names.
fn lex(grammar: &Grammar, text: &str) -> Vec<String> {
    let spec = grammar.lexer_mode().unwrap();
    let tables = ModeTables::build(&spec).unwrap();
    let (mut pos, mut names) = (0, Vec::new());
    loop {
        match tables.mode().next(text.as_bytes(), pos) {
            Lexed::Token(token) => {
                names.push(spec.terminals[token.kind as usize].name.clone());
                pos = token.end;
            }
            Lexed::End => return names,
            Lexed::Error { at } => panic!("no token at {at} of {text:?}"),
        }
    }
}

#[test]
fn cola_and_its_layout_rule() {
    let grammar = file("../bench/src/rustemo_cola/cola_layout.rustemo");
    assert_eq!(grammar.terminals.len(), 15);
    let layout = grammar.layout.expect("a Layout rule");
    assert_eq!(grammar.nonterminals[layout].name, "Layout");
    // `Layout: WS+ | EMPTY;` is `WS+` to the lexer, and `WS` is no token.
    let spec = grammar.lexer_mode().unwrap();
    let Some(Recognizer::Regex(ws)) = &grammar.terminals[14].recognizer else {
        panic!("WS is a regex")
    };
    assert_eq!(spec.layout, [format!("(?:(?:{ws}))+")]);
    assert_eq!(spec.terminals.len(), 14);
    assert!(spec.terminals.iter().all(|t| t.name != "WS"));
    assert_eq!(
        lex(
            &grammar,
            "claim plural claims:\n  // a note\n  ok: true, n: 1.5;"
        ),
        [
            "Identifier",
            "PluralKeyword",
            "Identifier",
            "Colon",
            "Identifier",
            "Colon",
            "BooleanTrue",
            "Comma",
            "Identifier",
            "Colon",
            "Number",
            "Semicolon"
        ]
    );
}

#[test]
fn json_gets_the_default_layout() {
    let grammar = file("../bench/src/rustemo_json/json.rustemo");
    assert_eq!(grammar.layout, None);
    assert_eq!(grammar.lexer_mode().unwrap().layout, [r"\s+"]);
    assert_eq!(
        lex(&grammar, "{ \"a\": [1, true] }"),
        [
            "OBrace",
            "JsonString",
            "Colon",
            "OBracket",
            "JsonNumber",
            "Comma",
            "True",
            "CBracket",
            "CBrace"
        ]
    );
}

/// The grammar language's own grammar is a grammar in that language.
#[test]
fn the_grammar_of_the_grammar_language() {
    let grammar = file("src/lang/grammr.grammr");
    assert_eq!(grammar.nonterminals[0].name, "File");
    assert_eq!(grammar.terminals.len(), 45);
    let rules = grammar
        .nonterminals
        .iter()
        .filter(|n| n.origin == Origin::Rule);
    assert_eq!(rules.count(), 30);
    // Its comments nest, so its layout is not regular: the lexer cannot
    // skip it yet (the design's nested-comment counter is not built).
    let error = grammar.lexer_mode().unwrap_err();
    assert_eq!(
        error.message,
        "layout must be regular, and `Comment` is recursive; write repetition with `*` or `+`"
    );
}

#[test]
fn layout_rules_become_non_empty_patterns() {
    let layout = |rule: &str| {
        let text = format!("S: A;\n{rule}\nterminals A: 'a'; W: /\\s/; C: /#.*/; O: '('; X: ')';");
        Grammar::parse(&text).unwrap().lexer_mode().unwrap().layout
    };
    assert_eq!(layout("Layout: (W | C)*;"), [r"(?:(?:(?:\s)|(?:#.*)))+"]);
    assert_eq!(
        layout("Layout: W* C?;"),
        [r"(?:(?:(?:\s))+(?:(?:#.*))?|(?:#.*))"]
    );
    assert_eq!(
        layout("Layout: O W+[C] X;"),
        [r"(?:(?:\()(?:\s)(?:(?:#.*)(?:\s))*(?:\)))"]
    );
    // Layout that is only ever empty: nothing to skip.
    assert!(layout("Layout: EMPTY;").is_empty());
    // A terminal of the layout only is not a token; one used by both is.
    let grammar =
        Grammar::parse("S: A W;\nLayout: W | C;\nterminals A: 'a'; W: /\\s/; C: /#.*/;").unwrap();
    let names: Vec<_> = grammar
        .lexer_mode()
        .unwrap()
        .terminals
        .into_iter()
        .map(|t| t.name)
        .collect();
    assert_eq!(names, ["A", "W"]);
}

/// The last section is claimr's, and is kept as text: with what comes
/// before it blanked, so that a place in it is a place in the grammar.
#[test]
fn the_constraints_section_is_kept_as_text() {
    let text = "S: S 'é' {More, 3} | 'x' {One};\nterminals E: 'é'; X: 'x';\n\
                constraints % of S\n{ prio(More) > prio(One) }.\n";
    let grammar = Grammar::parse(text).unwrap();
    let section = grammar.constraints.as_ref().expect("a section");
    // From the keyword's end on.
    let at = text.find(" % of S").unwrap();
    assert_eq!(section.span.start as usize, at);
    assert_eq!(&text[at..], &section.text[at..]);
    assert_eq!(section.text.len(), text.len());
    assert!(section.text[..at].chars().all(|c| c == ' ' || c == '\n'));
    assert_eq!(
        section.text.matches('\n').count(),
        text.matches('\n').count()
    );
    assert!(grammar.productions[0].priority_stated);
    assert!(!grammar.productions[1].priority_stated);
    // The section may be empty. The word is the section's wherever a
    // rule or a terminal could begin: none is defined by that name.
    let empty = Grammar::parse("S: 'x';\nterminals X: 'x';\nconstraints").unwrap();
    assert_eq!(
        empty.constraints.map(|c| c.text.trim().to_string()),
        Some(String::new())
    );
    let section = Grammar::parse("S: X;\nterminals X: 'x';\nconstraints: 'y';").unwrap();
    assert_eq!(section.terminals.len(), 1);
    assert!(section.constraints.is_some());
}

/// Without the feature `constraints` there is nothing to decide by the
/// section, and the grammar is refused rather than read without it.
#[cfg(not(feature = "constraints"))]
#[test]
fn a_grammar_with_constraints_needs_the_feature() {
    use grammr::table::{Options, Table, TableError};
    let grammar = Grammar::parse("S: 'x';\nterminals X: 'x';\nconstraints\n").unwrap();
    let Err(TableError::Constraints(error)) = Table::build(&grammar, &Options::default()) else {
        panic!("built");
    };
    assert!(
        error.message.contains("without the feature `constraints`"),
        "{error}"
    );
}
