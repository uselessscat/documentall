//! Changes previewed in the viewer that wait for confirmation.
//!
//! A proposal keeps the exact bytes its preview was computed from, in the
//! memory of one server run. Once confirmed, or found out of date, only its
//! outcome is kept, so repeating the confirmation never writes twice.

use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::adapters::fs_store::{lock_project, ProjectLock};
use crate::operations::change::{current_revision, PlannedChange};

use super::Outcome;

const TIME_TO_LIVE: Duration = Duration::from_secs(30 * 60);
const MAX_PROPOSALS: usize = 32;
const MAX_BYTES: usize = 32 * 1024 * 1024;

/// A validated change that has not been written, with its dry-run outcome.
#[derive(Clone, Debug)]
pub(super) struct Prepared {
    pub change: PlannedChange,
    pub outcome: Outcome,
}

/// Validate a change and, if asked to, write it. A writer has the project for
/// itself from before `prepare` reads it until it is written, so what was
/// checked cannot change in between.
pub(super) fn run(
    root: &Path,
    write: bool,
    prepare: impl FnOnce() -> Result<Prepared, Outcome>,
) -> Result<Prepared, Outcome> {
    if !write {
        return prepare();
    }
    let lock = turn(root)?;
    let mut prepared = prepare()?;
    prepared.outcome = prepared.write(root, &lock);
    Ok(prepared)
}

/// The turn to write, or the outcome of not getting it in time.
pub(super) fn turn(root: &Path) -> Result<ProjectLock, Outcome> {
    lock_project(root).map_err(|busy| Outcome::load_failure(vec![busy], None))
}

impl Prepared {
    /// Persist the prepared bytes. The outcome is the previewed one, no longer
    /// marked as a dry run and with the revision that the project has now.
    pub fn write(&self, root: &Path, lock: &ProjectLock) -> Outcome {
        let revision = match self.change.persist(root, lock) {
            Ok(revision) => revision,
            Err(diagnostics) => return Outcome::load_failure(diagnostics, current_revision(root)),
        };
        let mut outcome = self.outcome.clone();
        outcome.revision = revision;
        outcome.data["dry_run"] = json!(false);
        outcome
    }

    fn size(&self) -> usize {
        // The outcome repeats the change as a diff, which is never larger than
        // both sides together plus some context.
        let diff = self.outcome.data["diff"].as_str().map_or(0, str::len);
        self.change.size() + diff
    }
}

pub(super) enum State {
    Pending(Box<Prepared>),
    /// Written or rejected for good: the answer to any further confirmation.
    Settled(Outcome),
}

struct Entry {
    id: String,
    since: Instant,
    bytes: usize,
    state: State,
}

#[derive(Default)]
pub(super) struct Proposals {
    /// Oldest first.
    entries: Vec<Entry>,
}

impl Proposals {
    /// Keep a proposal and return its ID. The oldest ones make room for it; it
    /// is always kept itself, so a preview can always be confirmed.
    pub fn add(&mut self, prepared: Prepared, now: Instant) -> Result<String, String> {
        let mut random = [0u8; 16];
        getrandom::fill(&mut random)
            .map_err(|err| format!("Could not generate the proposal ID: {err}"))?;
        let id = hex::encode(random);
        self.expire(now);
        self.entries.push(Entry {
            id: id.clone(),
            since: now,
            bytes: prepared.size(),
            state: State::Pending(Box::new(prepared)),
        });
        while self.entries.len() > 1
            && (self.entries.len() > MAX_PROPOSALS || self.bytes() > MAX_BYTES)
        {
            self.entries.remove(0);
        }
        Ok(id)
    }

    pub fn get(&mut self, id: &str, now: Instant) -> Option<&State> {
        self.expire(now);
        let entry = self.entries.iter().find(|entry| entry.id == id)?;
        Some(&entry.state)
    }

    /// Replace a proposal by its final outcome, kept for as long as a new one.
    pub fn settle(&mut self, id: &str, outcome: Outcome, now: Instant) {
        let Some(index) = self.entries.iter().position(|entry| entry.id == id) else {
            return;
        };
        let mut entry = self.entries.remove(index);
        entry.since = now;
        entry.bytes = match &outcome.data {
            Value::Null => 0,
            data => data["diff"].as_str().map_or(0, str::len),
        };
        entry.state = State::Settled(outcome);
        self.entries.push(entry);
    }

    fn bytes(&self) -> usize {
        self.entries.iter().map(|entry| entry.bytes).sum()
    }

    fn expire(&mut self, now: Instant) {
        self.entries
            .retain(|entry| now.duration_since(entry.since) < TIME_TO_LIVE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::fs_store::FileChange;

    fn prepared(bytes: usize) -> Prepared {
        let file = FileChange {
            path: "a.dall".to_string(),
            before: None,
            after: Some("x".repeat(bytes)),
        };
        Prepared {
            change: PlannedChange::new("sha256:0".to_string(), vec![file]),
            outcome: Outcome::success(json!({ "dry_run": true }), Vec::new(), None),
        }
    }

    #[test]
    fn proposals_expire_and_settling_renews_them() {
        let start = Instant::now();
        let mut proposals = Proposals::default();
        let first = proposals.add(prepared(1), start).unwrap();
        let second = proposals.add(prepared(1), start).unwrap();
        let later = start + TIME_TO_LIVE / 2;
        proposals.settle(&first, Outcome::io("done"), later);
        let end = start + TIME_TO_LIVE;
        assert!(matches!(
            proposals.get(&first, end),
            Some(State::Settled(_))
        ));
        assert!(proposals.get(&second, end).is_none());
        assert!(proposals.get(&first, later + TIME_TO_LIVE).is_none());
    }

    #[test]
    fn the_oldest_proposals_make_room() {
        let now = Instant::now();
        let mut proposals = Proposals::default();
        let ids: Vec<String> = (0..=MAX_PROPOSALS)
            .map(|_| proposals.add(prepared(1), now).unwrap())
            .collect();
        assert!(proposals.get(&ids[0], now).is_none());
        assert!(proposals.get(&ids[1], now).is_some());

        let large = proposals.add(prepared(MAX_BYTES + 1), now).unwrap();
        assert!(proposals.get(&large, now).is_some());
        assert_eq!(proposals.entries.len(), 1);
        proposals.add(prepared(1), now).unwrap();
        assert!(proposals.get(&large, now).is_none());
    }
}
