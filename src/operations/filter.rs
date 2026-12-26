//! Which documents something is about: the same questions, with the same
//! names, in `search`, in `export` and in the `where` of `apply`.

use serde::{Deserialize, Deserializer, Serialize};

use crate::domain::model::{Diagnostic, Node};
use crate::domain::profile::Profile;

/// Folder of the files that are in none.
const ROOT_FOLDER: &str = "(root)";

/// A document has to answer to every question, with any of its values. Without
/// questions, every document does.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Filter {
    /// IDs, where `*` is any text; case does not count.
    #[serde(rename = "id", deserialize_with = "one_or_many", skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<String>,
    /// Types, also those composed from them.
    #[serde(rename = "type", deserialize_with = "one_or_many", skip_serializing_if = "Vec::is_empty")]
    pub types: Vec<String>,
    /// Folders of the project, with what is inside them.
    #[serde(rename = "folder", deserialize_with = "one_or_many", skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<String>,
    /// IDs of the document that holds it, as in `ids`.
    #[serde(rename = "parent", deserialize_with = "one_or_many", skip_serializing_if = "Vec::is_empty")]
    pub parents: Vec<String>,
    /// Fields that it lacks, all of them.
    #[serde(deserialize_with = "one_or_many", skip_serializing_if = "Vec::is_empty")]
    pub without: Vec<String>,
}

/// `"a"` is the same as `["a"]`.
fn one_or_many<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged, expecting = "expected a text or a list of texts")]
    enum Values {
        One(String),
        Many(Vec<String>),
    }
    Ok(match Values::deserialize(deserializer)? {
        Values::One(value) => vec![value],
        Values::Many(values) => values,
    })
}

impl Filter {
    /// Whether it asks nothing.
    pub fn is_empty(&self) -> bool {
        let questions = [&self.ids, &self.types, &self.folders, &self.parents, &self.without];
        questions.into_iter().flatten().all(|value| value.trim().is_empty())
    }

    /// Names that the project does not have are a mistake, not an empty answer.
    /// `written` are the types that the documents have: one of them can be gone.
    pub fn check(&self, profile: &Profile, written: &[&str]) -> Result<(), Vec<Diagnostic>> {
        let mut unknown: Vec<Diagnostic> = self
            .types
            .iter()
            .filter(|name| !profile.types.contains_key(*name) && !written.contains(&name.as_str()))
            .map(|name| {
                let message = format!("Type '{name}' does not exist; `dall schema list` has the whole name of each");
                Diagnostic::error("E-TYPE-UNKNOWN", message, "")
            })
            .collect();
        if unknown.is_empty() {
            unknown.extend(self.without.iter().filter(|field| !self.can_have(profile, field)).map(|field| {
                let message = match self.types.as_slice() {
                    [] => format!("No type has a field '{field}'; `dall schema get` lists them"),
                    types => format!("Type '{}' has no field '{field}'; `dall schema get` lists them", types.join("' or '")),
                };
                Diagnostic::error("E-FIELD-UNKNOWN", message, "")
            }));
        }
        if unknown.is_empty() { Ok(()) } else { Err(unknown) }
    }

    /// Whether some document that it asks for could have `field`.
    pub fn can_have(&self, profile: &Profile, field: &str) -> bool {
        profile.types.iter().any(|(name, def)| def.fields.contains_key(field) && self.is_of_type(profile, name))
    }

    fn is_of_type(&self, profile: &Profile, name: &str) -> bool {
        self.types.is_empty() || self.types.iter().any(|wanted| profile.accepts(wanted, name))
    }

    pub fn accepts(&self, profile: &Profile, node: &Node, parent: Option<&str>) -> bool {
        let is_any = |patterns: &[String], id: &str| patterns.iter().any(|pattern| is_like(pattern, id));
        (self.ids.is_empty() || is_any(&self.ids, &node.id))
            && self.is_of_type(profile, &node.kind)
            && (self.folders.is_empty() || self.folders.iter().any(|folder| is_inside(folder, &node.file)))
            && (self.parents.is_empty() || parent.is_some_and(|parent| is_any(&self.parents, parent)))
            && !node.fields.iter().any(|field| self.without.contains(&field.key))
    }

    /// The nodes of these trees that it asks for, in the order of the documents.
    pub fn select<'a>(&self, profile: &Profile, roots: impl Iterator<Item = &'a Node>) -> Vec<&'a Node> {
        fn walk<'a>(node: &'a Node, parent: Option<&str>, accepts: &impl Fn(&Node, Option<&str>) -> bool, out: &mut Vec<&'a Node>) {
            if accepts(node, parent) {
                out.push(node);
            }
            for child in &node.children {
                walk(child, Some(&node.id), accepts, out);
            }
        }
        let mut out = Vec::new();
        for root in roots {
            walk(root, None, &|node, parent| self.accepts(profile, node, parent), &mut out);
        }
        out
    }
}

/// Whether a file is in a folder, at any depth.
fn is_inside(folder: &str, file: &str) -> bool {
    let folder = folder.trim_start_matches("./").trim_end_matches('/');
    match file.rsplit_once('/') {
        Some((path, _)) => path == folder || path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/')),
        None => folder == ROOT_FOLDER,
    }
}

/// Whether `text` is what `pattern` says, where `*` is any text. Case does not
/// count.
fn is_like(pattern: &str, text: &str) -> bool {
    let (pattern, text) = (pattern.to_lowercase(), text.to_lowercase());
    let Some((start, rest)) = pattern.split_once('*') else {
        return pattern == text;
    };
    let Some(mut left) = text.strip_prefix(start) else {
        return false;
    };
    let (middle, end) = rest.rsplit_once('*').unwrap_or(("", rest));
    for part in middle.split('*') {
        match left.find(part) {
            Some(at) => left = &left[at + part.len()..],
            None => return false,
        }
    }
    left.ends_with(end)
}

#[cfg(test)]
mod tests {
    use super::{is_inside, is_like};

    #[test]
    fn a_folder_has_what_is_inside_it_at_any_depth() {
        for (folder, file, expected) in [
            ("context", "context/legal/a.dall", true),
            ("context/legal", "context/legal/a.dall", true),
            ("./context/legal/", "context/legal/deep/a.dall", true),
            ("legal", "context/legal/a.dall", false),
            ("context/leg", "context/legal/a.dall", false),
            ("context", "a.dall", false),
            ("(root)", "a.dall", true),
            ("(root)", "context/a.dall", false),
        ] {
            assert_eq!(is_inside(folder, file), expected, "{folder} {file}");
        }
    }

    #[test]
    fn a_pattern_can_have_text_anywhere() {
        for (pattern, text, expected) in
            [("fr-7", "FR-7", true), ("FR-*", "FR-7", true), ("*-7", "FR-7", true), ("F*-*7", "FR-17", true), ("FR", "FR-7", false)]
        {
            assert_eq!(is_like(pattern, text), expected, "{pattern} {text}");
        }
    }
}
