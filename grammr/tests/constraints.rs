// SPDX-License-Identifier: Apache-2.0

//! The `constraints` section: conflicts decided by what claimr says
//! the section entails, and what it refuses.

#![cfg(feature = "constraints")]

use grammr::grammar::Grammar;
use grammr::table::{Action, Options, Table, TableError};

const TERMINALS: &str = "terminals
Plus: '+'; Minus: '-'; Star: '*'; Less: '<'; Number: /\\d+/;
";

/// A grammar of expressions with these alternatives and this section.
fn expressions(alternatives: &str, constraints: Option<&str>) -> String {
    let section = constraints.map(|text| format!("constraints\n{text}\n"));
    format!(
        "Expr: {alternatives}\n    | Number;\n{TERMINALS}{}",
        section.unwrap_or_default()
    )
}

fn table(text: &str) -> (Grammar, Table) {
    let grammar = Grammar::parse(text).unwrap_or_else(|e| panic!("{e}"));
    let table = Table::build(&grammar, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    (grammar, table)
}

/// The error the section is refused with, as it is shown.
fn refused(text: &str) -> String {
    let grammar = Grammar::parse(text).unwrap_or_else(|e| panic!("{e}"));
    match Table::build(&grammar, &Options::default()) {
        Err(error @ TableError::Constraints(_)) => error.to_string(),
        other => panic!("not refused: {other:?}"),
    }
}

fn conflicts(text: &str) -> Vec<String> {
    let (grammar, table) = table(text);
    let conflicts = table.conflicts();
    conflicts
        .iter()
        .map(|c| table.describe(&grammar, c))
        .collect()
}

const OPERATORS: &str = "Expr '+' Expr {Add}
    | Expr '-' Expr {Sub}
    | Expr '*' Expr {Mul}
    | '-' Expr {Neg}";

#[test]
fn relations_decide_as_the_numbers_they_stand_for() {
    let numbered = "Expr '+' Expr {Add, 1, left}
    | Expr '-' Expr {Sub, 1, left}
    | Expr '*' Expr {Mul, 2, left}
    | '-' Expr {Neg, 3}";
    let (_, by_numbers) = table(&expressions(numbered, None));
    assert!(by_numbers.conflicts().is_empty());
    // The same order, said as relations: one of them follows from two
    // others (`Neg` above `Add`), one is an equality.
    let section = "{ prio(Mul) > prio(Add), prio(Neg) > prio(Mul) }.
{ prio(Add) = prio(Sub) }.
assoc(P, left) :- production(P, Expr), { P != Neg }.";
    let (_, by_relations) = table(&expressions(OPERATORS, Some(section)));
    assert_eq!(by_relations.states, by_numbers.states);
    // And as facts, one production at a time.
    let section = "{ prio(Neg) > prio(Mul), prio(Mul) > prio(Add), prio(Sub) = prio(Add) }.
assoc(Add, left). assoc(Sub, left). assoc(Mul, left).";
    let (_, by_facts) = table(&expressions(OPERATORS, Some(section)));
    assert_eq!(by_facts.states, by_numbers.states);
}

#[test]
fn what_the_constraints_do_not_order_stays_a_conflict() {
    let alternatives = "Expr '+' Expr {Add}
    | Expr '<' Expr {Lt}";
    let section = "assoc(Add, left). assoc(Lt, left).";
    let conflicts = conflicts(&expressions(alternatives, Some(section)));
    assert_eq!(conflicts.len(), 2, "{conflicts:#?}");
    assert!(
        conflicts[0].ends_with("; the constraints do not order `prio(Add)` and `prio(Lt)`"),
        "{}",
        conflicts[0]
    );
    assert!(
        conflicts[1].ends_with("; the constraints do not order `prio(Lt)` and `prio(Add)`"),
        "{}",
        conflicts[1]
    );
    // One relation, and there is none.
    let section = format!("{section}\n{{ prio(Add) > prio(Lt) }}.");
    assert!(self::conflicts(&expressions(alternatives, Some(&section))).is_empty());
}

#[test]
fn a_priority_not_stated_is_none_under_the_section() {
    // Without the section `Mul` has the default priority, 10, which is
    // above `Add`'s 5: decided, by a number nobody wrote.
    let alternatives = "Expr '+' Expr {Add, 5, left}
    | Expr '*' Expr {Mul, left}";
    assert!(conflicts(&expressions(alternatives, None)).is_empty());
    let undecided = conflicts(&expressions(alternatives, Some("")));
    assert_eq!(undecided.len(), 2, "{undecided:#?}");
    assert!(undecided[0].contains("do not order `prio(Add)` and `prio(Mul)`"));
    // The numbers in the braces are constraints like any other: a
    // relation to a production that states one is a relation to it.
    let section = "{ prio(Mul) >= 6 }.";
    assert!(conflicts(&expressions(alternatives, Some(section))).is_empty());
}

#[test]
fn the_braces_go_on_meaning_what_they_meant() {
    let alternatives = "Expr '+' Expr {Add, 1, left}
    | Expr '*' Expr {Mul, 2, right}";
    let (_, without) = table(&expressions(alternatives, None));
    let (_, with) = table(&expressions(alternatives, Some("% nothing more\n")));
    assert_eq!(with.states, without.states);
    // On a rule they are every production's.
    let rule = format!("Expr {{left, 4}}: Expr '+' Expr | Number;\n{TERMINALS}");
    let (_, without) = table(&rule);
    let (_, with) = table(&format!("{rule}constraints\n"));
    assert!(without.conflicts().is_empty());
    assert_eq!(with.states, without.states);
}

#[test]
fn productions_are_called_by_kind_rule_or_place() {
    let text = format!(
        "Expr: Expr '+' Expr | Negation | Number;\nNegation: '-' Expr;\n{TERMINALS}constraints
{{ prio(Negation) > prio('Expr#1') }}.
assoc('Expr#1', left)."
    );
    let (grammar, table) = table(&text);
    assert_eq!(
        grammar.production_names(),
        ["Expr#1", "Expr#2", "Expr#3", "Negation"]
    );
    assert!(table.conflicts().is_empty());
    // The other way round it parses otherwise: a conflict is decided
    // differently.
    let (_, other) = self::table(&text.replace('>', "<"));
    assert!(other.conflicts().is_empty());
    assert_ne!(other.states, table.states);
}

#[test]
fn a_kind_two_productions_have_names_neither() {
    let text = format!(
        "Expr: Expr '+' Term {{Binary}} | Term;\nTerm: Term '*' Number {{Binary}} | Number;\n\
         {TERMINALS}constraints\n{{ prio(Binary) > 1 }}."
    );
    let grammar = Grammar::parse(&text).unwrap();
    assert_eq!(grammar.ambiguous_production_names(), ["Binary"]);
    assert_eq!(
        grammar.production_names(),
        ["Expr#1", "Expr#2", "Term#1", "Term#2"]
    );
    assert_eq!(
        refused(&text),
        "6:1: in the constraints: `Binary` is the kind of more than one production: call the \
         one meant by its rule and place, as in `'Expr#2'`"
    );
}

#[test]
fn a_name_that_is_no_symbol_is_not_a_variable_in_silence() {
    let alternatives = "Expr '+' Expr {Add}\n    | Expr '*' Expr {Mul}";
    let grammar = |section: &str| expressions(alternatives, Some(section));
    assert_eq!(
        refused(&grammar("{ prio(Mull) > prio(Add) }.")),
        "7:1: in the constraints: `Mull` is not a terminal, a rule or a production of the \
         grammar, and a constraint outside a rule has no variables"
    );
    assert_eq!(
        refused(&grammar("% first\nassoc(P, left) :- production(P, Exp).")),
        "8:1: in the constraints: `Exp` is not a terminal, a rule or a production of the \
         grammar; as a variable it occurs once in its clause (write `_` for a variable that \
         is not used again)"
    );
    // `_` is the variable that occurs once, and a rule's or a
    // terminal's name is a constant too.
    let section = "assoc(P, left) :- production(P, _), { P != Number, P != Plus }.";
    let (_, table) = table(&grammar(&format!(
        "{section}\n{{ prio(Mul) > prio(Add) }}."
    )));
    assert!(table.conflicts().is_empty());
}

#[test]
fn what_claimr_refuses_is_refused_where_it_is() {
    let alternatives = "Expr '+' Expr {Add}\n    | Expr '*' Expr {Mul}";
    let grammar = |section: &str| expressions(alternatives, Some(section));
    // Not claimr.
    let error = refused(&grammar("{ prio(Mul) > prio(Add) }.\nassoc(Add left)."));
    assert!(error.starts_with("8:11: in the constraints: "), "{error}");
    // Constraints nothing satisfies, with claimr's smallest set of them.
    let error = refused(&grammar(
        "{ prio(Mul) > prio(Add) }.\n{ prio(Add) > prio(Mul) }.",
    ));
    assert!(error.contains("unsatisfiable"), "{error}");
    assert!(
        error.contains("fact 7:1") && error.contains("fact 8:1"),
        "{error}"
    );
    // A number in the braces that the section contradicts.
    let numbered = "Expr '+' Expr {Add, 1}\n    | Expr '*' Expr {Mul, 2}";
    let error = refused(&expressions(numbered, Some("{ prio(Add) > prio(Mul) }.")));
    assert!(error.contains("{ prio('Add') = 1 }.  fact 1:1"), "{error}");
    // A predicate nothing defines, both sides at once.
    assert_eq!(
        refused(&grammar("assoc(P, left) :- binary(P).")),
        "7:1: in the constraints: `binary/1` is called and not defined, in \
         `assoc(P, left) :- binary(P).`"
    );
    assert_eq!(
        refused(&grammar("assoc(Add, left). assoc(Add, right).")),
        "in the constraints: `Add` associates both left and right"
    );
}

#[test]
fn a_recursion_without_end_is_an_error_not_a_wait() {
    let alternatives = "Expr '+' Expr {Add}";
    let section = "assoc(P, left) :- assoc(P, left).";
    let error = refused(&expressions(alternatives, Some(section)));
    assert!(error.contains("step limit"), "{error}");
}

#[test]
fn a_parser_is_generated_from_a_grammar_with_constraints() {
    let section = "{ prio(Mul) > prio(Add), prio(Neg) > prio(Mul), prio(Add) = prio(Sub) }.
assoc(P, left) :- production(P, Expr), { P != Neg }.";
    let text = expressions(OPERATORS, Some(section));
    let parser = grammr::generate::generate(&text).unwrap_or_else(|e| panic!("{e}"));
    assert!(parser.contains("pub fn parse"));
    // The fingerprint is of the whole text, the section included.
    let other =
        grammr::generate::generate(&text.replace("assoc(P", "% a remark\nassoc(P")).unwrap();
    let fingerprint = |parser: &str| {
        parser
            .lines()
            .rev()
            .find(|l| l.contains("0x"))
            .map(str::to_string)
    };
    assert_ne!(fingerprint(&parser), fingerprint(&other));
}

/// The terminals named, as the recognizer takes them.
fn tokens(grammar: &Grammar, names: &str) -> Vec<usize> {
    let index = |name: &str| grammar.terminals.iter().position(|t| t.name == name);
    names
        .split_whitespace()
        .map(|name| index(name).unwrap_or_else(|| panic!("no terminal {name}")))
        .collect()
}

#[test]
fn a_production_may_associate_neither_way() {
    let alternatives = "Expr '+' Expr {Add}\n    | Expr '<' Expr {Lt}";
    let section = "{ prio(Add) > prio(Lt) }.\nassoc(Add, left). assoc(Lt, none).";
    let (grammar, table) = table(&expressions(alternatives, Some(section)));
    assert!(table.conflicts().is_empty());
    let accepts = |names: &str| table.recognize(&grammar, &tokens(&grammar, names)).is_ok();
    assert!(accepts("Number Less Number"));
    assert!(accepts("Number Plus Number Less Number Plus Number"));
    // A comparison of a comparison is no sentence: the second `<` is
    // where it stops.
    assert!(!accepts("Number Less Number Less Number"));
    // With `left` it is one.
    let (grammar, table) = self::table(&expressions(
        alternatives,
        Some(&section.replace("none", "left")),
    ));
    let tokens = tokens(&grammar, "Number Less Number Less Number");
    assert!(table.recognize(&grammar, &tokens).is_ok());
    // Two ways at once are refused.
    let both = format!("{section} assoc(Lt, left).");
    assert_eq!(
        refused(&expressions(alternatives, Some(&both))),
        "in the constraints: `Lt` associates both left and none"
    );
}

#[test]
fn a_terminal_associates_by_the_clauses_too() {
    // Nothing about the productions: the terminals decide, as their
    // braces would.
    let alternatives = "Expr '+' Expr {Add}\n    | Expr '*' Expr {Mul}";
    let section = "{ prio(Add) = prio(Mul) }.\nassoc(T, left) :- terminal(T).";
    let (_, by_clause) = table(&expressions(alternatives, Some(section)));
    assert!(by_clause.conflicts().is_empty());
    let braces = TERMINALS
        .replace("Plus: '+';", "Plus: '+' {left};")
        .replace("Star: '*';", "Star: '*' {left};");
    let text = format!(
        "Expr: {alternatives}\n    | Number;\n{braces}constraints\n{{ prio(Add) = prio(Mul) }}."
    );
    let (_, by_braces) = table(&text);
    assert_eq!(by_clause.states, by_braces.states);
    // And the other way it is another table.
    let (_, right) = table(&expressions(
        alternatives,
        Some(&section.replace("left", "right")),
    ));
    assert_ne!(right.states, by_clause.states);
}

#[test]
fn relations_may_be_given_by_rule() {
    let text = |section: &str| {
        format!(
            "Expr: Sum | Product | Unary | Number;
Sum: Expr '+' Expr {{Add}} | Expr '-' Expr {{Sub}};
Product: Expr '*' Expr {{Mul}};
Unary: '-' Expr {{Neg}};
{TERMINALS}constraints
{section}
"
        )
    };
    // Every production of one rule above every one of another, and
    // those of one rule level with each other.
    let by_rule = "above(P, Q) :- production(P, Product), production(Q, Sum).
above(P, Q) :- production(P, Unary), production(Q, Product).
level(P, Q) :- production(P, R), production(Q, R).
assoc(P, left) :- production(P, Sum) ; production(P, Product).";
    let (_, ruled) = table(&text(by_rule));
    assert!(
        ruled.conflicts().is_empty(),
        "{:#?}",
        conflicts(&text(by_rule))
    );
    let spelt = "{ prio(Mul) > prio(Add), prio(Neg) > prio(Mul), prio(Add) = prio(Sub) }.
assoc(Add, left). assoc(Sub, left). assoc(Mul, left).";
    let (_, spelt) = table(&text(spelt));
    assert_eq!(ruled.states, spelt.states);
    // What a relation holds of has to be productions, and the
    // relations together have to be possible.
    let error = refused(&text("above(P, Q) :- production(P, Product), rule(Q)."));
    assert_eq!(
        error,
        "8:1: in the constraints: `above` holds of `'Expr'`, which is no production"
    );
    let error = refused(&text("above(Mul, Add).\nabove(Add, Mul)."));
    assert!(error.contains("unsatisfiable"), "{error}");
}

#[test]
fn a_query_is_a_check_the_grammar_has_to_pass() {
    let alternatives = "Expr '+' Expr {Add}\n    | Expr '*' Expr {Mul}";
    let grammar = |section: &str| expressions(alternatives, Some(section));
    let ordered = "{ prio(Mul) > prio(Add) }.\nassoc(Add, left). assoc(Mul, left).\n";
    // Checks that hold change nothing.
    let checks = "binary(P) :- rhs(P, <Expr, _, Expr>).
?- binary(Add), binary(Mul).
?- \\+ rhs(_, <>).
?- rule(Expr), terminal(Plus), production(Mul, Expr).
?- { prio(Mul) > prio(Add) }.";
    let (_, checked) = table(&grammar(&format!("{ordered}{checks}")));
    let (_, plain) = table(&grammar(ordered));
    assert_eq!(checked.states, plain.states);
    // One that does not is the grammar refused, where the check is,
    // with what claimr tried.
    let error = refused(&grammar(&format!(
        "{ordered}binary(P) :- rhs(P, <Expr, _, Expr>).\n?- binary('Expr#3')."
    )));
    assert!(
        error
            .starts_with("10:1: in the constraints: the check does not hold: ?- binary('Expr#3')."),
        "{error}"
    );
    assert!(error.lines().count() > 1, "{error}");
    // A check is held to the grammar's names like any clause.
    let error = refused(&grammar("?- production(P, Exp)."));
    assert!(
        error.contains("`Exp` is not a terminal, a rule or a production"),
        "{error}"
    );
}

#[test]
fn non_associativity_leaves_no_action() {
    let alternatives = "Expr '<' Expr {Lt}";
    let (grammar, table) = table(&expressions(alternatives, Some("assoc(Lt, none).")));
    let less = grammar
        .terminals
        .iter()
        .position(|t| t.name == "Less")
        .unwrap();
    // The state that has read `Expr < Expr`: nothing on `<`.
    let complete = table.states.iter().find(|state| {
        state
            .actions
            .iter()
            .flatten()
            .any(|a| matches!(a, Action::Reduce(0)))
    });
    assert!(complete.expect("a state that reduces Lt").actions[less].is_empty());
}

/// The README's worked example, held to what it says.
#[test]
fn the_operator_nobody_ordered() {
    let rules = |braces: [&str; 4]| {
        format!(
            "Expr: Expr '+' Expr {{{}}}\n | Expr '-' Expr {{{}}}\n | Expr '*' Expr {{{}}}\n \
             | Expr '<' Expr {{{}}}\n | Number;\n{TERMINALS}",
            braces[0], braces[1], braces[2], braces[3]
        )
    };
    // With numbers `Lt`, which states none, is above them all: after
    // `Expr < Expr` a `+` reduces the comparison first. No conflict
    // says so.
    let numbered = rules(["Add, 1, left", "Sub, 1, left", "Mul, 2, left", "Lt, left"]);
    let (grammar, by_numbers) = table(&numbered);
    assert!(by_numbers.conflicts().is_empty());
    let plus = grammar
        .terminals
        .iter()
        .position(|t| t.name == "Plus")
        .unwrap();
    let after_comparison = |table: &Table| {
        let state = table
            .states
            .iter()
            .find(|state| state.kernel.contains(&(3, 3)));
        state.expect("a state after `Expr < Expr`").actions[plus].clone()
    };
    assert_eq!(after_comparison(&by_numbers), [Action::Reduce(3)]);
    // The word `constraints`, and it is six conflicts, each with the
    // pair nobody ordered.
    let undecided = conflicts(&format!("{numbered}constraints\n"));
    assert_eq!(undecided.len(), 6, "{undecided:#?}");
    assert!(
        undecided
            .iter()
            .all(|c| c.contains("do not order") && c.contains("prio(Lt)"))
    );
    // Ordered, the comparison waits for the sum, and does not chain.
    let section = "{ prio(Lt) < prio(Add), prio(Add) = prio(Sub), prio(Sub) < prio(Mul) }.
assoc(Add, left). assoc(Sub, left). assoc(Mul, left).
assoc(Lt, none).
binary(P) :- rhs(P, <Expr, _, Expr>).
?- \\+ (binary(P), \\+ assoc(P, _)).\n";
    let ordered = format!(
        "{}constraints\n{section}",
        rules(["Add", "Sub", "Mul", "Lt"])
    );
    let (grammar, by_relations) = table(&ordered);
    assert!(by_relations.conflicts().is_empty());
    assert!(matches!(
        after_comparison(&by_relations)[..],
        [Action::Shift(_)]
    ));
    let accepts = |names: &str| {
        by_relations
            .recognize(&grammar, &tokens(&grammar, names))
            .is_ok()
    };
    assert!(accepts("Number Less Number Plus Number Star Number"));
    assert!(!accepts("Number Less Number Less Number"));
    // An operator added without its associativity fails the check,
    // by name.
    let grown = ordered
        .replace(" | Number;", " | Expr '==' Expr {Eq}\n | Number;")
        .replace("terminals\n", "terminals\nEquals: '==';\n");
    let error = refused(&grown);
    assert!(error.contains("the check does not hold"), "{error}");
    assert!(error.contains("binary('Eq')"), "{error}");
}

/// A partial order said on purpose: two productions that do not mix.
#[test]
fn productions_that_are_apart_do_not_mix() {
    let text = |section: &str| {
        format!(
            "Expr: Expr '+' Expr {{Add}} | Expr '&' Expr {{And}} | Expr '==' Expr {{Eq}}
    | '(' Expr ')' {{Paren}} | Number;
terminals
Plus: '+'; Amp: '&'; Equals: '=='; Open: '('; Close: ')'; Number: /\\d+/;
constraints
{{ prio(Add) > prio(And), prio(Add) > prio(Eq) }}.
assoc(Add, left). assoc(And, left). assoc(Eq, none).
{section}
"
        )
    };
    // Not ordered and nothing said: two conflicts, as before.
    assert_eq!(conflicts(&text("")).len(), 2);
    // Said to be apart, either way round, and by a rule as well.
    let apart = [
        "apart(And, Eq).",
        "apart(Eq, And).",
        "apart(P, Eq) :- rhs(P, <_, Amp, _>).",
    ];
    let tables: Vec<_> = apart.iter().map(|section| table(&text(section))).collect();
    for (_, table) in &tables {
        assert!(table.conflicts().is_empty());
        assert_eq!(table.states, tables[0].1.states);
    }
    let (grammar, table) = &tables[0];
    let accepts = |names: &str| table.recognize(grammar, &tokens(grammar, names)).is_ok();
    // Mixed, neither reading is taken; in parentheses, either is said.
    assert!(!accepts("Number Amp Number Equals Number"));
    assert!(!accepts("Number Equals Number Amp Number"));
    assert!(accepts("Open Number Amp Number Close Equals Number"));
    assert!(accepts("Number Amp Open Number Equals Number Close"));
    // What is above both still goes under either, and each still
    // follows itself as it associates.
    assert!(accepts("Number Plus Number Equals Number Plus Number"));
    assert!(accepts("Number Plus Number Amp Number Plus Number"));
    assert!(accepts("Number Amp Number Amp Number"));
    // It does not reach through what is between them.
    assert!(!accepts("Number Amp Number Plus Number Equals Number"));
    // Apart is not ordered, and not of one production.
    assert_eq!(
        refused(&text("apart(And, Eq).\n{ prio(And) > prio(Eq) }.")),
        "in the constraints: `And` and `Eq` are apart, and the constraints order them"
    );
    let error = refused(&text("apart(Eq, Eq)."));
    assert!(
        error.contains("`Eq` is apart from itself: say `assoc(Eq, none)`"),
        "{error}"
    );
    let error = refused(&text("apart(And, Expr)."));
    assert!(error.contains("which is no production"), "{error}");
}
