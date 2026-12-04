// SPDX-License-Identifier: Apache-2.0

//! Typed syntax trees: the types a grammar's rules stand for, and the
//! actions that build them.
//!
//! The rules follow rustemo's inference where a rustemo user would
//! notice, and differ where the difference is cheaper or plainer:
//!
//! - a terminal with a pattern is the text it matched, a `&'i str` into
//!   the input; a terminal that is a fixed string is nothing, and
//!   neither is a rule made of such terminals only;
//! - `item+` and `item*` are a `Vec` (empty for no items: `item*` is not
//!   an `Option` of one); `item?` is an `Option`, or a `bool` where the
//!   item is nothing;
//! - a rule of one production with one thing in it is that thing;
//! - a rule of one production with more is a struct, a field per thing,
//!   with the span of the text it covers;
//! - a rule of several productions is an enum, a variant per production;
//! - a rule that may be empty is an `Option` of what it is otherwise;
//! - a type that would hold itself gets a `Box` where the cycle closes,
//!   and nowhere else.
//!
//! Values are built on the driver's value stack, which holds one enum
//! per grammar with a variant per type (`Slot`): safe code, the
//! mismatch arm unreachable by construction.

use crate::grammar::{Grammar, Origin, Symbol};
use crate::lexer::Recognizer;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// What a symbol's value is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Ty {
    /// No value: fixed text.
    Nothing,
    /// The text matched, a slice of the input.
    Text,
    Bool,
    /// The struct or enum of a nonterminal.
    Named(usize),
    Option(Box<Ty>),
    Vec(Box<Ty>),
}

/// One thing a production holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    /// Which element of the production's right-hand side.
    pub element: usize,
    /// The type of the field, before any `Box`.
    pub ty: Ty,
    /// The type of the element's symbol; differs from `ty` for a
    /// `name?=Symbol` element, whose field is a `bool`.
    pub source: Ty,
    /// The field closes a cycle of types: its named type is boxed.
    pub boxed: bool,
}

/// A production that is not empty, as a struct's body or an enum's variant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alternative {
    pub production: usize,
    /// The variant's name, when the rule is an enum.
    pub variant: String,
    pub fields: Vec<Field>,
    /// An enum variant with one unnamed thing in it: `Variant(T)`.
    pub tuple: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Made by the notation (`+`, `*`, `?`): no type of its own.
    Notation,
    /// Nothing, or a `bool` if the rule may be empty.
    Plain,
    /// The one thing its one production holds.
    Alias,
    Struct,
    Enum,
}

/// What a nonterminal is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// The name of its type, or of its alias.
    pub name: String,
    pub kind: Kind,
    /// Its productions that are not empty.
    pub alternatives: Vec<Alternative>,
    /// It has an empty production.
    pub optional: bool,
    /// What a reference to it holds.
    pub ty: Ty,
    /// Its type borrows from the input.
    pub borrows: bool,
    pub reachable: bool,
}

/// The types of a grammar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ast {
    /// By nonterminal.
    pub nodes: Vec<Node>,
    /// The type of the start rule: what a parse returns.
    pub root: Ty,
}

const RESERVED_TYPES: [&str; 14] = [
    "Span", "Slot", "Builder", "Option", "Vec", "Box", "Some", "None", "Result", "Ok", "Err",
    "Self", "bool", "str",
];

const KEYWORDS: [&str; 52] = [
    "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn", "for",
    "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return",
    "self", "static", "struct", "super", "trait", "true", "type", "unsafe", "use", "where",
    "while", "async", "await", "dyn", "abstract", "become", "box", "do", "final", "macro",
    "override", "priv", "typeof", "unsized", "virtual", "yield", "try", "gen", "span",
];

fn identifier(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    if out.chars().next().is_none_or(|c| c.is_numeric()) {
        out.insert(0, '_');
    }
    out
}

/// `JsonString` to `json_string`.
fn snake(name: &str) -> String {
    let mut out = String::new();
    let mut lower_before = false;
    for c in identifier(name).chars() {
        if c.is_uppercase() && lower_before {
            out.push('_');
        }
        lower_before = c.is_lowercase() || c.is_numeric();
        out.extend(c.to_lowercase());
    }
    out
}

/// The plural a field of several is named by. English as far as three
/// rules go; `name=` in the grammar says it better.
fn plural(name: &str) -> String {
    let ends = |suffixes: &[&str]| suffixes.iter().any(|s| name.ends_with(s));
    if ends(&["s", "x", "ch", "sh"]) {
        format!("{name}es")
    } else if name.ends_with('y') && !ends(&["ay", "ey", "oy", "uy"]) {
        format!("{}ies", &name[..name.len() - 1])
    } else {
        format!("{name}s")
    }
}

/// Make `names` distinct: those that occur more than once are numbered.
fn distinct(names: &mut [String]) {
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    for name in names.iter() {
        *count.entry(name.clone()).or_default() += 1;
    }
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for name in names.iter_mut() {
        if count[name] > 1 {
            let n = seen.entry(name.clone()).or_default();
            *n += 1;
            *name = format!("{name}_{n}");
        }
    }
    // Numbering can itself collide (`a`, `a`, `a_1`); such names get
    // underscores until they are free.
    let mut taken = BTreeSet::new();
    for name in names.iter_mut() {
        while !taken.insert(name.clone()) {
            name.push('_');
        }
    }
}

impl Ast {
    pub fn infer(grammar: &Grammar) -> Ast {
        let count = grammar.nonterminals.len();
        let alternatives = |n: usize| {
            let productions = grammar.nonterminals[n].productions.iter();
            productions.filter(|&&p| !grammar.productions[p].rhs.is_empty())
        };
        let optional =
            |n: usize| alternatives(n).count() < grammar.nonterminals[n].productions.len();

        // Which nonterminals hold anything: the least fixed point.
        let mut content = vec![false; count];
        let symbol_content = |content: &[bool], symbol: Symbol| match symbol {
            Symbol::Terminal(t) => !matches!(
                grammar.terminals[t].recognizer,
                Some(Recognizer::Literal(_))
            ),
            Symbol::NonTerminal(n) => content[n],
        };
        loop {
            let mut changed = false;
            for n in 0..count {
                let now = match grammar.nonterminals[n].origin {
                    Origin::OneOrMore { item, .. } => symbol_content(&content, item),
                    Origin::ZeroOrMore { one } => content[one],
                    Origin::Optional { .. } => true,
                    Origin::Rule | Origin::Group { .. } => match alternatives(n).count() {
                        0 => false,
                        1 => {
                            let rhs = &grammar.productions[*alternatives(n).next().unwrap()].rhs;
                            let holds = |e: &crate::grammar::Element| {
                                e.boolean || symbol_content(&content, e.symbol)
                            };
                            optional(n) || rhs.iter().any(holds)
                        }
                        _ => true,
                    },
                };
                if now != content[n] {
                    content[n] = now;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }

        // What kind of thing each nonterminal is.
        let held = |p: usize| {
            let rhs = grammar.productions[p].rhs.iter().enumerate();
            rhs.filter(|(_, e)| e.boolean || symbol_content(&content, e.symbol))
        };
        let kinds: Vec<Kind> = (0..count)
            .map(|n| match grammar.nonterminals[n].origin {
                Origin::OneOrMore { .. } | Origin::ZeroOrMore { .. } | Origin::Optional { .. } => {
                    Kind::Notation
                }
                Origin::Rule | Origin::Group { .. } => {
                    let mut productions = alternatives(n);
                    match (productions.next(), productions.next()) {
                        (None, _) => Kind::Plain,
                        (Some(_), Some(_)) => Kind::Enum,
                        (Some(&p), None) => {
                            let mut things = held(p);
                            match (things.next(), things.next()) {
                                (None, _) => Kind::Plain,
                                (Some((_, e)), None) if e.name.is_none() && !e.boolean => {
                                    Kind::Alias
                                }
                                _ => Kind::Struct,
                            }
                        }
                    }
                }
            })
            .collect();

        // The type a reference holds. Only aliases and the notation
        // look through to other types, so only they can loop; a loop
        // of them is a grammar that derives no text, and is nothing.
        struct Types<'a> {
            grammar: &'a Grammar,
            kinds: &'a [Kind],
            content: &'a [bool],
            optional: Vec<bool>,
            single: Vec<Option<Symbol>>,
            done: Vec<Option<Ty>>,
            visiting: Vec<bool>,
        }
        impl Types<'_> {
            fn symbol(&mut self, symbol: Symbol) -> Ty {
                match symbol {
                    Symbol::Terminal(t) => match self.grammar.terminals[t].recognizer {
                        Some(Recognizer::Literal(_)) => Ty::Nothing,
                        _ => Ty::Text,
                    },
                    Symbol::NonTerminal(n) => self.nonterminal(n),
                }
            }
            fn nonterminal(&mut self, n: usize) -> Ty {
                if let Some(ty) = &self.done[n] {
                    return ty.clone();
                }
                if self.visiting[n] {
                    return Ty::Nothing;
                }
                self.visiting[n] = true;
                let optional = |ty: Ty, optional: bool| match optional {
                    true => Ty::Option(Box::new(ty)),
                    false => ty,
                };
                let ty = match (self.kinds[n], self.grammar.nonterminals[n].origin) {
                    (_, Origin::OneOrMore { item, .. }) => match self.symbol(item) {
                        Ty::Nothing => Ty::Nothing,
                        ty => Ty::Vec(Box::new(ty)),
                    },
                    (_, Origin::ZeroOrMore { one }) => self.nonterminal(one),
                    (_, Origin::Optional { item }) => match self.symbol(item) {
                        Ty::Nothing => Ty::Bool,
                        ty => Ty::Option(Box::new(ty)),
                    },
                    (Kind::Plain, _) if self.content[n] => Ty::Bool,
                    (Kind::Plain, _) => Ty::Nothing,
                    (Kind::Alias, _) => {
                        let inner = self.symbol(self.single[n].expect("an alias holds one thing"));
                        match inner {
                            Ty::Nothing => Ty::Nothing,
                            inner => optional(inner, self.optional[n]),
                        }
                    }
                    _ => optional(Ty::Named(n), self.optional[n]),
                };
                self.visiting[n] = false;
                self.done[n] = Some(ty.clone());
                ty
            }
        }
        let single = |n: usize| match kinds[n] {
            Kind::Alias => held(*alternatives(n).next().unwrap())
                .next()
                .map(|(_, e)| e.symbol),
            _ => None,
        };
        let mut types = Types {
            grammar,
            kinds: &kinds,
            content: &content,
            optional: (0..count).map(optional).collect(),
            single: (0..count).map(single).collect(),
            done: vec![None; count],
            visiting: vec![false; count],
        };

        // Reachable from the start rule: the rest (the layout) is the
        // lexer's.
        let mut reachable = vec![false; count];
        let mut queue: Vec<usize> = grammar.start.into_iter().collect();
        while let Some(n) = queue.pop() {
            if std::mem::replace(&mut reachable[n], true) {
                continue;
            }
            for &p in &grammar.nonterminals[n].productions {
                for element in &grammar.productions[p].rhs {
                    if let Symbol::NonTerminal(to) = element.symbol {
                        queue.push(to);
                    }
                }
            }
        }

        // Names of types, distinct and clear of what the module uses.
        let mut type_names: Vec<String> = grammar
            .nonterminals
            .iter()
            .map(|n| identifier(&n.name))
            .collect();
        let mut taken: BTreeSet<String> = RESERVED_TYPES.iter().map(|s| s.to_string()).collect();
        for name in type_names.iter_mut() {
            while !taken.insert(name.clone()) {
                name.push('_');
            }
        }

        let field_base = |symbol: Symbol| -> String {
            fn base(grammar: &Grammar, symbol: Symbol) -> String {
                match symbol {
                    Symbol::Terminal(t) => snake(&grammar.terminals[t].name),
                    Symbol::NonTerminal(n) => match grammar.nonterminals[n].origin {
                        Origin::OneOrMore { item, .. } => plural(&base(grammar, item)),
                        Origin::ZeroOrMore { one } => base(grammar, Symbol::NonTerminal(one)),
                        Origin::Optional { item } => base(grammar, item),
                        Origin::Rule | Origin::Group { .. } => snake(&grammar.nonterminals[n].name),
                    },
                }
            }
            base(grammar, symbol)
        };

        let mut nodes: Vec<Node> = Vec::with_capacity(count);
        for n in 0..count {
            let ty = types.nonterminal(n);
            let mut node_alternatives = Vec::new();
            if matches!(kinds[n], Kind::Alias | Kind::Struct | Kind::Enum) {
                for (position, &p) in grammar.nonterminals[n].productions.iter().enumerate() {
                    let production = &grammar.productions[p];
                    if production.rhs.is_empty() {
                        continue;
                    }
                    let mut fields = Vec::new();
                    for (element, e) in production.rhs.iter().enumerate() {
                        let source = types.symbol(e.symbol);
                        let ty = match e.boolean {
                            true => Ty::Bool,
                            false => source.clone(),
                        };
                        if ty == Ty::Nothing {
                            continue;
                        }
                        let name = match &e.name {
                            Some(name) => snake(name),
                            None => field_base(e.symbol),
                        };
                        fields.push(Field {
                            name,
                            element,
                            ty,
                            source,
                            boxed: false,
                        });
                    }
                    let mut names: Vec<String> = fields.iter().map(|f| f.name.clone()).collect();
                    distinct(&mut names);
                    for name in names.iter_mut() {
                        if KEYWORDS.contains(&name.as_str()) {
                            name.push('_');
                        }
                    }
                    distinct(&mut names);
                    for (field, name) in fields.iter_mut().zip(names) {
                        field.name = name;
                    }
                    let variant = match (&production.kind, &production.rhs[..]) {
                        (Some(kind), _) => identifier(kind),
                        (None, [only]) => identifier(grammar.symbol_name(only.symbol)),
                        (None, _) => format!("C{}", position + 1),
                    };
                    let tuple = fields.len() == 1
                        && production.rhs[fields[0].element].name.is_none()
                        && !production.rhs[fields[0].element].boolean;
                    node_alternatives.push(Alternative {
                        production: p,
                        variant,
                        fields,
                        tuple,
                    });
                }
                let mut variants: Vec<String> = node_alternatives
                    .iter()
                    .map(|a| match a.variant.as_str() {
                        "Self" => "Self_".to_string(),
                        other => other.to_string(),
                    })
                    .collect();
                distinct(&mut variants);
                for (alternative, variant) in node_alternatives.iter_mut().zip(variants) {
                    alternative.variant = variant;
                }
            }
            nodes.push(Node {
                name: type_names[n].clone(),
                kind: kinds[n],
                alternatives: node_alternatives,
                optional: types.optional[n],
                ty,
                borrows: false,
                reachable: reachable[n],
            });
        }

        // A type that holds itself, directly or through others, has no
        // size. A `Vec` is already a pointer; anywhere else the cycle
        // is broken with a `Box`, at the field where a walk from the
        // start meets a type it is inside of.
        fn inline(ty: &Ty) -> Option<usize> {
            match ty {
                Ty::Named(n) => Some(*n),
                Ty::Option(inner) => inline(inner),
                _ => None,
            }
        }
        fn walk(n: usize, nodes: &mut [Node], state: &mut [u8]) {
            state[n] = 1;
            for a in 0..nodes[n].alternatives.len() {
                for f in 0..nodes[n].alternatives[a].fields.len() {
                    let Some(to) = inline(&nodes[n].alternatives[a].fields[f].ty) else {
                        continue;
                    };
                    match state[to] {
                        0 => walk(to, nodes, state),
                        1 => nodes[n].alternatives[a].fields[f].boxed = true,
                        _ => {}
                    }
                }
            }
            state[n] = 2;
        }
        let mut state = vec![0u8; count];
        let declared = |node: &Node| matches!(node.kind, Kind::Struct | Kind::Enum);
        let order = grammar.start.into_iter().chain(0..count);
        for n in order {
            if state[n] == 0 && declared(&nodes[n]) {
                walk(n, &mut nodes, &mut state);
            }
        }

        // Which types borrow from the input: again a least fixed point.
        fn mentions(ty: &Ty, borrows: &[bool]) -> bool {
            match ty {
                Ty::Text => true,
                Ty::Named(n) => borrows[*n],
                Ty::Option(inner) | Ty::Vec(inner) => mentions(inner, borrows),
                Ty::Nothing | Ty::Bool => false,
            }
        }
        let mut borrows = vec![false; count];
        loop {
            let mut changed = false;
            for n in 0..count {
                let fields = nodes[n].alternatives.iter().flat_map(|a| &a.fields);
                let now =
                    declared(&nodes[n]) && fields.into_iter().any(|f| mentions(&f.ty, &borrows));
                if now && !borrows[n] {
                    borrows[n] = true;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        for (node, borrows) in nodes.iter_mut().zip(&borrows) {
            node.borrows = *borrows;
        }

        let root = grammar
            .start
            .map_or(Ty::Nothing, |start| nodes[start].ty.clone());
        Ast { nodes, root }
    }

    /// A type as Rust text; `boxed` puts its named type in a `Box`.
    pub fn ty(&self, ty: &Ty, boxed: bool) -> String {
        match ty {
            Ty::Nothing => "()".into(),
            Ty::Text => "&'i str".into(),
            Ty::Bool => "bool".into(),
            Ty::Named(n) => {
                let node = &self.nodes[*n];
                let name = match node.borrows {
                    true => format!("{}<'i>", node.name),
                    false => node.name.clone(),
                };
                match boxed {
                    true => format!("Box<{name}>"),
                    false => name,
                }
            }
            Ty::Option(inner) => format!("Option<{}>", self.ty(inner, boxed)),
            Ty::Vec(inner) => format!("Vec<{}>", self.ty(inner, false)),
        }
    }

    fn borrows(&self, ty: &Ty) -> bool {
        match ty {
            Ty::Text => true,
            Ty::Named(n) => self.nodes[*n].borrows,
            Ty::Option(inner) | Ty::Vec(inner) => self.borrows(inner),
            Ty::Nothing | Ty::Bool => false,
        }
    }

    /// The module `ast` of a generated parser: the types, the actions
    /// that build them, and `parse`. It refers to the parser's
    /// `runtime` and `TABLES` through `super`.
    pub fn emit(&self, grammar: &Grammar, glr: bool) -> String {
        let mut slots: Vec<Ty> = Vec::new();
        let mut slot = |ty: &Ty| -> String {
            match ty {
                Ty::Nothing => "Nothing".into(),
                Ty::Text => "Text".into(),
                ty => {
                    let at = slots.iter().position(|t| t == ty).unwrap_or_else(|| {
                        slots.push(ty.clone());
                        slots.len() - 1
                    });
                    format!("V{at}")
                }
            }
        };

        // The reductions first: they say which slots there are.
        let root_slot = slot(&self.root);
        let mut arms = String::new();
        for (n, node) in self.nodes.iter().enumerate() {
            if !node.reachable || node.ty == Ty::Nothing {
                continue;
            }
            let nonterminal = &grammar.nonterminals[n];
            let result = slot(&node.ty);
            for (position, &p) in nonterminal.productions.iter().enumerate() {
                let rhs = &grammar.productions[p].rhs;
                // What to take from the children, by element, and the
                // value made of it.
                let mut takes: Vec<(usize, Ty)> = Vec::new();
                let value = match nonterminal.origin {
                    Origin::OneOrMore { .. } if position == 0 => {
                        let Ty::Vec(item) = &node.ty else {
                            unreachable!("`+` is a Vec")
                        };
                        takes.push((0, node.ty.clone()));
                        takes.push((rhs.len() - 1, (**item).clone()));
                        format!("{{ let mut v = a0; v.push(a{}); v }}", rhs.len() - 1)
                    }
                    Origin::OneOrMore { .. } => {
                        let Ty::Vec(item) = &node.ty else {
                            unreachable!("`+` is a Vec")
                        };
                        takes.push((0, (**item).clone()));
                        "vec![a0]".into()
                    }
                    Origin::ZeroOrMore { .. } if rhs.is_empty() => "Vec::new()".into(),
                    Origin::ZeroOrMore { .. } => {
                        takes.push((0, node.ty.clone()));
                        "a0".into()
                    }
                    Origin::Optional { .. } => match (&node.ty, rhs.is_empty()) {
                        (Ty::Bool, empty) => (!empty).to_string(),
                        (_, true) => "None".into(),
                        (Ty::Option(item), false) => {
                            takes.push((0, (**item).clone()));
                            "Some(a0)".into()
                        }
                        _ => unreachable!("`?` is an Option or a bool"),
                    },
                    Origin::Rule | Origin::Group { .. } => match (node.kind, rhs.is_empty()) {
                        (Kind::Plain, empty) => (!empty).to_string(),
                        (_, true) => "None".into(),
                        (_, false) => {
                            let alternative = node
                                .alternatives
                                .iter()
                                .find(|a| a.production == p)
                                .expect("a production that is not empty");
                            let inner = self.build(node, alternative, &mut takes);
                            match node.optional {
                                true => format!("Some({inner})"),
                                false => inner,
                            }
                        }
                    },
                };
                let _ = writeln!(arms, "                // {}", grammar.production_text(p));
                let _ = writeln!(arms, "                {p} => {{");
                takes.sort_by_key(|(element, _)| *element);
                let mut at = 0;
                for (element, ty) in &takes {
                    for _ in at..*element {
                        arms.push_str("                    c.next();\n");
                    }
                    let _ = writeln!(
                        arms,
                        "                    let a{element} = take!(c, {});",
                        slot(ty)
                    );
                    at = element + 1;
                }
                let _ = writeln!(
                    arms,
                    "                    Slot::{result}({value})\n                }}"
                );
            }
        }

        let mut out = String::from(
            "\n/// The typed syntax tree of the grammar, and the actions that build it.\n\
             #[allow(dead_code, unused_variables, unused_mut, unused_macros)]\n\
             #[allow(non_camel_case_types, non_snake_case)]\n\
             #[allow(clippy::all)]\n\
             pub mod ast {\n\
             \x20   /// The text a node covers, as byte offsets into the input.\n\
             \x20   #[derive(Debug, Clone, Copy, PartialEq, Eq)]\n\
             \x20   pub struct Span {\n        pub start: u32,\n        pub end: u32,\n    }\n",
        );
        for node in self.nodes.iter() {
            if !node.reachable {
                continue;
            }
            let generics = if node.borrows { "<'i>" } else { "" };
            let fields =
                |out: &mut String, alternative: &Alternative, indent: &str, public: &str| {
                    let _ = writeln!(out, "{indent}{public}span: Span,");
                    for field in &alternative.fields {
                        let ty = self.ty(&field.ty, field.boxed);
                        let _ = writeln!(out, "{indent}{public}{}: {ty},", field.name);
                    }
                };
            match node.kind {
                Kind::Struct => {
                    let _ = writeln!(
                        out,
                        "\n    /// `{}`\n    #[derive(Debug, Clone, PartialEq)]\n    pub struct {}{generics} {{",
                        grammar.production_text(node.alternatives[0].production),
                        node.name
                    );
                    fields(&mut out, &node.alternatives[0], "        ", "pub ");
                    out.push_str("    }\n");
                }
                Kind::Enum => {
                    let _ = writeln!(
                        out,
                        "\n    #[derive(Debug, Clone, PartialEq)]\n    pub enum {}{generics} {{",
                        node.name
                    );
                    for alternative in &node.alternatives {
                        let _ = writeln!(
                            out,
                            "        /// `{}`",
                            grammar.production_text(alternative.production)
                        );
                        match &alternative.fields[..] {
                            [] => {
                                let _ = writeln!(out, "        {},", alternative.variant);
                            }
                            [field] if alternative.tuple => {
                                let ty = self.ty(&field.ty, field.boxed);
                                let _ = writeln!(out, "        {}({ty}),", alternative.variant);
                            }
                            _ => {
                                let _ = writeln!(out, "        {} {{", alternative.variant);
                                fields(&mut out, alternative, "            ", "");
                                out.push_str("        },\n");
                            }
                        }
                    }
                    out.push_str("    }\n");
                }
                Kind::Alias if node.ty != Ty::Nothing => {
                    let generics = if self.borrows(&node.ty) { "<'i>" } else { "" };
                    let _ = writeln!(
                        out,
                        "\n    /// `{}`\n    pub type {}{generics} = {};",
                        grammar.production_text(node.alternatives[0].production),
                        node.name,
                        self.ty(&node.ty, false)
                    );
                }
                Kind::Alias | Kind::Plain | Kind::Notation => {}
            }
        }

        out.push_str(
            "\n    /// A value on the parser's stack: one variant per type.\n    \
             #[doc(hidden)]\n    #[derive(Clone)]\n    pub enum Slot<'i> {\n        Nothing(()),\n        Text(&'i str),\n",
        );
        for (at, ty) in slots.iter().enumerate() {
            let _ = writeln!(out, "        V{at}({}),", self.ty(ty, false));
        }
        out.push_str(
            "    }\n\n    \
             macro_rules! take {\n        \
             ($children:ident, $slot:ident) => {\n            \
             match $children.next() {\n                \
             Some(Slot::$slot(value)) => value,\n                \
             _ => unreachable!(),\n            }\n        };\n    }\n\n    \
             /// The actions that build the tree.\n    \
             #[derive(Debug, Default)]\n    pub struct Builder;\n\n    \
             impl<'i> super::runtime::parser::Actions<'i> for Builder {\n        \
             type Value = Slot<'i>;\n\n        \
             #[inline]\n        \
             fn token(&mut self, _: super::runtime::lexer::Token, text: &'i str) -> Slot<'i> {\n            \
             Slot::Text(text)\n        }\n\n        \
             #[inline]\n        \
             fn reduce(\n            &mut self,\n            production: u16,\n            \
             start: u32,\n            end: u32,\n            \
             mut c: std::vec::Drain<'_, Slot<'i>>,\n        ) -> Slot<'i> {\n            \
             match production {\n",
        );
        out.push_str(&arms);
        out.push_str(
            "                _ => Slot::Nothing(()),\n            }\n        }\n    }\n\n    \
             /// Parse `input` into its syntax tree.\n",
        );
        let (generics, input) = match self.borrows(&self.root) {
            true => ("<'i>", "&'i str"),
            false => ("", "&str"),
        };
        let root = self.ty(&self.root, false);
        if glr {
            let _ = writeln!(
                out,
                "    pub fn parse{generics}(input: {input}) -> Result<{root}, super::runtime::parser::ParseError> {{\n        \
                 // Built while parsing; by way of a forest only where\n        \
                 // the input can be read in more than one way.\n        \
                 let first = match super::parse_with(input, &mut Builder)? {{\n            \
                 super::Parsed::One(value) => Some(value),\n            \
                 super::Parsed::Many(mut trees) => super::build_from(&mut trees, input, 0, &mut Builder),\n        \
                 }};\n        \
                 match first {{\n            \
                 Some(Slot::{root_slot}(value)) => Ok(value),\n            _ => unreachable!(),\n        }}\n    }}\n\n    \
                 /// The syntax tree numbered `index` of a forest (from 0, below\n    \
                 /// `Forest::solutions`). `None` if there is no such tree.\n    \
                 pub fn build{generics}(\n        forest: &mut super::Forest,\n        input: {input},\n        \
                 index: usize,\n    ) -> Option<{root}> {{\n        \
                 match super::build(forest, input, index, &mut Builder)? {{\n            \
                 Slot::{root_slot}(value) => Some(value),\n            _ => unreachable!(),\n        }}\n    }}\n}}",
            );
        } else {
            let _ = writeln!(
                out,
                "    pub fn parse{generics}(input: {input}) -> Result<{root}, super::runtime::parser::ParseError> {{\n        \
                 match super::runtime::parser::parse(&super::TABLES, input, &mut Builder)? {{\n            \
                 Slot::{root_slot}(value) => Ok(value),\n            _ => unreachable!(),\n        }}\n    }}\n}}",
            );
        }
        out
    }

    /// The expression that builds a production's value from its
    /// children `a<element>`, noting in `takes` which are needed.
    fn build(
        &self,
        node: &Node,
        alternative: &Alternative,
        takes: &mut Vec<(usize, Ty)>,
    ) -> String {
        let mut values = Vec::new();
        for field in &alternative.fields {
            let child = format!("a{}", field.element);
            let value = if field.ty != field.source {
                // `name?=Symbol`: whether it matched.
                match &field.source {
                    Ty::Option(_) => {
                        takes.push((field.element, field.source.clone()));
                        format!("{child}.is_some()")
                    }
                    Ty::Vec(_) => {
                        takes.push((field.element, field.source.clone()));
                        format!("!{child}.is_empty()")
                    }
                    _ => "true".into(),
                }
            } else {
                takes.push((field.element, field.source.clone()));
                match field.boxed {
                    true => boxing(&field.ty, &child),
                    false => child,
                }
            };
            values.push((field.name.as_str(), value));
        }
        let record = |path: String| {
            let mut out = format!("{path} {{ span: Span {{ start, end }}");
            for (name, value) in &values {
                let _ = write!(out, ", {name}: {value}");
            }
            out + " }"
        };
        match node.kind {
            Kind::Alias => values.remove(0).1,
            Kind::Struct => record(node.name.clone()),
            Kind::Enum => {
                let path = format!("{}::{}", node.name, alternative.variant);
                match &values[..] {
                    [] => path,
                    [(_, value)] if alternative.tuple => format!("{path}({value})"),
                    _ => record(path),
                }
            }
            Kind::Plain | Kind::Notation => unreachable!("built where the notation is"),
        }
    }
}

/// `value`, with the named type inside `ty` put in a `Box`.
fn boxing(ty: &Ty, value: &str) -> String {
    match ty {
        Ty::Option(inner) => format!("{value}.map(|x| {})", boxing(inner, "x")),
        Ty::Named(_) => format!("Box::new({value})"),
        _ => value.to_string(),
    }
}
