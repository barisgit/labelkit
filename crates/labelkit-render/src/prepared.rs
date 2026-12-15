//! Keep the preview and original encoding inseparable. Newly rendered pixels need no encoder until archived or exported.
use crate::{Fonts, Preview, Template, render_svg};
use labelkit::{Error, ErrorCode, Media, Model, Result};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

#[derive(Debug)]
struct Prepared {
    preview: Preview,
    png: OnceLock<Vec<u8>>,
}

/// Validated, immutable artwork. Clones share both the raster and the lazy PNG cache.
#[derive(Clone, Debug)]
pub struct Label(Arc<Prepared>);

impl From<Preview> for Label {
    fn from(preview: Preview) -> Self {
        Self(Arc::new(Prepared {
            preview,
            png: OnceLock::new(),
        }))
    }
}

impl Label {
    /// Keep a supplied PNG verbatim, including optional source metadata.
    pub fn from_png(bytes: &[u8], model: Option<&str>, media: Option<&str>) -> Result<Self> {
        Self::from_png_with(bytes, model, media, || Ok(None))
    }
    /// Resolve incomplete PNG geometry lazily. Returning `None` uses offline defaults.
    pub fn from_png_with(
        bytes: &[u8],
        model: Option<&str>,
        media: Option<&str>,
        detect: impl FnOnce() -> Result<Option<(String, String)>>,
    ) -> Result<Self> {
        let preview = crate::png::decode_with(bytes, model, media, detect)?;
        Ok(Self(Arc::new(Prepared {
            preview,
            png: OnceLock::from(bytes.to_vec()),
        })))
    }
    /// Validated raster and searchable source.
    pub fn preview(&self) -> &Preview {
        &self.0.preview
    }
    /// Exact imported or lazily encoded PNG bytes.
    pub fn png(&self) -> &[u8] {
        self.0.png.get_or_init(|| self.preview().to_png())
    }
    /// Resolved source SVG, when available.
    pub fn svg(&self) -> Option<&str> {
        self.preview().source.svg.as_deref()
    }
    /// Write only on request, never overwriting an existing file.
    pub fn save(&self, output: Option<&Path>) -> Result<PathBuf> {
        crate::preview::save_bytes(self.png(), output)
    }
}

/// A prepared label or artwork to render for a printer's current geometry.
pub enum Artwork<'a> {
    /// Already reviewed pixels; never rendered again.
    Ready(&'a Label),
    /// An encoded PNG, optionally carrying model and stock metadata.
    Png(&'a [u8]),
    /// Raw SVG and its explicit fonts.
    Svg(&'a str, &'a Fonts),
    /// A trusted template with one row of variables.
    Template {
        /// SVG template source.
        source: &'a str,
        /// JSON object.
        variables: &'a serde_json::Value,
        /// Desired content length.
        length_mm: f64,
        /// Explicit fonts or the bundled default.
        fonts: Fonts,
    },
}

impl<'a> From<&'a Label> for Artwork<'a> {
    fn from(label: &'a Label) -> Self {
        Self::Ready(label)
    }
}

impl<'a> Artwork<'a> {
    /// One template row, with the bundled font and a 50 mm content length.
    pub fn template(source: &'a str, variables: &'a serde_json::Value) -> Self {
        Self::Template {
            source,
            variables,
            length_mm: 50.,
            fonts: Fonts::bundled(),
        }
    }
    /// Render offline, constraining even imported artwork to this model and tape.
    pub fn render(self, model: &'static Model, media: &'static Media) -> Result<Label> {
        match self {
            Self::Ready(label) => {
                let pixels = &label.preview().label;
                if pixels.model() != model {
                    return Err(Error::new(
                        ErrorCode::ModelConflict,
                        "Prepared label model differs from target.",
                    ));
                }
                if pixels.media() != media {
                    return Err(Error::new(
                        ErrorCode::MediaConflict,
                        "Prepared label tape differs from target.",
                    ));
                }
                Ok(label.clone())
            }
            Self::Png(bytes) => Label::from_png(bytes, Some(model.id), Some(media.id)),
            Self::Svg(svg, fonts) => render_svg(model, media, svg, fonts).map(Label::from),
            Self::Template {
                source,
                variables,
                length_mm,
                fonts,
            } => Template::new(model, media, length_mm, source, fonts)?
                .render(variables)
                .map(Label::from),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tape_alone_does_not_imply_default_model() {
        let model = labelkit::models::default_model();
        let label = Label::from(
            crate::text(
                model,
                model.media("24").unwrap(),
                "PX-04",
                None,
                &Fonts::bundled(),
            )
            .unwrap(),
        );
        let mut bytes = label.png().to_vec();
        // Remove the complete model iTXt chunk including its length, type and CRC.
        let key = b"labelkit:model";
        let start = bytes.windows(key.len()).position(|w| w == key).unwrap() - 8;
        let size = u32::from_be_bytes(bytes[start..start + 4].try_into().unwrap()) as usize;
        bytes.drain(start..start + size + 12);
        let loaded = Label::from_png_with(&bytes, None, None, || {
            Ok(Some(("pt-p710bt".into(), "24".into())))
        })
        .unwrap();
        assert_eq!(loaded.preview().label.model().id, "pt-p710bt");
        assert_eq!(loaded.png(), bytes);
    }

    #[test]
    fn no_encoding_until_requested_then_shared() {
        let model = labelkit::models::default_model();
        let label = Label::from(
            crate::text(
                model,
                model.media("9").unwrap(),
                "PX-04",
                None,
                &Fonts::bundled(),
            )
            .unwrap(),
        );
        let copy = label.clone();
        assert!(copy.0.png.get().is_none());
        assert_eq!(copy.png().as_ptr(), label.png().as_ptr());
    }
}
