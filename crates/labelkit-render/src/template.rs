//! Expand trusted, local `MiniJinja` artwork before the ordinary SVG policy and renderer.
use std::sync::Arc;

use labelkit::{Canvas, Error, ErrorCode, Media, Model, Result};
use minijinja::{AutoEscape, Environment, UndefinedBehavior, value::Serde};
use serde_json::{Value, json};

use crate::{Fonts, Preview, fit_text, render_svg};

/// One compiled SVG template bound to a printer, tape, length and font set.
pub struct Template<'a> {
    model: &'static Model,
    media: &'static Media,
    canvas: Canvas,
    fonts: Arc<Fonts>,
    env: Environment<'a>,
}

fn invalid(message: impl Into<String>) -> Error {
    Error::new(ErrorCode::InvalidTemplate, message.into())
}

const MAX_BYTES: usize = 1 << 20;
const NAME: &str = "label.svg.j2";

impl<'a> Template<'a> {
    /// Compile once for all rows. No file loader, system fonts or device access.
    pub fn new(
        model: &'static Model,
        media: &'static Media,
        length_mm: f64,
        source: &'a str,
        fonts: Fonts,
    ) -> Result<Self> {
        let canvas = Canvas::for_length(model, media, length_mm)?;
        if source.len() > MAX_BYTES {
            return Err(invalid("Template exceeds 1 MiB."));
        }
        let fonts = Arc::new(fonts);
        let mut env = Environment::new();
        env.set_auto_escape_callback(|_| AutoEscape::Html);
        env.set_undefined_behavior(UndefinedBehavior::Strict);
        env.set_fuel(Some(50_000));
        let face = Arc::clone(&fonts);
        env.add_function(
            "fit_text",
            move |text: minijinja::Value, x: f64, y: f64, w: f64, h: f64| {
                let text = text.as_str().ok_or_else(|| {
                    minijinja::Error::new(
                        minijinja::ErrorKind::InvalidOperation,
                        "fit_text expects a string; format numeric fields explicitly.",
                    )
                })?;
                fit_text(&face, text, x, y, w, h)
                    .map(minijinja::Value::from_safe_string)
                    .map_err(|e| {
                        minijinja::Error::new(minijinja::ErrorKind::InvalidOperation, e.message)
                    })
            },
        );
        env.add_template(NAME, source)
            .map_err(|e| invalid(e.to_string()))?;
        Ok(Self {
            model,
            media,
            canvas,
            fonts,
            env,
        })
    }

    /// The exact fonts used for measurement and rasterization.
    pub fn fonts(&self) -> &Fonts {
        &self.fonts
    }

    /// Expand one JSON object. The archived source is ordinary, fully resolved SVG.
    pub fn render(&self, variables: &Value) -> Result<Preview> {
        let mut ctx = variables
            .as_object()
            .ok_or_else(|| invalid("Expected a JSON object per label."))?
            .clone();
        let [width, height] = self.canvas.pixels;
        let mm = self
            .media
            .id
            .parse::<f64>()
            .map_err(|_| invalid("Expected a numeric tape width."))?;
        for (name, value) in [
            (
                "canvas",
                json!({"width":width,"height":height,"view_box":self.canvas.view_box}),
            ),
            ("printable", json!(self.canvas.printable)),
            ("dpi", json!(self.canvas.dpi)),
            ("tape", json!({"mm":mm})),
        ] {
            if ctx.insert(name.into(), value).is_some() {
                return Err(invalid(format!("Reserved variable: {name}.")));
            }
        }
        if ctx.contains_key("fit_text") {
            return Err(invalid("Reserved variable: fit_text."));
        }
        let mut buf = vec![0; MAX_BYTES];
        let mut remaining = buf.as_mut_slice();
        self.env
            .get_template(NAME)
            .map_err(|e| invalid(e.to_string()))?
            .render_captured_to(Serde(ctx), &mut remaining)
            .map_err(|e| invalid(e.to_string()))?;
        let size = MAX_BYTES - remaining.len();
        let svg = std::str::from_utf8(&buf[..size]).map_err(|e| invalid(e.to_string()))?;
        let preview = render_svg(self.model, self.media, svg, &self.fonts)?;
        if preview.label.raster().width() != width {
            return Err(invalid(format!(
                "Expected viewBox {} for this length.",
                self.canvas.view_box
            )));
        }
        Ok(preview)
    }
}
