use labelkit_ops::{Artwork, Label, labelkit::PrintMode};
use napi::bindgen_prelude::{Buffer, ClassInstance, Either4};
use napi_derive::napi;
use serde_json::Value;

use super::{HistoryOptions, Preview, PrintOptions, Result, fail, fonts, json};

/// Adaptive artwork with JSON variables; length defaults to 50 mm.
#[napi(object)]
pub struct TemplateInput {
    /// Trusted SVG template source.
    pub template: String,
    /// JSON object for template expansion.
    pub variables: Value,
    /// Requested content length in millimetres.
    pub length_mm: Option<f64>,
}

/// Optional constraints for a managed print; supply tape for offline artwork.
#[derive(Default)]
#[napi(object)]
pub struct ArtworkOptions {
    /// Explicit font files for SVG or template text.
    pub fonts: Option<Vec<String>>,
    /// Required printer model.
    pub model: Option<String>,
    /// Required tape id.
    pub tape: Option<String>,
}

/// Omit for a batch. Chains need an explicit serial.
#[derive(Default)]
#[napi(object)]
pub struct PageMode {
    /// Chain identifier.
    pub chain: Option<String>,
    /// Feed and cut after this final page.
    pub finish: Option<bool>,
}

impl PageMode {
    fn mode(&self) -> Result<PrintMode<'_>> {
        labelkit_ops::page_mode(self.chain.as_deref(), self.finish.unwrap_or(false)).map_err(fail)
    }
}

fn labels(pages: &[ClassInstance<'_, Preview>]) -> Vec<Label> {
    pages.iter().map(|page| page.inner.clone()).collect()
}

// Keep borrowed JS inputs and the SVG font set alive for the synchronous operation.
fn with_artwork<T>(
    input: Either4<String, Buffer, ClassInstance<'_, Preview>, TemplateInput>,
    paths: Option<Vec<String>>,
    run: impl FnOnce(Artwork<'_>) -> labelkit_ops::labelkit::Result<T>,
) -> Result<T> {
    let svg_fonts;
    let artwork = match &input {
        Either4::A(svg) => {
            svg_fonts = fonts(paths, false).map_err(fail)?;
            Artwork::Svg(svg, &svg_fonts)
        }
        Either4::B(png) => Artwork::Png(png),
        Either4::C(label) => Artwork::Ready(&label.inner),
        Either4::D(template) => Artwork::Template {
            source: &template.template,
            variables: &template.variables,
            length_mm: template.length_mm.unwrap_or(50.0),
            fonts: fonts(paths, true).map_err(fail)?,
        },
    };
    run(artwork).map_err(fail)
}

/// Exact labels in print order and any managed journal result.
#[napi]
pub struct PrintResult {
    inner: labelkit_ops::PrintResult,
}

#[napi]
impl PrintResult {
    /// The single label, or null for a multi-page batch.
    #[napi(getter)]
    pub fn label(&self) -> Option<Preview> {
        self.inner.label().cloned().map(|inner| Preview { inner })
    }

    /// All labels in print order.
    #[napi(getter)]
    pub fn labels(&self) -> Vec<Preview> {
        self.inner
            .labels
            .iter()
            .cloned()
            .map(|inner| Preview { inner })
            .collect()
    }

    /// Durable managed receipt, or null for a dry run or stateless print.
    #[napi(getter)]
    pub fn receipt(&self) -> Result<Value> {
        json(&self.inner.receipt)
    }

    /// Managed job details, including dry-run validation; null for stateless prints.
    #[napi(getter)]
    pub fn outcome(&self) -> Result<Value> {
        json(&self.inner.outcome)
    }
}

/// Stateless printer. Each print is a new intent; no journal or history.
#[napi]
pub struct Printer {
    inner: labelkit_ops::Printer,
}

#[napi]
impl Printer {
    /// Select a printer lazily, optionally by serial.
    #[napi(constructor)]
    pub fn new(serial: Option<String>) -> Result<Self> {
        Ok(Self {
            inner: labelkit_ops::Printer::connect(serial.as_deref()).map_err(fail)?,
        })
    }

    /// Read live device status.
    #[napi]
    pub fn status(&self) -> Result<Value> {
        json(self.inner.status().map_err(fail)?)
    }

    /// Prepare SVG, PNG, a preview, or a template for the loaded tape.
    #[napi]
    pub fn render(
        &self,
        input: Either4<String, Buffer, ClassInstance<'_, Preview>, TemplateInput>,
        fonts: Option<Vec<String>>,
    ) -> Result<Preview> {
        let inner = with_artwork(input, fonts, |art| self.inner.render(art))?;
        Ok(Preview { inner })
    }

    /// Print SVG, PNG, a preview, or a template without recording a job.
    #[napi]
    pub fn print(
        &self,
        input: Either4<String, Buffer, ClassInstance<'_, Preview>, TemplateInput>,
        fonts: Option<Vec<String>>,
    ) -> Result<PrintResult> {
        let inner = with_artwork(input, fonts, |art| self.inner.print(art))?;
        Ok(PrintResult { inner })
    }

    /// Print an ordered batch. Named chains require `ManagedPrinter`.
    #[napi]
    pub fn print_pages(&self, pages: Vec<ClassInstance<'_, Preview>>) -> Result<PrintResult> {
        let inner = self
            .inner
            .print_pages(&labels(&pages), PrintMode::Batch)
            .map_err(fail)?;
        Ok(PrintResult { inner })
    }
}

/// SQLite-backed printer with print-once job ids and history.
#[napi]
pub struct ManagedPrinter {
    pub(super) inner: labelkit_ops::ManagedPrinter,
}

#[napi]
impl ManagedPrinter {
    /// Select a printer lazily. Use `{ dryRun: true }` to validate prints offline.
    #[napi(constructor)]
    pub fn new(options: Option<PrintOptions>) -> Result<Self> {
        let options = options.unwrap_or_default();
        let inner = labelkit_ops::ManagedPrinter::connect(options.serial.as_deref())
            .map_err(fail)?
            .dry_run(options.dry_run.unwrap_or(false))
            .no_history(options.no_history.unwrap_or(false));
        Ok(Self { inner })
    }

    /// Read live device status.
    #[napi]
    pub fn status(&self) -> Result<Value> {
        json(self.inner.status().map_err(fail)?)
    }

    /// Prepare artwork for the loaded tape.
    #[napi]
    pub fn render(
        &self,
        input: Either4<String, Buffer, ClassInstance<'_, Preview>, TemplateInput>,
        fonts: Option<Vec<String>>,
    ) -> Result<Preview> {
        let inner = with_artwork(input, fonts, |art| self.inner.render(art))?;
        Ok(Preview { inner })
    }

    /// Prepare for a particular job, honoring offline and replay targets.
    #[napi]
    pub fn render_for(
        &self,
        input: Either4<String, Buffer, ClassInstance<'_, Preview>, TemplateInput>,
        job_id: String,
        options: Option<ArtworkOptions>,
    ) -> Result<Preview> {
        let options = options.unwrap_or_default();
        let inner = with_artwork(input, options.fonts, |art| {
            self.inner.render_for(
                art,
                &job_id,
                options.model.as_deref(),
                options.tape.as_deref(),
            )
        })?;
        Ok(Preview { inner })
    }

    /// Print SVG, PNG, a preview, or a template. Reuse the job id for retries.
    #[napi]
    pub fn print(
        &self,
        input: Either4<String, Buffer, ClassInstance<'_, Preview>, TemplateInput>,
        job_id: String,
        options: Option<ArtworkOptions>,
    ) -> Result<PrintResult> {
        let label = self.render_for(input, job_id.clone(), options)?;
        let inner = self
            .inner
            .print_pages(&[label.inner], PrintMode::Single, &job_id)
            .map_err(fail)?;
        Ok(PrintResult { inner })
    }

    /// Print a batch or one chain step as a single intent.
    #[napi]
    pub fn print_pages(
        &self,
        pages: Vec<ClassInstance<'_, Preview>>,
        job_id: String,
        mode: Option<PageMode>,
    ) -> Result<PrintResult> {
        let mode = mode.unwrap_or_default();
        let inner = self
            .inner
            .print_pages(&labels(&pages), mode.mode()?, &job_id)
            .map_err(fail)?;
        Ok(PrintResult { inner })
    }

    /// Look up the durable receipt for an intent.
    #[napi]
    pub fn job(&self, job_id: String) -> Result<Value> {
        json(self.inner.job(&job_id).map_err(fail)?)
    }

    /// Search archived labels, newest first.
    #[napi]
    pub fn history(&self, options: Option<HistoryOptions>) -> Result<Value> {
        json(
            self.inner
                .history(&super::history_query(options))
                .map_err(fail)?,
        )
    }

    /// Print an archived job as a new intent with this printer's options.
    #[napi]
    pub fn reprint(&self, source: String, job_id: String) -> Result<PrintResult> {
        let inner = self.inner.reprint(&source, &job_id).map_err(fail)?;
        Ok(PrintResult { inner })
    }
}
