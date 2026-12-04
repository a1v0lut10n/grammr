// SPDX-License-Identifier: Apache-2.0

//! The ledger: the same claims written as cola, JSON, YAML and TOML.
//!
//! The data is the ledger of colap's scale benchmark (`benches/scale.rs`
//! there): a map of claims, each with fifteen scalar fields and one nested
//! entity of two fields. Every value is derived from the claim's index, so
//! a ledger of a given size is the same text on every run and machine.

use std::fmt::Write as _;

/// Scalar fields per claim, not counting the nested `provenance`.
pub const FIELDS_PER_CLAIM: usize = 15;

/// The formats a ledger can be written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Cola,
    Json,
    Yaml,
    Toml,
}

impl Format {
    pub const ALL: [Format; 4] = [Format::Cola, Format::Json, Format::Yaml, Format::Toml];

    pub fn name(self) -> &'static str {
        match self {
            Format::Cola => "cola",
            Format::Json => "json",
            Format::Yaml => "yaml",
            Format::Toml => "toml",
        }
    }
}

/// One claim. Decimal values are kept as their literal text, so every
/// format carries the same digits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claim {
    pub key: String,
    pub title: String,
    pub source: String,
    pub kind: &'static str,
    pub confidence: String,
    pub weight: u64,
    pub verified: bool,
    pub author: String,
    pub created: String,
    pub status: &'static str,
    pub domain: &'static str,
    pub score: u64,
    pub ratio: String,
    pub note: String,
    pub retracted: bool,
    pub revision: u64,
    pub batch: u64,
    pub checked: bool,
}

impl Claim {
    pub fn new(i: usize) -> Claim {
        Claim {
            key: format!("cl-{i}"),
            title: format!("Claim number {i} about a thing"),
            source: format!("src-{}", i % 97),
            kind: "assertion",
            confidence: format!("0.{:02}", i % 100),
            weight: (i * 7 % 1000) as u64,
            verified: i % 3 == 0,
            author: format!("author-{}", i % 13),
            created: format!("2026-10-{:02}", i % 28 + 1),
            status: "open",
            domain: "knowledge",
            score: (i % 50) as u64,
            ratio: format!("0.{:03}", i % 1000),
            // Double quotes inside a single-quoted string: text every
            // format must carry, and JSON must escape.
            note: format!("single quoted \"note\" {i}"),
            retracted: false,
            revision: (i % 5) as u64,
            batch: (i / 100) as u64,
            checked: true,
        }
    }
}

/// What a correct reading of a ledger must add up to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Expected {
    pub claims: usize,
    pub fields: usize,
    pub weight_sum: u64,
}

pub fn expected(claims: usize) -> Expected {
    Expected {
        claims,
        fields: claims * FIELDS_PER_CLAIM,
        weight_sum: (0..claims).map(|i| Claim::new(i).weight).sum(),
    }
}

/// A ledger of `claims` claims in `format`.
pub fn write(format: Format, claims: usize) -> String {
    let mut out = String::new();
    match format {
        Format::Cola => {
            out.push_str("claim plural claims:\n");
            for c in (0..claims).map(Claim::new) {
                cola(&mut out, &c);
            }
            out.push_str(";\n");
        }
        Format::Json => {
            out.push_str("{\"claims\":{");
            for (i, c) in (0..claims).map(Claim::new).enumerate() {
                if i > 0 {
                    out.push(',');
                }
                json(&mut out, &c);
            }
            out.push_str("}}\n");
        }
        Format::Yaml => {
            out.push_str("claims:\n");
            for c in (0..claims).map(Claim::new) {
                yaml(&mut out, &c);
            }
        }
        Format::Toml => {
            for c in (0..claims).map(Claim::new) {
                toml(&mut out, &c);
            }
        }
    }
    out
}

fn cola(out: &mut String, c: &Claim) {
    let _ = write!(
        out,
        "    {}:
        title: \"{}\",
        source: \"{}\",
        kind: \"{}\",
        confidence: {},
        weight: {},
        verified: {},
        author: \"{}\",
        created: \"{}\",
        status: \"{}\",
        domain: \"{}\",
        score: {},
        ratio: {},
        note: '{}',
        retracted: {},
        revision: {}
        provenance:
            batch: {},
            checked: {}
        ;
    ;
",
        c.key,
        c.title,
        c.source,
        c.kind,
        c.confidence,
        c.weight,
        c.verified,
        c.author,
        c.created,
        c.status,
        c.domain,
        c.score,
        c.ratio,
        c.note,
        c.retracted,
        c.revision,
        c.batch,
        c.checked,
    );
}

fn json(out: &mut String, c: &Claim) {
    let _ = write!(
        out,
        "\"{}\":{{\"title\":\"{}\",\"source\":\"{}\",\"kind\":\"{}\",\"confidence\":{},\
         \"weight\":{},\"verified\":{},\"author\":\"{}\",\"created\":\"{}\",\"status\":\"{}\",\
         \"domain\":\"{}\",\"score\":{},\"ratio\":{},\"note\":\"{}\",\"retracted\":{},\
         \"revision\":{},\"provenance\":{{\"batch\":{},\"checked\":{}}}}}",
        c.key,
        c.title,
        c.source,
        c.kind,
        c.confidence,
        c.weight,
        c.verified,
        c.author,
        c.created,
        c.status,
        c.domain,
        c.score,
        c.ratio,
        c.note.replace('"', "\\\""),
        c.retracted,
        c.revision,
        c.batch,
        c.checked,
    );
}

fn yaml(out: &mut String, c: &Claim) {
    let _ = write!(
        out,
        "  {}:
    title: \"{}\"
    source: \"{}\"
    kind: \"{}\"
    confidence: {}
    weight: {}
    verified: {}
    author: \"{}\"
    created: \"{}\"
    status: \"{}\"
    domain: \"{}\"
    score: {}
    ratio: {}
    note: '{}'
    retracted: {}
    revision: {}
    provenance:
      batch: {}
      checked: {}
",
        c.key,
        c.title,
        c.source,
        c.kind,
        c.confidence,
        c.weight,
        c.verified,
        c.author,
        c.created,
        c.status,
        c.domain,
        c.score,
        c.ratio,
        c.note,
        c.retracted,
        c.revision,
        c.batch,
        c.checked,
    );
}

fn toml(out: &mut String, c: &Claim) {
    let _ = write!(
        out,
        "[claims.{key}]
title = \"{}\"
source = \"{}\"
kind = \"{}\"
confidence = {}
weight = {}
verified = {}
author = \"{}\"
created = \"{}\"
status = \"{}\"
domain = \"{}\"
score = {}
ratio = {}
note = '{}'
retracted = {}
revision = {}

[claims.{key}.provenance]
batch = {}
checked = {}

",
        c.title,
        c.source,
        c.kind,
        c.confidence,
        c.weight,
        c.verified,
        c.author,
        c.created,
        c.status,
        c.domain,
        c.score,
        c.ratio,
        c.note,
        c.retracted,
        c.revision,
        c.batch,
        c.checked,
        key = c.key,
    );
}

/// The cola ledger on one line: the same tokens as [`write`] gives for
/// [`Format::Cola`], separated by nothing, or by one space where two
/// tokens would otherwise run together. It takes the indentation out of
/// the comparison with JSON, which is written compactly.
pub fn write_cola_compact(claims: usize) -> String {
    let mut out = String::from("claim plural claims:");
    for c in (0..claims).map(Claim::new) {
        let _ = write!(
            out,
            "{}:title:\"{}\",source:\"{}\",kind:\"{}\",confidence:{},weight:{},verified:{},\
             author:\"{}\",created:\"{}\",status:\"{}\",domain:\"{}\",score:{},ratio:{},\
             note:'{}',retracted:{},revision:{} provenance:batch:{},checked:{};;",
            c.key,
            c.title,
            c.source,
            c.kind,
            c.confidence,
            c.weight,
            c.verified,
            c.author,
            c.created,
            c.status,
            c.domain,
            c.score,
            c.ratio,
            c.note,
            c.retracted,
            c.revision,
            c.batch,
            c.checked,
        );
    }
    out.push_str(";\n");
    out
}
