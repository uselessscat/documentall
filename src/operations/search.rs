//! Full-text search over a loaded project, for whoever does not know the ID.
//!
//! The viewer searches an export without a server, so it has its own index
//! (viewer/src/lib/search/search.ts, over MiniSearch). Both read the same
//! words, match them by the same rules and score them with the same formula;
//! tests/fixtures/search holds them to it.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::Serialize;

use crate::adapters::workspace::LoadedProject;
use crate::domain::identity::is_reserved_field;
use crate::domain::model::{Diagnostic, Node, Value};
use crate::domain::profile::Profile;
use crate::operations::query::{display_value, field_text};

/// How well a node answers, best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Match {
    /// It has every word, or the start of it, or its ID has the whole text.
    Exact,
    /// It has every word, some of them with typos.
    Fuzzy,
    /// It has only some of the words.
    Related,
}

#[derive(Clone, Debug)]
pub struct Request {
    pub query: String,
    /// IDs, where `*` is any text; none means any.
    pub ids: Vec<String>,
    /// Fields to look for the words in, or `id`; none means everywhere.
    pub fields: Vec<String>,
    /// Types, also those composed from them; none means any.
    pub kinds: Vec<String>,
    /// First segment of the path; none means any.
    pub folders: Vec<String>,
    /// The last level to list: each one includes the better ones.
    pub upto: Match,
    pub limit: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Hit {
    pub id: String,
    pub kind: String,
    pub title: Option<String>,
    pub file: String,
    #[serde(rename = "match")]
    pub level: Match,
    /// Where the words are or, when they are in the ID or in the type and
    /// there is no title, the first text of the node.
    pub field: Option<String>,
    pub snippet: Option<String>,
}

/// How many nodes answer at each level, listed or not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub exact: usize,
    pub fuzzy: usize,
    pub related: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct Found {
    pub results: Vec<Hit>,
    /// Those of the levels asked for, before the limit.
    pub total: usize,
    pub truncated: bool,
    pub counts: Counts,
}

/// Name of the ID among the fields to look in.
const ID: &str = "id";
/// Folder of the files that are in none.
const ROOT_FOLDER: &str = "(root)";
/// What a match in each place is worth: ID, type, title and the other values.
const BOOSTS: [f64; 4] = [6.0, 1.0, 3.0, 1.0];
const PREFIX_WEIGHT: f64 = 0.375;
const FUZZY_WEIGHT: f64 = 0.45;
const SNIPPET_CHARS: usize = 160;

/// Lowercase words of a text: whatever is not a letter or a number separates.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}

/// The viewer compares UTF-16 units, as JavaScript does: counting anything else
/// here would accept other typos.
fn units(word: &str) -> Vec<u16> {
    word.encode_utf16().collect()
}

/// A word of the query, and what it accepts.
struct Asked {
    word: String,
    length: usize,
    /// The start of a word is enough, except for short ones already finished.
    prefix: bool,
    typos: usize,
}

fn asked_words(query: &str) -> Vec<Asked> {
    let mut seen = BTreeSet::new();
    let unique: Vec<String> = words(query).into_iter().filter(|word| seen.insert(word.clone())).collect();
    let last = unique.len().saturating_sub(1);
    unique
        .into_iter()
        .enumerate()
        .map(|(index, word)| {
            let length = units(&word).len();
            let typos = if length > 4 { ((length as f64 * 0.2).round() as usize).min(6) } else { 0 };
            Asked { prefix: length > 2 || index == last, length, typos, word }
        })
        .collect()
}

/// Edits between two words, when they are at most `limit`.
fn distance(left: &str, right: &str, limit: usize) -> Option<usize> {
    let (left, right) = (units(left), units(right));
    if left.len().abs_diff(right.len()) > limit {
        return None;
    }
    let mut row: Vec<usize> = (0..=right.len()).collect();
    for (index, from) in left.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = index + 1;
        for (column, to) in right.iter().enumerate() {
            let replaced = diagonal + usize::from(from != to);
            diagonal = row[column + 1];
            row[column + 1] = replaced.min(diagonal + 1).min(row[column] + 1);
        }
    }
    Some(row[right.len()]).filter(|edits| *edits <= limit)
}

impl Asked {
    /// What finding `term` in place of this word is worth, and whether it has
    /// no typos.
    fn weigh(&self, term: &str) -> Option<(f64, bool)> {
        if term == self.word {
            return Some((1.0, true));
        }
        let length = units(term).len() as f64;
        if self.prefix && term.starts_with(&self.word) {
            return Some((PREFIX_WEIGHT * length / (length + 0.3 * (length - self.length as f64)), true));
        }
        if self.typos == 0 {
            return None;
        }
        let edits = distance(&self.word, term, self.typos)?;
        Some((FUZZY_WEIGHT * length / (length + edits as f64), false))
    }
}

fn kind_label<'a>(profile: &'a Profile, kind: &'a str) -> &'a str {
    let def = profile.types.get(kind);
    if let Some(label) = def.and_then(|def| def.label.as_deref()).filter(|label| !label.is_empty()) {
        return label;
    }
    match def.map(|def| def.components.as_slice()) {
        Some([only]) => kind_label(profile, only),
        _ => kind.rsplit("::").next().unwrap_or(kind),
    }
}

/// Whether the words are looked for in `field`.
fn is_asked(fields: &[String], field: &str) -> bool {
    fields.is_empty() || fields.iter().any(|one| one == field)
}

/// The values that are searched: references say nothing by themselves.
fn searched<'a>(node: &'a Node, fields: &'a [String]) -> impl Iterator<Item = (&'a str, String)> {
    node.fields
        .iter()
        .filter(|field| !is_reserved_field(&field.key) && !matches!(field.value, Value::Ref { .. }))
        .filter(|field| is_asked(fields, &field.key))
        .map(|field| (field.key.as_str(), display_value(&field.value)))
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

/// Where each word is: for each place of `BOOSTS`, node -> times.
#[derive(Default)]
struct Index {
    terms: BTreeMap<String, [BTreeMap<usize, usize>; 4]>,
    /// Different words of each node in each place.
    lengths: Vec<[usize; 4]>,
}

impl Index {
    fn build(project: &LoadedProject, nodes: &[&Node], fields: &[String]) -> Self {
        let mut index = Self::default();
        for (position, node) in nodes.iter().enumerate() {
            let (title, text): (Vec<_>, Vec<_>) = searched(node, fields).partition(|(key, _)| *key == "title");
            let joined = |values: Vec<(&str, String)>| {
                values.into_iter().map(|(_, value)| value).collect::<Vec<_>>().join("\n")
            };
            let id = if is_asked(fields, ID) { node.id.clone() } else { String::new() };
            // A field can also be called `kind`; types have their own filter.
            let kind = if fields.is_empty() {
                format!("{} {}", node.kind, kind_label(&project.profile, &node.kind))
            } else {
                String::new()
            };
            let places = [id, kind, joined(title), joined(text)];
            let mut lengths = [0; 4];
            for (place, text) in places.iter().enumerate() {
                for word in words(text) {
                    let times = index.terms.entry(word).or_default()[place].entry(position).or_insert(0);
                    if *times == 0 {
                        lengths[place] += 1;
                    }
                    *times += 1;
                }
            }
            index.lengths.push(lengths);
        }
        index
    }

    /// Nodes with any of the words, their level and their score (BM25+).
    fn score(&self, asked: &[Asked]) -> HashMap<usize, (Match, f64)> {
        let count = self.lengths.len() as f64;
        let average: [f64; 4] =
            std::array::from_fn(|place| self.lengths.iter().map(|lengths| lengths[place]).sum::<usize>() as f64 / count);
        // For each node: score, words found, and words found without typos.
        let mut found: HashMap<usize, (f64, BTreeSet<usize>, BTreeSet<usize>)> = HashMap::new();
        for (number, word) in asked.iter().enumerate() {
            for (term, places) in &self.terms {
                let Some((weight, clean)) = word.weigh(term) else {
                    continue;
                };
                for (place, nodes) in places.iter().enumerate() {
                    let having = nodes.len() as f64;
                    let rarity = (1.0 + (count - having + 0.5) / (having + 0.5)).ln();
                    for (node, times) in nodes {
                        let times = *times as f64;
                        let length = self.lengths[*node][place] as f64 / average[place];
                        let score = rarity * (0.5 + times * 2.2 / (times + 1.2 * (0.3 + 0.7 * length)));
                        let entry = found.entry(*node).or_default();
                        entry.0 += weight * BOOSTS[place] * score;
                        entry.1.insert(number);
                        if clean {
                            entry.2.insert(number);
                        }
                    }
                }
            }
        }
        found
            .into_iter()
            .map(|(node, (score, any, clean))| {
                let level = if clean.len() == asked.len() {
                    Match::Exact
                } else if any.len() == asked.len() {
                    Match::Fuzzy
                } else {
                    Match::Related
                };
                (node, (level, score * any.len() as f64))
            })
            .collect()
    }
}

/// Every node that answers, the best first: those whose ID has the text, and
/// then each level by its score.
fn ranked<'a>(project: &LoadedProject, nodes: &[&'a Node], query: &str, fields: &[String]) -> Vec<(&'a Node, Match)> {
    let query = query.trim();
    if query.is_empty() {
        return nodes.iter().map(|node| (*node, Match::Exact)).collect();
    }
    let needle = query.strip_prefix('@').unwrap_or(query).to_lowercase();
    let mut literal: Vec<&Node> = nodes
        .iter()
        .copied()
        .filter(|node| is_asked(fields, ID) && node.id.to_lowercase().contains(&needle))
        .collect();
    literal.sort_by_key(|node| (node.id.chars().count(), node.id.as_str()));
    let seen: BTreeSet<&str> = literal.iter().map(|node| node.id.as_str()).collect();

    let asked = asked_words(query);
    let mut others: Vec<(Match, i64, &Node)> = Index::build(project, nodes, fields)
        .score(&asked)
        .into_iter()
        .map(|(position, (level, score))| (level, (score * 1e6).round() as i64, nodes[position]))
        .filter(|(_, _, node)| !seen.contains(node.id.as_str()))
        .collect();
    others.sort_by(|a, b| (a.0, -a.1, a.2.id.as_str()).cmp(&(b.0, -b.1, b.2.id.as_str())));
    literal
        .into_iter()
        .map(|node| (node, Match::Exact))
        .chain(others.into_iter().map(|(level, _, node)| (node, level)))
        .collect()
}

/// The part of a text around the first word that answers, in one line.
fn excerpt(text: &str, asked: &[Asked]) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let characters: Vec<char> = line.chars().collect();
    if characters.len() <= SNIPPET_CHARS {
        return line;
    }
    let mut at = 0;
    let mut start = 0;
    for part in characters.split(|character| !character.is_alphanumeric()) {
        let word = part.iter().collect::<String>().to_lowercase();
        if !word.is_empty() && asked.iter().any(|asked| asked.weigh(&word).is_some()) {
            start = at;
            break;
        }
        at += part.len() + 1;
    }
    let from = start.saturating_sub(SNIPPET_CHARS / 3).min(characters.len() - SNIPPET_CHARS);
    let to = from + SNIPPET_CHARS;
    let middle: String = characters[from..to].iter().collect();
    format!(
        "{}{}{}",
        if from > 0 { "…" } else { "" },
        middle.trim(),
        if to < characters.len() { "…" } else { "" }
    )
}

fn hit(node: &Node, level: Match, asked: &[Asked], fields: &[String]) -> Hit {
    // The value with most of the words; the first one, if several do.
    let mut best: Option<(usize, &str, String)> = None;
    for (key, value) in searched(node, fields) {
        let present = words(&value);
        let having = asked.iter().filter(|asked| present.iter().any(|word| asked.weigh(word).is_some())).count();
        if having > best.as_ref().map_or(0, |(most, ..)| *most) {
            best = Some((having, key, value));
        }
    }
    let title = field_text(node, "title");
    let first = || {
        let field = node.fields.iter().find(|field| matches!(field.value, Value::Prose { .. }))?;
        Some((0, field.key.as_str(), display_value(&field.value)))
    };
    let shown = best.or_else(|| if title.is_none() { first() } else { None });
    let (field, snippet) = shown.map(|(_, key, value)| (key.to_string(), excerpt(&value, asked))).unzip();
    Hit {
        id: node.id.clone(),
        kind: node.kind.clone(),
        title,
        file: node.file.clone(),
        level,
        field,
        snippet,
    }
}

pub fn search(project: &LoadedProject, request: &Request) -> Result<Found, Vec<Diagnostic>> {
    let types = &project.profile.types;
    let mut unknown: Vec<Diagnostic> = request
        .kinds
        .iter()
        .filter(|kind| !types.contains_key(*kind))
        .map(|kind| {
            let message = format!("Type '{kind}' does not exist; `dall schema` lists the types by their whole name");
            Diagnostic::error("E-TYPE-UNKNOWN", message, "")
        })
        .collect();
    let declared = |field: &String| field == ID || types.values().any(|def| def.fields.contains_key(field));
    unknown.extend(request.fields.iter().filter(|field| !declared(field)).map(|field| {
        Diagnostic::error("E-FIELD-UNKNOWN", format!("No type has a field '{field}'; `dall schema` lists them"), "")
    }));
    if !unknown.is_empty() {
        return Err(unknown);
    }

    let any_or = |wanted: &[String], test: &dyn Fn(&str) -> bool| wanted.is_empty() || wanted.iter().any(|one| test(one));
    let mut found = ranked(project, &project.all_nodes(), &request.query, &request.fields);
    found.retain(|(node, _)| {
        let folder = node.file.split_once('/').map_or(ROOT_FOLDER, |(folder, _)| folder);
        any_or(&request.ids, &|pattern| is_like(pattern, &node.id))
            && any_or(&request.kinds, &|kind| project.profile.accepts(kind, &node.kind))
            && any_or(&request.folders, &|wanted| wanted.trim_end_matches('/') == folder)
    });
    let mut counts = Counts::default();
    for (_, level) in &found {
        match level {
            Match::Exact => counts.exact += 1,
            Match::Fuzzy => counts.fuzzy += 1,
            Match::Related => counts.related += 1,
        }
    }
    found.retain(|(_, level)| *level <= request.upto);
    let asked = asked_words(&request.query);
    Ok(Found {
        total: found.len(),
        truncated: found.len() > request.limit,
        results: found.iter().take(request.limit).map(|(node, level)| hit(node, *level, &asked, &request.fields)).collect(),
        counts,
    })
}
