//! Shared application policy: structured outcomes, exit classes and the rules
//! that decide whether a diagnostic blocks a command.

use serde_json::Value;

use crate::domain::model::{Diagnostic, Severity};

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
            revision,
            exit: ExitClass::Success,
            plain_error: None,
        }
    }

    /// A completed command whose `ok` flag may still be false (exit 1) while
    /// carrying a data payload, e.g. `check`, `trace --gaps` or `sources`.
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
            revision,
            exit: if ok {
                ExitClass::Success
            } else {
                ExitClass::DomainRejection
            },
            plain_error: None,
        }
    }

    /// Domain rejection with no data payload (validation / not-found failures).
    pub(crate) fn domain_failure(diagnostics: Vec<Diagnostic>, revision: Option<String>) -> Self {
        Self {
            ok: false,
            data: Value::Null,
            diagnostics,
            revision,
            exit: ExitClass::DomainRejection,
            plain_error: None,
        }
    }

    /// Failure while loading the project/profile; exit class is derived from
    /// the diagnostic codes by [`ExitPolicy::load_exit_class`].
    pub(crate) fn load_failure(diagnostics: Vec<Diagnostic>, revision: Option<String>) -> Self {
        let exit = ExitPolicy::load_exit_class(&diagnostics);
        Self {
            ok: false,
            data: Value::Null,
            diagnostics,
            revision,
            exit,
            plain_error: None,
        }
    }

    pub(crate) fn usage(message: impl Into<String>) -> Self {
        let message = message.into();
        let diagnostic = Diagnostic::error("E-USAGE", &message, "");
        Self {
            ok: false,
            data: Value::Null,
            diagnostics: vec![diagnostic],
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
            revision: None,
            exit: ExitClass::UsageOrIo,
            plain_error: Some(message),
        }
    }
}

/// Centralized business policy for diagnostics and exit codes.
pub struct ExitPolicy;

impl ExitPolicy {
    /// An error blocks read commands unless it is a source-status or coverage
    /// diagnostic (those are reported, not fatal, for read operations).
    pub fn is_blocking_read_error(diagnostic: &Diagnostic) -> bool {
        if diagnostic.severity != Severity::Error {
            return false;
        }
        !(diagnostic.code.starts_with("E-SOURCE-") || diagnostic.code.contains("COVERAGE"))
    }

    pub fn has_errors(diagnostics: &[Diagnostic]) -> bool {
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.severity == Severity::Error)
    }

    /// `--strict` promotes every warning to an error. Codes stay stable
    /// (`W-ACK-MISSING`, `W-REF-STALE`, `W-SOURCE-*`, `W-COVERAGE-*`,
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
