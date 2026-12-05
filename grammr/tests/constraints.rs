// SPDX-License-Identifier: Apache-2.0

//! The `constraints` section: conflicts decided by what claimr says
//! the section entails, and what it refuses.

#![cfg(feature = "constraints")]

use grammr::grammar::Grammar;
use grammr::table::{Options, Table, TableError};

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
    // A predicate nothing defines, a query, both sides at once.
    assert_eq!(
        refused(&grammar("assoc(P, left) :- binary(P).")),
        "7:1: in the constraints: `binary/1` is called and not defined, in \
         `assoc(P, left) :- binary(P).`"
    );
    assert_eq!(
        refused(&grammar("?- production(P, Expr).")),
        "7:1: in the constraints: a query has no meaning in a grammar's constraints"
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
