use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::vdf::{self, VdfNode};

/// Enumerate all Steam library folders for an install (README §3): the
/// default `<root>/steamapps` plus anything listed in `libraryfolders.vdf`
/// (games are often installed on a second drive).
///
/// Modern Steam lists the *default* library as one of the numbered entries
/// in `libraryfolders.vdf` too (commonly `"0"`), not just extra ones — so the
/// hardcoded default and the parsed entries can name the same directory.
/// Results are deduped (by canonical path, falling back to the raw path if
/// canonicalization fails) so that folder never gets scanned twice.
pub fn list_library_folders(steam_root: &Path) -> Result<Vec<PathBuf>> {
    let mut folders = vec![steam_root.join("steamapps")];

    let path = steam_root.join("steamapps/libraryfolders.vdf");
    if path.is_file() {
        let contents = fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        let tree = vdf::parse(&contents).with_context(|| format!("parsing {}", path.display()))?;

        if let Some(VdfNode::Object(entries)) = tree.get(&["libraryfolders"]) {
            for (key, node) in entries {
                // Entries are numeric indices ("0", "1", ...); anything else isn't a library slot.
                if key.parse::<u32>().is_err() {
                    continue;
                }
                if let Some(path_str) = node.get_str(&["path"]) {
                    folders.push(PathBuf::from(path_str).join("steamapps"));
                }
            }
        }
    }

    Ok(dedupe_by_canonical_path(folders))
}

fn dedupe_by_canonical_path(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    paths
        .into_iter()
        .filter(|path| {
            let key = fs::canonicalize(path).unwrap_or_else(|_| path.clone());
            seen.insert(key)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regression test: modern Steam lists the default library as one of the
    /// numbered `libraryfolders.vdf` entries (commonly `"0"`), which used to
    /// duplicate every game in the primary library.
    #[test]
    fn default_library_listed_in_libraryfolders_vdf_is_not_duplicated() {
        let dir = tempfile::TempDir::new().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("steamapps")).unwrap();

        let contents = format!(
            "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n",
            root.display()
        );
        fs::write(root.join("steamapps/libraryfolders.vdf"), contents).unwrap();

        let folders = list_library_folders(root).unwrap();
        assert_eq!(folders.len(), 1, "default library should not be listed twice: {folders:?}");
    }

    #[test]
    fn distinct_extra_library_is_kept_alongside_default() {
        let dir = tempfile::TempDir::new().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("steamapps")).unwrap();

        let extra_dir = dir.path().join("extra");
        fs::create_dir_all(extra_dir.join("steamapps")).unwrap();

        let contents = format!(
            "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n",
            root.display(),
            extra_dir.display()
        );
        fs::write(root.join("steamapps/libraryfolders.vdf"), contents).unwrap();

        let folders = list_library_folders(root).unwrap();
        assert_eq!(folders.len(), 2, "expected default + one distinct extra library: {folders:?}");
    }

    #[test]
    fn missing_libraryfolders_vdf_returns_just_the_default() {
        let dir = tempfile::TempDir::new().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("steamapps")).unwrap();

        let folders = list_library_folders(root).unwrap();
        assert_eq!(folders, vec![root.join("steamapps")]);
    }
}
