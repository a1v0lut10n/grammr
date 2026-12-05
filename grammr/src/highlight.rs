// SPDX-License-Identifier: Apache-2.0

//! The token vocabulary of grammr's grammar language, for editors.
//!
//! An error-tolerant lexer that works a line at a time and carries a
//! [`LineState`] from one line to the next. An editor's buffer is
//! mid-edit most of the time: a parse fails there, lexing never does.
//! Ranges are byte ranges within the line. The generator's parser
//! stays the source of truth for what a grammar *means*; this module
//! only names what each span *is*.
//!
//! ```
//! use grammr::highlight::{LineState, TokenKind, line_tokens};
//!
//! let line = "Expr: left=Expr '+' right=Expr {Add, 1, left} | Num;";
//! let (tokens, _) = line_tokens(line, LineState::default());
//! let kinds: Vec<(&str, TokenKind)> =
//!     tokens.iter().map(|t| (&line[t.range.clone()], t.kind)).collect();
//! assert_eq!(kinds[0], ("Expr", TokenKind::Definition));
//! assert_eq!(kinds[2], ("left", TokenKind::Field));
//! assert_eq!(kinds[4], ("Expr", TokenKind::Name));
//! assert_eq!(kinds[5], ("'+'", TokenKind::String));
//! assert_eq!(kinds[10], ("Add", TokenKind::Kind));
//! assert_eq!(kinds[14], ("left", TokenKind::Modifier));
//! ```
//!
//! After `constraints` a grammar goes on in claimr's language to its
//! end. Its tokens are named in the same vocabulary, as far as a line
//! lexer that knows no grammar can: a capitalised name there is a
//! [`TokenKind::Name`], a symbol of the grammar or a variable.
//!
//! Nothing here is part of a generated parser: the module is not among
//! [`crate::runtime::SOURCES`].

use std::ops::Range;

/// What a line starts in: what the lines before it left open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LineState {
    /// How many `/*` comments are open; they nest.
    comments: u32,
    /// Inside the braces after a rule's name or an alternative.
    braces: bool,
    /// Inside a rule or a terminal: its name has been seen, its `;`
    /// has not.
    inside: bool,
    /// After `constraints`: claimr's language, to the end.
    constraints: bool,
}

/// What a span is, in the vocabulary of the grammar language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    /// `// …` to the end of the line, or `/* … */`, which nests. In
    /// the constraints, `% …` to the end of the line.
    Comment,
    /// `terminals`, `constraints`, `import`, `as`.
    Keyword,
    /// The name of the rule or terminal being defined: `Expr` in
    /// `Expr: …;`.
    Definition,
    /// A rule or terminal referred to. In the constraints, a
    /// capitalised name: a symbol of the grammar, or a variable.
    Name,
    /// In the constraints, a name that is not capitalised: a
    /// predicate, a function or a constant (`prio`, `left`).
    Atom,
    /// The name an item is assigned to: `left` in `left=Expr`.
    Field,
    /// `'…'` or `"…"`: a terminal by its text. In the constraints, a
    /// quoted name or a string.
    String,
    /// `/…/`: a terminal by its regular expression.
    Regex,
    /// `@name` before a rule.
    Annotation,
    /// In braces, a word of the language: `left`, `right`, `shift`,
    /// `reduce`, `dynamic`, `nops`, `nopse`, `prefer`, `finish`,
    /// `nofinish`.
    Modifier,
    /// In braces, any other name: the kind of a production (`Add`) or
    /// the key of the grammar author's own datum.
    Kind,
    /// A number: a priority, mostly.
    Number,
    /// `true` or `false`, in braces.
    Boolean,
    /// `|`, the repetitions `*` `+` `?` and their greedy forms `*!`
    /// `+!` `?!`, and the assignments `=` `?=`. In the constraints,
    /// `:-` `=>` `->` `\+` `;` `|`, the relations and the arithmetic.
    Operator,
    /// `:` `;` `,` `(` `)` `{` `}` `[` `]`. In the constraints, `.`
    /// `,` `(` `)` `{` `}`.
    Punctuation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub range: Range<usize>,
    pub kind: TokenKind,
}

const MODIFIERS: [&str; 10] = [
    "left", "right", "shift", "reduce", "dynamic", "nops", "nopse", "prefer", "finish", "nofinish",
];

/// The tokens of one line, and the state the next line starts in. What
/// is not of the language is passed over, never an error.
pub fn line_tokens(line: &str, mut state: LineState) -> (Vec<Token>, LineState) {
    let b = line.as_bytes();
    let mut out: Vec<Token> = Vec::new();
    let mut push = |range: Range<usize>, kind| out.push(Token { range, kind });
    let mut i = 0;
    while i < b.len() {
        if state.constraints {
            constraints(line, i, &mut push);
            break;
        }
        if state.comments > 0 {
            let end = comment(b, i, &mut state.comments);
            push(i..end, TokenKind::Comment);
            i = end;
            continue;
        }
        let c = b[i];
        let next = b.get(i + 1).copied();
        match c {
            _ if c.is_ascii_whitespace() => i += 1,
            b'/' if next == Some(b'/') => {
                push(i..b.len(), TokenKind::Comment);
                i = b.len();
            }
            b'/' if next == Some(b'*') => {
                state.comments = 1;
                let end = comment(b, i + 2, &mut state.comments);
                push(i..end, TokenKind::Comment);
                i = end;
            }
            // A regular expression: to the next `/` no backslash
            // precedes, or as far as the line goes.
            b'/' => {
                let end = quoted(b, i, b'/');
                push(i..end, TokenKind::Regex);
                state.inside = true;
                i = end;
            }
            b'\'' | b'"' => {
                let end = quoted(b, i, c);
                push(i..end, TokenKind::String);
                state.inside = true;
                i = end;
            }
            b'@' => {
                let end = i + 1 + word(&b[i + 1..], false);
                push(i..end, TokenKind::Annotation);
                i = end;
            }
            _ if c.is_ascii_digit() => {
                let mut end = i + b[i..].iter().take_while(|d| d.is_ascii_digit()).count();
                // A fraction, in a datum of the author's.
                if b.get(end) == Some(&b'.') {
                    end += 1 + b[end + 1..]
                        .iter()
                        .take_while(|d| d.is_ascii_digit())
                        .count();
                }
                push(i..end, TokenKind::Number);
                i = end;
            }
            _ if c.is_ascii_alphabetic() || c == b'_' => {
                let end = i + word(&b[i..], true);
                let text = &line[i..end];
                let after = b[end..].iter().position(|w| !w.is_ascii_whitespace());
                let after = after.map(|at| &b[end + at..]).unwrap_or_default();
                let kind = if state.braces {
                    match text {
                        "true" | "false" => TokenKind::Boolean,
                        _ if MODIFIERS.contains(&text) => TokenKind::Modifier,
                        _ => TokenKind::Kind,
                    }
                } else if !state.inside {
                    match text {
                        // The section's heading, not a rule of that name.
                        "terminals" if after.first() != Some(&b':') => TokenKind::Keyword,
                        // Always the section: nothing is defined by
                        // this name.
                        "constraints" => TokenKind::Keyword,
                        "import" => TokenKind::Keyword,
                        _ => TokenKind::Definition,
                    }
                } else if text == "as" && after.first().is_some_and(|a| a.is_ascii_alphabetic()) {
                    TokenKind::Keyword
                } else if after.first() == Some(&b'=') || after.starts_with(b"?=") {
                    TokenKind::Field
                } else {
                    TokenKind::Name
                };
                // `terminals` opens a section and is no statement; so
                // does `constraints`, and the grammar's language ends.
                let section =
                    kind == TokenKind::Keyword && matches!(text, "terminals" | "constraints");
                state.inside = !section;
                state.constraints = section && text == "constraints";
                push(i..end, kind);
                i = end;
            }
            b'{' | b'}' => {
                state.braces = c == b'{';
                state.inside = true;
                push(i..i + 1, TokenKind::Punctuation);
                i += 1;
            }
            b';' => {
                (state.inside, state.braces) = (false, false);
                push(i..i + 1, TokenKind::Punctuation);
                i += 1;
            }
            b':' | b',' | b'(' | b')' | b'[' | b']' => {
                state.inside = true;
                push(i..i + 1, TokenKind::Punctuation);
                i += 1;
            }
            b'?' if next == Some(b'=') => {
                push(i..i + 2, TokenKind::Operator);
                i += 2;
            }
            b'*' | b'+' | b'?' if next == Some(b'!') => {
                push(i..i + 2, TokenKind::Operator);
                i += 2;
            }
            b'|' | b'*' | b'+' | b'?' | b'=' => {
                state.inside = true;
                push(i..i + 1, TokenKind::Operator);
                i += 1;
            }
            // Not of the language: one character on, whole.
            _ => i += line[i..].chars().next().map_or(1, char::len_utf8),
        }
    }
    (out, state)
}

/// The tokens of a line of the constraints from `i` on: claimr's
/// language, in which nothing goes on over a line.
fn constraints(line: &str, mut i: usize, push: &mut impl FnMut(Range<usize>, TokenKind)) {
    let b = line.as_bytes();
    let digits = |from: usize| b[from..].iter().take_while(|d| d.is_ascii_digit()).count();
    while i < b.len() {
        let c = b[i];
        let two = b.get(i..i + 2).unwrap_or_default();
        let (length, kind) = match c {
            _ if c.is_ascii_whitespace() => {
                i += 1;
                continue;
            }
            b'%' => (b.len() - i, TokenKind::Comment),
            b'\'' | b'"' => (quoted(b, i, c) - i, TokenKind::String),
            _ if c.is_ascii_digit() => {
                let whole = digits(i);
                // A fraction has digits: `1.` ends a clause.
                let fraction = match b.get(i + whole) {
                    Some(b'.') => digits(i + whole + 1),
                    _ => 0,
                };
                let fraction = if fraction > 0 { 1 + fraction } else { 0 };
                (whole + fraction, TokenKind::Number)
            }
            _ if c.is_ascii_alphabetic() || c == b'_' => {
                let kind = if c.is_ascii_lowercase() {
                    TokenKind::Atom
                } else {
                    TokenKind::Name
                };
                (word(&b[i..], false), kind)
            }
            _ if [&b":-"[..], b"?-", b"=>", b"!=", b"<=", b">=", b"->", b"\\+"].contains(&two) => {
                (2, TokenKind::Operator)
            }
            b'=' | b'<' | b'>' | b'+' | b'-' | b'*' | b'/' | b'|' | b';' => {
                (1, TokenKind::Operator)
            }
            b'.' | b',' | b'(' | b')' | b'{' | b'}' => (1, TokenKind::Punctuation),
            // Not of the language: one character on, whole.
            _ => {
                i += line[i..].chars().next().map_or(1, char::len_utf8);
                continue;
            }
        };
        push(i..i + length, kind);
        i += length;
    }
}

/// How long the name at the start of `b` is. A name of a grammar may
/// hold dots (`a.b`); an annotation's may not.
fn word(b: &[u8], dots: bool) -> usize {
    let part = |c: &&u8| c.is_ascii_alphanumeric() || **c == b'_' || (dots && **c == b'.');
    b.iter().take_while(part).count()
}

/// Where the text quoted by `quote` from `start` ends: after the next
/// `quote` no backslash precedes, or at the end of the line.
fn quoted(b: &[u8], start: usize, quote: u8) -> usize {
    let mut i = start + 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            c if c == quote => return i + 1,
            _ => i += 1,
        }
    }
    b.len()
}

/// Where the comment that `depth` says is open at `i` ends on this
/// line: after the `*/` that closes the outermost, or at the end of
/// the line, with `depth` then saying how many are still open.
///
/// As the language has it, a `//` inside, where a word starts, hides
/// the rest of the line: a `*/` after it closes nothing.
fn comment(b: &[u8], mut i: usize, depth: &mut u32) -> usize {
    let mut start_of_word = true;
    while i < b.len() {
        let pair = (b[i], b.get(i + 1).copied());
        match pair {
            (b'/', Some(b'*')) => {
                *depth += 1;
                i += 2;
                start_of_word = true;
            }
            (b'*', Some(b'/')) => {
                *depth -= 1;
                i += 2;
                if *depth == 0 {
                    return i;
                }
                start_of_word = true;
            }
            (b'/', Some(b'/')) if start_of_word => return b.len(),
            (c, _) if c.is_ascii_whitespace() => {
                i += 1;
                start_of_word = true;
            }
            // Inside a word, `*` and `/` take the character after them
            // along: `a//b` holds no line comment.
            (b'*' | b'/', Some(_)) => {
                i += 2;
                start_of_word = false;
            }
            _ => {
                i += 1;
                start_of_word = false;
            }
        }
    }
    b.len()
}

#[cfg(test)]
mod tests {
    use super::TokenKind::*;
    use super::*;

    /// The tokens of a text, line by line, as text and kind.
    fn lex(text: &str) -> Vec<(&str, TokenKind)> {
        let mut state = LineState::default();
        let mut all = Vec::new();
        for line in text.split('\n') {
            let (tokens, next) = line_tokens(line, state);
            state = next;
            all.extend(tokens.into_iter().map(|t| (&line[t.range], t.kind)));
        }
        all
    }

    #[test]
    fn a_rule_and_its_parts() {
        assert_eq!(
            lex("@ast Expr {left}: l=Expr '+' r?=Term* {Add, 1, left} | (A | B)+[Comma] | EMPTY;"),
            [
                ("@ast", Annotation),
                ("Expr", Definition),
                ("{", Punctuation),
                ("left", Modifier),
                ("}", Punctuation),
                (":", Punctuation),
                ("l", Field),
                ("=", Operator),
                ("Expr", Name),
                ("'+'", String),
                ("r", Field),
                ("?=", Operator),
                ("Term", Name),
                ("*", Operator),
                ("{", Punctuation),
                ("Add", Kind),
                (",", Punctuation),
                ("1", Number),
                (",", Punctuation),
                ("left", Modifier),
                ("}", Punctuation),
                ("|", Operator),
                ("(", Punctuation),
                ("A", Name),
                ("|", Operator),
                ("B", Name),
                (")", Punctuation),
                ("+", Operator),
                ("[", Punctuation),
                ("Comma", Name),
                ("]", Punctuation),
                ("|", Operator),
                ("EMPTY", Name),
                (";", Punctuation),
            ]
        );
    }

    #[test]
    fn terminals_and_what_recognises_them() {
        assert_eq!(
            lex(
                "terminals\nNum: /\\d+(\\.\\d+)?/ {prefer, 12};\nSlash: '/'; Q: \"a\\\"b\";\nRe: /a\\/b/;\nOpen: ;"
            ),
            [
                ("terminals", Keyword),
                ("Num", Definition),
                (":", Punctuation),
                ("/\\d+(\\.\\d+)?/", Regex),
                ("{", Punctuation),
                ("prefer", Modifier),
                (",", Punctuation),
                ("12", Number),
                ("}", Punctuation),
                (";", Punctuation),
                ("Slash", Definition),
                (":", Punctuation),
                ("'/'", String),
                (";", Punctuation),
                ("Q", Definition),
                (":", Punctuation),
                ("\"a\\\"b\"", String),
                (";", Punctuation),
                ("Re", Definition),
                (":", Punctuation),
                ("/a\\/b/", Regex),
                (";", Punctuation),
                ("Open", Definition),
                (":", Punctuation),
                (";", Punctuation),
            ]
        );
        // A terminal may be named for the keyword, and what is in
        // braces is the author's to name.
        assert_eq!(
            lex("terminals: 'terminals' {k: true, w: 1.5, s: 'x'};")[..3],
            [
                ("terminals", Definition),
                (":", Punctuation),
                ("'terminals'", String)
            ]
        );
        assert_eq!(
            lex("T: {k: true, w: 1.5, left};")[3..10],
            [
                ("k", Kind),
                (":", Punctuation),
                ("true", Boolean),
                (",", Punctuation),
                ("w", Kind),
                (":", Punctuation),
                ("1.5", Number),
            ]
        );
        assert_eq!(
            lex("import 'a/b.grammr' as base;\nS: base.T;"),
            [
                ("import", Keyword),
                ("'a/b.grammr'", String),
                ("as", Keyword),
                ("base", Name),
                (";", Punctuation),
                ("S", Definition),
                (":", Punctuation),
                ("base.T", Name),
                (";", Punctuation),
            ]
        );
    }

    #[test]
    fn a_rule_goes_on_over_lines() {
        // The name of a rule is the first of the statement, wherever
        // the lines break; greedy repetitions are one operator.
        assert_eq!(
            lex("S:\n    A*!\n  | as?! B+!\n  ;\nA\n  : 'a';"),
            [
                ("S", Definition),
                (":", Punctuation),
                ("A", Name),
                ("*!", Operator),
                ("|", Operator),
                ("as", Name),
                ("?!", Operator),
                ("B", Name),
                ("+!", Operator),
                (";", Punctuation),
                ("A", Definition),
                (":", Punctuation),
                ("'a'", String),
                (";", Punctuation),
            ]
        );
    }

    #[test]
    fn comments_nest_and_go_on_over_lines() {
        assert_eq!(
            lex("S: A // to the end ; B\n/* one /* two */ still\n one */ | B /* x */ ;"),
            [
                ("S", Definition),
                (":", Punctuation),
                ("A", Name),
                ("// to the end ; B", Comment),
                ("/* one /* two */ still", Comment),
                (" one */", Comment),
                ("|", Operator),
                ("B", Name),
                ("/* x */", Comment),
                (";", Punctuation),
            ]
        );
        // A line comment inside hides what would close; inside a word
        // it is none.
        assert_eq!(
            lex("/* a // */\n b//c */ S: A;")[..3],
            [
                ("/* a // */", Comment),
                (" b//c */", Comment),
                ("S", Definition)
            ]
        );
        let (_, open) = line_tokens("/* /* */", LineState::default());
        assert_ne!(open, LineState::default());
        assert_eq!(line_tokens(" */", open).1, LineState::default());
    }

    #[test]
    fn the_constraints_are_claimr_to_the_end() {
        use TokenKind::*;
        let text = "E: E '+' E {Add} | N;\nconstraints % from here\n\
                    { prio(Add) >= 1.5 }.\nassoc(P, left) :- production(P, 'E#2'), \\+ odd(P).";
        let tokens = lex(text);
        let from = tokens.iter().position(|t| t.0 == "constraints").unwrap();
        assert_eq!(
            tokens[from..],
            [
                ("constraints", Keyword),
                ("% from here", Comment),
                ("{", Punctuation),
                ("prio", Atom),
                ("(", Punctuation),
                ("Add", Name),
                (")", Punctuation),
                (">=", Operator),
                ("1.5", Number),
                ("}", Punctuation),
                (".", Punctuation),
                ("assoc", Atom),
                ("(", Punctuation),
                ("P", Name),
                (",", Punctuation),
                ("left", Atom),
                (")", Punctuation),
                (":-", Operator),
                ("production", Atom),
                ("(", Punctuation),
                ("P", Name),
                (",", Punctuation),
                ("'E#2'", String),
                (")", Punctuation),
                (",", Punctuation),
                ("\\+", Operator),
                ("odd", Atom),
                ("(", Punctuation),
                ("P", Name),
                (")", Punctuation),
                (".", Punctuation),
            ]
        );
        // A number at the end of a clause keeps its dot out.
        assert_eq!(
            lex("constraints\nf(1).")[3..],
            [("1", Number), (")", Punctuation), (".", Punctuation)]
        );
    }

    #[test]
    fn what_is_not_of_the_language_is_passed_over() {
        // Mid-edit: nothing closed, characters of no token, text that
        // is not ASCII.
        assert_eq!(
            lex("Größe: 'ö /x § {"),
            [
                ("Gr", Definition),
                ("e", Name),
                (":", Punctuation),
                ("'ö /x § {", String)
            ]
        );
        assert_eq!(lex("S: /ab")[2], ("/ab", Regex));
        assert_eq!(
            lex("S: 'a\\"),
            [("S", Definition), (":", Punctuation), ("'a\\", String)]
        );
        for text in ["", "§", "\\", "*/", "@", "{", "}}", "?", "=", "/", "'"] {
            let _ = lex(text);
        }
    }
}
