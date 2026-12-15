//! Single-line template text, fitted in SVG user units before rasterization.

use labelkit::{Error, ErrorCode, Result};
use resvg::usvg::{Node, Options, Resolvers, Tree};

use crate::Fonts;

pub(crate) fn fit_text(
    fonts: &Fonts,
    text: &str,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Result<String> {
    let invalid = |message| Error::new(ErrorCode::InvalidTemplate, message);
    if ![x, y, width, height, x + width, y + height]
        .into_iter()
        .all(svg_number)
        || width <= 0.0
        || height <= 0.0
    {
        return Err(invalid(
            "fit_text needs finite coordinates and positive dimensions.",
        ));
    }
    if text.trim().is_empty() || text.chars().any(char::is_control) {
        return Err(invalid(
            "fit_text needs one nonempty line without control characters.",
        ));
    }
    if text.chars().count() > 2000 {
        return Err(Error::new(
            ErrorCode::TextTooLarge,
            "fit_text accepts at most 2000 characters.",
        ));
    }
    let family = fonts
        .default_family()
        .ok_or_else(|| Error::new(ErrorCode::FontRequired, "fit_text needs at least one font."))?;

    // Fonts maps every generic family to the first supplied family. Keep the
    // exact same text element (including its shaping size) in both documents.
    let escaped = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;");
    let element = format!(
        r#"<text x="0" y="0" xml:space="preserve" style="writing-mode:lr-tb;font-family:monospace;font-size:100px;font-weight:normal;font-style:normal;text-anchor:start;dominant-baseline:auto;letter-spacing:0;word-spacing:0;stroke:none">{escaped}</text>"#
    );
    let svg =
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1">{element}</svg>"#);
    let options = Options {
        font_family: family.to_owned(),
        ..Options::default()
    };
    let resolvers = Resolvers {
        font: fonts.resolver(),
        ..Resolvers::default()
    };
    let tree = Tree::from_str(&svg, &options, &resolvers).map_err(|error| {
        Error::new(
            ErrorCode::InvalidTemplate,
            format!("Cannot measure fit_text: {error}"),
        )
    })?;
    // Text's own box includes typographic metrics; the flattened paths give
    // actual ink, including negative bearings, accents and descenders.
    let ink = match tree.root().children() {
        [Node::Text(node)] => node.flattened().bounding_box(),
        _ => None,
    }
    .filter(|bounds| bounds.width() > 0.0 && bounds.height() > 0.0)
    .ok_or_else(|| invalid("fit_text found no visible glyphs."))?;
    let w = f64::from(ink.width());
    let h = f64::from(ink.height());
    let scale = (width / w).min(height / h);
    // Below five ink rows a whole field can disappear during 1-bit thresholding.
    if scale * h < 5.0 || scale * w < 1.0 {
        return Err(invalid(
            "Fitted text is too small to print. Shorten it or enlarge its box.",
        ));
    }
    let tx = x + (width - scale * w) / 2.0 - scale * f64::from(ink.x());
    let ty = y + (height - scale * h) / 2.0 - scale * f64::from(ink.y());
    if ![tx, ty, scale].into_iter().all(svg_number) || scale < f64::from(f32::MIN_POSITIVE) {
        return Err(invalid("fit_text transform is outside SVG numeric range."));
    }
    Ok(format!(
        r#"<g transform="translate({tx} {ty}) scale({scale})">{element}</g>"#
    ))
}

fn svg_number(value: f64) -> bool {
    value.abs() <= f64::from(f32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::svg::rasterize;

    #[test]
    fn explicit_font_and_untrusted_text_round_trip_as_one_text_node() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fonts/RobotoMono.ttf");
        let fonts = Fonts::load(&[path]).unwrap();
        let text = r#"</text><script>"&'</script>  č"#;
        let fragment = fit_text(&fonts, text, 0.0, 0.0, 400.0, 80.0).unwrap();
        let doc = roxmltree::Document::parse(&fragment).unwrap();
        let group = doc.root_element();
        assert_eq!(
            group.children().filter(roxmltree::Node::is_element).count(),
            1
        );
        let node = group.first_element_child().unwrap();
        assert!(node.has_tag_name("text") && node.first_element_child().is_none());
        assert_eq!(node.text(), Some(text));
    }

    #[test]
    fn rejects_invalid_geometry_text_and_missing_fonts() {
        let fonts = Fonts::bundled();
        for [x, y, w, h] in [
            [f64::NAN, 0.0, 10.0, 10.0],
            [0.0, f64::INFINITY, 10.0, 10.0],
            [0.0, 0.0, 0.0, 10.0],
            [0.0, 0.0, 10.0, -1.0],
            [0.0, 0.0, 10.0, f64::MAX],
        ] {
            assert!(fit_text(&fonts, "A", x, y, w, h).is_err());
        }
        for text in ["", "  ", "a\nb", "a\0b", &"a".repeat(2001)] {
            assert!(fit_text(&fonts, text, 0.0, 0.0, 10.0, 10.0).is_err());
        }
        let empty = Fonts::load(&[]).unwrap();
        assert_eq!(
            fit_text(&empty, "A", 0.0, 0.0, 10.0, 10.0)
                .unwrap_err()
                .code,
            ErrorCode::FontRequired
        );
    }

    #[test]
    fn centers_real_ink_and_fills_the_limiting_dimension() {
        let fonts = Fonts::bundled();
        for (text, wide) in [("Čgj", false), ("Long label & <markup>", true)] {
            let fragment = fit_text(&fonts, text, 20.0, 15.0, 260.0, 50.0).unwrap();
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 80" writing-mode="tb" text-anchor="end" font-size="8">{fragment}</svg>"#
            );
            let raster = rasterize(&svg, 300, 80, &fonts).unwrap();
            let ink = raster.ink_bounds().unwrap();
            assert!(
                ink.left >= 20 && ink.right <= 280 && ink.top >= 15 && ink.bottom <= 65,
                "{ink:?}"
            );
            assert!((ink.left + ink.right).abs_diff(300) <= 2, "{ink:?}");
            assert!((ink.top + ink.bottom).abs_diff(80) <= 2, "{ink:?}");
            if wide {
                assert!(ink.right - ink.left >= 258, "{ink:?}");
            } else {
                assert!(ink.bottom - ink.top >= 48, "{ink:?}");
            }
        }
    }
}
