//! Agent-authored SVG at exact printer-dot geometry.

mod css;
mod policy;
mod rasterize;

use labelkit::{Error, ErrorCode, Label, Media, Model, Result};

pub(crate) use rasterize::rasterize;

use crate::{Fonts, Preview, Source};

/// Render a self-contained SVG to a validated label, offline.
///
/// The root `viewBox` must be `0 0 W head_pins` with integer `W` from 1 to the model's
/// `max_columns`; one unit is one printer dot. Every `href` and CSS `url()` must point to a
/// `#fragment` in the same document; DTDs, processing instructions, scripts, foreign
/// content, animation, and CSS at-rules are rejected. Text renders only with `fonts`.
pub fn render_svg(
    model: &'static Model,
    media: &'static Media,
    svg: &str,
    fonts: &Fonts,
) -> Result<Preview> {
    let checked = policy::check(model, svg)?;
    if checked.has_text && fonts.is_empty() {
        return Err(Error::new(
            ErrorCode::FontRequired,
            "SVG contains <text> but no font was given.",
        ));
    }
    let raster = rasterize(svg, checked.width, u32::from(model.head_pins), fonts)?;
    let label = Label::new(model, media, raster)?;
    Ok(Preview {
        label,
        source: Source {
            text: checked.text,
            qr: None,
            svg: Some(svg.to_owned()),
            fonts: fonts.families(),
        },
    })
}
