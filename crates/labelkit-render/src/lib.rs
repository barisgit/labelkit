//! Rendering for labelkit: agent-authored SVG, the `text` shortcut with an optional QR
//! code, and preview PNGs, all to a model's exact 1-bit raster. Offline; never touches a
//! device.
//!
//! - [`render_svg`]: a self-contained SVG at one unit per dot, with explicit [`Fonts`].
//! - [`text`]: auto-fitted text and a QR code, laid out on one label.
//! - [`Preview`]: the validated label with its [`Source`], as a PNG file and back.
//!
//! Only the fonts in a [`Fonts`] set are ever loaded; system fonts never are.

mod fit;
mod fonts;
mod png;
mod prepared;
mod preview;
pub use prepared::{Artwork, Label};
mod qr;
mod svg;
mod template;
mod text;

pub use fonts::{FontInfo, Fonts};
pub use preview::{Preview, Source};
pub use svg::render_svg;
pub use text::text;

pub(crate) use fit::fit_text;
pub use template::Template;
