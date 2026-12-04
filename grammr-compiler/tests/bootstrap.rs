// SPDX-License-Identifier: Apache-2.0

//! The generator reads grammars with a parser it generated itself,
//! which is checked in (`src/lang/parser.rs`). These tests hold the two
//! together.

use grammr_compiler::generate::generate;
use grammr_compiler::grammar::Grammar;

const GRAMMAR: &str = include_str!("../src/lang/grammr.rustemo");
const PARSER: &str = include_str!("../src/lang/parser.rs");

/// The parser checked in is what the generator, built on it, makes of
/// the grammar of the language: a fixed point. If this fails after a
/// change to the grammar or the generator, run
/// `cargo run -p grammr-compiler --example bootstrap`.
#[test]
fn the_checked_in_parser_is_what_the_generator_makes() {
    let made = generate(GRAMMAR).expect("the grammar of the language generates");
    // (After the licence line the file has as one of this repository.)
    let checked_in = PARSER.strip_prefix("// SPDX-License-Identifier: Apache-2.0\n");
    assert!(
        Some(made.as_str()) == checked_in,
        "src/lang/parser.rs is not what the generator makes of src/lang/grammr.rustemo: \
         run `cargo run -p grammr-compiler --example bootstrap`"
    );
}

/// The language's grammar is written in the language, comments that
/// nest included.
#[test]
fn the_grammar_of_the_language_reads_itself() {
    let grammar = Grammar::parse(GRAMMAR).unwrap();
    assert_eq!(grammar.nonterminals[0].name, "File");
    assert_eq!(grammar.terminals.len(), 43);
    let layout = grammar.layout().unwrap();
    let nested = layout.nested.expect("comments nest");
    let name = |t: usize| grammar.terminals[t].name.as_str();
    assert_eq!(
        (name(nested.open), name(nested.close)),
        ("OComment", "CComment")
    );
    let inside: Vec<&str> = nested.inside.iter().map(|&t| name(t)).collect();
    assert_eq!(inside, ["NotComment", "WS", "CommentLine"]);
    assert_eq!(layout.patterns, [r"\s+", "//.*"]);
}

#[test]
fn comments_nest_in_a_grammar() {
    let text = "/* a /* nested */ comment, // with */ this in it\n */\n\
                S: 'x' /* here /* too */ */ S | 'x'; // and to the end of the line\n\
                terminals X: 'x';";
    let grammar = Grammar::parse(text).unwrap();
    assert_eq!(grammar.productions.len(), 2);
    // One that is not closed is an error where the text runs out.
    let error = Grammar::parse("S: 'x'; /* open /* closed */\nterminals X: 'x';").unwrap_err();
    assert_eq!(error.line_column, Some((2, 18)));
    assert!(error.message.starts_with("syntax error: "), "{error}");
}

#[test]
fn a_syntax_error_says_what_was_found_and_what_could_be() {
    let error = Grammar::parse("S: 'x' ;;\nterminals X: 'x';").unwrap_err();
    assert_eq!(error.line_column, Some((1, 9)));
    assert_eq!(
        error.message,
        "syntax error: `;`, expected Terminals, Name, Annotation or end of input"
    );
    let error = Grammar::parse("S: 'x' | ;").unwrap_err();
    assert_eq!(error.line_column, Some((1, 10)));
    let error = Grammar::parse("S: 'x'").unwrap_err();
    assert!(
        error
            .message
            .starts_with("syntax error: the end of the grammar, expected "),
        "{error}"
    );
    let error = Grammar::parse("S: § ;").unwrap_err();
    assert!(
        error.message.starts_with("syntax error: `§`, expected "),
        "{error}"
    );
}

/// Layout that nests, in a grammar of its own: the lexer counts.
#[test]
fn a_generated_parser_skips_layout_that_nests() {
    use grammr_compiler::generate::Parser;
    use grammr_compiler::table::Options;
    let text = "S: Word+;\n\
                Layout: LayoutItem*;\nLayoutItem: WS | Comment;\n\
                Comment: '(*' Inside* '*)' | Line;\nInside: Comment | Other | WS;\n\
                terminals Word: /[a-z]+/; Open: '(*'; Close: '*)'; WS: /\\s+/;\n\
                Line: /#.*/; Other: /([^\\s(*#]|\\([^*]|\\*[^)])+/;";
    let grammar = Grammar::parse(text).unwrap();
    let parser = Parser::new(&grammar, &Options::default()).unwrap();
    let modes = parser.modes();
    let tables = parser.tables(&modes);
    let words = |input: &str| {
        grammr::parser::parse_tree(&tables, input).map(|tree| {
            let tokens = (0..tree.nodes.len() as u32).filter(|&n| tree.node(n).is_token);
            tokens
                .map(|n| tree.text(n, input).to_string())
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(words("a (* b (* c *) d *) e").unwrap(), ["a", "e"]);
    assert_eq!(words("(**)a(*(*(**)*)*)b # c").unwrap(), ["a", "b"]);
    // A line comment inside hides what would close.
    assert_eq!(words("a (* # *)\n *) b").unwrap(), ["a", "b"]);
    // Not closed: an error where the text runs out; closed once too
    // often: an error there.
    assert_eq!(words("a (* b (* c *) d").unwrap_err().at, 16);
    assert_eq!(words("a (* b *) *) c").unwrap_err().at, 10);

    // A recursive layout rule of any other shape is refused.
    let other = text.replace("'(*' Inside* '*)' | Line", "'(*' Inside* '*)' Line | Line");
    let error = Parser::new(&Grammar::parse(&other).unwrap(), &Options::default()).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("layout must be regular, or nest as"),
        "{error}"
    );
}
