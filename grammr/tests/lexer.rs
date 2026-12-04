// SPDX-License-Identifier: Apache-2.0

//! The generated automaton against the rule it is meant to implement,
//! stated independently: one regex at a time with the regex crate, then
//! the selection rule of the design record applied to the matches.

#![cfg(feature = "generator")]

use grammr::lexer::{LexerError, ModeSpec, ModeTables, Recognizer, Terminal};
use grammr::runtime::lexer::{Lexed, Token};

/// colap 0.5.0's terminals, with its `WS` terminal as layout.
fn cola() -> ModeSpec {
    ModeSpec {
        terminals: vec![
            Terminal::literal("BooleanTrue", "true"),
            Terminal::literal("BooleanFalse", "false"),
            Terminal::literal("Colon", ":"),
            Terminal::literal("Comma", ","),
            Terminal::literal("LBracket", "["),
            Terminal::literal("RBracket", "]"),
            Terminal::regex("Identifier", r"[a-zA-Z_][a-zA-Z0-9_.-]*"),
            Terminal::regex(
                "Number",
                r"[+-]?[0-9][0-9_]*(\.[0-9][0-9_]*)?([eE][+-]?[0-9]+)?",
            ),
            Terminal::literal("PluralKeyword", "plural"),
            Terminal::regex(
                "Reference",
                r"@[a-zA-Z_][a-zA-Z0-9_.-]*(/[a-zA-Z_][a-zA-Z0-9_.-]*)*",
            ),
            Terminal::regex("QuotedStringDouble", r#""([^"\\]|\\.)*""#),
            Terminal::regex("QuotedStringSingle", r"'([^'\\]|\\.)*'"),
            // Lazy: must stop at the first closing delimiter.
            Terminal::regex("BlockString", r#""""(?s:.*?)""""#),
            Terminal::literal("Semicolon", ";"),
        ],
        layout: vec![r"(\s+|//[^\n]*)+".into()],
    }
}

/// rustemo's JSON example grammar, with whitespace as layout.
fn json() -> ModeSpec {
    ModeSpec {
        terminals: vec![
            Terminal::literal("False", "false"),
            Terminal::literal("True", "true"),
            Terminal::literal("Null", "null"),
            Terminal::literal("Comma", ","),
            Terminal::regex("JsonNumber", r"-?\d+(\.\d+)?(e|E[-+]?\d+)?"),
            Terminal::regex("JsonString", r#""((\\")|[^"])*""#),
            Terminal::literal("OBracket", "["),
            Terminal::literal("CBracket", "]"),
            Terminal::literal("OBrace", "{"),
            Terminal::literal("CBrace", "}"),
            Terminal::literal("Colon", ":"),
        ],
        layout: vec![r"\s+".into()],
    }
}

/// Made up to exercise what the real grammars do not: priorities, strings
/// that are prefixes of each other, and regexes that tie.
fn contrived() -> ModeSpec {
    ModeSpec {
        terminals: vec![
            Terminal::regex("Word", r"[a-z]+"),
            Terminal::regex("Alnum", r"[a-z0-9]+"),
            Terminal::literal("Lt", "<"),
            Terminal::literal("Le", "<="),
            Terminal::literal("Arrow", "<=>"),
            Terminal::literal("If", "if"),
            // Lower priority than `Word`: `else` must lex as a word.
            Terminal::literal("Else", "else").with_priority(5),
            // Higher priority than everything: wins even when shorter.
            Terminal::regex("Hot", r"x[0-9]").with_priority(20),
            Terminal::regex("Comment", r"#[^\n]*").with_priority(5),
        ],
        layout: vec![r"[ \n]+".into()],
    }
}

/// The selection rule over one-at-a-time regex matches: `(kind, length)`.
struct Reference {
    /// (regex, rank), terminals first and then layout, as the kinds are.
    patterns: Vec<(regex::Regex, u32)>,
}

impl Reference {
    fn new(spec: &ModeSpec) -> Reference {
        let anchored = |p: &str| regex::Regex::new(&format!("^(?:{p})")).unwrap();
        let mut patterns = Vec::new();
        for t in &spec.terminals {
            patterns.push(match &t.recognizer {
                Recognizer::Literal(text) => (anchored(&regex::escape(text)), t.priority * 2 + 2),
                Recognizer::Regex(pattern) => (anchored(pattern), t.priority * 2 + 1),
            });
        }
        for pattern in &spec.layout {
            patterns.push((anchored(pattern), 0));
        }
        Reference { patterns }
    }

    fn scan(&self, rest: &str) -> Option<(u16, usize)> {
        self.patterns
            .iter()
            .enumerate()
            .filter_map(|(kind, (regex, rank))| Some((*rank, regex.find(rest)?.end(), kind)))
            // Highest rank, then longest, then first.
            .max_by_key(|&(rank, len, kind)| (rank, len, std::cmp::Reverse(kind)))
            .map(|(_, len, kind)| (kind as u16, len))
    }
}

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// Compare at every character position of `texts`; returns how often each
/// kind won, so a test can check its inputs reached what it is about.
fn agree(spec: &ModeSpec, texts: impl Iterator<Item = String>) -> Vec<usize> {
    let tables = ModeTables::build(spec).expect("the mode builds");
    let (mode, reference) = (tables.mode(), Reference::new(spec));
    let mut wins = vec![0; spec.terminals.len() + spec.layout.len()];
    for text in texts {
        for (pos, _) in text.char_indices() {
            let expected = reference.scan(&text[pos..]);
            let found = mode
                .scan(text.as_bytes(), pos)
                .map(|(k, end)| (k, end - pos));
            assert_eq!(found, expected, "at {:?} of {text:?}", &text[pos..]);
            if let Some((kind, _)) = found {
                wins[kind as usize] += 1;
            }
        }
    }
    wins
}

/// Random strings made of `pieces`.
fn random(pieces: &[&str], count: usize, max_pieces: usize) -> impl Iterator<Item = String> {
    let pieces: Vec<String> = pieces.iter().map(|p| p.to_string()).collect();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    (0..count).map(move |_| {
        let n = 1 + rng.below(max_pieces);
        (0..n)
            .map(|_| pieces[rng.below(pieces.len())].as_str())
            .collect()
    })
}

fn kind(spec: &ModeSpec, name: &str) -> usize {
    spec.terminals.iter().position(|t| t.name == name).unwrap()
}

#[test]
fn cola_agrees_on_delimiter_heavy_text() {
    let spec = cola();
    let pieces = [
        "\"", "\"", "\"", "\"", "'", "'", "\\", "/", "a", " ", "\n", "é",
    ];
    let wins = agree(&spec, random(&pieces, 60_000, 20));
    // The point of the test: the lazy pattern was reached, often.
    assert!(wins[kind(&spec, "BlockString")] > 1_000, "{wins:?}");
    assert!(wins[kind(&spec, "QuotedStringDouble")] > 1_000, "{wins:?}");
}

#[test]
fn cola_agrees_on_tokens_run_together() {
    let spec = cola();
    let pieces = [
        "true", "false", "plural", ":", ",", "[", "]", ";", "a", "x1", "_", "ish", " ", "\n", "9",
        ".", "-", "+", "e", "@", "/", "//", "1_0", "\"s\"", "'t'",
    ];
    let wins = agree(&spec, random(&pieces, 60_000, 6));
    // Block strings are the other test's business; these pieces cannot
    // form one.
    let block = kind(&spec, "BlockString");
    let never: Vec<usize> = (0..wins.len()).filter(|&k| wins[k] == 0).collect();
    assert_eq!(never, [block], "{wins:?}");
}

#[test]
fn json_agrees() {
    let spec = json();
    let pieces = [
        "true", "false", "null", ",", ":", "[", "]", "{", "}", "\"", "\"", "\\", "\\\"", "a", "1",
        "-", ".", "e", "E", "+", "0", " ", "\n", "\t", "é",
    ];
    let wins = agree(&spec, random(&pieces, 60_000, 8));
    assert!(wins.iter().all(|&w| w > 0), "a kind never won: {wins:?}");
}

#[test]
fn priorities_and_prefixes_agree() {
    let spec = contrived();
    let pieces = [
        "<",
        "=",
        ">",
        "if",
        "else",
        "x",
        "x7",
        "a",
        "b2",
        "9",
        "#",
        " ",
        "\n",
        "iff",
        "elsewhere",
    ];
    let wins = agree(&spec, random(&pieces, 60_000, 6));
    // `Else` has a lower priority than `Word`, which matches whatever it
    // does, so it can never win; everything else must have.
    let never: Vec<&str> = (0..spec.terminals.len())
        .filter(|&k| wins[k] == 0)
        .map(|k| spec.terminals[k].name.as_str())
        .collect();
    assert_eq!(never, ["Else"]);
}

/// The rule, spelled out on cases small enough to read.
#[test]
fn the_selection_rule_by_example() {
    let spec = contrived();
    let tables = ModeTables::build(&spec).unwrap();
    let scan = |text: &str| -> (&str, String) {
        let (k, end) = tables.mode().scan(text.as_bytes(), 0).expect("a match");
        let name = spec
            .terminals
            .get(k as usize)
            .map_or("layout", |t| t.name.as_str());
        (name, text[..end].to_string())
    };
    let is = |name: &'static str, text: &str| (name, text.to_string());
    // The longer string wins over the shorter.
    assert_eq!(scan("<=>"), is("Arrow", "<=>"));
    assert_eq!(scan("<=!"), is("Le", "<="));
    assert_eq!(scan("<!"), is("Lt", "<"));
    // A string beats a longer regex match of the same priority.
    assert_eq!(scan("iffy"), is("If", "if"));
    // Among regexes the longest wins; on a tie, the first.
    assert_eq!(scan("ab1"), is("Alnum", "ab1"));
    assert_eq!(scan("ab"), is("Word", "ab"));
    // Priority comes before everything: shorter but higher wins, and a
    // string of lower priority loses to a regex.
    assert_eq!(scan("x7abc"), is("Hot", "x7"));
    assert_eq!(scan("else"), is("Word", "else"));
    // Layout is what matches where no terminal does.
    assert_eq!(scan("  \n x"), is("layout", "  \n "));
}

#[test]
fn next_skips_layout_and_reports_spans() {
    let spec = cola();
    let tables = ModeTables::build(&spec).unwrap();
    let mode = tables.mode();
    let text = "  a: \"\"\"x\"\"\" // note\n ; ?";
    let mut pos = 0;
    let mut tokens = Vec::new();
    let last = loop {
        match mode.next(text.as_bytes(), pos) {
            Lexed::Token(token) => {
                pos = token.end;
                tokens.push(token);
            }
            other => break other,
        }
    };
    let token = |name: &str, start: u32, end: u32| Token {
        kind: kind(&spec, name) as u16,
        start,
        end,
    };
    assert_eq!(
        tokens,
        [
            token("Identifier", 2, 3),
            token("Colon", 3, 4),
            token("BlockString", 5, 12),
            token("Semicolon", 22, 23),
        ]
    );
    // `?` is no terminal of cola.
    assert_eq!(last, Lexed::Error { at: 24 });
    assert_eq!(mode.next(b"  // only layout\n", 0), Lexed::End);
    assert_eq!(mode.next(b"", 0), Lexed::End);
}

#[test]
fn patterns_that_cannot_be_lexed_are_rejected() {
    let build = |pattern: &str| {
        ModeTables::build(&ModeSpec {
            terminals: vec![Terminal::regex("T", pattern)],
            layout: vec![],
        })
    };
    assert_eq!(
        build("a*"),
        Err(LexerError::MatchesEmpty {
            terminal: "T".into()
        })
    );
    // Lookahead is not regular; the regex syntax itself refuses it.
    assert!(matches!(build(r"a(?=b)"), Err(LexerError::Pattern { .. })));
}

/// `\b` is the ASCII word boundary: `é` is not a word character for it,
/// so `if` followed by `é` is still the keyword.
#[test]
fn word_boundaries_are_ascii() {
    let spec = ModeSpec {
        terminals: vec![
            Terminal::regex("If", r"if\b"),
            Terminal::regex("Word", r"\w+"),
        ],
        layout: vec![],
    };
    let tables = ModeTables::build(&spec).unwrap();
    let scan = |text: &str| tables.mode().scan(text.as_bytes(), 0);
    assert_eq!(scan("if x"), Some((0, 2))); // a tie in length: the first
    assert_eq!(scan("if("), Some((0, 2)));
    assert_eq!(scan("iffy"), Some((1, 4)));
    assert_eq!(scan("ifé"), Some((1, 4))); // `\w` is Unicode: the word is longer
    assert_eq!(scan("if"), Some((0, 2)));
}

#[test]
fn the_tables_are_small() {
    for (spec, name) in [(cola(), "cola"), (json(), "json")] {
        let tables = ModeTables::build(&spec).unwrap();
        let bytes = tables.bytes(false);
        assert!(tables.fits_u16(), "{name}");
        assert!(tables.states() < 400, "{name}: {} states", tables.states());
        assert!(bytes < 64 * 1024, "{name}: {bytes} bytes of tables");
    }
}
