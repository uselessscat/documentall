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

use serde::{Deserialize, Serialize};

use super::testcode::TestIndex;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
    // `junit::works` is a target, not `:works` for the strategy `junit`.
    let is_path = |rest: &str| rest.starts_with(':') && !rest.starts_with("::");
    let prefixed =
        value.split_once(':').filter(|(name, rest)| declared.iter().any(|known| known == name) && !is_path(rest));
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
    /// Whether it supports its document.
    pub fn supports(self) -> bool {
        matches!(self, Self::Found | Self::Passed | Self::Covered)
    }

    /// Whether it says something against its document. What nobody looked at
    /// neither supports it nor goes against it.
    pub fn is_against(self) -> bool {
        !self.supports() && self != Self::Unchecked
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

/// Tests that a JUnit report counts in its totals but does not list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Untold {
    pub tests: usize,
    /// Failures and skipped tests that it counts, but no test that it lists has.
    pub failed: usize,
    pub skipped: usize,
}

impl Untold {
    /// The difference between the totals of a suite and what is inside. A suite
    /// repeats the totals of the ones that it holds, so only the largest counts.
    fn of(suite: roxmltree::Node) -> Self {
        let mut inside = Self::default();
        for child in suite.children().filter(roxmltree::Node::is_element) {
            let found = Self::of(child);
            inside.tests += found.tests;
            inside.failed += found.failed;
            inside.skipped += found.skipped;
        }
        if !matches!(suite.tag_name().name(), "testsuite" | "testsuites") {
            return inside;
        }
        let total = |name| suite.attribute(name).and_then(|text| text.trim().parse::<usize>().ok()).unwrap_or(0);
        let cases: Vec<RunResult> =
            suite.descendants().filter(|node| node.has_tag_name("testcase")).map(result_of).collect();
        let untold = |counted: usize, result| {
            counted.saturating_sub(cases.iter().filter(|found| **found == result).count())
        };
        Self {
            tests: inside.tests.max(total("tests").saturating_sub(cases.len())),
            failed: inside.failed.max(untold(total("failures").saturating_add(total("errors")), RunResult::Failed)),
            skipped: inside.skipped.max(untold(total("skipped").saturating_add(total("disabled")), RunResult::Skipped)),
        }
    }
}

fn result_of(case: roxmltree::Node) -> RunResult {
    let has = |tags: &[&str]| case.children().any(|child| tags.contains(&child.tag_name().name()));
    if has(&["failure", "error"]) {
        RunResult::Failed
    } else if has(&["skipped"]) || case.attribute("status") == Some("notrun") {
        RunResult::Skipped
    } else {
        RunResult::Passed
    }
}

/// What was read for a strategy.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Strategy {
    pub config: StrategyConfig,
    /// Tests of `code`.
    pub code: TestIndex,
    /// Results of `junit`, by `class::name`.
    pub results: BTreeMap<String, RunResult>,
    /// What the reports of `junit` count and do not detail.
    pub untold: Untold,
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
            untold: Untold::default(),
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
        let untold = Untold::of(document.root_element());
        self.untold.tests += untold.tests;
        self.untold.failed += untold.failed;
        self.untold.skipped += untold.skipped;
        for case in document.descendants().filter(|node| node.has_tag_name("testcase")) {
            let suite = case.parent().and_then(|suite| suite.attribute("name"));
            let class = case.attribute("classname").or(suite).unwrap_or_default();
            let id = format!("{class}::{}", case.attribute("name").unwrap_or_default());
            let result = result_of(case);
            let known = self.results.entry(id).or_insert(result);
            *known = result.max(*known);
        }
    }

    /// Read an lcov report. `base` is the absolute root of the strategy, to
    /// make relative the files that a report names with their whole path. A
    /// damaged report counts for nothing: half of it would say what it does not.
    pub fn add_lcov(&mut self, path: &str, source: &str, base: &str) {
        match read_lcov(source, base) {
            Ok(files) => {
                for (file, found) in files {
                    let lines = self.lines.entry(file).or_default();
                    for (number, executed) in found {
                        *lines.entry(number).or_default() |= executed;
                    }
                }
            }
            Err(reason) => self.broken.push((path.to_string(), reason)),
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
        let (status, detail) = self.reported(target);
        // Nobody can speak for everything without one of the reports.
        if target == EVERYTHING && status.supports() && !self.broken.is_empty() {
            return (EvidenceStatus::NoResult, format!("{detail}, but a report cannot be read"));
        }
        (status, detail)
    }

    fn reported(&self, target: &str) -> (EvidenceStatus, String) {
        use EvidenceStatus::*;
        let missing = || (NoResult, "no report has it".to_string());
        match self.config.kind {
            StrategyKind::Junit if target == EVERYTHING => {
                let count = |wanted| self.results.values().filter(|found| **found == wanted).count();
                let failed = count(RunResult::Failed) + self.untold.failed;
                let counts = [
                    (count(RunResult::Passed), "passed"),
                    (failed, "failed"),
                    (count(RunResult::Skipped) + self.untold.skipped, "skipped"),
                    (self.untold.tests, "without detail"),
                ];
                let said: Vec<String> =
                    counts.iter().filter(|(count, _)| *count > 0).map(|(count, what)| format!("{count} {what}")).collect();
                match said.len() {
                    0 => missing(),
                    _ if failed > 0 => (Failed, said.join(", ")),
                    // Everything passed only if each one of them did.
                    1 if counts[0].0 > 0 => (Passed, said.join(", ")),
                    _ => (NoResult, said.join(", ")),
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

type Lines = BTreeMap<u64, bool>;

/// Every file of an lcov report, with whether each line was executed.
fn read_lcov(source: &str, base: &str) -> Result<BTreeMap<String, Lines>, String> {
    let mut files: BTreeMap<String, Lines> = BTreeMap::new();
    let mut open: Option<String> = None;
    for line in source.lines().map(str::trim) {
        let invalid = || format!("invalid line '{line}'");
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "end_of_record" {
            open.take().ok_or_else(invalid)?;
            continue;
        }
        let (key, data) = line.split_once(':').ok_or_else(invalid)?;
        match key {
            "SF" => {
                let name = data.replace('\\', "/");
                let relative = name.strip_prefix(base).and_then(|rest| rest.strip_prefix('/')).unwrap_or(&name);
                let name = relative.trim_start_matches("./").to_string();
                if name.is_empty() || open.is_some() {
                    return Err(invalid());
                }
                files.entry(name.clone()).or_default();
                open = Some(name);
            }
            "DA" => {
                let file = open.as_ref().ok_or_else(invalid)?;
                let mut parts = data.split(',');
                let number = parts.next().and_then(|text| text.parse::<u64>().ok()).ok_or_else(invalid)?;
                let hits = parts.next().and_then(|text| text.parse::<f64>().ok()).filter(|hits| hits.is_finite());
                let executed = hits.ok_or_else(invalid)? > 0.0;
                *files.entry(file.clone()).or_default().entry(number).or_default() |= executed;
            }
            // Functions, branches, totals and what other versions add.
            _ if !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_uppercase() || byte == b'_') => {}
            _ => return Err(invalid()),
        }
    }
    if let Some(file) = open {
        return Err(format!("it ends in the middle of '{file}'"));
    }
    if files.is_empty() {
        return Err("it has no files".to_string());
    }
    Ok(files)
}

/// Whether a text is a whole `http` or `https` address: with a host, and with
/// a port only if it is a valid one.
pub fn is_web_address(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://")) else {
        return false;
    };
    if text.chars().any(|ch| ch.is_whitespace() || ch.is_control() || matches!(ch, '<' | '>' | '"' | '\\')) {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let server = authority.rsplit_once('@').map_or(authority, |(_, server)| server);
    let (host, port) = match server.strip_prefix('[') {
        Some(inside) => {
            let Some((address, after)) = inside.split_once(']') else { return false };
            if address.parse::<std::net::Ipv6Addr>().is_err() || !(after.is_empty() || after.starts_with(':')) {
                return false;
            }
            (None, after.strip_prefix(':'))
        }
        None => match server.split_once(':') {
            Some((host, port)) => (Some(host), Some(port)),
            None => (Some(server), None),
        },
    };
    let label = |label: &str| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|ch| ch.is_alphanumeric() || matches!(ch, '-' | '_'))
    };
    host.is_none_or(|host| host.strip_suffix('.').unwrap_or(host).split('.').all(label))
        && port.is_none_or(|port| port.bytes().all(|byte| byte.is_ascii_digit()) && port.parse::<u16>().is_ok())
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
        assert_eq!(check(&runs, "*"), (EvidenceStatus::NoResult, "2 passed, 1 skipped".into()));
        // The worst result of a repeated test counts.
        runs.add_junit(
            "b.xml",
            r#"<testsuite name="s"><testcase name="lone"><failure>no</failure></testcase></testsuite>"#,
        );
        assert_eq!(check(&runs, "s::lone").0, EvidenceStatus::Failed);
        assert_eq!(check(&runs, "*"), (EvidenceStatus::Failed, "1 passed, 1 failed, 1 skipped".into()));
        runs.add_junit("c.xml", "<testsuite>");
        assert_eq!(runs.broken.len(), 1);
    }

    #[test]
    fn a_junit_report_passes_only_if_all_that_it_counts_did() {
        use EvidenceStatus::*;
        let all = |suites: &str| {
            let mut runs = strategy(StrategyKind::Junit, 0.0);
            runs.add_junit("a.xml", suites);
            check(&runs, "*")
        };
        let one = r#"<testcase name="a"/>"#;
        assert_eq!(all(&format!(r#"<testsuite tests="1" failures="0">{one}</testsuite>"#)), (Passed, "1 passed".into()));
        for (totals, status, detail) in [
            (r#"tests="2" failures="1""#, Failed, "1 passed, 1 failed, 1 without detail"),
            (r#"tests="1" errors="1""#, Failed, "1 passed, 1 failed"),
            (r#"tests="2""#, NoResult, "1 passed, 1 without detail"),
            (r#"tests="1" skipped="1""#, NoResult, "1 passed, 1 skipped"),
        ] {
            assert_eq!(all(&format!("<testsuite {totals}>{one}</testsuite>")), (status, detail.into()));
            // The one that holds it repeats its totals.
            let suites = format!("<testsuites {totals}><testsuite {totals}>{one}</testsuite></testsuites>");
            assert_eq!(all(&suites), (status, detail.into()));
        }
        assert_eq!(all(r#"<testsuite tests="1" failures="1"/>"#).0, Failed);
    }

    #[test]
    fn a_target_can_start_like_the_name_of_its_strategy() {
        let one = ["junit".to_string()];
        assert_eq!(parse_link("junit::works", &one), Ok(("junit", "junit::works")));
        assert_eq!(parse_link("junit:junit::works", &one), Ok(("junit", "junit::works")));
        // A test without a class.
        assert_eq!(parse_link("junit:::works", &one), Ok(("junit", "::works")));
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

    #[test]
    fn a_damaged_report_counts_for_nothing() {
        for damaged in [
            "SF:src/a.rs\nDA:1,1\nDA:broken\nend_of_record\n",
            "SF:src/a.rs\nDA:1,1\nDA:2,NaN\nend_of_record\n",
            "SF:src/a.rs\nDA:1,1\n<html>\nend_of_record\n",
            // Cut short, between records and inside one.
            "SF:src/a.rs\nDA:1,1\n",
            "SF:src/a.rs\nDA:1,1\nSF:src/b.rs\nDA:1,0\nend_of_record\n",
            "SF:src/a.rs\nDA:1,1\nend_of_record\nDA:2,0\n",
            "SF:\nDA:1,1\nend_of_record\n",
        ] {
            let mut lines = strategy(StrategyKind::Lcov, 75.0);
            lines.add_lcov("bad.info", damaged, "/code");
            assert_eq!(lines.broken.len(), 1, "{damaged}");
            assert!(lines.lines.is_empty(), "{damaged}");
            assert_eq!(check(&lines, "*").0, EvidenceStatus::NoResult);
            // Another report still speaks for its files, but not for everything.
            lines.add_lcov("good.info", "SF:src/c.rs\nFN:1,main\nDA:1,1,checksum\nLF:1\nend_of_record\n", "/code");
            assert_eq!(check(&lines, "src/c.rs").0, EvidenceStatus::Covered);
            assert_eq!(check(&lines, "*").0, EvidenceStatus::NoResult);
        }
    }

    #[test]
    fn a_web_address_has_a_host() {
        for good in [
            "https://ci.example/run/7",
            "HTTP://localhost:8080?q=1#a",
            "https://user@x.test.",
            "http://[::1]:80/a",
            "https://münchen.example/ñ",
            "http://127.0.0.1",
        ] {
            assert!(is_web_address(good), "{good}");
        }
        for bad in [
            "https://", "https:///run", "https://?q", "https://:80", "https://a b.test", "https://a..b", "https://-a.test",
            "https://x.test:port", "https://x.test:99999", "https://[::1", "https://[zz]/", "ftp://x.test", "x.test", "https:/x.test",
            "https://user@", "",
        ] {
            assert!(!is_web_address(bad), "{bad}");
        }
    }
}
