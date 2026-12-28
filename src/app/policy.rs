//! Shared application policy: structured outcomes, exit classes and the rules
//! that decide whether a diagnostic blocks a command.

use serde_json::Value;

use crate::domain::model::{Diagnostic, Severity};
use crate::operations::ack_index::{W_ACK_MISSING, W_REF_STALE};
use crate::operations::findings::{count, Counts};
use crate::operations::validate::{is_unmet_check, E_HASH_MISMATCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitClass {
    Success,
    DomainRejection,
    UsageOrIo,
}

impl ExitClass {
    pub fn code(self) -> i32 {
        match self {
            ExitClass::Success => 0,
            ExitClass::DomainRejection => 1,
            ExitClass::UsageOrIo => 2,
        }
    }
}

/// Structured result of an application use case. The CLI layer is responsible
/// for rendering it (human or JSON envelope) and exiting with `exit.code()`.
#[derive(Clone, Debug)]
pub struct Outcome {
    pub ok: bool,
    pub data: Value,
    pub diagnostics: Vec<Diagnostic>,
    /// Findings that exist and are not in `diagnostics`, by code.
    pub omitted: Counts,
    pub revision: Option<String>,
    pub exit: ExitClass,
    /// When set, a human (non-JSON) renderer should print `error: {message}`
    /// to stderr instead of the diagnostic list; JSON still emits the envelope.
    pub plain_error: Option<String>,
}

impl Outcome {
    pub(crate) fn success(
        data: Value,
        diagnostics: Vec<Diagnostic>,
        revision: Option<String>,
    ) -> Self {
        Self {
            ok: true,
            data,
            diagnostics,
            omitted: Counts::new(),
            revision,
            exit: ExitClass::Success,
            plain_error: None,
        }
    }

    /// A completed command whose `ok` flag may still be false (exit 1) while
    /// carrying a data payload, e.g. `check`, `trace` or `sources`.
    pub(crate) fn completed(
        ok: bool,
        data: Value,
        diagnostics: Vec<Diagnostic>,
        revision: Option<String>,
    ) -> Self {
        Self {
            ok,
            data,
            diagnostics,
            omitted: Counts::new(),
            revision,
            exit: if ok {
                ExitClass::Success
            } else {
                ExitClass::DomainRejection
            },
            plain_error: None,
        }
    }

    /// Keep only the findings that answer the command and count the others.
    pub(crate) fn showing(mut self, answers: impl Fn(&Diagnostic) -> bool) -> Self {
        let (shown, others): (Vec<_>, Vec<_>) = self.diagnostics.into_iter().partition(answers);
        self.diagnostics = shown;
        self.omitted(count(&others))
    }

    pub(crate) fn omitted(mut self, others: Counts) -> Self {
        for (code, times) in others {
            *self.omitted.entry(code).or_default() += times;
        }
        self
    }

    /// Warnings are not why something fails: with an error, they only count.
    fn failure(self) -> Self {
        if ExitPolicy::has_errors(&self.diagnostics) {
            self.showing(|diagnostic| diagnostic.severity == Severity::Error)
        } else {
            self
        }
    }

    /// Domain rejection with no data payload (validation / not-found failures).
    pub(crate) fn domain_failure(diagnostics: Vec<Diagnostic>, revision: Option<String>) -> Self {
        Self {
            ok: false,
            data: Value::Null,
            diagnostics,
            omitted: Counts::new(),
            revision,
            exit: ExitClass::DomainRejection,
            plain_error: None,
        }
        .failure()
    }

    /// Failure while loading the project/profile; exit class is derived from
    /// the diagnostic codes by [`ExitPolicy::load_exit_class`].
    pub(crate) fn load_failure(diagnostics: Vec<Diagnostic>, revision: Option<String>) -> Self {
        let exit = ExitPolicy::load_exit_class(&diagnostics);
        Self {
            ok: false,
            data: Value::Null,
            diagnostics,
            omitted: Counts::new(),
            revision,
            exit,
            plain_error: None,
        }
        .failure()
    }

    pub(crate) fn usage(message: impl Into<String>) -> Self {
        let message = message.into();
        let diagnostic = Diagnostic::error("E-USAGE", &message, "");
        Self {
            ok: false,
            data: Value::Null,
            diagnostics: vec![diagnostic],
            omitted: Counts::new(),
            revision: None,
            exit: ExitClass::UsageOrIo,
            plain_error: Some(message),
        }
    }

    pub(crate) fn io(message: impl Into<String>) -> Self {
        let message = message.into();
        let diagnostic = Diagnostic::error("E-IO", &message, "");
        Self {
            ok: false,
            data: Value::Null,
            diagnostics: vec![diagnostic],
            omitted: Counts::new(),
            revision: None,
            exit: ExitClass::UsageOrIo,
            plain_error: Some(message),
        }
    }
}

/// Centralized business policy for diagnostics and exit codes.
pub struct ExitPolicy;

impl ExitPolicy {
    /// An error blocks read commands unless it is an unmet check
    /// (those are reported, not fatal, for read operations).
    pub fn is_blocking_read_error(diagnostic: &Diagnostic) -> bool {
        diagnostic.severity == Severity::Error && !is_unmet_check(diagnostic)
    }

    /// A node edited by hand says what it says: it can be read, with a warning,
    /// while nothing can be written nor exported.
    pub fn is_edited_by_hand(diagnostic: &Diagnostic) -> bool {
        diagnostic.code == E_HASH_MISMATCH
    }

    pub fn has_errors(diagnostics: &[Diagnostic]) -> bool {
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.severity == Severity::Error)
    }

    /// `--strict` promotes every warning to an error. Codes stay stable
    /// (`W-ACK-MISSING`, `W-REF-STALE`, `W-CHECK-*`,
    /// `W-MENTION-UNRESOLVED`); only the reported severity changes, so a strict
    /// run exits 1 while the default run exits 0.
    pub fn apply_strict(diagnostics: Vec<Diagnostic>, strict: bool) -> Vec<Diagnostic> {
        if !strict {
            return diagnostics;
        }
        diagnostics
            .into_iter()
            .map(|mut diagnostic| {
                if diagnostic.severity == Severity::Warning {
                    diagnostic.severity = Severity::Error;
                }
                diagnostic
            })
            .collect()
    }

    /// `--strict` without the reviews that are pending: they are for whoever
    /// reads, and what was written can be right before that.
    pub fn apply_strict_but_reviews(diagnostics: Vec<Diagnostic>) -> Vec<Diagnostic> {
        diagnostics
            .into_iter()
            .map(|mut diagnostic| {
                let review = [W_ACK_MISSING, W_REF_STALE].contains(&diagnostic.code.as_str());
                if diagnostic.severity == Severity::Warning && !review {
                    diagnostic.severity = Severity::Error;
                }
                diagnostic
            })
            .collect()
    }

    /// Missing profile or I/O errors are usage/IO failures (exit 2); any other
    /// diagnostic is a domain rejection (exit 1).
    pub fn load_exit_class(diagnostics: &[Diagnostic]) -> ExitClass {
        if diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E-PROFILE-MISSING" || diagnostic.code == "E-IO")
        {
            ExitClass::UsageOrIo
        } else {
            ExitClass::DomainRejection
        }
    }
}
