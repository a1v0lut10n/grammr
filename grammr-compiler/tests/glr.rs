// SPDX-License-Identifier: Apache-2.0

//! The GLR driver on right-nulled tables.
//!
//! How many trees an input has is checked against a count made a
//! different way: straight from the grammar, by trying every split of
//! the input for every production. On grammars that are not ambiguous
//! the one tree must be the LR driver's.

use grammr::parser::{ParseError, Tree};
use grammr_compiler::generate::Parser;
use grammr_compiler::grammar::{Grammar, Symbol};
use grammr_compiler::lexer::Recognizer;
use grammr_compiler::table::Options;
use std::collections::{BTreeSet, HashMap};

fn glr(text: &str) -> (Grammar, Parser) {
    let grammar = Grammar::parse(text).expect("the grammar reads");
    let parser = Parser::glr(&grammar).expect("tables build");
    (grammar, parser)
}

/// How many trees the GLR parser finds, and each of them as text.
fn trees(grammar: &Grammar, parser: &Parser, input: &str) -> Result<Vec<String>, ParseError> {
    let modes = parser.modes();
    let tables = parser.glr_tables(&modes).expect("a GLR parser");
    let mut forest = grammr::glr::parse(&tables, input)?;
    let solutions = forest.solutions();
    assert!(solutions < 100_000, "{solutions} trees for `{input}`");
    assert_eq!(solutions > 1, forest.ambiguities() > 0, "`{input}`");
    let mut shown = Vec::new();
    for index in 0..solutions {
        let tree = forest.tree(&tables, input, index);
        shown.push(show(grammar, &tree.expect("a tree per solution"), input));
    }
    assert!(forest.tree(&tables, input, solutions).is_none());
    shown.sort();
    Ok(shown)
}

fn show(grammar: &Grammar, tree: &Tree, input: &str) -> String {
    fn node(grammar: &Grammar, tree: &Tree, input: &str, id: u32, out: &mut String) {
        let n = tree.node(id);
        if n.is_token {
            out.push_str(tree.text(id, input));
            return;
        }
        let production = &grammar.productions[n.symbol as usize];
        out.push_str(&grammar.nonterminals[production.nonterminal].name);
        out.push('(');
        for (i, &child) in tree.children(id).iter().enumerate() {
            if i > 0 {
                out.push(' ');
            }
            node(grammar, tree, input, child, out);
        }
        out.push(')');
    }
    let mut out = String::new();
    node(grammar, tree, input, tree.root, &mut out);
    out
}

/// Counts the trees of a string of terminals from the grammar alone.
/// For grammars whose terminals are single characters, without cycles
/// (`A` deriving `A`): with one, the count would be wrong, not endless.
struct Count<'g> {
    grammar: &'g Grammar,
    tokens: Vec<usize>,
    /// By nonterminal and span; `None` while being counted.
    memo: HashMap<(usize, usize, usize), Option<usize>>,
}

impl Count<'_> {
    fn of(grammar: &Grammar, input: &str) -> Option<usize> {
        let terminal = |c: char| {
            let is = |r: &Option<Recognizer>| *r == Some(Recognizer::Literal(c.to_string()));
            grammar.terminals.iter().position(|t| is(&t.recognizer))
        };
        let tokens: Option<Vec<usize>> = input.chars().map(terminal).collect();
        let mut count = Count {
            grammar,
            tokens: tokens?,
            memo: HashMap::new(),
        };
        let end = count.tokens.len();
        Some(count.nonterminal(grammar.start.unwrap(), 0, end))
    }

    fn nonterminal(&mut self, n: usize, from: usize, to: usize) -> usize {
        match self.memo.get(&(n, from, to)) {
            Some(Some(count)) => return *count,
            // Asked for while being counted: with no cycle in the
            // grammar, what would follow from it has no tree.
            Some(None) => return 0,
            None => {}
        }
        self.memo.insert((n, from, to), None);
        let grammar = self.grammar;
        let mut total = 0;
        for &p in &grammar.nonterminals[n].productions {
            let rhs: Vec<Symbol> = grammar.productions[p]
                .rhs
                .iter()
                .map(|e| e.symbol)
                .collect();
            total += self.sequence(&rhs, from, to);
        }
        self.memo.insert((n, from, to), Some(total));
        total
    }

    fn sequence(&mut self, symbols: &[Symbol], from: usize, to: usize) -> usize {
        let Some((&first, rest)) = symbols.split_first() else {
            return usize::from(from == to);
        };
        let mut total = 0;
        for middle in from..=to {
            // The rest first: where it has no tree, the first symbol
            // is not asked, which is what keeps left recursion finite.
            let right = self.sequence(rest, middle, to);
            if right == 0 {
                continue;
            }
            let left = match first {
                Symbol::Terminal(t) => usize::from(middle == from + 1 && self.tokens[from] == t),
                Symbol::NonTerminal(n) => self.nonterminal(n, from, middle),
            };
            total += left * right;
        }
        total
    }
}

/// Every string over `alphabet` up to `longest` characters has as many
/// trees by the parser as by the count, all of them different.
fn agrees_on_every_string(text: &str, alphabet: &str, longest: usize) {
    let (grammar, parser) = glr(text);
    let mut strings = vec![String::new()];
    let mut from = 0;
    for _ in 0..longest {
        let until = strings.len();
        for i in from..until {
            for c in alphabet.chars() {
                strings.push(format!("{}{c}", strings[i]));
            }
        }
        from = until;
    }
    let mut sentences = 0;
    for input in &strings {
        let expected = Count::of(&grammar, input).expect("terminals for every character");
        match trees(&grammar, &parser, input) {
            Ok(found) => {
                assert_eq!(found.len(), expected, "`{input}`: {found:#?}");
                let distinct: BTreeSet<&String> = found.iter().collect();
                assert_eq!(distinct.len(), found.len(), "`{input}`: {found:#?}");
                sentences += 1;
            }
            Err(_) => assert_eq!(expected, 0, "`{input}` has {expected} trees"),
        }
    }
    assert!(sentences > 0, "no string was a sentence");
}

#[test]
fn ambiguous_expressions_have_catalan_many_trees() {
    let text = "E: E '+' E | E '*' E | 'n';\nterminals Plus: '+'; Times: '*'; N: 'n';";
    let (grammar, parser) = glr(text);
    let mut input = String::from("n");
    for expected in [1, 1, 2, 5, 14, 42, 132] {
        let found = trees(&grammar, &parser, &input).unwrap();
        assert_eq!(found.len(), expected, "{input}");
        input.push_str(" + n");
    }
    let found = trees(&grammar, &parser, "n + n * n").unwrap();
    assert_eq!(
        found,
        ["E(E(E(n) + E(n)) * E(n))", "E(E(n) + E(E(n) * E(n)))"]
    );
    agrees_on_every_string(text, "n+*", 7);
}

#[test]
fn every_way_of_bracketing_a_string() {
    agrees_on_every_string("S: S S | 'a';\nterminals A: 'a';", "a", 9);
    agrees_on_every_string("S: S S S | S S | 'a';\nterminals A: 'a';", "a", 7);
}

#[test]
fn grammars_that_are_not_lr_but_not_ambiguous() {
    // Odd palindromes: where the middle is cannot be known going left
    // to right.
    let text = "S: 'a' S 'a' | 'b' S 'b' | 'a' | 'b';\nterminals A: 'a'; B: 'b';";
    agrees_on_every_string(text, "ab", 9);
    let (grammar, parser) = glr(text);
    assert_eq!(
        trees(&grammar, &parser, "abbba").unwrap(),
        ["S(a S(b S(b) b) a)"]
    );
}

#[test]
fn empty_rules_everywhere() {
    // Empty at the start of a production, hiding a left recursion.
    agrees_on_every_string("S: B S 'a' | 'a';\nB: EMPTY;\nterminals A: 'a';", "a", 8);
    // Empty at the end: reduced without being visited.
    agrees_on_every_string(
        "S: 'b' A;\nA: 'a' A B | EMPTY;\nB: EMPTY;\nterminals Ta: 'a'; Tb: 'b';",
        "ab",
        7,
    );
    // Empty anywhere, and ambiguously so.
    agrees_on_every_string("S: A A;\nA: 'a' | EMPTY;\nterminals Ta: 'a';", "a", 4);
    agrees_on_every_string(
        "S: A B C;\nA: 'a' | EMPTY;\nB: 'b' | EMPTY;\nC: 'c' | EMPTY;\n\
         terminals Ta: 'a'; Tb: 'b'; Tc: 'c';",
        "abc",
        4,
    );
    agrees_on_every_string(
        "S: A S 'b' | 'x';\nA: 'a' | EMPTY;\nterminals Ta: 'a'; Tb: 'b'; Tx: 'x';",
        "abx",
        6,
    );
    agrees_on_every_string(
        "S: X Y X;\nX: 'a' X | EMPTY;\nY: 'a' | EMPTY;\nterminals Ta: 'a';",
        "a",
        6,
    ); // What is not visited derives nothing in more than one way. (The
    // grammar is Γ2 of Scott and Johnstone 2006 with `S: A` added, as
    // in rustemo's tests.)
    let text = "S: 'a' S A | A | EMPTY;\nA: EMPTY;\nterminals Ta: 'a';";
    agrees_on_every_string(text, "a", 6);
    let (grammar, parser) = glr(text);
    assert_eq!(
        trees(&grammar, &parser, "a").unwrap(),
        ["S(a S() A())", "S(a S(A()) A())"]
    );
    agrees_on_every_string(
        "S: 'a' B B;\nB: C C | D;\nC: EMPTY | D;\nD: EMPTY;\nterminals Ta: 'a';",
        "a",
        2,
    );
}

#[test]
fn the_dangling_else_has_both_readings() {
    let text = "S: 'i' S | 'i' S 'e' S | 'x';\nterminals I: 'i'; E: 'e'; X: 'x';";
    let (grammar, parser) = glr(text);
    assert_eq!(
        trees(&grammar, &parser, "iixex").unwrap(),
        ["S(i S(i S(x) e S(x)))", "S(i S(i S(x)) e S(x))"]
    );
    agrees_on_every_string(text, "iex", 7);
}

/// A grammar with a cycle has endlessly many trees for a sentence. The
/// parser ends all the same, and says so.
#[test]
fn a_cycle_ends() {
    let (_, parser) = glr("S: S | A S | 'x';\nA: EMPTY;\nterminals X: 'x';");
    let modes = parser.modes();
    let tables = parser.glr_tables(&modes).unwrap();
    let mut forest = grammr::glr::parse(&tables, "x").unwrap();
    assert_eq!(forest.solutions(), usize::MAX);
    assert!(forest.ambiguities() > 0);
    // The cycle goes through what one head reduced before there were
    // two. (G1 of Nozohoor-Farshi, "GLR parsing for ε-grammars", as in
    // rustemo's tests.)
    let (_, parser) = glr("S: A;\nA: S | 'x';\nterminals X: 'x';");
    let modes = parser.modes();
    let tables = parser.glr_tables(&modes).unwrap();
    let mut forest = grammr::glr::parse(&tables, "x").unwrap();
    assert_eq!(forest.solutions(), usize::MAX);
    assert_eq!(forest.ambiguities(), 1);
}

#[test]
fn priorities_and_associativity_still_decide() {
    let (grammar, parser) = glr("E: E '+' E {1, left} | E '*' E {2, left} | E E | Num;\n\
         terminals Plus: '+'; Times: '*'; Num: /\\d+/;");
    // Juxtaposition has no associativity: both ways. The rest is decided.
    assert_eq!(
        trees(&grammar, &parser, "1 + 2 * 3 + 4").unwrap(),
        ["E(E(E(1) + E(E(2) * E(3))) + E(4))"]
    );
    assert_eq!(trees(&grammar, &parser, "1 2 3").unwrap().len(), 2);
}

/// Heads lex for themselves: at one position one head sees a keyword
/// and another a name, each by the mode of its state.
#[test]
fn heads_lex_in_their_own_modes() {
    let (grammar, parser) = glr(
        "S: Decl | Call;\nDecl: 'let' Name '=' Num;\nCall: Name Name '=' Num Bang;\n\
         terminals Let: 'let'; Eq: '='; Bang: '!'; Name: /[a-z]+/; Num: /\\d+/;",
    );
    assert_eq!(
        trees(&grammar, &parser, "let x = 1").unwrap(),
        ["S(Decl(let x = 1))"]
    );
    let error = trees(&grammar, &parser, "let x = 1 !").unwrap_err();
    assert_eq!(error.at, 10);
    assert_eq!(
        trees(&grammar, &parser, "f x = 1 !").unwrap(),
        ["S(Call(f x = 1 !))"]
    );
}

#[test]
fn errors_are_those_of_the_furthest_head() {
    let (grammar, parser) = glr("E: E '+' E | 'n';\nterminals Plus: '+'; N: 'n';");
    let error = trees(&grammar, &parser, "n + n + + n").unwrap_err();
    // After `+` only `n` is lexed for: a `+` there is no token at all.
    assert_eq!((error.at, error.found), (8, None));
    let error = trees(&grammar, &parser, "n n").unwrap_err();
    assert_eq!((error.at, error.found), (2, None));
    let error = trees(&grammar, &parser, "n + ?").unwrap_err();
    assert_eq!((error.at, error.found), (4, None));
    let error = trees(&grammar, &parser, "n +").unwrap_err();
    assert_eq!((error.at, error.found), (3, Some(2)));
}

/// Where a grammar is LR, the GLR driver finds one tree, and it is the
/// LR driver's, node for node and span for span.
#[test]
fn on_an_lr_grammar_the_tree_is_the_lr_drivers() {
    let file = |path: &str| {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
        std::fs::read_to_string(path).unwrap()
    };
    let cases = [
        (
            file("../bench/src/rustemo_json/json.rustemo"),
            r#" {"a": [1, 2, {"b": null, "c": []}], "d": {}, "e": "x"} "#.to_string(),
        ),
        (
            file("../bench/src/rustemo_cola/cola_layout.rustemo"),
            "claim plural claims:\n  c1: text: \"a\", weight: 3, tags: [x, y,],\n    \
             source: kind: paper;\n  ;\n  c2: ok: true;\n; // done\n"
                .to_string(),
        ),
        (
            "E: E '+' E {1, left} | E '*' E {2, left} | '(' E ')' | Num;\n\
             terminals Plus: '+'; Times: '*'; Open: '('; Close: ')'; Num: /\\d+/;"
                .to_string(),
            "1 + 2 * (3 + 4) * 5".to_string(),
        ),
    ];
    for (text, input) in cases {
        let grammar = Grammar::parse(&text).unwrap();
        let lr = Parser::new(&grammar, &Options::default()).unwrap();
        let modes = lr.modes();
        let expected = grammr::parser::parse_tree(&lr.tables(&modes), &input).unwrap();

        let parser = Parser::glr(&grammar).unwrap();
        let modes = parser.modes();
        let tables = parser.glr_tables(&modes).unwrap();
        let mut forest = grammr::glr::parse(&tables, &input).unwrap();
        assert_eq!(forest.solutions(), 1, "{input}");
        assert_eq!(forest.ambiguities(), 0, "{input}");
        let found = forest.tree(&tables, &input, 0).unwrap();
        assert_eq!(
            show(&grammar, &found, &input),
            show(&grammar, &expected, &input)
        );
        assert_eq!(found, expected, "{input}");
    }
}

/// The driver is an LR driver while it has one head, and goes to and
/// from its graph where the grammar makes it: every statement here
/// starts and ends with one head, and an expression inside it has
/// several.
#[test]
fn one_head_in_between_ambiguities() {
    let text = "S: Stmt+;\nStmt: 'b' E ';' | 'c' ';' | 'b' ';';\nE: E '+' E | 'n' | EMPTY;\n\
                terminals B: 'b'; C: 'c'; N: 'n'; Plus: '+'; Semi: ';';";
    let (grammar, parser) = glr(text);
    let inputs = [
        "c;",
        "b;",
        "bn;",
        "c;bn+n+n;c;",
        "bn+n;bn+n+n;",
        "c;c;c;bn+n+n+n;c;c;b;bn;b+;",
        "b+n+;c;b++;",
        "c;bn+n",
        "c;bn+n;;",
        "c;bnn;c;",
        "",
    ];
    let mut sentences = 0;
    for input in inputs {
        let expected = Count::of(&grammar, input).expect("terminals for every character");
        match trees(&grammar, &parser, input) {
            Ok(found) => {
                assert_eq!(found.len(), expected, "`{input}`: {found:#?}");
                let distinct: BTreeSet<&String> = found.iter().collect();
                assert_eq!(distinct.len(), found.len(), "`{input}`: {found:#?}");
                sentences += 1;
            }
            Err(_) => assert_eq!(expected, 0, "`{input}` has {expected} trees"),
        }
    }
    assert_eq!(sentences, 7);
    // Long enough for many changes of driver, with a count to check:
    // 2 trees for each `bn+n+n;`.
    let input = "c;bn+n+n;".repeat(12);
    let modes = parser.modes();
    let tables = parser.glr_tables(&modes).expect("a GLR parser");
    let mut forest = grammr::glr::parse(&tables, &input).unwrap();
    assert_eq!(forest.solutions(), 1 << 12);
    assert_eq!(forest.ambiguities(), 12);
    let error = grammr::glr::parse(&tables, "c;bn+n+n;c;bn+n+nc;").unwrap_err();
    assert_eq!(error.at, 17);
}
