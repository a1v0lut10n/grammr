// SPDX-License-Identifier: Apache-2.0

//! Benchmark harness for grammr.
//!
//! One generated ledger, written in several formats, read by several
//! parsers. The anchor comparison is cola read by colap (a parser generated
//! by rustemo, the baseline grammr starts from) against JSON, YAML and TOML
//! read by the standard Rust parsers for those formats.
//!
//! - [`ledger`] generates the data and writes it in each format;
//! - [`parsers`] holds one timed, verified reader per parser;
//! - [`runner`] runs them and reports;
//! - [`factors`] is a separate experiment: what makes cola on rustemo
//!   slower than JSON on rustemo;
//! - [`lexers`] runs grammr's generated lexers on the ledgers;
//! - [`generated`] runs grammr's generated parsers on them;
//! - [`tables`] notes what a parse reads of a parser's tables.

#![forbid(unsafe_code)]

pub mod factors;
pub mod generated;
pub mod ledger;
pub mod lexers;
pub mod parsers;
pub mod runner;
pub mod rustemo_cola;
pub mod rustemo_json;
pub mod tables;
