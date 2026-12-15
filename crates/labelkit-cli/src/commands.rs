//! One function per command: parse inputs, call the libraries, shape the result.

use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use labelkit_ops::labelkit::{Canvas, Error, ErrorCode, Media, Model, PrintMode, Result, models};
use labelkit_ops::{Fonts, HistoryQuery, Preview, PrintOptions};
use serde::Serialize;
use serde_json::{Value, json};

use crate::cli::{Command, JobFlags, Output, Target};

/// Run one command and return its JSON data.
pub fn run(command: Command, serial: Option<&str>) -> Result<Value> {
    match command {
        Command::Models => to_value(models::all()),
        Command::Canvas { target, length_mm } => {
            let (model, media) = target.resolve()?;
            to_value(Canvas::for_length(model, media, length_mm)?)
        }
        Command::Render {
            svg,
            target,
            fonts,
            output,
        } => render(&svg, &target, &fonts, &output),
        Command::Text {
            text,
            target,
            qr,
            fonts,
            output,
        } => {
            let (model, media) = target.resolve()?;
            let fonts = if fonts.is_empty() {
                Fonts::bundled()
            } else {
                Fonts::load(&fonts)?
            };
            let preview = labelkit_ops::text(model, media, &text, qr.as_deref(), &fonts)?;
            saved(&preview, &fonts, &output)
        }
        Command::Status => to_value(labelkit_ops::status(serial)?),
        Command::Print {
            png,
            chain,
            job,
            tape,
            model,
        } => {
            let bytes = read(&png)?;
            let preview = Preview::from_png(&bytes, model.as_deref(), tape.as_deref())?;
            let mode = chain.as_deref().map_or(PrintMode::Single, PrintMode::Chain);
            to_value(labelkit_ops::print_pages(
                &[(&preview, &bytes)],
                mode,
                &job.options(serial),
            )?)
        }
        Command::Batch { pages, job } => sequence(&pages, PrintMode::Batch, &job.options(serial)),
        Command::Finish { png, chain, job } => {
            sequence(&[png], PrintMode::Finish(&chain), &job.options(serial))
        }
        Command::ConfirmCut { chain, last_job } => {
            labelkit_ops::confirm_cut(&chain, &last_job)?;
            Ok(json!({"chain":chain,"last_job":last_job,"released":true}))
        }
        Command::Job { job_id } => to_value(labelkit_ops::job(&job_id)?),
        Command::History {
            query,
            since,
            until,
            limit,
        } => {
            let query = HistoryQuery {
                text: query,
                since,
                until,
                limit,
            };
            Ok(json!({ "entries": labelkit_ops::history(&query)? }))
        }
        Command::Reprint { source, job } => {
            to_value(labelkit_ops::reprint(&source, &job.options(serial))?)
        }
    }
}

fn sequence(paths: &[PathBuf], mode: PrintMode<'_>, options: &PrintOptions<'_>) -> Result<Value> {
    let contents = paths.iter().map(|p| read(p)).collect::<Result<Vec<_>>>()?;
    let previews = contents
        .iter()
        .map(|bytes| Preview::from_png(bytes, None, None))
        .collect::<Result<Vec<_>>>()?;
    let pages: Vec<_> = previews
        .iter()
        .zip(&contents)
        .map(|(p, bytes)| (p, bytes.as_slice()))
        .collect();
    to_value(labelkit_ops::print_pages(&pages, mode, options)?)
}

impl JobFlags {
    fn options<'a>(&'a self, serial: Option<&'a str>) -> PrintOptions<'a> {
        PrintOptions {
            job_id: &self.job_id,
            serial,
            dry_run: self.dry_run,
            no_history: self.no_history,
        }
    }
}

impl Target {
    fn resolve(&self) -> Result<(&'static Model, &'static Media)> {
        let model = match &self.model {
            Some(id) => models::find(id)?,
            None => models::default_model(),
        };
        Ok((model, model.media(&self.tape)?))
    }
}

fn render(svg: &Path, target: &Target, fonts: &[PathBuf], output: &Output) -> Result<Value> {
    let (model, media) = target.resolve()?;
    let source = if svg == Path::new("-") {
        let mut text = String::new();
        std::io::stdin()
            .read_to_string(&mut text)
            .map_err(|e| Error::new(ErrorCode::Io, format!("stdin: {e}")))?;
        text
    } else {
        String::from_utf8(read(svg)?).map_err(|_| {
            Error::new(
                ErrorCode::InvalidSvg,
                format!("{} is not UTF-8.", svg.display()),
            )
        })?
    };
    let fonts = Fonts::load(fonts)?;
    let preview = labelkit_ops::render_svg(model, media, &source, &fonts)?;
    saved(&preview, &fonts, output)
}

fn saved(preview: &Preview, fonts: &Fonts, output: &Output) -> Result<Value> {
    let path = preview.save(output.output.as_deref())?;
    merge(
        preview.label.info(),
        json!({ "preview": path, "fonts": fonts.info() }),
    )
}

fn read(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).map_err(|e| Error::new(ErrorCode::Io, format!("{}: {e}", path.display())))
}

fn to_value(value: impl Serialize) -> Result<Value> {
    serde_json::to_value(value).map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))
}

/// Serialize `base` and add `extra`'s fields.
fn merge(base: impl Serialize, extra: Value) -> Result<Value> {
    let mut value = to_value(base)?;
    if let (Value::Object(map), Value::Object(more)) = (&mut value, extra) {
        map.extend(more);
    }
    Ok(value)
}
