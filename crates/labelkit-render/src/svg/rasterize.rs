//! SVG to exact 1-bit pixels through resvg, with only the explicit fonts.

use labelkit::{Error, ErrorCode, Raster, Result};
use resvg::tiny_skia::{Color, Pixmap, Transform};
use resvg::usvg::{ImageHrefResolver, Options, Resolvers, Tree};

use crate::Fonts;

/// Render `svg` onto a white `width` x `height` canvas and threshold it without dithering.
///
/// A pixel is ink when its luminance, computed as Pillow computes `L`, is below 128.
/// No resources directory is set and image hrefs resolve to nothing.
pub(crate) fn rasterize(svg: &str, width: u32, height: u32, fonts: &Fonts) -> Result<Raster> {
    let mut options = Options::default();
    if let Some(family) = fonts.default_family() {
        family.clone_into(&mut options.font_family);
    }
    let resolvers = Resolvers {
        image_href: ImageHrefResolver {
            resolve_data: Box::new(|_, _, _, _| None),
            resolve_string: Box::new(|_, _, _| None),
        },
        font: fonts.resolver(),
    };
    let tree = Tree::from_str(svg, &options, &resolvers).map_err(|error| {
        Error::new(
            ErrorCode::SvgRenderFailed,
            format!("resvg could not render the SVG: {error}"),
        )
    })?;
    let mut pixmap = Pixmap::new(width, height).ok_or_else(|| {
        Error::new(
            ErrorCode::Internal,
            format!("Cannot allocate a {width}x{height} canvas."),
        )
    })?;
    pixmap.fill(Color::WHITE);
    #[expect(
        clippy::cast_precision_loss,
        reason = "canvas sizes are at most a few thousand dots"
    )]
    let transform = Transform::from_scale(
        width as f32 / tree.size().width(),
        height as f32 / tree.size().height(),
    );
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Ok(threshold(&pixmap))
}

fn threshold(pixmap: &Pixmap) -> Raster {
    let (width, height) = (pixmap.width(), pixmap.height());
    let mut raster = Raster::new(width, height);
    // The canvas is opaque white underneath, so premultiplied colour equals colour.
    for (index, pixel) in (0..).zip(pixmap.pixels()) {
        if luminance(pixel.red(), pixel.green(), pixel.blue()) < 128 {
            raster.set(index % width, index / width, true);
        }
    }
    raster
}

/// Pillow's `RGB` to `L` conversion (ITU-R 601-2 luma, fixed point).
fn luminance(red: u8, green: u8, blue: u8) -> u32 {
    (u32::from(red) * 19_595 + u32::from(green) * 38_470 + u32::from(blue) * 7_471 + 0x8000) >> 16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luminance_matches_pillow_at_the_threshold() {
        assert_eq!(luminance(0, 0, 0), 0);
        assert_eq!(luminance(255, 255, 255), 255);
        assert_eq!(luminance(128, 128, 128), 128);
        assert_eq!(luminance(127, 127, 127), 127);
        assert_eq!(luminance(255, 0, 0), 76);
    }
}
