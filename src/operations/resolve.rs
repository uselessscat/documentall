//! Conflicts that a Git merge leaves only in what `dall` computes.
//!
//! Two branches that change the same node always conflict in its `_hash`, and in
//! its `_ack` if both reviewed it, although Git merges their texts by itself. In
//! those conflicts there is nothing to decide: `_hash` is computed again, and an
//! `_ack` is worth only what its hash says. The one that is of the merged state
//! stays in force; any other is kept, and is stale because nobody read the
//! result. Whatever else is in a conflict is for a person.
//!
//! It only reads the marks in the files: it knows nothing of Git.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::path::Path;

use serde::Serialize;

use crate::adapters::fs_store::FileChange;
use crate::adapters::workspace::{load_project_as, LoadedFile, LoadedProject};
use crate::domain::identity::{
    explicit_nid, is_valid_hash, is_valid_subtree_hash, set_ack, RESERVED_ACK, RESERVED_HASH,
};
use crate::domain::model::{Diagnostic, Node, ParsedFile};
use crate::operations::ack_index::{AckIndex, AckStatus};
use crate::operations::change::unified_diff;
use crate::operations::fmt::{in_scope, rehash_where};

pub const E_CONFLICT_CONTENT: &str = "E-CONFLICT-CONTENT";

/// A node whose computed lines were in conflict.
#[derive(Clone, Debug, Serialize)]
pub struct ResolvedNode {
    pub id: String,
    pub file: String,
    pub subtree_hash: String,
    pub ack_status: AckStatus,
}

#[derive(Clone, Debug, Serialize)]
pub struct ResolveResult {
    pub dry_run: bool,
    pub changed_files: Vec<String>,
    pub resolved: Vec<ResolvedNode>,
    pub diff: String,
}

/// The files as they will be, and the project that they make.
pub struct Resolution {
    pub files: Vec<FileChange>,
    pub project: LoadedProject,
    pub result: ResolveResult,
}

/// A conflict without its marks.
#[derive(Debug, PartialEq, Eq)]
struct Region {
    /// Line of its first mark.
    line: usize,
    /// Where its lines are in the text without marks.
    kept: Range<usize>,
    /// Fields that are there, at least one.
    fields: usize,
    /// The `_ack` of each side.
    acks: Vec<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Unmarked {
    text: String,
    regions: Vec<Region>,
    /// Lines where a conflict starts that has something else, or is not whole.
    content: Vec<usize>,
}

fn is_mark(line: &str, mark: &str) -> bool {
    line.strip_prefix(mark).is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\r', '\n']))
}

/// Field and value of a line that `dall` computes, in any of the formats.
fn computed(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.trim().split_once(": ")?;
    let valid = match key {
        RESERVED_HASH => is_valid_hash(value),
        RESERVED_ACK => is_valid_subtree_hash(value),
        _ => false,
    };
    valid.then_some((key, value))
}

/// The lines that stay from a conflict: one for each field that some side has.
fn merge_computed<'a>(ours: &[&'a str], theirs: &[&'a str]) -> Option<(Vec<&'a str>, Vec<String>)> {
    let mut kept: BTreeMap<bool, &str> = BTreeMap::new();
    let mut acks = Vec::new();
    for side in [ours, theirs] {
        let mut seen = HashSet::new();
        for line in side {
            let (key, value) = computed(line)?;
            if !seen.insert(key) {
                return None;
            }
            if key == RESERVED_ACK {
                acks.push(value.to_string());
            }
            // `_hash` goes before `_ack`.
            kept.entry(key == RESERVED_ACK).or_insert(line);
        }
    }
    (!kept.is_empty()).then(|| (kept.into_values().collect(), acks))
}

fn unmark(source: &str) -> Unmarked {
    let lines: Vec<&str> = source.split_inclusive('\n').collect();
    let mut out = Unmarked::default();
    let mut at = 0;
    while at < lines.len() {
        if !is_mark(lines[at], "<<<<<<<") {
            out.text.push_str(lines[at]);
            at += 1;
            continue;
        }
        let find = |from: usize, mark: &str| (from..lines.len()).find(|line| is_mark(lines[*line], mark));
        let whole = find(at + 1, "=======").and_then(|middle| Some((middle, find(middle + 1, ">>>>>>>")?)));
        let merged = whole.and_then(|(middle, end)| {
            // With `merge.conflictStyle=diff3` there is also what both changed.
            let ours = find(at + 1, "|||||||").filter(|base| *base < middle).unwrap_or(middle);
            merge_computed(&lines[at + 1..ours], &lines[middle + 1..end]).map(|merged| (merged, end))
        });
        let Some(((kept, acks), end)) = merged else {
            out.content.push(at + 1);
            // What it has inside is not another conflict.
            at = whole.map_or(lines.len(), |(_, end)| end + 1);
            continue;
        };
        let start = out.text.len();
        out.text.extend(kept.iter().copied());
        out.regions.push(Region { line: at + 1, kept: start..out.text.len(), fields: kept.len(), acks });
        at = end + 1;
    }
    out
}

fn content_conflict(path: &str, line: usize) -> Diagnostic {
    Diagnostic::error(
        E_CONFLICT_CONTENT,
        "This conflict is not only of `_hash` and `_ack`: decide what the document says, keep one of each of those \
         lines, and run `dall resolve` again",
        path,
    )
    .at_line_col(line, 1)
}

/// The node that has all the lines of a conflict as its own fields. In a text,
/// such as an example of a conflict, they are nobody's.
fn owner<'a>(file: &'a LoadedFile, region: &Region) -> Option<&'a Node> {
    let mut nodes = Vec::new();
    file.roots().for_each(|root| root.walk(&mut nodes));
    nodes.into_iter().find(|node| {
        let own = node.fields.iter().filter(|field| {
            [RESERVED_HASH, RESERVED_ACK].contains(&field.key.as_str()) && region.kept.contains(&field.key_span.start)
        });
        own.count() == region.fields
    })
}

fn text_of(project: &LoadedProject, file: &LoadedFile) -> Result<String, Vec<Diagnostic>> {
    let parsed =
        ParsedFile { imports: file.imports.clone(), root: file.root.clone(), extra_roots: file.extra_roots.clone() };
    project
        .document_text(&file.path, parsed)
        .map_err(|message| vec![Diagnostic::error("E-FMT", message, file.path.clone())])
}

/// Settle the conflicts in scope without writing. One that is not only of
/// computed lines rejects them all: with a mark left the project does not load.
pub fn plan_resolve(root: &Path, scopes: Option<&[String]>) -> Result<Resolution, Vec<Diagnostic>> {
    let mut marked: BTreeMap<String, (String, Unmarked)> = BTreeMap::new();
    let loaded = load_project_as(root, &mut |path, bytes| {
        let Some(source) = std::str::from_utf8(&bytes).ok().filter(|_| in_scope(path, scopes)) else {
            return bytes;
        };
        let unmarked = unmark(source);
        if unmarked.regions.is_empty() && unmarked.content.is_empty() {
            return bytes;
        }
        let text = unmarked.text.clone();
        marked.insert(path.to_string(), (source.to_string(), unmarked));
        text.into_bytes()
    });
    let undecided: Vec<Diagnostic> = marked
        .iter()
        .flat_map(|(path, (_, unmarked))| unmarked.content.iter().map(|line| content_conflict(path, *line)))
        .collect();
    if !undecided.is_empty() {
        return Err(undecided);
    }
    let mut project = loaded?;

    // Whose they are, by identity: a merge can repeat an ID.
    let mut acks: HashMap<String, Vec<String>> = HashMap::new();
    let mut foreign = Vec::new();
    for (path, (_, unmarked)) in &marked {
        let file = project.files.iter().find(|file| file.path == *path);
        for region in &unmarked.regions {
            match file.and_then(|file| owner(file, region)).and_then(explicit_nid) {
                Some(nid) => acks.entry(nid.to_string()).or_default().extend(region.acks.iter().cloned()),
                None => foreign.push(content_conflict(path, region.line)),
            }
        }
    }
    if !foreign.is_empty() {
        return Err(foreign);
    }

    // Only theirs: any other `_hash` that does not match was edited by hand.
    rehash_where(&mut project, |_, node| explicit_nid(node).is_some_and(|nid| acks.contains_key(nid)));
    let texts = |project: &LoadedProject| -> Result<Vec<FileChange>, Vec<Diagnostic>> {
        let files = project.files.iter().filter_map(|file| Some((file, marked.get(&file.path)?)));
        files
            .map(|(file, (source, _))| {
                Ok(FileChange {
                    path: file.path.clone(),
                    before: Some(source.clone()),
                    after: Some(text_of(project, file)?),
                })
            })
            .collect()
    };
    let mut project = project.with_changes(&texts(&project)?)?;

    let index = AckIndex::build(&project);
    for file in project.files.iter_mut().filter(|file| marked.contains_key(&file.path)) {
        let mut pending: Vec<&mut Node> = file.roots_mut().collect();
        while let Some(node) = pending.pop() {
            let entry = explicit_nid(node).and_then(|nid| Some((acks.get(nid)?, index.entry_by_nid(nid)?)));
            if let Some((sides, entry)) = entry {
                if sides.contains(&entry.subtree_hash) {
                    set_ack(node, &entry.subtree_hash);
                }
            }
            pending.extend(&mut node.children);
        }
    }
    let files = texts(&project)?;
    let project = project.with_changes(&files)?;

    let index = AckIndex::build(&project);
    let resolved = index
        .entries()
        .iter()
        .filter(|entry| acks.contains_key(&entry.nid))
        .map(|entry| ResolvedNode {
            id: entry.id.clone(),
            file: entry.file.clone(),
            subtree_hash: entry.subtree_hash.clone(),
            ack_status: entry.status,
        })
        .collect();
    let side = |text: &Option<String>| text.clone().unwrap_or_default();
    let result = ResolveResult {
        dry_run: true,
        changed_files: files.iter().map(|file| file.path.clone()).collect(),
        resolved,
        diff: files.iter().map(|file| unified_diff(&file.path, &side(&file.before), &side(&file.after))).collect(),
    };
    Ok(Resolution { files, project, result })
}

#[cfg(test)]
mod tests {
    use super::*;

    const H1: &str = "h1_00000000000000000000000000000001";
    const H2: &str = "h2_00000000000000000000000000000002";

    #[test]
    fn computed_lines_lose_their_marks_with_and_without_the_base() {
        for base in ["", "||||||| base\n  _hash: old\n"] {
            let source = format!("a\n<<<<<<< HEAD\n  _hash: {H1}\n{base}=======\n  _hash: {H1}\n  _ack: {H2}\n>>>>>>> b\nz\n");
            let found = unmark(&source);
            assert_eq!(found.text, format!("a\n  _hash: {H1}\n  _ack: {H2}\nz\n"));
            assert_eq!((found.regions[0].line, found.regions[0].fields), (2, 2));
            assert_eq!(found.regions[0].acks, [H2]);
            assert!(found.content.is_empty());
        }
    }

    #[test]
    fn anything_else_in_a_conflict_is_content() {
        for inside in [
            format!("  _hash: {H1}\n  title: \"A\"\n=======\n  _hash: {H1}\n>>>>>>> b\n"),
            "  _hash: h1_x\n=======\n  _hash: h1_y\n>>>>>>> b\n".to_string(),
            format!("  _hash: {H1}\n  _hash: {H1}\n=======\n>>>>>>> b\n"),
            "=======\n>>>>>>> b\n".to_string(),
            format!("  _hash: {H1}\n=======\n  _hash: {H1}\n"),
        ] {
            let found = unmark(&format!("a\n<<<<<<< HEAD\n{inside}"));
            assert_eq!((found.content, found.regions.len()), (vec![2], 0), "{inside}");
        }
        // The underline of a title is not a conflict.
        assert_eq!(unmark("Title\n=======\n"), Unmarked { text: "Title\n=======\n".into(), ..Default::default() });
    }
}
