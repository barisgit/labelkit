//! A raster validated for one model and medium: the unit that gets printed.

use std::fmt::Write as _;

use serde::Serialize;
use sha2::{Digest as _, Sha256};

use crate::{Error, ErrorCode, Media, Model, Raster, Result};

/// Exact pixels that fit a model's head and a medium's printable band.
///
/// Construction is the only validation point: a `Label` always has head-height rows,
/// 1 to `max_columns` columns, and ink only inside the band.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    model: &'static Model,
    media: &'static Media,
    raster: Raster,
}

/// A content-free description of a label for receipts and JSON output.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LabelInfo {
    /// Model id.
    pub model: &'static str,
    /// Media id.
    pub media: &'static str,
    /// `[columns, rows]`.
    pub pixels: [u32; 2],
    /// Inked length along the medium in millimetres, excluding feed and cut margins.
    pub content_length_mm: f64,
    /// Content digest; see [`Label::digest`].
    pub digest: String,
}

impl Label {
    /// Validate `raster` for `model` and `media`.
    pub fn new(model: &'static Model, media: &'static Media, raster: Raster) -> Result<Self> {
        if raster.height() != u32::from(model.head_pins) {
            return Err(Error::new(
                ErrorCode::InvalidImage,
                format!(
                    "Expected a raster exactly {} pixels high for {}; got {}.",
                    model.head_pins,
                    model.name,
                    raster.height()
                ),
            ));
        }
        if !(1..=model.max_columns).contains(&raster.width()) {
            return Err(Error::new(
                ErrorCode::InvalidLength,
                format!(
                    "Label is {} columns; {} accepts 1 through {}.",
                    raster.width(),
                    model.name,
                    model.max_columns
                ),
            ));
        }
        let band = media.band;
        let Some(ink) = raster.ink_bounds() else {
            return Err(Error::new(ErrorCode::BlankLabel, "Label is blank."));
        };
        let (top, bottom) = (u32::from(band.top), u32::from(band.top + band.height));
        if ink.top < top || ink.bottom > bottom {
            return Err(Error::new(
                ErrorCode::InkOutsideBand,
                format!(
                    "Ink spans rows {}..{}; {} prints only rows {top}..{bottom}.",
                    ink.top, ink.bottom, media.name
                ),
            )
            .with_hint(format!(
                "Keep ink inside rows {top}..{bottom} (SVG y) for {}; run labelkit canvas.",
                media.name
            )));
        }
        Ok(Self {
            model,
            media,
            raster,
        })
    }

    /// The model this label was validated for.
    pub fn model(&self) -> &'static Model {
        self.model
    }

    /// The medium this label was validated for.
    pub fn media(&self) -> &'static Media {
        self.media
    }

    /// The exact pixels.
    pub fn raster(&self) -> &Raster {
        &self.raster
    }

    /// Lowercase hex SHA-256 over model, media, dimensions, and pixels.
    ///
    /// Two labels share a digest exactly when they would send the same pixels to the same
    /// kind of printer and medium; PNG encoding and metadata do not affect it.
    pub fn digest(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(
            format!(
                "labelkit/1\n{}\n{}\n{}x{}\n",
                self.model.id,
                self.media.id,
                self.raster.width(),
                self.raster.height()
            )
            .as_bytes(),
        );
        hasher.update(self.raster.packed());
        hasher
            .finalize()
            .iter()
            .fold(String::new(), |mut hex, byte| {
                let _ = write!(hex, "{byte:02x}");
                hex
            })
    }

    /// A content-free summary.
    pub fn info(&self) -> LabelInfo {
        let length = f64::from(self.raster.width()) * self.model.mm_per_dot();
        LabelInfo {
            model: self.model.id,
            media: self.media.id,
            pixels: [self.raster.width(), self.raster.height()],
            content_length_mm: (length * 10.0).round() / 10.0,
            digest: self.digest(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models;

    fn p700() -> &'static Model {
        models::find("pt-p700").unwrap()
    }

    fn raster_with(rows: &[u32]) -> Raster {
        let mut raster = Raster::new(10, 128);
        for &row in rows {
            raster.set(4, row, true);
        }
        raster
    }

    #[test]
    fn validates_height_length_blank_and_band() {
        let model = p700();
        let twelve = model.media("12").unwrap();
        let code = |raster| Label::new(model, twelve, raster).unwrap_err().code;
        assert_eq!(code(Raster::new(10, 64)), ErrorCode::InvalidImage);
        assert_eq!(code(Raster::new(2001, 128)), ErrorCode::InvalidLength);
        assert_eq!(code(raster_with(&[])), ErrorCode::BlankLabel);
        assert_eq!(code(raster_with(&[25])), ErrorCode::InkOutsideBand);
        assert_eq!(code(raster_with(&[102])), ErrorCode::InkOutsideBand);
        assert!(Label::new(model, twelve, raster_with(&[26, 101])).is_ok());
    }

    #[test]
    fn digest_depends_on_media_and_pixels() {
        let model = p700();
        let make = |media, rows: &[u32]| {
            Label::new(model, model.media(media).unwrap(), raster_with(rows))
                .unwrap()
                .digest()
        };
        assert_eq!(make("24", &[60]), make("24", &[60]));
        assert_ne!(make("24", &[60]), make("18", &[60]));
        assert_ne!(make("24", &[60]), make("24", &[61]));
        assert_eq!(make("24", &[60]).len(), 64);
    }
}
