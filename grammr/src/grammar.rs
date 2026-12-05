// SPDX-License-Identifier: Apache-2.0

//! The grammar front end: a grammar's text in, a [`Grammar`] out.
//!
//! The language read is rustemo's, as it is, so that existing grammars
//! are the test material. A [`Grammar`] is the plain form the rest of the
//! generator works on: terminals, nonterminals and productions that are
//! sequences of symbols, with the notation's sugar (`*`, `+`, `?`,
//! separators, groups, strings written inline) resolved.
//!
//! The text is parsed by a parser grammr generated from the grammar of
//! the language ([`crate::lang`]). This module's reader is the only
//! code that sees that parser's types.
//!
//! Where grammr differs from rustemo 0.9.1 on the same text:
//!
//! - `A+[Comma]` and `A+` are different nonterminals (`A1Comma`, `A1`);
//!   rustemo names both `A1`, so the first one seen wins;
//! - parenthesised groups work (`(A | B)+`), as the nonterminal
//!   `<Rule>G<n>`;
//! - the greedy operators (`*!`, `+!`, `?!`) and `import` are errors
//!   here; in rustemo the first panic and the second is ignored.

use crate::lang::parser;
use crate::lang::parser::ast;
use crate::lexer::{ModeSpec, Recognizer};
use std::collections::{BTreeMap, HashMap};
use std::fmt;

/// A byte range of the grammar's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

/// A terminal or a nonterminal, by index into [`Grammar::terminals`] or
/// [`Grammar::nonterminals`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Symbol {
    Terminal(usize),
    NonTerminal(usize),
}

/// rustemo's default priority, for terminals and productions alike.
pub const DEFAULT_PRIORITY: u32 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Associativity {
    #[default]
    None,
    /// `left`, or its synonym `reduce`.
    Left,
    /// `right`, or its synonym `shift`.
    Right,
    /// Neither: `a < b < c` is no sentence. Not a word of the braces;
    /// a `constraints` section says it, as `assoc(Lt, none)`.
    NonAssociative,
}

/// The value of a user-defined metadata entry (`{ name: value }`).
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(u64),
    Float(f64),
    Bool(bool),
    Str(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Terminal {
    pub name: String,
    /// `None` for a terminal declared without one (`Name: ;`), which a
    /// lexer written by hand is meant to recognise.
    pub recognizer: Option<Recognizer>,
    pub priority: u32,
    pub associativity: Associativity,
    /// `prefer`: wins a tie against another terminal.
    pub prefer: bool,
    /// `finish` / `nofinish`, when stated.
    pub finish: Option<bool>,
    pub dynamic: bool,
    pub user: BTreeMap<String, Value>,
    pub annotation: Option<String>,
    /// Of the name, where the terminal is declared.
    pub span: Span,
}

/// Where a nonterminal comes from: a rule of the grammar, or the notation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// A rule the grammar states.
    Rule,
    /// `item+` or `item+[separator]`: `N: N item | item`.
    OneOrMore {
        item: Symbol,
        separator: Option<Symbol>,
    },
    /// `item*`: `N: One | <empty>`, `One` being the nonterminal of `item+`.
    ZeroOrMore { one: usize },
    /// `item?`: `N: item | <empty>`.
    Optional { item: Symbol },
    /// `( ... )` inside the rule `rule`.
    Group { rule: usize },
}

#[derive(Debug, Clone, PartialEq)]
pub struct NonTerminal {
    pub name: String,
    pub origin: Origin,
    /// Indices into [`Grammar::productions`], in the rule's order.
    pub productions: Vec<usize>,
    pub annotation: Option<String>,
    /// Of the rule's name; for a nonterminal made by the notation, of
    /// the first reference that made it.
    pub span: Span,
}

/// One symbol of a production's right-hand side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    pub symbol: Symbol,
    /// `name=Symbol` or `name?=Symbol`.
    pub name: Option<String>,
    /// `name?=Symbol`: only whether it matched is of interest.
    pub boolean: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Production {
    pub nonterminal: usize,
    /// Empty for the empty production (`EMPTY` in the text).
    pub rhs: Vec<Element>,
    pub priority: u32,
    /// Whether the grammar states the priority, on the production or
    /// on its rule. One that is not stated is [`DEFAULT_PRIORITY`],
    /// and under a `constraints` section is no priority at all.
    pub priority_stated: bool,
    pub associativity: Associativity,
    pub dynamic: bool,
    /// `nops`: no prefer-shift here.
    pub nops: bool,
    /// `nopse`: no prefer-shift over empty reductions here.
    pub nopse: bool,
    /// The name given in braces (`{Add}`).
    pub kind: Option<String>,
    pub user: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Grammar {
    /// In the order of the `terminals` section.
    pub terminals: Vec<Terminal>,
    /// The rules in the grammar's order, then those made by the notation.
    pub nonterminals: Vec<NonTerminal>,
    pub productions: Vec<Production>,
    /// The first rule; `None` for a grammar of terminals only.
    pub start: Option<usize>,
    /// The rule named `Layout`, if there is one.
    pub layout: Option<usize>,
    /// The `constraints` section, if the grammar has one.
    pub constraints: Option<Constraints>,
}

/// A grammar's `constraints` section: clauses and constraints about the
/// grammar in claimr's language, which the table builder decides
/// conflicts by (`crate::constraints`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Constraints {
    /// The section's text after all of the grammar that comes before
    /// it, blanked: every byte but the line ends a space. An offset
    /// and a line in this text are the grammar's.
    pub text: String,
    /// Of the section's own text in the grammar.
    pub span: Span,
}

/// A grammar's layout as the lexer takes it: see [`Grammar::layout`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// Patterns to skip.
    pub patterns: Vec<String>,
    pub nested: Option<NestedLayout>,
}

/// Layout that nests, by its terminals: what opens and closes it, and
/// what else may be inside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NestedLayout {
    pub open: usize,
    pub close: usize,
    pub inside: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrammarError {
    pub message: String,
    pub span: Option<Span>,
    /// One-based line and column (in characters) of the span's start.
    pub line_column: Option<(u32, u32)>,
}

impl fmt::Display for GrammarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line_column {
            Some((line, column)) => write!(f, "{line}:{column}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl std::error::Error for GrammarError {}

impl GrammarError {
    fn at(source: &str, span: Option<Span>, message: String) -> GrammarError {
        let line_column = span.map(|span| {
            let before = &source[..(span.start as usize).min(source.len())];
            let line = before.matches('\n').count() as u32 + 1;
            let column = before.rsplit('\n').next().unwrap_or("").chars().count() as u32 + 1;
            (line, column)
        });
        GrammarError {
            message,
            span,
            line_column,
        }
    }
}

type Result<T> = std::result::Result<T, GrammarError>;

/// The span of a node of the syntax tree.
fn span_of(span: ast::Span) -> Option<Span> {
    Some(Span {
        start: span.start,
        end: span.end,
    })
}

/// The text of a string constant, quotes off and escapes resolved.
fn unquote(literal: &str) -> String {
    let inner = &literal[1..literal.len() - 1];
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(c @ ('\\' | '\'' | '"')) => out.push(c),
            Some(other) => out.extend(['\\', other]),
            None => out.push('\\'),
        }
    }
    out
}

/// What a production's braces can say; rule-level braces give defaults.
#[derive(Clone)]
struct ProductionMeta {
    priority: u32,
    priority_stated: bool,
    associativity: Associativity,
    dynamic: bool,
    nops: bool,
    nopse: bool,
    kind: Option<String>,
    user: BTreeMap<String, Value>,
}

impl Default for ProductionMeta {
    fn default() -> Self {
        ProductionMeta {
            priority: DEFAULT_PRIORITY,
            priority_stated: false,
            associativity: Associativity::None,
            dynamic: false,
            nops: false,
            nopse: false,
            kind: None,
            user: BTreeMap::new(),
        }
    }
}

struct Reader<'s> {
    source: &'s str,
    grammar: Grammar,
    /// Terminals and nonterminals share one namespace.
    names: HashMap<String, Symbol>,
    /// Terminals by the text of their string recognizer.
    literals: HashMap<String, usize>,
    groups: usize,
}

impl Reader<'_> {
    fn error<T>(&self, span: Option<Span>, message: String) -> Result<T> {
        Err(GrammarError::at(self.source, span, message))
    }

    /// Where a piece of the grammar's text is in it: the syntax tree
    /// holds a name or a constant as the slice of the source it is.
    fn at(&self, text: &str) -> Option<Span> {
        let start = (text.as_ptr() as usize).checked_sub(self.source.as_ptr() as usize)?;
        (start + text.len() <= self.source.len()).then_some(Span {
            start: start as u32,
            end: (start + text.len()) as u32,
        })
    }

    fn value(&self, value: &ast::ConstVal) -> Result<Value> {
        Ok(match *value {
            ast::ConstVal::IntConst(v) => Value::Int(self.int(v)?),
            ast::ConstVal::FloatConst(v) => match v.parse() {
                Ok(float) => Value::Float(float),
                Err(_) => return self.error(self.at(v), format!("`{v}` is not a number")),
            },
            ast::ConstVal::BoolConst(v) => Value::Bool(v == "true"),
            ast::ConstVal::StrConst(v) => Value::Str(unquote(v)),
        })
    }

    fn int<T: std::str::FromStr>(&self, v: &str) -> Result<T> {
        match v.parse() {
            Ok(int) => Ok(int),
            Err(_) => self.error(self.at(v), format!("`{v}` is out of range")),
        }
    }

    fn name(&self, kind: &str, name: &str) -> Result<()> {
        if self.names.contains_key(name) {
            return self.error(
                self.at(name),
                format!("{kind} `{name}` is defined more than once"),
            );
        }
        if matches!(name, "EMPTY" | "STOP") {
            return self.error(self.at(name), format!("`{name}` is reserved"));
        }
        Ok(())
    }

    fn terminal(&mut self, rule: &ast::TerminalRule) -> Result<()> {
        use ast::TerminalRule::*;
        let (annotation, name, recognizer, meta) = match rule {
            C1 {
                annotation,
                name,
                recognizer,
                ..
            } => (annotation, *name, Some(recognizer), None),
            C2 {
                annotation, name, ..
            } => (annotation, *name, None, None),
            C3 {
                annotation,
                name,
                recognizer,
                meta,
                ..
            } => (annotation, *name, Some(recognizer), Some(meta)),
            C4 {
                annotation,
                name,
                meta,
                ..
            } => (annotation, *name, None, Some(meta)),
        };
        self.name("terminal", name)?;
        let index = self.grammar.terminals.len();
        let recognizer = match recognizer {
            None => None,
            Some(ast::Recognizer::StrConst(text)) => {
                let text = unquote(text);
                if let Some(&other) = self.literals.get(&text) {
                    return self.error(
                        self.at(name),
                        format!(
                            "terminals `{}` and `{name}` recognise the same text {text:?}",
                            self.grammar.terminals[other].name
                        ),
                    );
                }
                self.literals.insert(text.clone(), index);
                Some(Recognizer::Literal(text))
            }
            Some(ast::Recognizer::RegexTerm(regex)) => Some(Recognizer::Regex(
                regex[1..regex.len() - 1].replace(r"\/", "/"),
            )),
        };
        let mut terminal = Terminal {
            name: name.to_string(),
            recognizer,
            priority: DEFAULT_PRIORITY,
            associativity: Associativity::None,
            prefer: false,
            finish: None,
            dynamic: false,
            user: BTreeMap::new(),
            annotation: annotation.map(|a| a[1..].to_string()),
            span: self.at(name).unwrap_or_default(),
        };
        let mut metas = Vec::new();
        let mut list = meta;
        while let Some(datas) = list {
            list = match datas {
                ast::TermMetaDatas::C1 {
                    metas: more, meta, ..
                } => {
                    metas.push(meta);
                    Some(&**more)
                }
                ast::TermMetaDatas::TermMetaData { meta, .. } => {
                    metas.push(meta);
                    None
                }
            };
        }
        for meta in metas.into_iter().rev() {
            use ast::TermMetaData::*;
            match meta {
                Prefer => terminal.prefer = true,
                Finish => terminal.finish = Some(true),
                NoFinish => terminal.finish = Some(false),
                Left | Reduce => terminal.associativity = Associativity::Left,
                Right | Shift => terminal.associativity = Associativity::Right,
                Dynamic => terminal.dynamic = true,
                Priority(priority) => terminal.priority = self.int(priority)?,
                UserMetaData(user) => {
                    let value = self.value(&user.value)?;
                    terminal.user.insert(user.name.to_string(), value);
                }
            }
        }
        self.names
            .insert(terminal.name.clone(), Symbol::Terminal(index));
        self.grammar.terminals.push(terminal);
        Ok(())
    }

    fn production_meta(
        &self,
        mut meta: ProductionMeta,
        datas: &ast::ProdMetaDatas,
    ) -> Result<ProductionMeta> {
        let mut metas = Vec::new();
        let mut list = Some(datas);
        while let Some(datas) = list {
            list = match datas {
                ast::ProdMetaDatas::C1 {
                    metas: more, meta, ..
                } => {
                    metas.push(meta);
                    Some(&**more)
                }
                ast::ProdMetaDatas::ProdMetaData { meta, .. } => {
                    metas.push(meta);
                    None
                }
            };
        }
        for data in metas.into_iter().rev() {
            use ast::ProdMetaData::*;
            match data {
                Left | Reduce => meta.associativity = Associativity::Left,
                Right | Shift => meta.associativity = Associativity::Right,
                Dynamic => meta.dynamic = true,
                NOPS => meta.nops = true,
                NOPSE => meta.nopse = true,
                Priority(priority) => {
                    meta.priority = self.int(priority)?;
                    meta.priority_stated = true;
                }
                UserMetaData(user) => {
                    let value = self.value(&user.value)?;
                    meta.user.insert(user.name.to_string(), value);
                }
                ProdKind(kind) => meta.kind = Some(kind.to_string()),
            }
        }
        Ok(meta)
    }

    fn symbol_name(&self, symbol: Symbol) -> &str {
        match symbol {
            Symbol::Terminal(t) => &self.grammar.terminals[t].name,
            Symbol::NonTerminal(n) => &self.grammar.nonterminals[n].name,
        }
    }

    /// The nonterminal the notation makes under `name`, made on first use.
    fn made(
        &mut self,
        name: String,
        span: Option<Span>,
        origin: Origin,
        productions: Vec<Vec<Symbol>>,
    ) -> Result<usize> {
        match self.names.get(&name) {
            Some(&Symbol::NonTerminal(n)) if self.grammar.nonterminals[n].origin == origin => {
                return Ok(n);
            }
            Some(_) => {
                return self.error(
                    span,
                    format!("the notation here needs the name `{name}`, which the grammar defines"),
                );
            }
            None => {}
        }
        let index = self.grammar.nonterminals.len();
        self.names.insert(name.clone(), Symbol::NonTerminal(index));
        self.grammar.nonterminals.push(NonTerminal {
            name,
            origin,
            productions: Vec::new(),
            annotation: None,
            span: span.unwrap_or_default(),
        });
        for rhs in productions {
            // `index` itself stands for the nonterminal being made.
            let rhs = rhs
                .into_iter()
                .map(|symbol| Element {
                    symbol,
                    name: None,
                    boolean: false,
                })
                .collect();
            self.push(index, rhs, ProductionMeta::default());
        }
        Ok(index)
    }

    fn push(&mut self, nonterminal: usize, rhs: Vec<Element>, meta: ProductionMeta) {
        let index = self.grammar.productions.len();
        self.grammar.productions.push(Production {
            nonterminal,
            rhs,
            priority: meta.priority,
            priority_stated: meta.priority_stated,
            associativity: meta.associativity,
            dynamic: meta.dynamic,
            nops: meta.nops,
            nopse: meta.nopse,
            kind: meta.kind,
            user: meta.user,
        });
        self.grammar.nonterminals[nonterminal]
            .productions
            .push(index);
    }

    /// The symbol a reference stands for, sugar resolved. `None` for
    /// `EMPTY`, which stands for nothing.
    fn reference(
        &mut self,
        rule: usize,
        reference: &ast::GrammarSymbolRef,
    ) -> Result<Option<Symbol>> {
        let (symbol, span, operator) = match reference {
            ast::GrammarSymbolRef::C1 {
                gsymbol,
                repetition_operator,
                ..
            } => {
                let (symbol, span) = match *gsymbol {
                    ast::GrammarSymbol::Name(name) if name == "EMPTY" => {
                        if repetition_operator.is_some() {
                            return self.error(self.at(name), "`EMPTY` cannot repeat".into());
                        }
                        return Ok(None);
                    }
                    ast::GrammarSymbol::Name(name) => match self.names.get(name) {
                        Some(&symbol) => (symbol, self.at(name)),
                        None => {
                            return self.error(
                                self.at(name),
                                format!("`{name}` is neither a rule nor a terminal"),
                            );
                        }
                    },
                    ast::GrammarSymbol::StrConst(text) => match self.literals.get(&unquote(text)) {
                        Some(&terminal) => (Symbol::Terminal(terminal), self.at(text)),
                        None => {
                            return self.error(
                                self.at(text),
                                format!("no terminal in the `terminals` section recognises {text}"),
                            );
                        }
                    },
                };
                (symbol, span, repetition_operator)
            }
            ast::GrammarSymbolRef::C2 {
                production_group,
                repetition_operator,
                ..
            } => {
                self.groups += 1;
                let name = format!("{}G{}", self.grammar.nonterminals[rule].name, self.groups);
                let span = span_of(production_group.span);
                let group = self.made(name, span, Origin::Group { rule }, Vec::new())?;
                self.alternatives(
                    rule,
                    group,
                    &production_group.prod_rule_rhs,
                    &ProductionMeta::default(),
                )?;
                (Symbol::NonTerminal(group), span, repetition_operator)
            }
        };
        let Some(operator) = operator else {
            return Ok(Some(symbol));
        };
        let separator = match operator.repetition_modifiers.as_deref() {
            None => None,
            Some(&[name]) => match self.names.get(name) {
                Some(&separator) => Some(separator),
                None => {
                    return self.error(
                        self.at(name),
                        format!("separator `{name}` is neither a rule nor a terminal"),
                    );
                }
            },
            Some(_) => {
                return self.error(
                    span_of(operator.span),
                    "a repetition takes one separator".into(),
                );
            }
        };
        let base = self.symbol_name(symbol).to_string();
        let separated = separator.map_or("", |s| self.symbol_name(s)).to_string();
        let one = |reader: &mut Self| {
            let origin = Origin::OneOrMore {
                item: symbol,
                separator,
            };
            // The nonterminal's own index is not known before it is made.
            let own = Symbol::NonTerminal(reader.grammar.nonterminals.len());
            let name = format!("{base}1{separated}");
            let own = match reader.names.get(&name) {
                Some(&existing) => existing,
                None => own,
            };
            let mut recursive = vec![own];
            recursive.extend(separator);
            recursive.push(symbol);
            reader.made(name, span, origin, vec![recursive, vec![symbol]])
        };
        use ast::RepetitionOperatorOp::*;
        let made = match operator.repetition_operator_op {
            OneOrMore => one(self)?,
            ZeroOrMore => {
                let one = one(self)?;
                self.made(
                    format!("{base}0{separated}"),
                    span,
                    Origin::ZeroOrMore { one },
                    vec![vec![Symbol::NonTerminal(one)], vec![]],
                )?
            }
            Optional => {
                if separator.is_some() {
                    return self.error(span_of(operator.span), "`?` takes no separator".into());
                }
                self.made(
                    format!("{base}Opt"),
                    span,
                    Origin::Optional { item: symbol },
                    vec![vec![symbol], vec![]],
                )?
            }
            ZeroOrMoreGreedy | OneOrMoreGreedy | OptionalGreedy => {
                return self.error(
                    span_of(operator.span),
                    "the greedy operators (`*!`, `+!`, `?!`) are not supported".into(),
                );
            }
        };
        Ok(Some(Symbol::NonTerminal(made)))
    }

    /// Add the productions of `rhs` to `nonterminal`; `rule` is the rule
    /// of the grammar they are written in.
    fn alternatives(
        &mut self,
        rule: usize,
        nonterminal: usize,
        rhs: &ast::GrammarRuleRHS,
        defaults: &ProductionMeta,
    ) -> Result<()> {
        let mut productions = Vec::new();
        let mut list = Some(rhs);
        while let Some(rhs) = list {
            list = match rhs {
                ast::GrammarRuleRHS::C1 {
                    rhs, production, ..
                } => {
                    productions.push(production);
                    Some(&**rhs)
                }
                ast::GrammarRuleRHS::Production(last) => {
                    productions.push(last);
                    None
                }
            };
        }
        for production in productions.into_iter().rev() {
            let (assignments, meta) = match production {
                ast::Production::Assignment1(assignments) => (assignments, defaults.clone()),
                ast::Production::C2 {
                    assignments, meta, ..
                } => (assignments, self.production_meta(defaults.clone(), meta)?),
            };
            let mut elements = Vec::new();
            for assignment in assignments {
                let (name, boolean, reference) = match assignment {
                    ast::Assignment::PlainAssignment(a) => (Some(a.name), false, &a.gsymref),
                    ast::Assignment::BoolAssignment(a) => (Some(a.name), true, &a.gsymref),
                    ast::Assignment::GrammarSymbolRef(reference) => (None, false, reference),
                };
                match self.reference(rule, reference)? {
                    Some(symbol) => elements.push(Element {
                        symbol,
                        name: name.map(|n| n.to_string()),
                        boolean,
                    }),
                    None => {
                        if let Some(name) = name {
                            return self.error(self.at(name), "`EMPTY` cannot be named".into());
                        }
                    }
                }
            }
            self.push(nonterminal, elements, meta);
        }
        Ok(())
    }
}

impl Grammar {
    /// Read a grammar from its text.
    pub fn parse(source: &str) -> Result<Grammar> {
        let file = parser::ast::parse(source).map_err(|error| {
            // What was found: the token the parser stopped at, or the
            // character the lexer did.
            let rest = &source[error.at as usize..];
            let found = match rest.chars().next() {
                None => "the end of the grammar".to_string(),
                Some(c) => {
                    let word = |c: char| c.is_alphanumeric() || c == '_';
                    let end = rest.find(|c: char| !word(c)).unwrap_or(rest.len());
                    format!("`{}`", &rest[..end.max(c.len_utf8())])
                }
            };
            let expected = parser::expected(&error);
            let expected = match expected.split_last() {
                None => String::new(),
                Some((last, [])) => format!(", expected {last}"),
                Some((last, others)) => format!(", expected {} or {last}", others.join(", ")),
            };
            let span = Span {
                start: error.at,
                end: error.at + rest.chars().next().map_or(0, |c| c.len_utf8() as u32),
            };
            GrammarError::at(
                source,
                Some(span),
                format!("syntax error: {found}{expected}"),
            )
        })?;
        let (no_imports, no_rules, no_terminals) = (Vec::new(), Vec::new(), Vec::new());
        let (imports, rules, terminals, constraints) = match &file {
            ast::File::C1 {
                grammar_rules,
                constraints,
                ..
            } => (&no_imports, grammar_rules, &no_terminals, constraints),
            ast::File::C2 {
                import_stms,
                grammar_rules,
                constraints,
                ..
            } => (import_stms, grammar_rules, &no_terminals, constraints),
            ast::File::C3 {
                grammar_rules,
                terminal_rules,
                constraints,
                ..
            } => (&no_imports, grammar_rules, terminal_rules, constraints),
            ast::File::C4 {
                import_stms,
                grammar_rules,
                terminal_rules,
                constraints,
                ..
            } => (import_stms, grammar_rules, terminal_rules, constraints),
            ast::File::C5 {
                terminal_rules,
                constraints,
                ..
            } => (&no_imports, &no_rules, terminal_rules, constraints),
        };
        let mut reader = Reader {
            source,
            grammar: Grammar {
                terminals: Vec::new(),
                nonterminals: Vec::new(),
                productions: Vec::new(),
                start: None,
                layout: None,
                constraints: None,
            },
            names: HashMap::new(),
            literals: HashMap::new(),
            groups: 0,
        };
        if let Some(import) = imports.first() {
            let (ast::ImportStm::C1 { path, .. } | ast::ImportStm::C2 { path, .. }) = import;
            return reader.error(reader.at(path), "`import` is not supported yet".into());
        }
        for terminal in terminals {
            reader.terminal(terminal)?;
        }
        // Every rule's name first: rules refer to each other in any order.
        let mut parts = Vec::new();
        for rule in rules {
            let (annotation, name, meta, rhs) = match rule {
                ast::GrammarRule::C1 {
                    annotation,
                    name,
                    rhs,
                    ..
                } => (annotation, *name, None, rhs),
                ast::GrammarRule::C2 {
                    annotation,
                    name,
                    meta,
                    rhs,
                    ..
                } => (annotation, *name, Some(meta), rhs),
            };
            reader.name("rule", name)?;
            let index = reader.grammar.nonterminals.len();
            reader
                .names
                .insert(name.to_string(), Symbol::NonTerminal(index));
            reader.grammar.nonterminals.push(NonTerminal {
                name: name.to_string(),
                origin: Origin::Rule,
                productions: Vec::new(),
                annotation: annotation.map(|a| a[1..].to_string()),
                span: reader.at(name).unwrap_or_default(),
            });
            parts.push((index, meta, rhs));
        }
        for (index, meta, rhs) in parts {
            let defaults = match meta {
                Some(meta) => reader.production_meta(ProductionMeta::default(), meta)?,
                None => ProductionMeta::default(),
            };
            reader.alternatives(index, index, rhs, &defaults)?;
        }
        let mut grammar = reader.grammar;
        grammar.start = (!rules.is_empty()).then_some(0);
        grammar.layout = grammar
            .nonterminals
            .iter()
            .position(|n| n.name == "Layout" && n.origin == Origin::Rule);
        if grammar.layout == Some(0) {
            // A grammar of nothing but layout has no start rule.
            grammar.start = None;
        }
        grammar.constraints = constraints.as_ref().map(|section| {
            // An empty section is one all the same: at its keyword's end.
            let span = match section.text {
                Some(text) => {
                    let start = text.as_ptr() as usize - source.as_ptr() as usize;
                    Span {
                        start: start as u32,
                        end: (start + text.len()) as u32,
                    }
                }
                None => Span {
                    start: section.span.end,
                    end: section.span.end,
                },
            };
            // Byte for byte, so that an offset is the grammar's too.
            let blank = |byte: u8| if byte == b'\n' { '\n' } else { ' ' };
            let mut text: String = source[..span.start as usize].bytes().map(blank).collect();
            text.push_str(&source[span.start as usize..span.end as usize]);
            Constraints { text, span }
        });
        Ok(grammar)
    }

    /// A name for every production, as a `constraints` section calls
    /// it: its kind (`{Add}`), if no other production states the same
    /// one; or its rule's name, if it is the rule's only production;
    /// or else the rule's name and its place in the rule, `Expr#2`. A
    /// name two productions would have is none's: see
    /// [`Grammar::ambiguous_production_names`].
    pub fn production_names(&self) -> Vec<String> {
        self.production_naming().0
    }

    /// The names [`Grammar::production_names`] gives no production
    /// because more than one could claim them.
    pub fn ambiguous_production_names(&self) -> Vec<String> {
        self.production_naming().1
    }

    fn production_naming(&self) -> (Vec<String>, Vec<String>) {
        let rule = |p: &Production| &self.nonterminals[p.nonterminal];
        let claim = |p: &Production| match &p.kind {
            Some(kind) => Some(kind.clone()),
            None if rule(p).productions.len() == 1 => Some(rule(p).name.clone()),
            None => None,
        };
        let mut claims: BTreeMap<String, usize> = BTreeMap::new();
        for name in self.productions.iter().filter_map(claim) {
            *claims.entry(name).or_default() += 1;
        }
        let names = self.productions.iter().enumerate().map(|(index, p)| {
            let place = rule(p).productions.iter().position(|&other| other == index);
            match claim(p) {
                Some(name) if claims[&name] == 1 => name,
                _ => format!("{}#{}", rule(p).name, place.map_or(0, |place| place + 1)),
            }
        });
        let names = names.collect();
        let ambiguous = claims.into_iter().filter(|&(_, count)| count > 1);
        (names, ambiguous.map(|(name, _)| name).collect())
    }

    pub fn symbol_name(&self, symbol: Symbol) -> &str {
        match symbol {
            Symbol::Terminal(t) => &self.terminals[t].name,
            Symbol::NonTerminal(n) => &self.nonterminals[n].name,
        }
    }

    /// A production as text, for messages and tests: `Expr: Expr Plus Term`.
    pub fn production_text(&self, production: usize) -> String {
        let production = &self.productions[production];
        let mut out = format!("{}:", self.nonterminals[production.nonterminal].name);
        for element in &production.rhs {
            out.push(' ');
            out.push_str(self.symbol_name(element.symbol));
        }
        out
    }

    /// The terminals that can occur in what `from` derives, in grammar
    /// order.
    pub fn terminals_of(&self, from: usize) -> Vec<usize> {
        let mut seen = vec![false; self.nonterminals.len()];
        let mut used = vec![false; self.terminals.len()];
        let mut todo = vec![from];
        seen[from] = true;
        while let Some(nonterminal) = todo.pop() {
            for &production in &self.nonterminals[nonterminal].productions {
                for element in &self.productions[production].rhs {
                    match element.symbol {
                        Symbol::Terminal(t) => used[t] = true,
                        Symbol::NonTerminal(n) if !seen[n] => {
                            seen[n] = true;
                            todo.push(n);
                        }
                        Symbol::NonTerminal(_) => {}
                    }
                }
            }
        }
        (0..used.len()).filter(|&t| used[t]).collect()
    }

    /// The one lexer mode of the whole grammar: every terminal the start
    /// rule can reach, in grammar order (a token's kind is its index in
    /// that list, [`ModeSpec::terminals`]), and the `Layout` rule as the
    /// lexer's layout.
    ///
    /// Layout is recognised by the lexer (design decision 2), so the
    /// `Layout` rule must be regular, and written so that it shows: with
    /// the repetition operators, not with recursion. Where rustemo skips
    /// one match of `Layout`, the lexer skips any number of non-empty
    /// ones, and inside it alternatives are tried in the order written,
    /// as in a regex. A grammar without a `Layout` rule gets rustemo's
    /// default, whitespace.
    ///
    /// `prefer`, `finish` and `nofinish` are read but not acted on yet.
    pub fn lexer_mode(&self) -> std::result::Result<ModeSpec, GrammarError> {
        let mut terminals = Vec::new();
        for t in self
            .start
            .map_or(Vec::new(), |start| self.terminals_of(start))
        {
            terminals.push(self.lexer_terminal(t)?);
        }
        Ok(ModeSpec {
            terminals,
            layout: self.layout_patterns()?,
        })
    }

    /// The terminal as the lexer generator takes it; an error if it has
    /// no recognizer.
    pub fn lexer_terminal(
        &self,
        terminal: usize,
    ) -> std::result::Result<crate::lexer::Terminal, GrammarError> {
        let terminal = &self.terminals[terminal];
        match &terminal.recognizer {
            Some(recognizer) => Ok(crate::lexer::Terminal {
                name: terminal.name.clone(),
                recognizer: recognizer.clone(),
                priority: terminal.priority,
            }),
            None => Err(GrammarError {
                message: format!("terminal `{}` has no recognizer", terminal.name),
                span: Some(terminal.span),
                line_column: None,
            }),
        }
    }

    /// The `Layout` rule as the lexer's layout patterns: see
    /// [`Grammar::lexer_mode`].
    pub fn layout_patterns(&self) -> std::result::Result<Vec<String>, GrammarError> {
        let pattern = |terminal: usize| -> std::result::Result<String, GrammarError> {
            Ok(match self.lexer_terminal(terminal)?.recognizer {
                Recognizer::Literal(text) => regex_syntax::escape(&text),
                Recognizer::Regex(pattern) => pattern,
            })
        };
        Ok(match self.layout {
            None => vec![r"\s+".to_string()],
            Some(layout) => {
                let mut visiting = Vec::new();
                let regex = self.regex_of(Symbol::NonTerminal(layout), &mut visiting, &pattern)?;
                regex
                    .non_empty()
                    .map(|r| r.to_string())
                    .into_iter()
                    .collect()
            }
        })
    }

    /// The `Layout` rule for the lexer modes of a parser: patterns to
    /// skip, and at most one layout that nests.
    ///
    /// A rule may be recursive in one way: `C: Open Inside Close | ...`,
    /// where `Open` and `Close` are terminals and `Inside` is a
    /// repetition whose items are terminals or `C` itself (nested
    /// comments). `C` must then be an item of the layout, not a part
    /// of one, and its other alternatives single terminals. That is
    /// not regular; the lexer counts (`crate::runtime::lexer::Nested`).
    pub fn layout(&self) -> std::result::Result<Layout, GrammarError> {
        let regular = match self.layout_patterns() {
            Ok(patterns) => {
                return Ok(Layout {
                    patterns,
                    nested: None,
                });
            }
            Err(error) => error,
        };
        let Some(layout) = self.layout else {
            return Err(regular);
        };
        // The recursive rule: the one the regular reading stopped at.
        let Some(rule) = (0..self.nonterminals.len())
            .find(|&n| Some(self.nonterminals[n].span) == regular.span && self.reaches(n, n))
        else {
            return Err(regular);
        };
        let not_that = |what: &str| GrammarError {
            message: format!(
                "layout must be regular, or nest as `{0}: Open Inside Close`, the items of \
                 `Inside` being terminals or `{0}`; {what}",
                self.nonterminals[rule].name
            ),
            span: Some(self.nonterminals[rule].span),
            line_column: None,
        };
        let mut nested: Option<NestedLayout> = None;
        let mut plain = Vec::new();
        for &production in &self.nonterminals[rule].productions {
            let rhs = &self.productions[production].rhs;
            match rhs.iter().map(|e| e.symbol).collect::<Vec<_>>()[..] {
                [Symbol::Terminal(t)] => plain.push(t),
                [Symbol::Terminal(open), inside, Symbol::Terminal(close)] if nested.is_none() => {
                    let mut items = Vec::new();
                    if !self.repeated_items(inside, rule, &mut items, &mut Vec::new()) {
                        return Err(not_that("what is between them is not such a repetition"));
                    }
                    nested = Some(NestedLayout {
                        open,
                        close,
                        inside: items,
                    });
                }
                _ => {
                    return Err(not_that(
                        "an alternative of it is neither that nor a terminal",
                    ));
                }
            }
        }
        let Some(mut nested) = nested else {
            return Err(regular);
        };
        // Inside, the rule itself is one of the items: what opens it
        // (which the lexer counts) or one of its other alternatives.
        for &t in &plain {
            if !nested.inside.contains(&t) {
                nested.inside.push(t);
            }
        }
        // Around it: the layout's other items, the rule's place taken
        // by its other alternatives.
        let mut items = Vec::new();
        if !self.repeated_items(
            Symbol::NonTerminal(layout),
            rule,
            &mut items,
            &mut Vec::new(),
        ) {
            return Err(not_that(
                "it must be an item of the layout, not a part of one",
            ));
        }
        let mut patterns = Vec::new();
        for t in items.into_iter().chain(plain) {
            let pattern = match self.lexer_terminal(t)?.recognizer {
                Recognizer::Literal(text) => regex_syntax::escape(&text),
                Recognizer::Regex(pattern) => pattern,
            };
            if !patterns.contains(&pattern) {
                patterns.push(pattern);
            }
        }
        Ok(Layout {
            patterns,
            nested: Some(nested),
        })
    }

    /// Does `from` derive something with `to` in it?
    fn reaches(&self, from: usize, to: usize) -> bool {
        let mut seen = vec![false; self.nonterminals.len()];
        let mut todo = vec![from];
        while let Some(n) = todo.pop() {
            for &production in &self.nonterminals[n].productions {
                for element in &self.productions[production].rhs {
                    if let Symbol::NonTerminal(m) = element.symbol {
                        if m == to {
                            return true;
                        }
                        if !std::mem::replace(&mut seen[m], true) {
                            todo.push(m);
                        }
                    }
                }
            }
        }
        false
    }

    /// Is `symbol` any number of items, each a terminal or the rule
    /// `nesting`? The terminals go to `items`.
    fn repeated_items(
        &self,
        symbol: Symbol,
        nesting: usize,
        items: &mut Vec<usize>,
        visiting: &mut Vec<usize>,
    ) -> bool {
        let n = match symbol {
            Symbol::Terminal(t) => {
                if !items.contains(&t) {
                    items.push(t);
                }
                return true;
            }
            Symbol::NonTerminal(n) if n == nesting => return true,
            Symbol::NonTerminal(n) if visiting.contains(&n) => return false,
            Symbol::NonTerminal(n) => n,
        };
        visiting.push(n);
        let rule = &self.nonterminals[n];
        let all = match rule.origin {
            Origin::OneOrMore {
                item,
                separator: None,
            } => self.repeated_items(item, nesting, items, visiting),
            Origin::OneOrMore { .. } => false,
            Origin::ZeroOrMore { one } => {
                self.repeated_items(Symbol::NonTerminal(one), nesting, items, visiting)
            }
            Origin::Optional { item } => self.repeated_items(item, nesting, items, visiting),
            // Alternatives, each one item.
            Origin::Rule | Origin::Group { .. } => rule.productions.iter().all(|&production| {
                match &self.productions[production].rhs[..] {
                    [] => true,
                    [one] => self.repeated_items(one.symbol, nesting, items, visiting),
                    _ => false,
                }
            }),
        };
        visiting.pop();
        all
    }

    /// What `symbol` derives, as a regular expression; an error if the
    /// rules it is made of are recursive.
    fn regex_of(
        &self,
        symbol: Symbol,
        visiting: &mut Vec<usize>,
        pattern: &dyn Fn(usize) -> std::result::Result<String, GrammarError>,
    ) -> std::result::Result<Regex, GrammarError> {
        let nonterminal = match symbol {
            Symbol::Terminal(t) => return Ok(Regex::Pattern(pattern(t)?)),
            Symbol::NonTerminal(n) => n,
        };
        let rule = &self.nonterminals[nonterminal];
        if visiting.contains(&nonterminal) {
            return Err(GrammarError {
                message: format!(
                    "layout must be regular, and `{}` is recursive; \
                     write repetition with `*` or `+`",
                    rule.name
                ),
                span: Some(rule.span),
                line_column: None,
            });
        }
        visiting.push(nonterminal);
        let mut of = |symbol| self.regex_of(symbol, visiting, pattern);
        let regex = match rule.origin {
            Origin::OneOrMore {
                item,
                separator: None,
            } => Regex::Plus(Box::new(of(item)?)),
            Origin::OneOrMore {
                item,
                separator: Some(separator),
            } => Regex::Sequence(vec![
                of(item)?,
                Regex::Star(Box::new(Regex::Sequence(vec![of(separator)?, of(item)?]))),
            ]),
            Origin::ZeroOrMore { one } => Regex::Optional(Box::new(of(Symbol::NonTerminal(one))?)),
            Origin::Optional { item } => Regex::Optional(Box::new(of(item)?)),
            Origin::Rule | Origin::Group { .. } => {
                let mut alternatives = Vec::new();
                for &production in &rule.productions {
                    let mut sequence = Vec::new();
                    for element in &self.productions[production].rhs {
                        sequence.push(of(element.symbol)?);
                    }
                    alternatives.push(Regex::Sequence(sequence));
                }
                Regex::Alternation(alternatives)
            }
        };
        visiting.pop();
        Ok(regex)
    }
}

/// A regular expression over terminal patterns: as much of one as turning
/// a layout rule into a lexer pattern needs.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Regex {
    /// A terminal's pattern. Never matches the empty string: the lexer
    /// generator rejects a terminal that does.
    Pattern(String),
    Sequence(Vec<Regex>),
    Alternation(Vec<Regex>),
    Star(Box<Regex>),
    Plus(Box<Regex>),
    Optional(Box<Regex>),
}

impl Regex {
    fn nullable(&self) -> bool {
        match self {
            Regex::Pattern(_) => false,
            Regex::Sequence(parts) => parts.iter().all(Regex::nullable),
            Regex::Alternation(parts) => parts.iter().any(Regex::nullable),
            Regex::Star(_) | Regex::Optional(_) => true,
            Regex::Plus(inner) => inner.nullable(),
        }
    }

    /// The same language without the empty string; `None` if nothing is
    /// left. The lexer cannot skip an empty layout, and need not.
    fn non_empty(&self) -> Option<Regex> {
        if !self.nullable() {
            return Some(self.clone());
        }
        match self {
            Regex::Pattern(_) => unreachable!("a pattern is not nullable"),
            Regex::Star(inner) | Regex::Plus(inner) => {
                inner.non_empty().map(|inner| Regex::Plus(Box::new(inner)))
            }
            Regex::Optional(inner) => inner.non_empty(),
            Regex::Alternation(parts) => {
                let parts: Vec<Regex> = parts.iter().filter_map(Regex::non_empty).collect();
                match parts.len() {
                    0 => None,
                    1 => parts.into_iter().next(),
                    _ => Some(Regex::Alternation(parts)),
                }
            }
            // Every part can be empty. A non-empty match has a first part
            // that is not: that part non-empty, then the rest as it is.
            Regex::Sequence(parts) => {
                let mut alternatives = Vec::new();
                for (i, part) in parts.iter().enumerate() {
                    if let Some(first) = part.non_empty() {
                        let mut sequence = vec![first];
                        sequence.extend(parts[i + 1..].iter().cloned());
                        alternatives.push(if sequence.len() == 1 {
                            sequence.remove(0)
                        } else {
                            Regex::Sequence(sequence)
                        });
                    }
                }
                match alternatives.len() {
                    0 => None,
                    1 => alternatives.into_iter().next(),
                    _ => Some(Regex::Alternation(alternatives)),
                }
            }
        }
    }
}

impl fmt::Display for Regex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Regex::Pattern(pattern) => write!(f, "(?:{pattern})"),
            Regex::Sequence(parts) => parts.iter().try_for_each(|part| write!(f, "{part}")),
            Regex::Alternation(parts) => {
                f.write_str("(?:")?;
                for (i, part) in parts.iter().enumerate() {
                    if i > 0 {
                        f.write_str("|")?;
                    }
                    write!(f, "{part}")?;
                }
                f.write_str(")")
            }
            Regex::Star(inner) => write!(f, "(?:{inner})*"),
            Regex::Plus(inner) => write!(f, "(?:{inner})+"),
            Regex::Optional(inner) => write!(f, "(?:{inner})?"),
        }
    }
}
