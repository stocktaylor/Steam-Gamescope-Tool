use anyhow::{Context, Result};

use super::options::OptionSpec;

/// The catalog is data, not code (README §2) — this is the only place that
/// needs to change when gamescope adds/renames a flag.
const CATALOG_RON: &str = include_str!("../../assets/gamescope_options.ron");

/// Parse the embedded catalog into `OptionSpec`s. Called once at startup.
pub fn load_embedded() -> Result<Vec<OptionSpec>> {
    ron::de::from_str(CATALOG_RON).context("failed to parse embedded assets/gamescope_options.ron")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_catalog_parses() {
        let specs = load_embedded().expect("embedded catalog must parse");
        assert!(!specs.is_empty());
    }

    #[test]
    fn flags_are_unique() {
        let specs = load_embedded().unwrap();
        let mut flags: Vec<&str> = specs.iter().map(|s| s.flag.as_str()).collect();
        flags.sort_unstable();
        let mut deduped = flags.clone();
        deduped.dedup();
        assert_eq!(flags.len(), deduped.len(), "duplicate flag name in catalog");
    }
}
