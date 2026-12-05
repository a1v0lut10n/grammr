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
//! - `production(P, N)`: the production `P` is of the rule `N`;
//! - `{ prio(P) = n }` for a production whose braces state a priority,
//!   on itself or on its rule;
//! - `assoc(P, left)` or `assoc(P, right)` for one whose braces state
//!   an associativity.
//!
//! A priority is a number: between two of them `=` and `!=` are
//! equality of the numbers, as `<` and `>` are their order, where
//! claimr alone would compare the two terms.
//!
//! So `{1, left}` goes on meaning what it meant, among productions
//! that state numbers. A production that states none has no priority
//! but by the constraints.
//!
//! Associativity is asked where two priorities are equal: `assoc(P,
//! left)` and `assoc(P, right)`, as queries of the clauses.

use crate::grammar::{Associativity, Grammar, GrammarError, Origin, Span};
use claimr::{
    ArithOp, Atom, Clause, Constraint, ConstraintExpr, Expr, Goal, Number, Program, RelOp,
};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// What a query of the section's clauses may take: enough for any
/// grammar's worth of facts, and an end to a recursion that has none.
const STEP_LIMIT: u64 = 100_000;

/// The order of a grammar's productions by its `constraints` section.
pub struct Order {
    /// The section's clauses, the grammar's symbols resolved in them,
    /// and the grammar's facts.
    clauses: Vec<(Clause, claimr::Span)>,
    /// [`Grammar::production_names`].
    names: Vec<String>,
    /// The productions a constraint names the priority of: any other
    /// is not ordered with anything.
    constrained: BTreeSet<String>,
    /// Whether a clause defines `assoc/2`.
    associates: bool,
    compared: HashMap<(usize, usize), Option<Ordering>>,
    associativity: HashMap<usize, Associativity>,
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
        let mut constrained = BTreeSet::new();
        for (mut clause, span) in parsed {
            resolver
                .clause(&mut clause)
                .map_err(|message| at(span, message))?;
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
        for (production, name) in grammar.productions.iter().zip(&names) {
            let rule = &grammar.nonterminals[production.nonterminal];
            let span = place(rule.span.start);
            let of = vec![constant(name), constant(&rule.name)];
            clauses.push((fact("production", of), span));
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
            let side = match production.associativity {
                Associativity::None => continue,
                Associativity::Left => "left",
                Associativity::Right => "right",
            };
            let associates = vec![constant(name), constant(side)];
            clauses.push((fact("assoc", associates), span));
        }
        let associates = clauses.iter().any(|(clause, _)| {
            let (Clause::Fact(head)
            | Clause::Rule { head, .. }
            | Clause::ConstraintRule { head, .. }
            | Clause::Implication { head, .. }) = clause
            else {
                return false;
            };
            head.name == "assoc" && head.args.len() == 2
        });

        // The clauses on their own: do they compile, and is every
        // predicate they call defined?
        let section = section.span;
        let program = Program::compile_spanned(&clauses).map_err(|error| match error.span() {
            Some(span) => at(span, error.to_string()),
            None => GrammarError {
                message: format!("in the constraints: {error}"),
                span: Some(section),
                line_column: None,
            },
        })?;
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

        Ok(Order {
            clauses,
            names,
            constrained,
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
        order
    }

    /// How the production associates: whether `assoc(p, left)` or
    /// `assoc(p, right)` follows from the clauses. Both is an error.
    pub fn associativity(&mut self, p: usize) -> Associativity {
        if !self.associates {
            return Associativity::None;
        }
        if let Some(&known) = self.associativity.get(&p) {
            return known;
        }
        let name = self.names[p].clone();
        let side = |side: &str| {
            Goal::Atom(Atom {
                name: "assoc".to_string(),
                args: vec![Expr::Ident(name.clone()), Expr::Ident(side.to_string())],
            })
        };
        let associativity = match self.ask(vec![side("left"), side("right")])[..] {
            [true, true] => {
                self.fail(format!(
                    "in the constraints: `{name}` associates both left and right"
                ));
                Associativity::None
            }
            [true, _] => Associativity::Left,
            [_, true] => Associativity::Right,
            _ => Associativity::None,
        };
        self.associativity.insert(p, associativity);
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
            Clause::Query(_) => {
                return Err("a query has no meaning in a grammar's constraints".to_string());
            }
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
