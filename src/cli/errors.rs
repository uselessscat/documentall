//! Usage/IO error output and clap parse-error handling.

use serde_json::{json, Value};

use crate::contract;
use crate::domain::model::Diagnostic;

use super::VERSION;

pub(super) fn usage_error(json: bool, message: impl AsRef<str>) -> i32 {
    let message = message.as_ref();
    if json {
        let diagnostic = Diagnostic::error("E-USAGE", message, "");
        contract::output_json(false, Value::Null, &[diagnostic], None);
    } else {
        eprintln!("error: {message}");
    }
    2
}

pub(super) fn io_error(json: bool, message: impl AsRef<str>) -> i32 {
    let message = message.as_ref();
    if json {
        let diagnostic = Diagnostic::error("E-IO", message, "");
        contract::output_json(false, Value::Null, &[diagnostic], None);
    } else {
        eprintln!("error: {message}");
    }
    2
}

fn print_text(text: &str) {
    print!("{text}");
    if !text.ends_with('\n') {
        println!();
    }
}

fn clap_message(err: &clap::Error) -> String {
    let rendered = err.to_string();
    let mut lines = rendered.lines();
    let first_line = lines.next().unwrap_or("invalid arguments").trim();
    let mut message = first_line
        .strip_prefix("error: ")
        .unwrap_or(first_line)
        .to_string();
    for line in lines {
        let line = line.trim();
        if line.is_empty() {
            break;
        }
        message.push(' ');
        message.push_str(line);
    }
    message
}

pub(super) fn handle_parse_error(err: clap::Error, json_mode: bool) -> i32 {
    use clap::error::ErrorKind;
    match err.kind() {
        ErrorKind::DisplayHelp => {
            let text = err.to_string();
            if json_mode {
                contract::output_json(true, json!({ "help": text }), &[], None);
            } else {
                print_text(&text);
            }
            0
        }
        ErrorKind::DisplayVersion => {
            let text = err.to_string();
            if json_mode {
                contract::output_json(true, json!({ "version": VERSION }), &[], None);
            } else {
                print_text(&text);
            }
            0
        }
        _ => {
            let message = clap_message(&err);
            if json_mode {
                let diagnostic = Diagnostic::error("E-USAGE", &message, "");
                contract::output_json(false, Value::Null, &[diagnostic], None);
            } else {
                let text = err.to_string();
                eprint!("{text}");
                if !text.ends_with('\n') {
                    eprintln!();
                }
            }
            2
        }
    }
}
