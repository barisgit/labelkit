//! Python bindings: a thin wrapper over `labelkit-ops`; no behavior of their own.
//!
//! Printing and status release the GIL while they wait on the device.
//!
//! Failures raise `labelkit.LabelkitError` with `.code` (for example `invalid_svg` or
//! `job_uncertain`) and `.hint` (the recovery step).

use std::path::PathBuf;

use labelkit_ops::labelkit::{self, Canvas, Media, Model, models as registry};
use labelkit_ops::{Fonts, HistoryQuery, PrintOptions};
use pyo3::create_exception;
use pyo3::exceptions::PyException;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyList};

create_exception!(
    _labelkit,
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
#[pyclass(frozen, module = "labelkit")]
pub struct Preview {
    inner: labelkit_ops::Preview,
    png: Vec<u8>,
}

impl Preview {
    fn rendered(inner: labelkit_ops::Preview) -> Self {
        let png = inner.to_png();
        Self { inner, png }
    }
}

#[pymethods]
impl Preview {
    /// Content-free summary: model, media, pixels, length, digest.
    fn info(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        py_value(py, &self.inner.label.info())
    }

    /// What the label says: text, QR payload, source SVG, font families.
    fn source(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        py_value(py, &self.inner.source)
    }

    /// The exact PNG that `print_label` sends.
    fn png<'py>(&self, py: Python<'py>) -> Bound<'py, PyBytes> {
        PyBytes::new(py, &self.png)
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
    Ok(Preview::rendered(preview))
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
    Ok(Preview::rendered(preview))
}

/// Load a preview PNG exactly as saved; `tape` and `model` are needed only for PNGs
/// without labelkit metadata.
#[pyfunction]
#[pyo3(signature = (png, *, tape=None, model=None))]
fn load_png(png: Vec<u8>, tape: Option<&str>, model: Option<&str>) -> PyResult<Preview> {
    let inner = labelkit_ops::Preview::from_png(&png, model, tape).map_err(fail)?;
    Ok(Preview { inner, png })
}

/// Print a preview at most once per job id.
#[pyfunction]
#[pyo3(signature = (preview, job_id, *, serial=None, dry_run=false, no_history=false))]
fn print_label(
    py: Python<'_>,
    preview: &Preview,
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
    let printed = py.detach(|| labelkit_ops::print(&preview.inner, &preview.png, &options));
    py_value(py, &printed.map_err(fail)?)
}

/// Print an ordered batch, or one page in a named chain, at most once per job id.
///
/// With no chain, pass at least two pages. A chain needs one page and an explicit
/// printer serial; use `finish=True` to feed and cut after its final page.
#[pyfunction]
#[pyo3(signature = (pages, job_id, *, serial=None, dry_run=false, no_history=false, chain=None, finish=false))]
fn print_pages(
    pages: &Bound<'_, PyList>,
    job_id: &str,
    serial: Option<&str>,
    dry_run: bool,
    no_history: bool,
    chain: Option<&str>,
    finish: bool,
) -> PyResult<Py<PyAny>> {
    let py = pages.py();
    let pages = pages.extract::<Vec<Py<Preview>>>()?;
    let mode = labelkit_ops::page_mode(chain, finish).map_err(fail)?;
    let options = PrintOptions {
        job_id,
        serial,
        dry_run,
        no_history,
    };
    let pages: Vec<_> = pages
        .iter()
        .map(|page| {
            let page = page.get();
            (&page.inner, page.png.as_slice())
        })
        .collect();
    let printed = py.detach(|| labelkit_ops::print_pages(&pages, mode, &options));
    py_value(py, &printed.map_err(fail)?)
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

/// The native module behind the `labelkit` package.
#[pymodule]
mod _labelkit {
    #[pymodule_export]
    use super::{
        LabelkitError, Preview, canvas, confirm_cut, history, job, load_png, models, print_label,
        print_pages, render_svg, reprint, status, text,
    };
}
