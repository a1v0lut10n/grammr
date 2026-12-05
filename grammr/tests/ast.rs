// SPDX-License-Identifier: Apache-2.0

//! The types inferred from a grammar. That the generated code builds
//! them is checked where generated parsers are compiled and run
//! (`tests/generate.rs`).

#![cfg(feature = "generator")]

use grammr::ast::{Ast, Kind, Ty};
use grammr::grammar::Grammar;

fn infer(text: &str) -> (Grammar, Ast) {
    let grammar = Grammar::parse(text).expect("the grammar reads");
    let ast = Ast::infer(&grammar);
    (grammar, ast)
}

/// The type a reference to the rule holds, as Rust text.
fn ty(grammar: &Grammar, ast: &Ast, rule: &str) -> String {
    let n = grammar.nonterminals.iter().position(|n| n.name == rule);
    let node = &ast.nodes[n.unwrap_or_else(|| panic!("no rule `{rule}`"))];
    ast.ty(&node.ty, false)
}

fn fields(grammar: &Grammar, ast: &Ast, rule: &str) -> Vec<String> {
    let n = grammar
        .nonterminals
        .iter()
        .position(|n| n.name == rule)
        .unwrap();
    let alternatives = ast.nodes[n].alternatives.iter();
    alternatives
        .map(|a| {
            let fields = a.fields.iter();
            let fields: Vec<String> = fields
                .map(|f| format!("{}: {}", f.name, ast.ty(&f.ty, f.boxed)))
                .collect();
            let name = match ast.nodes[n].kind {
                Kind::Enum => &a.variant,
                _ => &ast.nodes[n].name,
            };
            format!("{name} {{{}}}", fields.join(", "))
        })
        .collect()
}

const TERMINALS: &str = "terminals Name: /[a-z]+/; Num: /\\d+/; Comma: ','; Plus: '+'; \
                         Open: '('; Close: ')'; Kw: 'kw'; Semi: ';';";

#[test]
fn text_is_borrowed_and_fixed_text_is_nothing() {
    let (g, ast) = infer(&format!(
        "S: A B C;\nA: Name;\nB: Kw;\nC: Kw Semi;\n{TERMINALS}"
    ));
    assert_eq!(ty(&g, &ast, "A"), "&'i str");
    assert_eq!(ty(&g, &ast, "B"), "()");
    assert_eq!(ty(&g, &ast, "C"), "()");
    // A rule that holds one thing is that thing: S is A.
    assert_eq!(ty(&g, &ast, "S"), "&'i str");
    assert_eq!(ast.root, Ty::Text);
}

#[test]
fn repetitions_are_vectors_and_options_are_options() {
    let (g, ast) = infer(&format!(
        "S: Name+ Num* Name+[Comma] Num? Kw? Kw+ rest=T*;\nT: Name Num;\n{TERMINALS}"
    ));
    assert_eq!(
        fields(&g, &ast, "S"),
        [
            "S {names_1: Vec<&'i str>, nums: Vec<&'i str>, names_2: Vec<&'i str>, \
          num: Option<&'i str>, kw: bool, rest: Vec<T<'i>>}"
        ]
    );
    // `Kw+` holds nothing: how many there were is not kept.
    assert_eq!(ty(&g, &ast, "Kw1"), "()");
    assert_eq!(ty(&g, &ast, "T"), "T<'i>");
}

#[test]
fn several_productions_are_an_enum() {
    let (g, ast) = infer(&format!(
        "V: Kw | Name | Name Num {{Pair}} | Open V Close | key=Name Semi;\n{TERMINALS}"
    ));
    assert_eq!(
        fields(&g, &ast, "V"),
        [
            "Kw {}",
            "Name {name: &'i str}",
            "Pair {name: &'i str, num: &'i str}",
            "C4 {v: Box<V<'i>>}",
            "C5 {key: &'i str}",
        ]
    );
    let node = &ast.nodes[0];
    assert_eq!(node.kind, Kind::Enum);
    // One unnamed thing is a tuple variant; a named one keeps its name.
    let tuple: Vec<bool> = node.alternatives.iter().map(|a| a.tuple).collect();
    assert_eq!(tuple, [false, true, false, true, false]);
}

#[test]
fn a_rule_that_may_be_empty_is_an_option() {
    let (g, ast) = infer(&format!(
        "S: A B C;\nA: Name Num | EMPTY;\nB: Name | EMPTY;\nC: Kw | EMPTY;\n{TERMINALS}"
    ));
    assert_eq!(ty(&g, &ast, "A"), "Option<A<'i>>");
    assert_eq!(ty(&g, &ast, "B"), "Option<&'i str>");
    assert_eq!(ty(&g, &ast, "C"), "bool");
}

#[test]
fn a_box_goes_where_a_type_would_hold_itself_and_nowhere_else() {
    let (g, ast) = infer(&format!(
        "E: E Plus T | T;\nT: Open E Close | Name | Call;\nCall: Name Open E*[Comma] Close;\n{TERMINALS}"
    ));
    // E holds itself; T holds E, which is inside E by then; a call's
    // arguments are in a Vec, which is a pointer already.
    assert_eq!(
        fields(&g, &ast, "E"),
        ["C1 {e: Box<E<'i>>, t: T<'i>}", "T {t: T<'i>}"]
    );
    assert_eq!(
        fields(&g, &ast, "T"),
        [
            "C1 {e: Box<E<'i>>}",
            "Name {name: &'i str}",
            "Call {call: Call<'i>}"
        ]
    );
    assert_eq!(
        fields(&g, &ast, "Call"),
        ["Call {name: &'i str, es: Vec<E<'i>>}"]
    );
}

#[test]
fn a_type_borrows_only_if_it_holds_text() {
    let (g, ast) = infer(&format!(
        "S: Flags Name;\nFlags: Kw? Semi? Comma;\n{TERMINALS}"
    ));
    assert_eq!(fields(&g, &ast, "Flags"), ["Flags {kw: bool, semi: bool}"]);
    assert_eq!(ty(&g, &ast, "Flags"), "Flags");
    assert_eq!(ty(&g, &ast, "S"), "S<'i>");
}

#[test]
fn names_stay_clear_of_keywords_and_of_each_other() {
    let (g, ast) = infer(
        "Option: Type Type Match Span;\nType: Name Name;\n\
         terminals Name: /[a-z]+/; Match: /m+/; Span: /s+/;",
    );
    assert_eq!(ty(&g, &ast, "Option"), "Option_<'i>");
    assert_eq!(
        fields(&g, &ast, "Option"),
        ["Option_ {type_1: Type<'i>, type_2: Type<'i>, match_: &'i str, span_: &'i str}"]
    );
}

#[test]
fn layout_gets_no_type() {
    let (g, ast) = infer(&format!(
        "S: Name;\nLayout: Ws+ | EMPTY;\n{TERMINALS} Ws: /\\s+/;"
    ));
    let layout = g.layout.expect("a layout rule");
    assert!(!ast.nodes[layout].reachable);
    assert!(!ast.emit(&g, false).contains("Layout"));
}
