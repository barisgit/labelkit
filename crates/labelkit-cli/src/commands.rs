//! One function per command: parse inputs, call the libraries, shape the result.

mod templates;

use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use labelkit_ops::labelkit::{Canvas, Error, ErrorCode, Media, Model, PrintMode, Result, models};
use labelkit_ops::{Artwork, Fonts, HistoryQuery, Label, ManagedPrinter, Preview, PrintResult};
use serde::Serialize;
use serde_json::{Value, json};

use crate::cli::{Command, JobFlags, Output, PrintInput, Target, TemplateFlags};

/// Run one command and return its JSON data.
pub fn run(command: Command, serial: Option<&str>) -> Result<Value> {
    // Reject unbound chains before direct SVG rendering can probe a printer.
    if matches!(
        &command,
        Command::Print { chain: Some(_), .. } | Command::Finish { .. }
    ) && serial.is_none_or(|s| s.trim().is_empty())
    {
        return Err(Error::new(
            ErrorCode::InvalidSequence,
            "A chain requires an explicit --serial.",
        ));
    }
    match command {
        Command::Models => to_value(models::all()),
        Command::Canvas { target, length_mm } => {
            let (model, media) = target.resolve()?;
            to_value(Canvas::for_length(model, media, length_mm)?)
        }
        Command::Render {
            svg,
            template,
            target,
            fonts,
            output,
        } => render(&svg, &target, &fonts, &output, &template),
        Command::Text {
            text,
            target,
            qr,
            fonts,
            output,
        } => {
            let (model, media) = target.resolve()?;
            let fonts = default_fonts(&fonts)?;
            let preview = labelkit_ops::text(model, media, &text, qr.as_deref(), &fonts)?;
            saved(&preview, &fonts, &output)
        }
        Command::Status => to_value(labelkit_ops::status(serial)?),
        Command::Print { input, chain, job } => {
            let mode = chain.as_deref().map_or(PrintMode::Single, PrintMode::Chain);
            let printer = job.printer(serial)?;
            let label = input.prepare(&printer, &job.job_id)?;
            outcome(printer.print_pages(&[label], mode, &job.job_id)?)
        }
        Command::Batch { pages, job } => sequence(&pages, PrintMode::Batch, &job, serial),
        Command::Finish { png, chain, job } => {
            sequence(&[png], PrintMode::Finish(&chain), &job, serial)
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
        Command::Export {
            job_id,
            page,
            output,
        } => export(&job_id, page, &output),
        Command::Reprint { source, job } => {
            let printer = job.printer(serial)?;
            outcome(printer.reprint(&source, &job.job_id)?)
        }
    }
}

fn export(job_id: &str, page: usize, output: &Path) -> Result<Value> {
    use std::io::{ErrorKind, Write as _};

    let png = labelkit_ops::export_png(job_id, page)?;
    let io_error = |e| Error::new(ErrorCode::Io, format!("{}: {e}", output.display()));
    let mut file = fs::File::create_new(output).map_err(|e| {
        if e.kind() == ErrorKind::AlreadyExists {
            Error::new(
                ErrorCode::OutputExists,
                format!("{} already exists.", output.display()),
            )
        } else {
            io_error(e)
        }
    })?;
    if let Err(e) = file.write_all(&png).and_then(|()| file.sync_all()) {
        let _ = fs::remove_file(output);
        return Err(io_error(e));
    }
    let path = fs::canonicalize(output).map_err(io_error)?;
    Ok(json!({ "job_id": job_id, "page": page, "preview": path }))
}

fn sequence(
    paths: &[PathBuf],
    mode: PrintMode<'_>,
    job: &JobFlags,
    serial: Option<&str>,
) -> Result<Value> {
    let pages = paths
        .iter()
        .map(|p| Label::from_png(&read(p)?, None, None))
        .collect::<Result<Vec<_>>>()?;
    outcome(
        job.printer(serial)?
            .print_pages(&pages, mode, &job.job_id)?,
    )
}

fn outcome(result: PrintResult) -> Result<Value> {
    to_value(
        result
            .outcome
            .ok_or_else(|| Error::new(ErrorCode::Internal, "Missing managed print outcome."))?,
    )
}

impl PrintInput {
    fn prepare(&self, printer: &ManagedPrinter, job_id: &str) -> Result<Label> {
        let model = self.model.as_deref();
        let tape = self.tape.as_deref();
        let template = self.template.enabled(&self.file);
        if !self
            .file
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("svg") || ext.eq_ignore_ascii_case("j2"))
        {
            if template || !self.fonts.is_empty() {
                return Err(Error::new(
                    ErrorCode::Usage,
                    "Font and template options require an .svg or .svg.j2 file.",
                ));
            }
            return printer.render_for(Artwork::Png(&read(&self.file)?), job_id, model, tape);
        }
        let source = svg_source(&self.file)?;
        let variables;
        let fonts;
        let artwork = if template {
            variables = templates::single(&self.template)?;
            Artwork::Template {
                source: &source,
                variables: &variables,
                length_mm: self.template.length_mm.unwrap_or(50.),
                fonts: default_fonts(&self.fonts)?,
            }
        } else {
            fonts = Fonts::load(&self.fonts)?;
            Artwork::Svg(&source, &fonts)
        };
        printer.render_for(artwork, job_id, model, tape)
    }
}

impl JobFlags {
    fn printer(&self, serial: Option<&str>) -> Result<ManagedPrinter> {
        Ok(ManagedPrinter::connect(serial)?
            .dry_run(self.dry_run)
            .no_history(self.no_history))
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

fn render(
    svg: &Path,
    target: &Target,
    fonts: &[PathBuf],
    output: &Output,
    flags: &TemplateFlags,
) -> Result<Value> {
    let (model, media) = target.resolve()?;
    let source = svg_source(svg)?;
    if flags.enabled(svg) {
        let template = labelkit_ops::Template::new(
            model,
            media,
            flags.length_mm.unwrap_or(50.),
            &source,
            default_fonts(fonts)?,
        )?;
        return templates::render(&template, flags, output);
    }
    let fonts = Fonts::load(fonts)?;
    let preview = labelkit_ops::render_svg(model, media, &source, &fonts)?;
    saved(&preview, &fonts, output)
}

fn svg_source(svg: &Path) -> Result<String> {
    if svg == Path::new("-") {
        let mut text = String::new();
        std::io::stdin()
            .read_to_string(&mut text)
            .map_err(|e| Error::new(ErrorCode::Io, format!("stdin: {e}")))?;
        Ok(text)
    } else {
        String::from_utf8(read(svg)?).map_err(|_| {
            Error::new(
                ErrorCode::InvalidSvg,
                format!("{} is not UTF-8.", svg.display()),
            )
        })
    }
}

impl TemplateFlags {
    fn enabled(&self, svg: &Path) -> bool {
        svg.extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("j2"))
            || self.length_mm.is_some()
            || !self.vars.is_empty()
            || self.data.is_some()
    }
}

fn default_fonts(fonts: &[PathBuf]) -> Result<Fonts> {
    if fonts.is_empty() {
        Ok(Fonts::bundled())
    } else {
        Fonts::load(fonts)
    }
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
