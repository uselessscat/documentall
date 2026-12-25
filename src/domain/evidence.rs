//! Evidence of a document: what the reserved word `_test` points to.
//!
//! `documentall.toml` declares strategies as `[tests.<name>]`, a type says with
//! the `strategy` of a `_check` which ones its documents use, and a document writes in
//! `_test` only what to look at: `_test: "<target>"`. When its type has several
//! strategies, the target carries the name: `_test: "<name>:<target>"`. The
//! kind of the strategy says what a target is and what is checked:
//!
//! | kind      | target         | checked                                     |
//! |-----------|----------------|---------------------------------------------|
//! | `code`    | `path::name`   | the test exists; its code is part of `h2_`  |
//! | `file`    | `path`         | the file exists; its bytes are part of `h2_`|
//! | `url`     | `https://...`  | only its form: the engine uses no network   |
//! | `command` | any text       | the program exits with 0 for that target    |
//! | `junit`   | `class::name`  | the last run in the reports passed          |
//! | `lcov`    | file or folder | lines executed in the reports reach `min`   |
//!
//! `*` is every result of a `junit` or `lcov` strategy. Results are not part
//! of any hash: they are produced again by every run, without anybody changing
//! what the document says. Programs are data of the project, which may come
//! from anywhere, so only an explicit request runs them (`dall check --run`).

use std::collections::BTreeMap;

use serde::Serialize;

use super::testcode::TestIndex;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StrategyKind {
    Code,
    File,
    Url,
    Command,
    Junit,
    Lcov,
}

impl StrategyKind {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "code" => Self::Code,
            "file" => Self::File,
            "url" => Self::Url,
            "command" => Self::Command,
            "junit" => Self::Junit,
            "lcov" => Self::Lcov,
            _ => return None,
        })
    }

    /// Whether it reads the files of `paths`.
    pub fn has_paths(self) -> bool {
        matches!(self, Self::Code | Self::Junit | Self::Lcov)
    }
}

/// Target that stands for every result.
const EVERYTHING: &str = "*";

/// What `dall check` makes of a test that no document links.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Unlinked {
    #[default]
    Warning,
    Error,
}

/// `[tests.<name>]` in `documentall.toml`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StrategyConfig {
    pub kind: StrategyKind,
    /// Directory that `paths` and targets are relative to, from the project
    /// root. It may be above it: documentation often lives next to the code.
    pub root: String,
    /// Code or reports to read, for the kinds that have them.
    pub paths: Vec<String>,
    /// Program and arguments of `command`; `{target}` in an argument is
    /// replaced, and without it the target is the last argument.
    pub command: Vec<String>,
    /// Seconds that `command` may take.
    pub timeout: u64,
    /// Lowest percentage of executed lines, for `lcov`.
    pub min: f64,
    /// Whether a test of `code` without a document fails `dall check`.
    pub unlinked: Unlinked,
}

/// Strategy name: a lowercase word that may hold digits, `-` and `_`.
pub fn is_strategy_name(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_lowercase())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_".contains(&byte))
}

/// Strategy and target of the `_test` of a document whose type declares the
/// strategies `declared`.
pub fn parse_link<'a>(value: &'a str, declared: &'a [String]) -> Result<(&'a str, &'a str), String> {
    let prefixed = value.split_once(':').filter(|(name, _)| declared.iter().any(|known| known == name));
    let (name, target) = match (prefixed, declared) {
        (Some(link), _) => link,
        (None, [only]) => (only.as_str(), value),
        (None, []) => return Err("no check of its type uses a strategy of documentall.toml: add _check <name> { strategy: ... } to it".to_string()),
        (None, several) => {
            return Err(format!("its type has several strategies, write \"<strategy>:<target>\" with one of {}", several.join(", ")))
        }
    };
    if target.trim().is_empty() {
        return Err("the target is empty".to_string());
    }
    Ok((name, target))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceStatus {
    /// The code or the file exists; the engine knows nothing of its result.
    Found,
    NotFound,
    Passed,
    Failed,
    /// No report has it, or it was skipped.
    NoResult,
    /// The engine did not look: a program without `--run`, or a URL.
    Unchecked,
    Covered,
    LowCoverage,
}

impl EvidenceStatus {
    /// Whether it supports its document, or at least says nothing against it.
    pub fn supports(self) -> bool {
        match self {
            Self::Found | Self::Passed | Self::Covered | Self::Unchecked => true,
            Self::NotFound | Self::Failed | Self::NoResult | Self::LowCoverage => false,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Found => "found",
            Self::NotFound => "not found",
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::NoResult => "no result",
            Self::Unchecked => "unchecked",
            Self::Covered => "covered",
            Self::LowCoverage => "low coverage",
        }
    }
}

/// A `_test` of a node and what is known about it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Evidence {
    pub strategy: String,
    pub target: String,
    pub kind: StrategyKind,
    pub status: EvidenceStatus,
    pub detail: String,
    /// What the hash of the node takes: `None` when the target is missing, and
    /// nothing for results.
    #[serde(skip)]
    pub digest: Option<String>,
}

impl Evidence {
    /// Its state in words. `*` is a whole report: only its result says something.
    pub fn describe(&self) -> String {
        let target = if self.target == EVERYTHING { String::new() } else { format!("{} ", self.target) };
        let detail = if self.detail.is_empty() { String::new() } else { format!(": {}", self.detail) };
        format!("{target}{}{detail}", self.status.label())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum RunResult {
    Skipped,
    Passed,
    Failed,
}

/// What was read for a strategy.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Strategy {
    pub config: StrategyConfig,
    /// Tests of `code`.
    pub code: TestIndex,
    /// Results of `junit`, by `class::name`.
    pub results: BTreeMap<String, RunResult>,
    /// Lines of `lcov`, by file: whether each one was executed.
    pub lines: BTreeMap<String, BTreeMap<u64, bool>>,
    /// Whether `command` accepted each target, and what it said.
    pub runs: BTreeMap<String, (bool, String)>,
    /// Reports that cannot be read, with the reason.
    pub broken: Vec<(String, String)>,
}

/// Every strategy by name.
pub type Strategies = BTreeMap<String, Strategy>;

impl Strategy {
    pub fn new(config: StrategyConfig) -> Self {
        Self {
            config,
            code: TestIndex::default(),
            results: BTreeMap::new(),
            lines: BTreeMap::new(),
            runs: BTreeMap::new(),
            broken: Vec::new(),
        }
    }

    /// Read a JUnit report. A test that appears again keeps its worst result.
    pub fn add_junit(&mut self, path: &str, source: &str) {
        let options = roxmltree::ParsingOptions { allow_dtd: false, ..Default::default() };
        let document = match roxmltree::Document::parse_with_options(source, options) {
            Ok(document) => document,
            Err(err) => return self.broken.push((path.to_string(), err.to_string())),
        };
        for case in document.descendants().filter(|node| node.has_tag_name("testcase")) {
            let suite = case.parent().and_then(|suite| suite.attribute("name"));
            let class = case.attribute("classname").or(suite).unwrap_or_default();
            let id = format!("{class}::{}", case.attribute("name").unwrap_or_default());
            let has = |tags: &[&str]| {
                case.children().any(|child| tags.contains(&child.tag_name().name()))
            };
            let result = if has(&["failure", "error"]) {
                RunResult::Failed
            } else if has(&["skipped"]) {
                RunResult::Skipped
            } else {
                RunResult::Passed
            };
            let known = self.results.entry(id).or_insert(result);
            *known = result.max(*known);
        }
    }

    /// Read an lcov report. `base` is the absolute root of the strategy, to
    /// make relative the files that a report names with their whole path.
    pub fn add_lcov(&mut self, path: &str, source: &str, base: &str) {
        let mut file: Option<String> = None;
        let mut records = 0;
        for line in source.lines().map(str::trim) {
            if let Some(name) = line.strip_prefix("SF:") {
                let name = name.replace('\\', "/");
                let relative = name
                    .strip_prefix(base)
                    .and_then(|rest| rest.strip_prefix('/'))
                    .unwrap_or(&name);
                file = Some(relative.trim_start_matches("./").to_string());
                records += 1;
            } else if line == "end_of_record" {
                file = None;
            } else if let (Some(file), Some(data)) = (&file, line.strip_prefix("DA:")) {
                let mut parts = data.split(',');
                let number = parts.next().and_then(|text| text.parse::<u64>().ok());
                let hits = parts.next().and_then(|text| text.parse::<f64>().ok());
                let (Some(number), Some(hits)) = (number, hits) else {
                    self.broken.push((path.to_string(), format!("invalid line '{line}'")));
                    return;
                };
                let lines = self.lines.entry(file.clone()).or_default();
                *lines.entry(number).or_default() |= hits > 0.0;
            }
        }
        if records == 0 {
            self.broken.push((path.to_string(), "it has no files".to_string()));
        }
    }

    /// Percentage of executed lines in a file, a folder or everything.
    fn covered(&self, target: &str) -> Option<f64> {
        let folder = target.trim_end_matches('/');
        let inside = |file: &str| {
            target == EVERYTHING
                || file
                    .strip_prefix(folder)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        let (mut executed, mut total) = (0usize, 0usize);
        for (_, lines) in self.lines.iter().filter(|(file, _)| inside(file)) {
            total += lines.len();
            executed += lines.values().filter(|line| **line).count();
        }
        (total > 0).then(|| 100.0 * executed as f64 / total as f64)
    }

    /// Evaluate a target. `file_digest` reads a file under the root.
    pub fn evidence(
        &self,
        name: &str,
        target: &str,
        file_digest: impl Fn(&str) -> Option<String>,
    ) -> Evidence {
        use EvidenceStatus::*;
        let (status, detail, digest) = match self.config.kind {
            StrategyKind::Code => match self.code.cases.get(target) {
                Some(case) => (Found, format!("{}:{}", case.file, case.line), Some(case.digest.clone())),
                None => (
                    NotFound,
                    "it was renamed or deleted, or it is outside the paths of the strategy".to_string(),
                    None,
                ),
            },
            StrategyKind::File => match file_digest(target) {
                Some(digest) => (Found, target.to_string(), Some(digest)),
                None => (NotFound, "no such file under the root of the strategy".to_string(), None),
            },
            _ => {
                let (status, detail) = self.result(target);
                (status, detail, Some(String::new()))
            }
        };
        Evidence {
            strategy: name.to_string(),
            target: target.to_string(),
            kind: self.config.kind,
            status,
            detail,
            digest,
        }
    }

    fn result(&self, target: &str) -> (EvidenceStatus, String) {
        use EvidenceStatus::*;
        let missing = || (NoResult, "no report has it".to_string());
        match self.config.kind {
            StrategyKind::Junit if target == EVERYTHING => {
                let count = |wanted| self.results.values().filter(|found| **found == wanted).count();
                match (count(RunResult::Passed), count(RunResult::Failed)) {
                    (0, 0) => missing(),
                    (passed, 0) => (Passed, format!("{passed} passed")),
                    (passed, failed) => (Failed, format!("{passed} passed, {failed} failed")),
                }
            }
            StrategyKind::Junit => match self.results.get(target) {
                Some(RunResult::Passed) => (Passed, "last run".to_string()),
                Some(RunResult::Failed) => (Failed, "last run".to_string()),
                Some(RunResult::Skipped) => (NoResult, "it was skipped".to_string()),
                None => missing(),
            },
            StrategyKind::Lcov => match self.covered(target) {
                Some(found) => (
                    if found >= self.config.min { Covered } else { LowCoverage },
                    // Rounded down: it never shows a minimum that it misses.
                    format!("{:.1}% of lines, minimum {}%", (found * 10.0).floor() / 10.0, self.config.min),
                ),
                None => missing(),
            },
            StrategyKind::Command => match self.runs.get(target) {
                Some((passed, detail)) => (if *passed { Passed } else { Failed }, detail.clone()),
                None => (Unchecked, "dall check --run asks its program".to_string()),
            },
            _ => (Unchecked, "the engine uses no network".to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strategy(kind: StrategyKind, min: f64) -> Strategy {
        let (paths, command) = (Vec::new(), Vec::new());
        Strategy::new(StrategyConfig { kind, root: ".".into(), paths, command, timeout: 1, min, unlinked: Unlinked::default() })
    }

    fn check(strategy: &Strategy, target: &str) -> (EvidenceStatus, String) {
        let found = strategy.evidence("x", target, |_| None);
        // Results never reach a hash.
        assert_eq!(found.digest.as_deref(), Some(""));
        (found.status, found.detail)
    }

    #[test]
    fn a_document_names_the_strategy_only_when_its_type_has_several() {
        let one = ["rust".to_string()];
        let two = ["rust".to_string(), "lint".to_string()];
        assert_eq!(parse_link("src/a.rs::b", &one), Ok(("rust", "src/a.rs::b")));
        assert_eq!(parse_link("rust:src/a.rs::b", &one), Ok(("rust", "src/a.rs::b")));
        assert_eq!(parse_link("https://x.test/1", &one), Ok(("rust", "https://x.test/1")));
        assert_eq!(parse_link("lint:src/a.rs", &two), Ok(("lint", "src/a.rs")));
        assert!(parse_link("src/a.rs::b", &two).is_err());
        assert!(parse_link("src/a.rs::b", &[]).is_err());
        assert!(parse_link("rust: ", &one).is_err());
    }

    #[test]
    fn junit_results_are_read_by_class_and_name() {
        let mut runs = strategy(StrategyKind::Junit, 0.0);
        assert_eq!(check(&runs, "*").0, EvidenceStatus::NoResult);
        runs.add_junit(
            "a.xml",
            r#"<?xml version="1.0"?><testsuites><testsuite name="s">
              <testcase classname="a.test.ts" name="sum &gt; adds"/>
              <testcase name="lone"/>
              <testcase name="later"><skipped/></testcase>
            </testsuite></testsuites>"#,
        );
        assert_eq!(check(&runs, "a.test.ts::sum > adds").0, EvidenceStatus::Passed);
        assert_eq!(check(&runs, "s::lone").0, EvidenceStatus::Passed);
        assert_eq!(check(&runs, "s::later").0, EvidenceStatus::NoResult);
        assert_eq!(check(&runs, "s::other").0, EvidenceStatus::NoResult);
        assert_eq!(check(&runs, "*").0, EvidenceStatus::Passed);
        // The worst result of a repeated test counts.
        runs.add_junit(
            "b.xml",
            r#"<testsuite name="s"><testcase name="lone"><failure>no</failure></testcase></testsuite>"#,
        );
        assert_eq!(check(&runs, "s::lone").0, EvidenceStatus::Failed);
        assert_eq!(check(&runs, "*"), (EvidenceStatus::Failed, "1 passed, 1 failed".into()));
        runs.add_junit("c.xml", "<testsuite>");
        assert_eq!(runs.broken.len(), 1);
    }

    #[test]
    fn coverage_counts_executed_lines_of_a_file_a_folder_or_everything() {
        let mut lines = strategy(StrategyKind::Lcov, 75.0);
        lines.add_lcov(
            "lcov.info",
            "TN:\nSF:/code/src/a.rs\nDA:1,1\nDA:2,0\nend_of_record\nSF:src/b/c.rs\nDA:1,3\nDA:2,1\nend_of_record\n",
            "/code",
        );
        assert_eq!(
            check(&lines, "src/a.rs"),
            (EvidenceStatus::LowCoverage, "50.0% of lines, minimum 75%".into())
        );
        assert_eq!(check(&lines, "src/b/").0, EvidenceStatus::Covered);
        assert_eq!(check(&lines, "*").0, EvidenceStatus::Covered);
        assert_eq!(check(&lines, "src/b/c").0, EvidenceStatus::NoResult);
        // Another report adds the lines that it executed.
        lines.add_lcov("more.info", "SF:src/a.rs\nDA:2,1\nend_of_record\n", "/code");
        assert_eq!(check(&lines, "src/a.rs").0, EvidenceStatus::Covered);
        lines.add_lcov("bad.info", "nothing", "/code");
        assert_eq!(lines.broken.len(), 1);
    }
}
