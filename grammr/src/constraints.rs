// SPDX-License-Identifier: Apache-2.0

//! The `constraints` section of a grammar, decided by claimr.
//!
//! A grammar may end in a section of clauses and constraints about
//! itself, in [claimr](https://github.com/a1v0lut10n/claimr)'s language:
//!
//! ```text
//! Expr: Expr '+' Expr {Add}
//!     | Expr '*' Expr {Mul}
//!     | Number;
//!
//! terminals
//! Number: /\d+/;
//!
//! constraints
//! { prio(Mul) > prio(Add) }.
//! assoc(P, left) :- production(P, Expr).
//! ```
//!
//! With the section, a production's priority is no longer a number
//! every production has, but an unknown, `prio(P)`, about which only
//! what the constraints entail is known. The table builder
//! (`crate::table`) resolves a conflict by priority only if they order
//! the two productions: `prio(Mul) > prio(Add)` holds when adding its
//! negation to the constraints leaves them without a solution. Two
//! productions they do not order stay a conflict, reported with the
//! pair, where a default number would have decided silently.
//!
//! # Names
//!
//! A production is called by [`Grammar::production_names`]: its kind,
//! its rule's name if it is alone in the rule, or `'Expr#2'` (quoted,
//! as claimr wants a name that is not a plain one).
//!
//! In claimr a capitalised name is a variable, and the symbols of a
//! grammar are capitalised. Here **a capitalised name that is a
//! terminal, a rule or a production of the grammar is that symbol**, a
//! constant; any other is a variable. So that a misspelt symbol is not
//! taken for a variable in silence, a variable has to occur twice in
//! its clause (`_` is the variable that does not), and a constraint
//! outside a rule has none.
//!
//! # What the grammar says
//!
//! The section is read together with facts about the grammar:
//!
//! - `rule(N)` and `terminal(T)`: its rules and its terminals;
//! - `production(P, N)`: the production `P` is of the rule `N`;
//! - `rhs(P, <A, B, C>)`: the symbols of its right-hand side, as the
//!   grammar has them once its notation is resolved (`Item*` is a
//!   nonterminal of its own);
//! - `{ prio(P) = n }` for a production whose braces state a priority,
//!   on itself or on its rule;
//! - `assoc(S, left)` or `assoc(S, right)` for a production or a
//!   terminal whose braces state an associativity.
//!
//! A priority is a number: between two of them `=` and `!=` are
//! equality of the numbers, as `<` and `>` are their order, where
//! claimr alone would compare the two terms.
//!
//! So `{1, left}` goes on meaning what it meant, among productions
//! that state numbers. A production that states none has no priority
//! but by the constraints.
//!
//! # Associativity
//!
//! Associativity is asked where two priorities are equal: `assoc(S,
//! left)`, `assoc(S, right)` and `assoc(S, none)`, as queries of the
//! clauses, of the terminal first and then of the production. `none`
//! is neither: the table is left with no action there, and
//! `a < b < c` is a syntax error at the second `<`.
//!
//! # Relations by rule
//!
//! A constraint outside a rule names its productions one by one. Two
//! predicates say the same of many: every solution of `above(P, Q)`
//! is `prio(P) > prio(Q)`, and every one of `level(P, Q)` is
//! `prio(P) = prio(Q)`.
//!
//! ```text
//! above(P, Q) :- production(P, Product), production(Q, Sum).
//! level(P, Q) :- production(P, R), production(Q, R).
//! ```
//!
//! A third says that two productions are not ordered, on purpose:
//! every solution of `apart(P, Q)` is a pair that does not mix. Where
//! the two meet, the table is left with no action, as with
//! `assoc(S, none)`: `a & b == c` is a syntax error, and
//! `(a & b) == c` is what its author has to write. A pair cannot be
//! apart and ordered by the constraints.
//!
//! # Checks
//!
//! A query in the section is a check: it has a solution, or the
//! grammar is refused, with claimr's account of why it found none.
//!
//! ```text
//! ?- \+ rhs(_, <>).      % no production is empty
//! ```

use crate::grammar::{Associativity, Grammar, GrammarError, Origin, Span};
use claimr::{
    ArithOp, Atom, Clause, Constraint, ConstraintExpr, Expr, Goal, Number, Program, RelOp,
};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// What a query of the section's clauses may take: enough for any
/// grammar's worth of facts, and an end to a recursion that has none.
const STEP_LIMIT: u64 = 100_000;

/// How much of claimr's account of a check that fails is shown.
const FAILURE_LINES: usize = 12;

/// The order of a grammar's productions by its `constraints` section.
pub struct Order {
    /// The section's clauses, the grammar's symbols resolved in them,
    /// and the grammar's facts.
    clauses: Vec<(Clause, claimr::Span)>,
    /// [`Grammar::production_names`].
    names: Vec<String>,
    /// The terminals' names.
    terminals: Vec<String>,
    /// The productions a constraint names the priority of: any other
    /// is not ordered with anything.
    constrained: BTreeSet<String>,
    /// The pairs of productions said to be apart, each both ways.
    apart: BTreeSet<(String, String)>,
    /// Whether a clause defines `assoc/2`.
    associates: bool,
    compared: HashMap<(usize, usize), Option<Ordering>>,
    /// By name: of a production or of a terminal.
    associativity: HashMap<String, Associativity>,
    /// Of the section's text in the grammar: where an error without a
    /// place of its own is reported.
    section: Span,
    /// The first error of a query. The table builder goes on without
    /// an answer and asks at its end ([`Order::finish`]).
    error: Option<GrammarError>,
}

impl Order {
    /// Read the grammar's `constraints` section, which it must have.
    pub fn new(grammar: &Grammar) -> Result<Order, GrammarError> {
        let section = grammar.constraints.as_ref().expect("a constraints section");
        let text = &section.text;
        let parsed = claimr::parse_program_spanned(text).map_err(|error| GrammarError {
            message: format!("in the constraints: {}", error.message),
            span: error.offset.map(|offset| Span {
                start: offset as u32,
                end: offset as u32,
            }),
            line_column: error
                .line
                .zip(error.column)
                .map(|(line, column)| (line as u32, column as u32)),
        })?;

        let names = grammar.production_names();
        let rules = grammar.nonterminals.iter();
        let rules = rules.filter(|n| n.origin == Origin::Rule).map(|n| &n.name);
        let mut symbols: BTreeSet<&str> = rules.map(String::as_str).collect();
        symbols.extend(grammar.terminals.iter().map(|t| t.name.as_str()));
        symbols.extend(names.iter().map(String::as_str));
        let ambiguous = grammar.ambiguous_production_names();
        let resolver = Resolver {
            symbols: &symbols,
            ambiguous: &ambiguous,
        };

        let mut clauses = Vec::with_capacity(parsed.len());
        // The section's queries: checks, asked once all else is read.
        let mut checks = Vec::new();
        let mut constrained = BTreeSet::new();
        for (mut clause, span) in parsed {
            resolver
                .clause(&mut clause)
                .map_err(|message| at(span, message))?;
            if matches!(clause, Clause::Query(_)) {
                checks.push((clause, span));
                continue;
            }
            if let Clause::ConstraintFact(constraints) = &clause {
                for constraint in &constraints.terms {
                    prioritised(&constraint.left, &mut constrained);
                    prioritised(&constraint.right, &mut constrained);
                }
            }
            clauses.push((clause, span));
        }

        // What the grammar says, each fact at its rule's name.
        let place = |offset: u32| {
            let before = &text[..(offset as usize).min(text.len())];
            claimr::Span {
                line: before.matches('\n').count() + 1,
                column: before.rsplit('\n').next().unwrap_or("").chars().count() + 1,
                offset: offset as usize,
            }
        };
        let constant = |name: &str| Expr::Ident(name.to_string());
        let fact = |name: &str, args: Vec<Expr>| {
            Clause::Fact(Atom {
                name: name.to_string(),
                args,
            })
        };
        let side = |associativity: Associativity| match associativity {
            Associativity::None => None,
            Associativity::Left => Some("left"),
            Associativity::Right => Some("right"),
            Associativity::NonAssociative => Some("none"),
        };
        for rule in grammar.nonterminals.iter() {
            if rule.origin == Origin::Rule {
                let span = place(rule.span.start);
                clauses.push((fact("rule", vec![constant(&rule.name)]), span));
            }
        }
        for terminal in &grammar.terminals {
            let span = place(terminal.span.start);
            clauses.push((fact("terminal", vec![constant(&terminal.name)]), span));
            if let Some(side) = side(terminal.associativity) {
                let associates = vec![constant(&terminal.name), constant(side)];
                clauses.push((fact("assoc", associates), span));
            }
        }
        for (production, name) in grammar.productions.iter().zip(&names) {
            let rule = &grammar.nonterminals[production.nonterminal];
            let span = place(rule.span.start);
            let of = vec![constant(name), constant(&rule.name)];
            clauses.push((fact("production", of), span));
            let symbols = production.rhs.iter();
            let symbols = symbols.map(|element| constant(grammar.symbol_name(element.symbol)));
            let symbols = Expr::List {
                items: symbols.collect(),
                tail: None,
            };
            clauses.push((fact("rhs", vec![constant(name), symbols]), span));
            if production.priority_stated {
                let stated = Constraint {
                    left: prio(name),
                    op: RelOp::Eq,
                    right: Expr::Number(Number::from(production.priority)),
                };
                let stated = ConstraintExpr {
                    terms: vec![stated],
                };
                clauses.push((Clause::ConstraintFact(stated), span));
                constrained.insert(name.clone());
            }
            if let Some(side) = side(production.associativity) {
                let associates = vec![constant(name), constant(side)];
                clauses.push((fact("assoc", associates), span));
            }
        }
        // Where the clauses of a predicate begin, if it has any.
        let defined = |clauses: &[(Clause, claimr::Span)], name: &str| {
            clauses.iter().find_map(|(clause, span)| {
                let (Clause::Fact(head)
                | Clause::Rule { head, .. }
                | Clause::ConstraintRule { head, .. }
                | Clause::Implication { head, .. }) = clause
                else {
                    return None;
                };
                (head.name == name && head.args.len() == 2).then_some(*span)
            })
        };
        let associates = defined(&clauses, "assoc").is_some();

        let section = section.span;
        let refused = |error: claimr::EvalError| match error.span() {
            Some(span) => at(span, error.to_string()),
            None => GrammarError {
                message: format!("in the constraints: {error}"),
                span: Some(section),
                line_column: None,
            },
        };
        let all = |clauses: &[(Clause, claimr::Span)], more: &[(Clause, claimr::Span)]| {
            let mut all = clauses.to_vec();
            all.extend_from_slice(more);
            all
        };
        // The clauses and the checks on their own: do they compile,
        // and is every predicate they call defined?
        let program = Program::compile_spanned(&all(&clauses, &checks)).map_err(refused)?;
        if let Some(call) = program.undefined().first() {
            let message = format!(
                "`{}/{}` is called and not defined, in `{}`",
                call.name, call.arity, call.clause
            );
            return Err(match call.span {
                Some(span) => at(span, message),
                None => GrammarError {
                    message: format!("in the constraints: {message}"),
                    span: Some(section),
                    line_column: None,
                },
            });
        }

        // Relations by rule: every solution of `above(P, Q)` says
        // `prio(P) > prio(Q)`, every one of `level(P, Q)` that the two
        // are equal.
        let mut apart = BTreeSet::new();
        let relations = [
            ("above", Some(RelOp::Gt)),
            ("level", Some(RelOp::Eq)),
            ("apart", None),
        ];
        for (relation, op) in relations {
            let Some(span) = defined(&clauses, relation) else {
                continue;
            };
            let variable = |name: &str| Expr::Var(name.to_string());
            let query = Clause::Query(vec![Goal::Atom(Atom {
                name: relation.to_string(),
                args: vec![variable("P"), variable("Q")],
            })]);
            let program =
                Program::compile_spanned(&all(&clauses, &[(query, span)])).map_err(refused)?;
            let query = program.queries().last().expect("the query");
            let mut solutions = program.solve(query).with_step_limit(STEP_LIMIT);
            let mut pairs: BTreeSet<(String, String)> = BTreeSet::new();
            for answer in solutions.by_ref() {
                let production = |variable: &str| match answer.binding(variable) {
                    Some(claimr::Term::Atom(name)) if names.contains(name) => Ok(name.clone()),
                    Some(other) => Err(at(
                        span,
                        format!("`{relation}` holds of `{other}`, which is no production"),
                    )),
                    None => Err(at(
                        span,
                        format!(
                            "`{relation}` holds of anything: `{variable}` is not bound to a \
                             production in a solution of `{relation}(P, Q)`"
                        ),
                    )),
                };
                pairs.insert((production("P")?, production("Q")?));
            }
            if let Some(error) = solutions.error() {
                return Err(at(span, format!("{}: {error}", query.text())));
            }
            // Apart is no constraint: it is what the table builder is
            // told where the constraints order nothing.
            let Some(op) = op else {
                for (one, other) in pairs {
                    if one == other {
                        let message = format!(
                            "`{one}` is apart from itself: say `assoc({one}, none)` for a \
                             production that does not follow itself"
                        );
                        return Err(at(span, message));
                    }
                    apart.insert((other.clone(), one.clone()));
                    apart.insert((one, other));
                }
                continue;
            };
            for (above, below) in pairs {
                // Equality as arithmetic: see `Resolver::constraints`.
                let (left, right) = match op {
                    RelOp::Eq => (
                        Expr::Binary {
                            op: ArithOp::Sub,
                            left: Box::new(prio(&above)),
                            right: Box::new(prio(&below)),
                        },
                        Expr::Number(Number::from(0u32)),
                    ),
                    _ => (prio(&above), prio(&below)),
                };
                let terms = vec![Constraint { left, op, right }];
                clauses.push((Clause::ConstraintFact(ConstraintExpr { terms }), span));
                constrained.extend([above, below]);
            }
        }

        // The checks: each has a solution, or the grammar is refused
        // with why claimr found none.
        let program = Program::compile_spanned(&all(&clauses, &checks)).map_err(refused)?;
        for (query, (_, span)) in program.queries().iter().zip(&checks) {
            let mut solutions = program.solve(query);
            solutions = solutions.with_step_limit(STEP_LIMIT).with_explanations();
            if solutions.next().is_some() {
                continue;
            }
            let mut message = match solutions.error() {
                Some(error) => format!("{}: {error}", query.text()),
                None => format!("the check does not hold: {}", query.text()),
            };
            let why = solutions.failure().map(|failure| failure.lines());
            for line in why.unwrap_or_default().iter().take(FAILURE_LINES) {
                message.push_str("\n  ");
                message.push_str(line);
            }
            return Err(at(*span, message));
        }

        Ok(Order {
            clauses,
            names,
            terminals: grammar.terminals.iter().map(|t| t.name.clone()).collect(),
            constrained,
            apart,
            associates,
            compared: HashMap::new(),
            associativity: HashMap::new(),
            section,
            error: None,
        })
    }

    /// The priority of the production `p` against that of `q`, if the
    /// constraints entail one: `Greater` when they have no solution
    /// with `prio(p) <= prio(q)`, and so on. `None`: they leave more
    /// than one open.
    pub fn compare(&mut self, p: usize, q: usize) -> Option<Ordering> {
        if p == q {
            return Some(Ordering::Equal);
        }
        if let Some(&known) = self.compared.get(&(p, q)) {
            return known;
        }
        let constrained = |p: usize| self.constrained.contains(&self.names[p]);
        let order = if constrained(p) && constrained(q) {
            let (left, right) = (&self.names[p], &self.names[q]);
            let possible = |op: RelOp| {
                let constraint = Constraint {
                    left: prio(left),
                    op,
                    right: prio(right),
                };
                Goal::Constraint(ConstraintExpr {
                    terms: vec![constraint],
                })
            };
            let ops = [RelOp::Le, RelOp::Ge, RelOp::Lt, RelOp::Gt];
            match self.ask(ops.map(possible).to_vec())[..] {
                [false, ..] => Some(Ordering::Greater),
                [_, false, ..] => Some(Ordering::Less),
                [_, _, false, false] => Some(Ordering::Equal),
                _ => None,
            }
        } else {
            None
        };
        self.compared.insert((p, q), order);
        self.compared.insert((q, p), order.map(Ordering::reverse));
        if order.is_some() && self.apart(p, q) {
            let (p, q) = (&self.names[p], &self.names[q]);
            self.fail(format!(
                "in the constraints: `{p}` and `{q}` are apart, and the constraints order them"
            ));
        }
        order
    }

    /// Whether the two productions are said to be apart: a solution of
    /// `apart(p, q)` or of `apart(q, p)`.
    pub fn apart(&mut self, p: usize, q: usize) -> bool {
        // Most grammars say it of nothing.
        !self.apart.is_empty()
            && self
                .apart
                .contains(&(self.names[p].clone(), self.names[q].clone()))
    }

    /// How the production associates: which of `assoc(p, left)`,
    /// `assoc(p, right)` and `assoc(p, none)` follows from the clauses.
    /// More than one is an error.
    pub fn associativity(&mut self, p: usize) -> Associativity {
        self.associates(self.names[p].clone())
    }

    /// How the terminal associates, by the same clauses.
    pub fn terminal_associativity(&mut self, t: usize) -> Associativity {
        self.associates(self.terminals[t].clone())
    }

    fn associates(&mut self, name: String) -> Associativity {
        if !self.associates {
            return Associativity::None;
        }
        if let Some(&known) = self.associativity.get(&name) {
            return known;
        }
        let side = |side: &str| {
            Goal::Atom(Atom {
                name: "assoc".to_string(),
                args: vec![Expr::Ident(name.clone()), Expr::Ident(side.to_string())],
            })
        };
        let sides = [
            ("left", Associativity::Left),
            ("right", Associativity::Right),
            ("none", Associativity::NonAssociative),
        ];
        let answers = self.ask(sides.iter().map(|(word, _)| side(word)).collect());
        let held: Vec<_> = sides
            .iter()
            .zip(answers)
            .filter(|(_, held)| *held)
            .collect();
        let associativity = match held[..] {
            [] => Associativity::None,
            [((_, associativity), _)] => *associativity,
            [((first, _), _), ((second, _), _), ..] => {
                self.fail(format!(
                    "in the constraints: `{name}` associates both {first} and {second}"
                ));
                Associativity::None
            }
        };
        self.associativity.insert(name, associativity);
        associativity
    }

    /// The first error a query ran into, if any did.
    pub fn finish(self) -> Result<(), GrammarError> {
        self.error.map_or(Ok(()), Err)
    }

    /// For each goal, whether it has a solution as a query of the
    /// clauses. A query that fails with an error has none, and the
    /// error is kept.
    fn ask(&mut self, goals: Vec<Goal>) -> Vec<bool> {
        let nowhere = claimr::Span {
            line: 0,
            column: 0,
            offset: 0,
        };
        let count = goals.len();
        let mut clauses = self.clauses.clone();
        clauses.extend(
            goals
                .into_iter()
                .map(|goal| (Clause::Query(vec![goal]), nowhere)),
        );
        let program = match Program::compile_spanned(&clauses) {
            Ok(program) => program,
            Err(error) => {
                self.fail(format!("in the constraints: {error}"));
                return vec![false; count];
            }
        };
        let mut answers = Vec::with_capacity(count);
        let mut failed = None;
        for query in program.queries() {
            let mut solutions = program.solve(query).with_step_limit(STEP_LIMIT);
            answers.push(solutions.next().is_some());
            if let Some(error) = solutions.error() {
                failed.get_or_insert(format!("in the constraints, {}: {error}", query.text()));
            }
        }
        if let Some(message) = failed {
            self.fail(message);
        }
        answers
    }

    fn fail(&mut self, message: String) {
        self.error.get_or_insert(GrammarError {
            message,
            span: Some(self.section),
            line_column: None,
        });
    }
}

/// An error at a clause of the section. The section's text is the
/// grammar's with what comes before blanked, so the place is the
/// grammar's.
fn at(span: claimr::Span, message: String) -> GrammarError {
    GrammarError {
        message: format!("in the constraints: {message}"),
        span: Some(Span {
            start: span.offset as u32,
            end: span.offset as u32,
        }),
        line_column: Some((span.line as u32, span.column as u32)),
    }
}

/// `prio(name)`: the priority of a production, an unknown of claimr's
/// linear constraints.
fn prio(name: &str) -> Expr {
    Expr::Atom(Box::new(Atom {
        name: "prio".to_string(),
        args: vec![Expr::Ident(name.to_string())],
    }))
}

/// The names in `prio(name)` terms of an expression.
fn prioritised(expr: &Expr, names: &mut BTreeSet<String>) {
    match expr {
        Expr::Atom(atom) => {
            if let ("prio", [Expr::Ident(name)]) = (atom.name.as_str(), &atom.args[..]) {
                names.insert(name.clone());
            }
            for arg in &atom.args {
                prioritised(arg, names);
            }
        }
        Expr::Neg(inner) | Expr::Len(inner) => prioritised(inner, names),
        Expr::Binary { left, right, .. } | Expr::Concat(left, right) => {
            prioritised(left, names);
            prioritised(right, names);
        }
        Expr::List { items, tail } => {
            for item in items.iter().chain(tail.as_deref()) {
                prioritised(item, names);
            }
        }
        Expr::Var(_) | Expr::Number(_) | Expr::Ident(_) | Expr::Comprehension { .. } => {}
    }
}

/// Makes the grammar's symbols constants in a clause, and holds what
/// is left a variable to occurring twice.
struct Resolver<'a> {
    symbols: &'a BTreeSet<&'a str>,
    ambiguous: &'a [String],
}

impl Resolver<'_> {
    fn clause(&self, clause: &mut Clause) -> Result<(), String> {
        // The variables left in the clause, with how often each occurs.
        let mut variables: BTreeMap<String, usize> = BTreeMap::new();
        let seen = &mut variables;
        match clause {
            Clause::Fact(head) => self.atom(head, seen)?,
            Clause::Rule { head, body } | Clause::ConstraintRule { head, body } => {
                self.atom(head, seen)?;
                self.goals(body, seen)?;
            }
            Clause::ConstraintFact(constraints) => self.constraints(constraints, seen)?,
            Clause::Implication { constraint, head } => {
                self.constraints(constraint, seen)?;
                self.atom(head, seen)?;
            }
            Clause::Query(goals) => self.goals(goals, seen)?,
            Clause::Directive { .. } => {}
        }
        let fact = matches!(clause, Clause::ConstraintFact(_));
        for (name, &count) in &variables {
            if fact {
                return Err(format!(
                    "`{name}` is not a terminal, a rule or a production of the grammar, \
                     and a constraint outside a rule has no variables"
                ));
            }
            if count == 1 {
                return Err(format!(
                    "`{name}` is not a terminal, a rule or a production of the grammar; \
                     as a variable it occurs once in its clause (write `_` for a variable \
                     that is not used again)"
                ));
            }
        }
        Ok(())
    }

    fn goals(&self, goals: &mut [Goal], seen: &mut BTreeMap<String, usize>) -> Result<(), String> {
        for goal in goals {
            match goal {
                Goal::Atom(atom) => self.atom(atom, seen)?,
                Goal::Constraint(constraints) => self.constraints(constraints, seen)?,
                Goal::Or(left, right) => {
                    self.goals(left, seen)?;
                    self.goals(right, seen)?;
                }
                Goal::IfThenElse { cond, then, els } => {
                    self.goals(cond, seen)?;
                    self.goals(then, seen)?;
                    if let Some(els) = els {
                        self.goals(els, seen)?;
                    }
                }
                Goal::Not(inner) => self.goals(inner, seen)?,
            }
        }
        Ok(())
    }

    fn constraints(
        &self,
        constraints: &mut ConstraintExpr,
        seen: &mut BTreeMap<String, usize>,
    ) -> Result<(), String> {
        for constraint in &mut constraints.terms {
            self.expr(&mut constraint.left, seen)?;
            self.expr(&mut constraint.right, seen)?;
            // Between two terms claimr's `=` and `!=` are of the terms,
            // and `prio(Add)` is not the term `prio(Sub)`. Between two
            // priorities they are meant of the numbers: `left - right`
            // against 0 says that.
            let priority = |expr: &Expr| matches!(expr, Expr::Atom(atom) if atom.name == "prio");
            let of_terms = matches!(constraint.op, RelOp::Eq | RelOp::Neq);
            if of_terms && priority(&constraint.left) && priority(&constraint.right) {
                let zero = Expr::Number(Number::from(0u32));
                let right = std::mem::replace(&mut constraint.right, zero);
                let left = std::mem::replace(&mut constraint.left, Expr::Ident(String::new()));
                constraint.left = Expr::Binary {
                    op: ArithOp::Sub,
                    left: Box::new(left),
                    right: Box::new(right),
                };
            }
        }
        Ok(())
    }

    fn atom(&self, atom: &mut Atom, seen: &mut BTreeMap<String, usize>) -> Result<(), String> {
        atom.args
            .iter_mut()
            .try_for_each(|arg| self.expr(arg, seen))
    }

    fn expr(&self, expr: &mut Expr, seen: &mut BTreeMap<String, usize>) -> Result<(), String> {
        match expr {
            Expr::Var(name) if name == "_" => {}
            Expr::Var(name) => {
                if self.ambiguous.contains(name) {
                    return Err(format!(
                        "`{name}` is the kind of more than one production: call the one \
                         meant by its rule and place, as in `'Expr#2'`"
                    ));
                }
                if self.symbols.contains(name.as_str()) {
                    *expr = Expr::Ident(std::mem::take(name));
                } else {
                    *seen.entry(name.clone()).or_default() += 1;
                }
            }
            Expr::Number(_) | Expr::Ident(_) => {}
            Expr::Atom(atom) => self.atom(atom, seen)?,
            Expr::Neg(inner) | Expr::Len(inner) => self.expr(inner, seen)?,
            Expr::Binary { left, right, .. } | Expr::Concat(left, right) => {
                self.expr(left, seen)?;
                self.expr(right, seen)?;
            }
            Expr::List { items, tail } => {
                for item in items {
                    self.expr(item, seen)?;
                }
                if let Some(tail) = tail {
                    self.expr(tail, seen)?;
                }
            }
            Expr::Comprehension { template, body } => {
                self.expr(template, seen)?;
                self.goals(body, seen)?;
            }
        }
        Ok(())
    }
}
