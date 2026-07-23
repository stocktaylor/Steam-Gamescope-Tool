use std::collections::HashMap;

use serde::Deserialize;

use super::categories::Category;

/// Widget-relevant shape of a single gamescope flag (README §5).
#[derive(Debug, Clone, Deserialize)]
pub enum OptionKind {
    Bool,
    Int {
        min: Option<i64>,
        max: Option<i64>,
        unit: Option<String>,
    },
    Float {
        min: Option<f64>,
        max: Option<f64>,
        unit: Option<String>,
    },
    Choice {
        variants: Vec<String>,
    },
    Text,
    Path,
}

/// One entry in `assets/gamescope_options.ron` (README §5).
#[derive(Debug, Clone, Deserialize)]
pub struct OptionSpec {
    /// Long flag name, without the leading `--` (e.g. `"output-width"`).
    pub flag: String,
    pub short: Option<char>,
    pub category: Category,
    pub kind: OptionKind,
    pub label: String,
    pub help: String,
}

/// A typed value for one flag, keyed by `OptionSpec::flag` in `GamescopeInvocation`.
#[derive(Debug, Clone, PartialEq)]
pub enum OptionValue {
    Bool(bool),
    Int(i64),
    Float(f64),
    Choice(String),
    Text(String),
    Path(String),
}

/// A parsed `gamescope <flags> --` segment (README §4).
///
/// Only `PartialEq` (not `Eq`) since `OptionValue::Float` holds an `f64`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GamescopeInvocation {
    /// Values for flags recognized by the catalog, keyed by `OptionSpec::flag`.
    pub values: HashMap<String, OptionValue>,
    /// Tokens for flags *not* in the catalog, preserved verbatim rather than dropped.
    pub raw_extra: Vec<String>,
}
