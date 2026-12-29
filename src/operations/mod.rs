//! Operations over the domain: validation, queries, acknowledgements and
//! surgical edits.

pub mod ack;
pub mod ack_index;
pub mod change;
mod definitions;
pub mod edit;
pub mod export;
pub mod filter;
pub mod findings;
pub mod fmt;
pub mod migration;
mod ops;
pub mod query;
pub mod read_export;
mod rename_field;
mod rename_type;
pub mod resolve;
pub mod search;
pub mod validate;
mod work_file;

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    /// Each module can be read and tested without those that use it.
    #[test]
    fn the_operations_do_not_depend_on_each_other_in_circles() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/operations");
        let sources: BTreeMap<String, String> = std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .map(|path| (path.file_stem().unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&path).unwrap()))
            .filter(|(name, _)| name != "mod")
            .collect();
        let mut pending: BTreeMap<&str, Vec<&str>> = sources
            .iter()
            .map(|(name, source)| {
                let code: Vec<&str> = source.lines().filter(|line| !line.trim_start().starts_with("//")).collect();
                let code = code.join("\n");
                assert!(!code.contains("operations::{"), "{name}: import each module by its name");
                let used = sources.keys().filter(|other| {
                    *other != name
                        && [format!("operations::{other}::"), format!("operations::{other};"), format!("super::{other}")]
                            .iter()
                            .any(|path| code.contains(path))
                });
                (name.as_str(), used.map(String::as_str).collect())
            })
            .collect();
        assert!(pending.values().any(|used| !used.is_empty()));
        while !pending.is_empty() {
            let ready: Vec<&str> =
                pending.iter().filter(|(_, used)| !used.iter().any(|name| pending.contains_key(name))).map(|(name, _)| *name).collect();
            assert!(!ready.is_empty(), "circular dependency among {pending:?}");
            for name in ready {
                pending.remove(name);
            }
        }
    }
}
