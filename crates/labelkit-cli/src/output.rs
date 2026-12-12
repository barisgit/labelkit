//! The JSON envelope, human output, and exit codes.

use std::io::{self, Write as _};
use std::process::ExitCode;

use labelkit_ops::labelkit::Error;
use serde_json::{Value, json};

/// Print a successful result.
pub fn success(data: &Value, json: bool) -> ExitCode {
    let mut stdout = io::stdout().lock();
    let written = if json {
        writeln!(stdout, "{}", json!({ "ok": true, "data": data }))
    } else {
        writeln!(stdout, "{}", human(data, 0).trim_end())
    };
    if written.is_err() {
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

/// Print a failure: the envelope on stdout with `--json`, otherwise text on stderr.
pub fn failure(error: &Error, json: bool) -> ExitCode {
    let _ = if json {
        writeln!(
            io::stdout().lock(),
            "{}",
            json!({ "ok": false, "error": error })
        )
    } else {
        writeln!(
            io::stderr().lock(),
            "error[{}]: {}\nhint: {}",
            error.code,
            error.message,
            error.hint
        )
    };
    ExitCode::from(error.kind().exit_code())
}

/// Readable text for people: `key: value` lines, nested values indented.
fn human(value: &Value, depth: usize) -> String {
    let pad = "  ".repeat(depth);
    match value {
        Value::Object(map) => map
            .iter()
            .filter(|(_, v)| !v.is_null())
            .map(|(key, v)| match v {
                Value::Object(_) => format!("{pad}{key}:\n{}", human(v, depth + 1)),
                Value::Array(items) if items.iter().any(Value::is_object) => {
                    format!("{pad}{key}:\n{}", human(v, depth + 1))
                }
                _ => format!("{pad}{key}: {}\n", scalar(v)),
            })
            .collect(),
        Value::Array(items) => items
            .iter()
            .flat_map(|item| [format!("{pad}-\n"), human(item, depth + 1)])
            .collect(),
        other => format!("{pad}{}\n", scalar(other)),
    }
}

fn scalar(value: &Value) -> String {
    match value {
        Value::String(text) => text.replace('\n', "\\n"),
        Value::Array(items) => items.iter().map(scalar).collect::<Vec<_>>().join(", "),
        other => other.to_string(),
    }
}
