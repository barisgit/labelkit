//! Python input types and lazy printer handles.

use std::path::PathBuf;

use labelkit_ops::{self as ops, Artwork, Label};
use pyo3::prelude::*;
use pyo3::types::PyTuple;

use super::{Preview, fail, fonts, py_value, target};

/// Self-contained SVG artwork, with explicit font files if it contains text.
#[pyclass(frozen, module = "labelkit_print")]
pub struct Svg {
    source: String,
    paths: Vec<PathBuf>,
}

#[pymethods]
impl Svg {
    #[new]
    #[pyo3(signature = (source, *, fonts=Vec::new()))]
    fn new(source: String, fonts: Vec<PathBuf>) -> Self {
        Self {
            source,
            paths: fonts,
        }
    }
}

/// PNG artwork to validate against the target printer and tape.
#[pyclass(frozen, module = "labelkit_print")]
pub struct Png {
    bytes: Vec<u8>,
}

#[pymethods]
impl Png {
    #[new]
    fn new(png: Vec<u8>) -> Self {
        Self { bytes: png }
    }
}

/// Trusted adaptive SVG template with its variables and content length.
#[pyclass(frozen, module = "labelkit_print")]
pub struct Template {
    source: String,
    length_mm: f64,
    variables: serde_json::Value,
    paths: Vec<PathBuf>,
}

#[pymethods]
impl Template {
    #[new]
    #[pyo3(signature = (source, length_mm, variables, *, fonts=Vec::new()))]
    fn new(
        source: String,
        length_mm: f64,
        variables: &Bound<'_, PyAny>,
        fonts: Vec<PathBuf>,
    ) -> PyResult<Self> {
        Ok(Self {
            source,
            length_mm,
            variables: pythonize::depythonize(variables)?,
            paths: fonts,
        })
    }

    /// Load a trusted UTF-8 SVG template from disk.
    #[staticmethod]
    #[pyo3(signature = (path, length_mm, variables, *, fonts=Vec::new()))]
    fn load(
        path: PathBuf,
        length_mm: f64,
        variables: &Bound<'_, PyAny>,
        fonts: Vec<PathBuf>,
    ) -> PyResult<Self> {
        Self::new(std::fs::read_to_string(path)?, length_mm, variables, fonts)
    }
}

#[derive(FromPyObject)]
enum Input {
    Ready(Py<Preview>),
    Svg(Py<Svg>),
    Png(Py<Png>),
    Template(Py<Template>),
}

impl Input {
    fn with<T>(
        &self,
        action: impl FnOnce(Artwork<'_>) -> ops::labelkit::Result<T>,
    ) -> ops::labelkit::Result<T> {
        match self {
            Self::Ready(label) => action(Artwork::Ready(&label.get().inner)),
            Self::Svg(svg) => {
                let svg = svg.get();
                action(Artwork::Svg(&svg.source, &fonts(&svg.paths, false)?))
            }
            Self::Png(png) => action(Artwork::Png(&png.get().bytes)),
            Self::Template(template) => {
                let template = template.get();
                action(Artwork::Template {
                    source: &template.source,
                    variables: &template.variables,
                    length_mm: template.length_mm,
                    fonts: fonts(&template.paths, true)?,
                })
            }
        }
    }
}

/// The exact labels in print order and the managed receipt, if recorded.
#[pyclass(frozen, module = "labelkit_print", get_all)]
pub struct PrintResult {
    labels: Py<PyTuple>,
    receipt: Py<PyAny>,
    outcome: Py<PyAny>,
}

impl PrintResult {
    fn convert(py: Python<'_>, result: ops::labelkit::Result<ops::PrintResult>) -> PyResult<Self> {
        let result = result.map_err(fail)?;
        Ok(Self {
            labels: PyTuple::new(py, result.labels.into_iter().map(Preview::from))?.unbind(),
            receipt: py_value(py, &result.receipt)?,
            outcome: py_value(py, &result.outcome)?,
        })
    }
}

#[pymethods]
impl PrintResult {
    /// The single label, or None for a batch.
    #[getter]
    fn label(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let labels = self.labels.bind(py);
        if labels.len() == 1 {
            labels.get_item(0).map(Bound::unbind)
        } else {
            Ok(py.None())
        }
    }
}

fn labels(pages: &[Py<Preview>]) -> Vec<Label> {
    pages.iter().map(|p| p.get().inner.clone()).collect()
}

fn render<'a>(
    input: Artwork<'a>,
    tape: Option<&str>,
    model: Option<&str>,
    detect: impl FnOnce(Artwork<'a>) -> ops::labelkit::Result<Label>,
) -> ops::labelkit::Result<Label> {
    if model.is_none() && tape.is_none() {
        return detect(input);
    }
    if let Artwork::Png(bytes) = input {
        return Label::from_png(bytes, model, tape);
    }
    if let Artwork::Ready(label) = &input {
        let pixels = &label.preview().label;
        let (model, media) = target(
            tape.unwrap_or(pixels.media().id),
            model.or(Some(pixels.model().id)),
        )?;
        return input.render(model, media);
    }
    if let Some(tape) = tape {
        let (model, media) = target(tape, model)?;
        input.render(model, media)
    } else {
        Err(ops::labelkit::Error::new(
            ops::labelkit::ErrorCode::Usage,
            "Specify tape for offline rendering with a model.",
        ))
    }
}

/// Stateless printer. Construction is lazy; no journal, history, or retry protection.
#[pyclass(frozen, module = "labelkit_print")]
pub struct Printer(ops::Printer);

#[pymethods]
impl Printer {
    #[new]
    #[pyo3(signature = (serial=None))]
    fn new(serial: Option<&str>) -> PyResult<Self> {
        ops::Printer::connect(serial).map(Self).map_err(fail)
    }

    fn status(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        py_value(py, &py.detach(|| self.0.status()).map_err(fail)?)
    }

    /// Detect the loaded tape, or render offline with explicit tape.
    #[pyo3(signature = (artwork, *, tape=None, model=None))]
    fn render(
        &self,
        py: Python<'_>,
        artwork: Input,
        tape: Option<&str>,
        model: Option<&str>,
    ) -> PyResult<Preview> {
        py.detach(|| artwork.with(|input| render(input, tape, model, |art| self.0.render(art))))
            .map(Preview::from)
            .map_err(fail)
    }

    /// Send a Label, Template, Svg or Png. Each call is a new physical print.
    fn print(&self, py: Python<'_>, artwork: Input) -> PyResult<PrintResult> {
        PrintResult::convert(py, py.detach(|| artwork.with(|input| self.0.print(input))))
    }

    /// Print an ordered batch. Named chains require `ManagedPrinter`.
    fn print_pages(&self, py: Python<'_>, pages: Vec<Py<Preview>>) -> PyResult<PrintResult> {
        let mode = ops::labelkit::PrintMode::Batch;
        PrintResult::convert(py, py.detach(|| self.0.print_pages(&labels(&pages), mode)))
    }
}

/// SQLite-backed printer. Reuse a job id for retries of the same intent.
#[pyclass(frozen, module = "labelkit_print")]
pub struct ManagedPrinter {
    inner: ops::ManagedPrinter,
}

#[pymethods]
impl ManagedPrinter {
    #[new]
    #[pyo3(signature = (serial=None, *, dry_run=false, no_history=false))]
    fn new(serial: Option<&str>, dry_run: bool, no_history: bool) -> PyResult<Self> {
        let inner = ops::ManagedPrinter::connect(serial)
            .map_err(fail)?
            .dry_run(dry_run)
            .no_history(no_history);
        Ok(Self { inner })
    }

    fn status(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        py_value(py, &py.detach(|| self.inner.status()).map_err(fail)?)
    }

    /// Render for a retry with `job_id`, or detect the loaded tape for a new job.
    #[pyo3(signature = (artwork, *, job_id=None, tape=None, model=None))]
    fn render(
        &self,
        py: Python<'_>,
        artwork: Input,
        job_id: Option<&str>,
        tape: Option<&str>,
        model: Option<&str>,
    ) -> PyResult<Preview> {
        py.detach(|| {
            artwork.with(|input| {
                if let Some(id) = job_id {
                    self.inner.render_for(input, id, model, tape)
                } else {
                    render(input, tape, model, |art| self.inner.render(art))
                }
            })
        })
        .map(Preview::from)
        .map_err(fail)
    }

    /// Print a Label, Template, Svg or Png once per job id.
    #[pyo3(signature = (artwork, job_id, *, tape=None, model=None))]
    fn print(
        &self,
        py: Python<'_>,
        artwork: Input,
        job_id: &str,
        tape: Option<&str>,
        model: Option<&str>,
    ) -> PyResult<PrintResult> {
        PrintResult::convert(
            py,
            py.detach(|| {
                artwork.with(|input| {
                    if tape.is_none() && model.is_none() {
                        return self.inner.print(input, job_id);
                    }
                    let label = self.inner.render_for(input, job_id, model, tape)?;
                    self.inner.print(Artwork::Ready(&label), job_id)
                })
            }),
        )
    }

    #[pyo3(signature = (pages, job_id, *, chain=None, finish=false))]
    fn print_pages(
        &self,
        py: Python<'_>,
        pages: Vec<Py<Preview>>,
        job_id: &str,
        chain: Option<&str>,
        finish: bool,
    ) -> PyResult<PrintResult> {
        let mode = ops::page_mode(chain, finish).map_err(fail)?;
        PrintResult::convert(
            py,
            py.detach(|| self.inner.print_pages(&labels(&pages), mode, job_id)),
        )
    }

    fn job(&self, py: Python<'_>, job_id: &str) -> PyResult<Py<PyAny>> {
        py_value(py, &py.detach(|| self.inner.job(job_id)).map_err(fail)?)
    }

    #[pyo3(signature = (query=None, *, since=None, until=None, limit=0))]
    fn history(
        &self,
        py: Python<'_>,
        query: Option<String>,
        since: Option<String>,
        until: Option<String>,
        limit: u32,
    ) -> PyResult<Py<PyAny>> {
        let query = ops::HistoryQuery {
            text: query,
            since,
            until,
            limit,
        };
        py_value(py, &py.detach(|| self.inner.history(&query)).map_err(fail)?)
    }

    /// Reprint archived labels under a new job id, without rendering again.
    fn reprint(&self, py: Python<'_>, source: &str, job_id: &str) -> PyResult<PrintResult> {
        PrintResult::convert(py, py.detach(|| self.inner.reprint(source, job_id)))
    }
}
