//! Parse template variables and publish single or series previews.
use crate::cli::{Output, TemplateFlags};
use labelkit_ops::{
    Template,
    labelkit::{Error, ErrorCode, Result},
};
use serde_json::{Value, json};
mod data;
use std::path::Path;

fn invalid(message: impl Into<String>) -> Error {
    Error::new(ErrorCode::InvalidTemplate, message.into())
}

pub(super) fn single(flags: &TemplateFlags) -> Result<Value> {
    let data = input(flags)?;
    if !data.is_object() {
        return Err(invalid(
            "Printing requires one JSON object. Use render and batch for a series.",
        ));
    }
    with_vars(data, flags)
}

fn input(flags: &TemplateFlags) -> Result<Value> {
    let Some(path) = flags.data.as_deref() else {
        return Ok(json!({}));
    };
    let bytes = super::read(path)?;
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("csv"))
    {
        return data::parse(&bytes).map_err(|e| invalid(e.to_string()));
    }
    let mut reader = csv::Reader::from_reader(bytes.as_slice());
    let headers = reader
        .headers()
        .map_err(|e| invalid(e.to_string()))?
        .clone();
    for (i, key) in headers.iter().enumerate() {
        if key.trim().is_empty() || headers.iter().take(i).any(|k| k == key) {
            return Err(invalid("CSV headers must be nonempty and unique."));
        }
    }
    let mut rows = Vec::new();
    for row in reader.records() {
        let row = row.map_err(|e| invalid(e.to_string()))?;
        rows.push(Value::Object(
            headers
                .iter()
                .zip(&row)
                .map(|(k, v)| (k.to_owned(), Value::from(v)))
                .collect(),
        ));
    }
    Ok(Value::Array(rows))
}

fn with_vars(mut row: Value, flags: &TemplateFlags) -> Result<Value> {
    let fields = row
        .as_object_mut()
        .ok_or_else(|| invalid("Expected an object for each label."))?;
    for var in &flags.vars {
        let (key, value) = var
            .split_once('=')
            .ok_or_else(|| invalid("Use --var NAME=VALUE."))?;
        if key.trim().is_empty() || fields.insert(key.into(), Value::from(value)).is_some() {
            return Err(invalid(format!("Empty or duplicate variable: {key:?}.")));
        }
    }
    Ok(row)
}

pub(super) fn render(
    template: &Template<'_>,
    flags: &TemplateFlags,
    output: &Output,
) -> Result<Value> {
    let data = input(flags)?;
    let Value::Array(rows) = data else {
        return super::saved(
            &template.render(&with_vars(data, flags)?)?,
            template.fonts(),
            output,
        );
    };
    let dir = output
        .output
        .as_deref()
        .ok_or_else(|| invalid("For a series pass --output NEW_DIRECTORY."))?;
    if rows.is_empty() || rows.len() > 1000 {
        return Err(invalid("Provide 1 to 1000 rows per series."));
    }
    let parent = dir
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let parent = parent.canonicalize().map_err(|e| io_error(dir, &e))?;
    let dest = parent.join(
        dir.file_name()
            .ok_or_else(|| invalid("Expected a new output directory."))?,
    );
    let staging = tempfile::tempdir_in(&parent).map_err(|e| io_error(dir, &e))?;
    let mut pages = Vec::new();
    for (i, row) in rows.into_iter().enumerate() {
        let name = format!("{:04}.png", i + 1);
        with_vars(row, flags)
            .and_then(|v| template.render(&v))
            .and_then(|p| p.save(Some(&staging.path().join(&name))))
            .map_err(|mut e| {
                e.message = format!("Row {}: {}", i + 1, e.message);
                e
            })?;
        pages.push(dest.join(name));
    }
    publish(staging.path(), &dest).map_err(|e| io_error(dir, &e))?;
    let _ = staging.keep();
    Ok(json!({"pages":pages,"fonts":template.fonts().info()}))
}

fn io_error(dir: &Path, e: &std::io::Error) -> Error {
    let code = if e.kind() == std::io::ErrorKind::AlreadyExists {
        ErrorCode::OutputExists
    } else {
        ErrorCode::Io
    };
    Error::new(code, format!("{}: {e}", dir.display()))
}

#[cfg(any(target_os = "linux", target_vendor = "apple"))]
fn publish(staging: &Path, dest: &Path) -> std::io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    Ok(renameat_with(
        CWD,
        staging,
        CWD,
        dest,
        RenameFlags::NOREPLACE,
    )?)
}

#[cfg(not(any(target_os = "linux", target_vendor = "apple")))]
fn publish(staging: &Path, dest: &Path) -> std::io::Result<()> {
    if dest.try_exists()? {
        return Err(std::io::ErrorKind::AlreadyExists.into());
    }
    std::fs::rename(staging, dest)
}
