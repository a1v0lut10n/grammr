// SPDX-License-Identifier: Apache-2.0

//! One timed, verified reader per parser.
//!
//! Each case parses the text once and stops the clock before anything
//! else happens: the result is inspected and dropped outside the timed
//! region. What a parser builds differs (see [`Case::result`]), so compare
//! like with like: the tree-building cases with each other, and colap's
//! model as the cost a colap user pays on top.

use crate::ledger::Format;
use colap::cola_actions::{Entity, FieldValue, Item, Scalar};
use rustemo::Parser as _;
use std::hint::black_box;
use std::time::{Duration, Instant};

/// What a reading added up to; compared with [`crate::ledger::expected`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    pub claims: usize,
    pub fields: usize,
    /// `None` where the case does not read values back.
    pub weight_sum: Option<u64>,
}

#[derive(Debug, Clone, Copy)]
pub struct Reading {
    pub elapsed: Duration,
    pub summary: Summary,
}

pub struct Case {
    pub format: Format,
    /// The parser, with the generator behind it where there is one.
    pub parser: &'static str,
    /// What the timed region produces.
    pub result: &'static str,
    pub read: fn(&str) -> Result<Reading, String>,
}

pub fn cases() -> Vec<Case> {
    vec![
        Case {
            format: Format::Cola,
            parser: "colap 0.5.0 (rustemo 0.9.1)",
            result: "AST",
            read: colap_ast,
        },
        Case {
            format: Format::Cola,
            parser: "colap 0.5.0 (rustemo 0.9.1)",
            result: "AST + model",
            read: colap_model,
        },
        Case {
            format: Format::Json,
            parser: "serde_json",
            result: "Value tree",
            read: json_value,
        },
        Case {
            format: Format::Json,
            parser: "rustemo 0.9.1 (JSON example)",
            result: "AST",
            read: rustemo_json_ast,
        },
        Case {
            format: Format::Yaml,
            parser: "serde_yaml",
            result: "Value tree",
            read: yaml_value,
        },
        Case {
            format: Format::Toml,
            parser: "toml",
            result: "Table tree",
            read: toml_table,
        },
    ]
}

/// The generated parser alone: text to AST, no model.
fn colap_ast(text: &str) -> Result<Reading, String> {
    let parser = colap::cola::ColaParser::new();
    let start = Instant::now();
    let ast = black_box(parser.parse(black_box(text)));
    let elapsed = start.elapsed();
    let ast = ast.map_err(|e| e.to_string())?;

    let mut summary = Summary {
        claims: 0,
        fields: 0,
        weight_sum: Some(0),
    };
    let ledger = match ast.as_deref() {
        Some([Entity::PluralEntity(ledger)]) => ledger,
        _ => return Err("expected one plural entity".into()),
    };
    for item in ledger.entity_definition.iter().flatten() {
        let Item::Entity(claim) = item else {
            return Err("field at ledger level".into());
        };
        let Entity::SingularEntity(claim) = claim.as_ref() else {
            return Err("claim is not a singular entity".into());
        };
        summary.claims += 1;
        for item in claim.entity_definition.iter().flatten() {
            let (Item::Field1(field) | Item::Field2(field)) = item else {
                continue;
            };
            summary.fields += 1;
            if field.identifier.as_str() == "weight" {
                let FieldValue::Scalar(Scalar::Number(n)) = &field.field_value else {
                    return Err("weight is not a number".into());
                };
                let n: u64 = n.parse().map_err(|_| "weight is not an integer")?;
                summary.weight_sum = summary.weight_sum.map(|s| s + n);
            }
        }
    }
    Ok(Reading { elapsed, summary })
}

/// What a colap user calls: text to AST to model.
fn colap_model(text: &str) -> Result<Reading, String> {
    let start = Instant::now();
    let parsed = black_box(colap::parse_cola_str(black_box(text), None));
    let elapsed = start.elapsed();
    let model = parsed.map_err(|e| e.to_string())?.model;

    let claims = model
        .find_entity_by_path("claims")
        .and_then(|id| model.get_node(id))
        .ok_or("no `claims` entity")?;
    let claims = claims.borrow();
    let fields = claims
        .children
        .iter()
        .filter_map(|&id| model.get_node(id))
        .map(|node| node.borrow().fields.len())
        .sum();
    Ok(Reading {
        elapsed,
        summary: Summary {
            claims: claims.children.len(),
            fields,
            weight_sum: None,
        },
    })
}

fn json_value(text: &str) -> Result<Reading, String> {
    let start = Instant::now();
    let value = black_box(serde_json::from_str::<serde_json::Value>(black_box(text)));
    let elapsed = start.elapsed();
    let value = value.map_err(|e| e.to_string())?;

    let claims = value
        .get("claims")
        .and_then(|c| c.as_object())
        .ok_or("no `claims` object")?;
    let mut summary = Summary {
        claims: claims.len(),
        fields: 0,
        weight_sum: Some(0),
    };
    for claim in claims.values() {
        let claim = claim.as_object().ok_or("claim is not an object")?;
        summary.fields += claim.values().filter(|v| !v.is_object()).count();
        let weight = claim.get("weight").and_then(|w| w.as_u64());
        summary.weight_sum = Some(summary.weight_sum.unwrap_or(0) + weight.ok_or("no weight")?);
    }
    Ok(Reading { elapsed, summary })
}

/// The same JSON text through a rustemo-generated parser: rustemo's own
/// JSON example grammar, default settings, default actions.
fn rustemo_json_ast(text: &str) -> Result<Reading, String> {
    use crate::rustemo_json::json::JsonParser;
    use crate::rustemo_json::json_actions::{Member, Value};

    /// The members of an object, or an error if the value is something else.
    fn members(value: &Value) -> Result<&[Member], String> {
        match value {
            Value::Object(object) => Ok(object.as_deref().unwrap_or_default()),
            _ => Err("expected an object".into()),
        }
    }

    let parser = JsonParser::new();
    let start = Instant::now();
    let ast = black_box(parser.parse(black_box(text)));
    let elapsed = start.elapsed();
    let ast = ast.map_err(|e| e.to_string())?;

    // Keys are the token text as written, quotes included.
    let [ledger] = members(&ast)? else {
        return Err("expected one top-level member".into());
    };
    if ledger.json_string != "\"claims\"" {
        return Err("no `claims` object".into());
    }
    let claims = members(&ledger.value)?;
    let mut summary = Summary {
        claims: claims.len(),
        fields: 0,
        weight_sum: Some(0),
    };
    for claim in claims {
        for field in members(&claim.value)? {
            if matches!(field.value, Value::Object(_)) {
                continue;
            }
            summary.fields += 1;
            if field.json_string == "\"weight\"" {
                let Value::JsonNumber(n) = &field.value else {
                    return Err("weight is not a number".into());
                };
                let n: u64 = n.parse().map_err(|_| "weight is not an integer")?;
                summary.weight_sum = summary.weight_sum.map(|s| s + n);
            }
        }
    }
    Ok(Reading { elapsed, summary })
}

fn yaml_value(text: &str) -> Result<Reading, String> {
    let start = Instant::now();
    let value = black_box(serde_yaml::from_str::<serde_yaml::Value>(black_box(text)));
    let elapsed = start.elapsed();
    let value = value.map_err(|e| e.to_string())?;

    let claims = value
        .get("claims")
        .and_then(|c| c.as_mapping())
        .ok_or("no `claims` mapping")?;
    let mut summary = Summary {
        claims: claims.len(),
        fields: 0,
        weight_sum: Some(0),
    };
    for (_, claim) in claims {
        let claim = claim.as_mapping().ok_or("claim is not a mapping")?;
        summary.fields += claim.values().filter(|v| !v.is_mapping()).count();
        let weight = claim.get("weight").and_then(|w| w.as_u64());
        summary.weight_sum = Some(summary.weight_sum.unwrap_or(0) + weight.ok_or("no weight")?);
    }
    Ok(Reading { elapsed, summary })
}

fn toml_table(text: &str) -> Result<Reading, String> {
    let start = Instant::now();
    let table = black_box(black_box(text).parse::<toml::Table>());
    let elapsed = start.elapsed();
    let table = table.map_err(|e| e.to_string())?;

    let claims = table
        .get("claims")
        .and_then(|c| c.as_table())
        .ok_or("no `claims` table")?;
    let mut summary = Summary {
        claims: claims.len(),
        fields: 0,
        weight_sum: Some(0),
    };
    for claim in claims.values() {
        let claim = claim.as_table().ok_or("claim is not a table")?;
        summary.fields += claim.values().filter(|v| !v.is_table()).count();
        let weight = claim.get("weight").and_then(|w| w.as_integer());
        let weight = u64::try_from(weight.ok_or("no weight")?).map_err(|e| e.to_string())?;
        summary.weight_sum = Some(summary.weight_sum.unwrap_or(0) + weight);
    }
    Ok(Reading { elapsed, summary })
}
