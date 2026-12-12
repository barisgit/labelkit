//! Exact drawing geometry for a model, medium, and length.

use serde::Serialize;

use crate::{Band, Error, ErrorCode, Media, Model, Result};

/// The pixel canvas an agent draws on: one SVG unit is one printer dot.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Canvas {
    /// Model id.
    pub model: &'static str,
    /// Media id.
    pub media: &'static str,
    /// Dots per inch.
    pub dpi: u16,
    /// Millimetres per dot.
    pub mm_per_dot: f64,
    /// `[columns, rows]`.
    pub pixels: [u32; 2],
    /// The root `viewBox` an SVG must declare.
    pub view_box: String,
    /// Length the columns cover, excluding feed and cut margins.
    pub content_length_mm: f64,
    /// Rows that may carry ink.
    pub printable: Band,
}

impl Canvas {
    /// The canvas for `length_mm` of content, rounded to whole columns.
    pub fn for_length(
        model: &'static Model,
        media: &'static Media,
        length_mm: f64,
    ) -> Result<Self> {
        let invalid = |message: String| {
            Error::new(ErrorCode::InvalidLength, message).with_hint(format!(
                "Use a length from {:.2} mm through {:.0} mm.",
                model.mm_per_dot(),
                f64::from(model.max_columns) * model.mm_per_dot()
            ))
        };
        if !length_mm.is_finite() || length_mm <= 0.0 {
            return Err(invalid(
                "Length must be a finite positive number of millimetres.".into(),
            ));
        }
        let columns = (length_mm / model.mm_per_dot()).round();
        if !(1.0..=f64::from(model.max_columns)).contains(&columns) {
            return Err(invalid(format!(
                "{length_mm} mm is {columns} columns; {} accepts 1 through {}.",
                model.name, model.max_columns
            )));
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "range-checked above against max_columns"
        )]
        let columns = columns as u32;
        Ok(Self::new(model, media, columns))
    }

    /// The canvas for an exact number of columns.
    pub fn new(model: &'static Model, media: &'static Media, columns: u32) -> Self {
        let mm_per_dot = model.mm_per_dot();
        Self {
            model: model.id,
            media: media.id,
            dpi: model.dpi,
            mm_per_dot: (mm_per_dot * 10_000.0).round() / 10_000.0,
            pixels: [columns, u32::from(model.head_pins)],
            view_box: format!("0 0 {columns} {}", model.head_pins),
            content_length_mm: (f64::from(columns) * mm_per_dot * 100.0).round() / 100.0,
            printable: media.band,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models;

    #[test]
    fn twelve_mm_fifty_mm_matches_the_helper() {
        let model = models::find("pt-p700").unwrap();
        let canvas = Canvas::for_length(model, model.media("12").unwrap(), 50.0).unwrap();
        assert_eq!(canvas.pixels, [354, 128]);
        assert_eq!(canvas.view_box, "0 0 354 128");
        assert_eq!(
            canvas.printable,
            Band {
                top: 26,
                height: 76
            }
        );
    }

    #[test]
    fn rejects_lengths_outside_the_model() {
        let model = models::find("pt-p700").unwrap();
        let media = model.media("24").unwrap();
        for length in [0.0, -1.0, f64::NAN, f64::INFINITY, 1e300, 300.0] {
            let error = Canvas::for_length(model, media, length).unwrap_err();
            assert_eq!(error.code, ErrorCode::InvalidLength, "{length}");
        }
    }
}
