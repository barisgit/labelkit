//! Node.js bindings: a thin wrapper over `labelkit-ops`; no behavior of their own.
//!
//! Failures throw an `Error` whose `code` is the labelkit error code (for example
//! `invalid_svg` or `job_uncertain`) and whose message ends with the recovery hint.

use std::path::PathBuf;

use labelkit_ops::labelkit::{self, Canvas, Media, Model, models};
use labelkit_ops::{Fonts, HistoryQuery, PrintOptions as OpsPrintOptions};
use napi::bindgen_prelude::{Buffer, ClassInstance};
use napi_derive::napi;
use serde_json::Value;

mod printers;

type Result<T> = napi::Result<T, String>;

fn fail(error: labelkit::Error) -> napi::Error<String> {
    let mut message = error.message;
    message.push(' ');
    message.push_str(&error.hint);
    napi::Error::new(error.code.as_str().to_owned(), message)
}

fn json(value: impl serde::Serialize) -> Result<Value> {
    serde_json::to_value(value).map_err(|e| napi::Error::new("internal".to_owned(), e.to_string()))
}

fn target(tape: &str, model: Option<&str>) -> labelkit::Result<(&'static Model, &'static Media)> {
    let model = model.map_or_else(|| Ok(models::default_model()), models::find)?;
    Ok((model, model.media(tape)?))
}

/// The given font files; with none, the bundled font when `bundled`, else no fonts.
fn fonts(paths: Option<Vec<String>>, bundled: bool) -> labelkit::Result<Fonts> {
    let paths: Vec<PathBuf> = paths
        .unwrap_or_default()
        .into_iter()
        .map(PathBuf::from)
        .collect();
    if paths.is_empty() && bundled {
        Ok(Fonts::bundled())
    } else {
        Fonts::load(&paths)
    }
}

/// A rendered or loaded label with its exact PNG bytes.
#[napi]
pub struct Preview {
    inner: labelkit_ops::Label,
}

impl Preview {
    fn rendered(inner: labelkit_ops::Preview) -> Self {
        Self {
            inner: inner.into(),
        }
    }
}

#[napi]
impl Preview {
    /// Content-free summary: model, media, pixels, length, digest.
    #[napi]
    pub fn info(&self) -> Result<Value> {
        json(self.inner.preview().label.info())
    }

    /// What the label says: text, QR payload, source SVG, font families.
    #[napi]
    pub fn source(&self) -> Result<Value> {
        json(&self.inner.preview().source)
    }

    /// Expanded SVG when this label was rendered from artwork.
    #[napi]
    pub fn svg(&self) -> Option<String> {
        self.inner.svg().map(str::to_owned)
    }

    /// The exact PNG that `print` sends.
    #[napi]
    pub fn png(&self) -> Buffer {
        self.inner.png().to_vec().into()
    }

    /// Save as a new PNG (never overwrites); default: a new file in the preview cache.
    #[napi]
    pub fn save(&self, path: Option<String>) -> Result<String> {
        let path = path.map(PathBuf::from);
        let saved = self.inner.save(path.as_deref()).map_err(fail)?;
        Ok(saved.to_string_lossy().into_owned())
    }
}

/// Supported printer models and their media.
#[napi]
pub fn models() -> Result<Value> {
    json(models::all())
}

/// The exact SVG canvas for a medium and content length.
#[napi]
pub fn canvas(tape: String, length_mm: f64, model: Option<String>) -> Result<Value> {
    let (model, media) = target(&tape, model.as_deref()).map_err(fail)?;
    json(Canvas::for_length(model, media, length_mm).map_err(fail)?)
}

/// Options for `renderSvg`.
#[napi(object)]
pub struct RenderOptions {
    /// Font files available to `<text>`; the first is the default family.
    pub fonts: Option<Vec<String>>,
    /// Model id; default is the first registry model.
    pub model: Option<String>,
}

/// Rasterize a self-contained SVG for a medium.
#[napi]
pub fn render_svg(svg: String, tape: String, options: Option<RenderOptions>) -> Result<Preview> {
    let options = options.unwrap_or(RenderOptions {
        fonts: None,
        model: None,
    });
    let (model, media) = target(&tape, options.model.as_deref()).map_err(fail)?;
    let fonts = fonts(options.fonts, false).map_err(fail)?;
    let preview = labelkit_ops::render_svg(model, media, &svg, &fonts).map_err(fail)?;
    Ok(Preview::rendered(preview))
}

/// Render one trusted SVG template with a JSON object and optional font files.
#[napi]
pub fn render_template(
    svg: String,
    tape: String,
    length_mm: f64,
    variables: Value,
    options: Option<RenderOptions>,
) -> Result<Preview> {
    let options = options.unwrap_or(RenderOptions {
        fonts: None,
        model: None,
    });
    let (model, media) = target(&tape, options.model.as_deref()).map_err(fail)?;
    let fonts = fonts(options.fonts, true).map_err(fail)?;
    let template =
        labelkit_ops::Template::new(model, media, length_mm, &svg, fonts).map_err(fail)?;
    Ok(Preview::rendered(
        template.render(&variables).map_err(fail)?,
    ))
}

/// Exact PNG bytes from one archived page (one-based, default first).
#[napi]
pub fn export_png(job_id: String, page: Option<u32>) -> Result<Buffer> {
    labelkit_ops::export_png(&job_id, page.unwrap_or(1) as usize)
        .map(Buffer::from)
        .map_err(fail)
}

/// Options for `text`.
#[napi(object)]
pub struct TextOptions {
    /// QR payload placed after the text.
    pub qr: Option<String>,
    /// Font files; default is the bundled Roboto Mono.
    pub fonts: Option<Vec<String>>,
    /// Model id; default is the first registry model.
    pub model: Option<String>,
}

/// Render auto-fitted text and an optional QR code for a medium.
#[napi]
pub fn text(text: String, tape: String, options: Option<TextOptions>) -> Result<Preview> {
    let options = options.unwrap_or(TextOptions {
        qr: None,
        fonts: None,
        model: None,
    });
    let (model, media) = target(&tape, options.model.as_deref()).map_err(fail)?;
    let fonts = fonts(options.fonts, true).map_err(fail)?;
    let preview =
        labelkit_ops::text(model, media, &text, options.qr.as_deref(), &fonts).map_err(fail)?;
    Ok(Preview::rendered(preview))
}

/// Options for `loadPng`, needed only for PNGs without labelkit metadata.
#[napi(object)]
pub struct LoadOptions {
    /// Media id.
    pub tape: Option<String>,
    /// Model id; default is the first registry model.
    pub model: Option<String>,
}

/// Load a preview PNG exactly as saved.
#[napi]
pub fn load_png(png: Buffer, options: Option<LoadOptions>) -> Result<Preview> {
    let (model, tape) = options.map_or((None, None), |o| (o.model, o.tape));
    let inner =
        labelkit_ops::Label::from_png(&png, model.as_deref(), tape.as_deref()).map_err(fail)?;
    Ok(Preview { inner })
}

/// Options for `print` and `reprint`.
#[derive(Default)]
#[napi(object)]
pub struct PrintOptions {
    /// Required printer serial.
    pub serial: Option<String>,
    /// Validate offline only.
    pub dry_run: Option<bool>,
    /// Do not archive this print in history.
    pub no_history: Option<bool>,
}

fn print_options<'a>(job_id: &'a str, options: Option<&'a PrintOptions>) -> OpsPrintOptions<'a> {
    OpsPrintOptions {
        job_id,
        serial: options.and_then(|o| o.serial.as_deref()),
        dry_run: options.and_then(|o| o.dry_run).unwrap_or(false),
        no_history: options.and_then(|o| o.no_history).unwrap_or(false),
    }
}

/// Print a preview at most once per job id.
#[napi]
pub fn print(preview: &Preview, job_id: String, options: Option<PrintOptions>) -> Result<Value> {
    let printer = printers::ManagedPrinter::new(options)?;
    json(
        printer
            .inner
            .print(labelkit_ops::Artwork::Ready(&preview.inner), &job_id)
            .map_err(fail)?
            .outcome,
    )
}

/// Options for `printPages`.
#[derive(Default)]
#[napi(object)]
pub struct PrintPagesOptions {
    /// Printer serial; required for a chain.
    pub serial: Option<String>,
    /// Validate offline only.
    pub dry_run: Option<bool>,
    /// Do not archive this print in history.
    pub no_history: Option<bool>,
    /// Chain id; omit to print a batch of two or more pages.
    pub chain: Option<String>,
    /// Feed and cut the chain after printing its final page.
    pub finish: Option<bool>,
}

/// Print an ordered batch, or one page in a named chain, at most once per job id.
#[napi]
pub fn print_pages(
    pages: Vec<ClassInstance<'_, Preview>>,
    job_id: String,
    options: Option<PrintPagesOptions>,
) -> Result<Value> {
    let options = options.unwrap_or_default();
    let mode = printers::PageMode {
        chain: options.chain,
        finish: options.finish,
    };
    let printer = printers::ManagedPrinter::new(Some(PrintOptions {
        serial: options.serial,
        dry_run: options.dry_run,
        no_history: options.no_history,
    }))?;
    printer.print_pages(pages, job_id, Some(mode))?.outcome()
}

/// Close a chain in the journal after manually feeding and cutting its tape.
#[napi]
pub fn confirm_cut(chain_id: String, last_job_id: String) -> Result<()> {
    labelkit_ops::confirm_cut(&chain_id, &last_job_id).map_err(fail)
}

/// Print an archived label again, exactly, as a new intent.
#[napi]
pub fn reprint(source: String, job_id: String, options: Option<PrintOptions>) -> Result<Value> {
    let options = print_options(&job_id, options.as_ref());
    json(labelkit_ops::reprint(&source, &options).map_err(fail)?)
}

/// Status of the connected printer.
#[napi]
pub fn status(serial: Option<String>) -> Result<Value> {
    json(labelkit_ops::status(serial.as_deref()).map_err(fail)?)
}

/// The receipt for a job id.
#[napi]
pub fn job(job_id: String) -> Result<Value> {
    json(labelkit_ops::job(&job_id).map_err(fail)?)
}

/// History search options.
#[napi(object)]
pub struct HistoryOptions {
    /// Substring of text, QR payload, or job id.
    pub query: Option<String>,
    /// Earliest day, YYYY-MM-DD.
    pub since: Option<String>,
    /// Latest day, YYYY-MM-DD.
    pub until: Option<String>,
    /// Most entries; default 20.
    pub limit: Option<u32>,
}

/// Search printed labels, newest first.
#[napi]
pub fn history(options: Option<HistoryOptions>) -> Result<Value> {
    json(labelkit_ops::history(&history_query(options)).map_err(fail)?)
}

fn history_query(options: Option<HistoryOptions>) -> HistoryQuery {
    options.map_or_else(HistoryQuery::default, |o| HistoryQuery {
        text: o.query,
        since: o.since,
        until: o.until,
        limit: o.limit.unwrap_or(0),
    })
}
