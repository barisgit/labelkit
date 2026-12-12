//! The `text` shortcut: auto-fitted text and an optional QR code, laid out on one label.

use std::fmt::Write as _;

use labelkit::{Band, Error, ErrorCode, Label, Media, Model, Raster, Result};

use crate::svg::rasterize;
use crate::{Fonts, Preview, Source, qr};

const MAX_CHARS: usize = 2000;
const MAX_LINES: usize = 8;
const MAX_FONT_PX: u16 = 48;
const MIN_FONT_PX: u16 = 10;
/// Rows kept free of text inside the band.
const BAND_MARGIN: u16 = 8;
/// Paper left and right of the content, in dots.
const EDGE: u32 = 14;
/// Paper between text and QR, in dots.
const GAP: u32 = 12;
/// Extra dots between lines, beyond the font's ascent plus descent.
const LINE_SPACING: f32 = 4.0;

/// Lay out `text` (auto-fitted, left-aligned lines) and an optional QR code, offline.
///
/// Text takes the largest pixel size from 48 (or the band height less 8) down to 10 whose
/// ink fits the band less 8 rows; the QR uses the largest integer module size that fits the
/// band, at least 3 dots. Pieces sit 14 dots from each end, 12 dots apart, vertically
/// centred on the head.
pub fn text(
    model: &'static Model,
    media: &'static Media,
    text: &str,
    qr: Option<&str>,
    fonts: &Fonts,
) -> Result<Preview> {
    let qr = qr.filter(|payload| !payload.is_empty());
    let has_text = !text.trim().is_empty();
    if !has_text && qr.is_none() {
        return Err(Error::new(
            ErrorCode::EmptyLabel,
            "Provide text and/or a QR payload.",
        ));
    }
    if text.chars().count() > MAX_CHARS || text.lines().count() > MAX_LINES {
        return Err(Error::new(
            ErrorCode::TextTooLarge,
            format!("Text exceeds {MAX_CHARS} characters or {MAX_LINES} lines."),
        ));
    }
    let mut pieces = Vec::new();
    if has_text {
        if fonts.is_empty() {
            return Err(Error::new(
                ErrorCode::FontRequired,
                "Text needs at least one font.",
            ));
        }
        pieces.push(fit_text(model, media.band, text, fonts)?);
    }
    if let Some(payload) = qr {
        pieces.push(qr::qr(payload, media.band.height)?);
    }
    let label = Label::new(model, media, compose(model, media.band, &pieces))?;
    Ok(Preview {
        label,
        source: Source {
            text: text.to_owned(),
            qr: qr.map(str::to_owned),
            svg: None,
            fonts: if has_text {
                fonts.families()
            } else {
                Vec::new()
            },
        },
    })
}

/// Pieces side by side, each centred on the printable band.
fn compose(model: &Model, band: Band, pieces: &[Raster]) -> Raster {
    let gaps = GAP * u32::try_from(pieces.len().saturating_sub(1)).unwrap_or(0);
    let width = pieces.iter().map(Raster::width).sum::<u32>() + 2 * EDGE + gaps;
    let height = u32::from(model.head_pins);
    let mut raster = Raster::new(width, height);
    let mut x = EDGE;
    for piece in pieces {
        let free = u32::from(band.height).saturating_sub(piece.height());
        raster.draw(piece, x, u32::from(band.top) + free / 2);
        x += piece.width() + GAP;
    }
    raster
}

/// The largest size whose ink fits; fit shrinks monotonically with size, so bisect.
fn fit_text(model: &Model, band: Band, text: &str, fonts: &Fonts) -> Result<Raster> {
    let max_height = u32::from(band.height.saturating_sub(BAND_MARGIN));
    let max_width = model.max_columns.saturating_sub(2 * EDGE);
    let (mut low, mut high) = (
        MIN_FONT_PX,
        MAX_FONT_PX.min(band.height.saturating_sub(BAND_MARGIN)),
    );
    let mut best = None;
    while low <= high {
        let size = low + (high - low) / 2;
        match render_block(text, size, max_width, fonts)? {
            Some(block) if block.height() <= max_height && block.width() <= max_width => {
                best = Some(block);
                low = size + 1;
            }
            _ => high = size - 1,
        }
    }
    best.ok_or_else(|| {
        Error::new(
            ErrorCode::TextDoesNotFit,
            format!("Text cannot fit {max_height} rows at {MIN_FONT_PX} px or larger."),
        )
    })
}

/// Render the lines at `size` px through the SVG path and crop to the ink.
///
/// Returns `None` when the text is wider than `max_width` (it reaches the scratch edge).
fn render_block(text: &str, size: u16, max_width: u32, fonts: &Fonts) -> Result<Option<Raster>> {
    let px = f32::from(size);
    let metrics = fonts
        .line_metrics(px)
        .ok_or_else(|| Error::new(ErrorCode::InvalidFont, "The first font has no metrics."))?;
    let ascent = whole(metrics.ascent);
    let pitch = whole(metrics.ascent + metrics.descent + LINE_SPACING);
    let pad = u32::from(size);
    let lines: Vec<&str> = text.lines().collect();
    let count = u32::try_from(lines.len()).unwrap_or(u32::MAX);
    let width = max_width + 2 * pad + 1;
    let height = 2 * pad + ascent + count.saturating_sub(1) * pitch + whole(metrics.descent);
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" font-size="{size}">"#
    );
    for (line, index) in lines.iter().zip(0..) {
        let _ = write!(
            svg,
            r#"<text x="{pad}" y="{}" xml:space="preserve">{}</text>"#,
            pad + ascent + index * pitch,
            escape(line)
        );
    }
    svg.push_str("</svg>");
    let scratch = rasterize(&svg, width, height, fonts)?;
    let Some(ink) = scratch.ink_bounds() else {
        return Ok(Some(Raster::new(0, 0)));
    };
    if ink.right >= width {
        return Ok(None);
    }
    Ok(Some(scratch.crop(
        ink.left,
        ink.top,
        ink.right - ink.left,
        ink.bottom - ink.top,
    )))
}

/// Round a non-negative pixel metric up to whole dots.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "font metrics at 10-48 px are small non-negative numbers"
)]
fn whole(pixels: f32) -> u32 {
    pixels.max(0.0).ceil() as u32
}

fn escape(line: &str) -> String {
    line.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
