//! Python bindings: a thin wrapper over `labelkit-ops`; no behavior of their own.
//!
//! Printing and status release the GIL while they wait on the device.
//!
//! Failures raise `labelkit_print.LabelkitError` with `.code` (for example `invalid_svg` or
//! `job_uncertain`) and `.hint` (the recovery step).

use std::path::PathBuf;

use labelkit_ops::labelkit::{self, Canvas, Media, Model, models as registry};
use labelkit_ops::{Fonts, HistoryQuery, PrintOptions};
use pyo3::create_exception;
use pyo3::exceptions::PyException;
use pyo3::prelude::*;
use pyo3::types::PyBytes;

mod printer;

create_exception!(
    labelkit_print,
    LabelkitError,
    PyException,
    "A labelkit failure with `.code` and `.hint`."
);

fn fail(error: labelkit::Error) -> PyErr {
    Python::attach(|py| {
        let err = LabelkitError::new_err(error.message);
        let value = err.value(py);
        match value
            .setattr("code", error.code.as_str())
            .and_then(|()| value.setattr("hint", error.hint))
        {
            Ok(()) => err,
            Err(setattr) => setattr,
        }
    })
}

fn py_value(py: Python<'_>, value: &impl serde::Serialize) -> PyResult<Py<PyAny>> {
    pythonize::pythonize(py, value)
        .map(Bound::unbind)
        .map_err(|e| PyException::new_err(e.to_string()))
}

fn target(tape: &str, model: Option<&str>) -> labelkit::Result<(&'static Model, &'static Media)> {
    let model = model.map_or_else(|| Ok(registry::default_model()), registry::find)?;
    Ok((model, model.media(tape)?))
}

/// The given font files; with none, the bundled font when `bundled`, else no fonts.
fn fonts(paths: &[PathBuf], bundled: bool) -> labelkit::Result<Fonts> {
    if paths.is_empty() && bundled {
        Ok(Fonts::bundled())
    } else {
        Fonts::load(paths)
    }
}

/// A rendered or loaded label with its exact PNG bytes.
#[pyclass(frozen, module = "labelkit_print")]
pub struct Preview {
    inner: labelkit_ops::Label,
}

impl From<labelkit_ops::Label> for Preview {
    fn from(inner: labelkit_ops::Label) -> Self {
        Self { inner }
    }
}

#[pymethods]
impl Preview {
    /// Content-free summary: model, media, pixels, length, digest.
    fn info(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        py_value(py, &self.inner.preview().label.info())
    }

    /// What the label says: text, QR payload, source SVG, font families.
    fn source(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        py_value(py, &self.inner.preview().source)
    }

    /// The exact PNG that `print_label` sends.
    fn png<'py>(&self, py: Python<'py>) -> Bound<'py, PyBytes> {
        PyBytes::new(py, self.inner.png())
    }

    /// Source SVG, if present.
    fn svg(&self) -> Option<&str> {
        self.inner.svg()
    }

    /// Save as a new PNG (never overwrites); default: a new file in the preview cache.
    #[pyo3(signature = (path=None))]
    fn save(&self, path: Option<PathBuf>) -> PyResult<PathBuf> {
        self.inner.save(path.as_deref()).map_err(fail)
    }
}

/// Supported printer models and their media.
#[pyfunction]
fn models(py: Python<'_>) -> PyResult<Py<PyAny>> {
    py_value(py, &registry::all())
}

/// The exact SVG canvas for a medium and content length.
#[pyfunction]
#[pyo3(signature = (tape, length_mm, *, model=None))]
fn canvas(py: Python<'_>, tape: &str, length_mm: f64, model: Option<&str>) -> PyResult<Py<PyAny>> {
    let (model, media) = target(tape, model).map_err(fail)?;
    py_value(
        py,
        &Canvas::for_length(model, media, length_mm).map_err(fail)?,
    )
}

/// Rasterize a self-contained SVG for a medium.
#[pyfunction]
#[pyo3(signature = (svg, tape, *, fonts=Vec::new(), model=None))]
fn render_svg(
    svg: &str,
    tape: &str,
    fonts: Vec<PathBuf>,
    model: Option<&str>,
) -> PyResult<Preview> {
    let (model, media) = target(tape, model).map_err(fail)?;
    let fonts = self::fonts(&fonts, false).map_err(fail)?;
    let preview = labelkit_ops::render_svg(model, media, svg, &fonts).map_err(fail)?;
    Ok(Preview::from(labelkit_ops::Label::from(preview)))
}

/// Render auto-fitted text and an optional QR code for a medium.
#[pyfunction]
#[pyo3(signature = (text, tape, *, qr=None, fonts=Vec::new(), model=None))]
fn text(
    text: &str,
    tape: &str,
    qr: Option<&str>,
    fonts: Vec<PathBuf>,
    model: Option<&str>,
) -> PyResult<Preview> {
    let (model, media) = target(tape, model).map_err(fail)?;
    let fonts = self::fonts(&fonts, true).map_err(fail)?;
    let preview = labelkit_ops::text(model, media, text, qr, &fonts).map_err(fail)?;
    Ok(Preview::from(labelkit_ops::Label::from(preview)))
}

/// Load a preview PNG exactly as saved; `tape` and `model` are needed only for PNGs
/// without labelkit metadata.
#[pyfunction]
#[pyo3(signature = (png, *, tape=None, model=None))]
fn load_png(png: Vec<u8>, tape: Option<&str>, model: Option<&str>) -> PyResult<Preview> {
    labelkit_ops::Label::from_png(&png, model, tape)
        .map(Preview::from)
        .map_err(fail)
}

/// Close a chain in the journal after manually feeding and cutting its tape.
#[pyfunction]
fn confirm_cut(py: Python<'_>, chain_id: &str, last_job_id: &str) -> PyResult<()> {
    py.detach(|| labelkit_ops::confirm_cut(chain_id, last_job_id))
        .map_err(fail)
}

/// Print an archived label again, exactly, as a new intent.
#[pyfunction]
#[pyo3(signature = (source, job_id, *, serial=None, dry_run=false, no_history=false))]
fn reprint(
    py: Python<'_>,
    source: &str,
    job_id: &str,
    serial: Option<&str>,
    dry_run: bool,
    no_history: bool,
) -> PyResult<Py<PyAny>> {
    let options = PrintOptions {
        job_id,
        serial,
        dry_run,
        no_history,
    };
    let printed = py.detach(|| labelkit_ops::reprint(source, &options));
    py_value(py, &printed.map_err(fail)?)
}

/// Status of the connected printer.
#[pyfunction]
#[pyo3(signature = (*, serial=None))]
fn status(py: Python<'_>, serial: Option<&str>) -> PyResult<Py<PyAny>> {
    let status = py.detach(|| labelkit_ops::status(serial));
    py_value(py, &status.map_err(fail)?)
}

/// The receipt for a job id.
#[pyfunction]
fn job(py: Python<'_>, job_id: &str) -> PyResult<Py<PyAny>> {
    py_value(py, &labelkit_ops::job(job_id).map_err(fail)?)
}

/// Search printed labels, newest first.
#[pyfunction]
#[pyo3(signature = (query=None, *, since=None, until=None, limit=0))]
fn history(
    py: Python<'_>,
    query: Option<String>,
    since: Option<String>,
    until: Option<String>,
    limit: u32,
) -> PyResult<Py<PyAny>> {
    let query = HistoryQuery {
        text: query,
        since,
        until,
        limit,
    };
    py_value(py, &labelkit_ops::history(&query).map_err(fail)?)
}

/// Render one trusted SVG template with a dictionary of variables.
#[pyfunction]
#[pyo3(signature = (svg, tape, length_mm, variables, *, fonts=Vec::new(), model=None))]
fn render_template(
    svg: &str,
    tape: &str,
    length_mm: f64,
    variables: &Bound<'_, PyAny>,
    fonts: Vec<PathBuf>,
    model: Option<&str>,
) -> PyResult<Preview> {
    let (model, media) = target(tape, model).map_err(fail)?;
    let fonts = self::fonts(&fonts, true).map_err(fail)?;
    let data: serde_json::Value = pythonize::depythonize(variables)?;
    let template =
        labelkit_ops::Template::new(model, media, length_mm, svg, fonts).map_err(fail)?;
    Ok(Preview::from(labelkit_ops::Label::from(
        template.render(&data).map_err(fail)?,
    )))
}

/// Exact PNG bytes from one archived page (one-based, default first).
#[pyfunction]
#[pyo3(signature = (job_id, page=1))]
fn export_png<'py>(py: Python<'py>, job_id: &str, page: usize) -> PyResult<Bound<'py, PyBytes>> {
    let bytes = labelkit_ops::export_png(job_id, page).map_err(fail)?;
    Ok(PyBytes::new(py, &bytes))
}

/// The native module behind the `labelkit_print` package.
#[pymodule]
mod _labelkit {
    #[pymodule_export]
    use super::printer::{ManagedPrinter, Png, PrintResult, Printer, Svg, Template};
    #[pymodule_export]
    use super::{
        LabelkitError, Preview, canvas, confirm_cut, export_png, history, job, load_png, models,
        render_svg, render_template, reprint, status, text,
    };
}
