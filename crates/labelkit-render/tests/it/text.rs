use labelkit::{ErrorCode, Raster};
use labelkit_render::{Fonts, text};

use super::{media, p700};

fn glyphs(text_: &str) -> Raster {
    let preview = text(p700(), media("24"), text_, None, &Fonts::bundled())
        .unwrap_or_else(|error| panic!("{text_:?}: {error}"));
    let raster = preview.label.raster().clone();
    let ink = raster.ink_bounds().unwrap();
    raster.crop(
        ink.left,
        ink.top,
        ink.right - ink.left,
        ink.bottom - ink.top,
    )
}

#[test]
fn text_and_qr_fit_the_band_with_fixed_edges() {
    let preview = text(
        p700(),
        media("18"),
        "Xanthan Gum\nLot 42",
        Some("LOT-2026-0042"),
        &Fonts::bundled(),
    )
    .unwrap();
    let band = media("18").band;
    let raster = preview.label.raster();
    let ink = raster.ink_bounds().unwrap();
    assert_eq!(ink.left, 14);
    assert!(raster.width() - ink.right >= 14);
    assert!(ink.top >= u32::from(band.top) && ink.bottom <= u32::from(band.top + band.height));
    assert_eq!(preview.source.text, "Xanthan Gum\nLot 42");
    assert_eq!(preview.source.qr.as_deref(), Some("LOT-2026-0042"));
    assert_eq!(preview.source.fonts, vec!["Roboto Mono".to_owned()]);
}

#[test]
fn qr_modules_are_at_least_three_dots() {
    let preview = text(
        p700(),
        media("18"),
        "",
        Some("LOT-2026-0042"),
        &Fonts::bundled(),
    )
    .unwrap();
    let raster = preview.label.raster();
    let ink = raster.ink_bounds().unwrap();
    // The top-left finder pattern starts with a solid run of 7 modules.
    let run = (ink.left..ink.right)
        .take_while(|&x| raster.ink(x, ink.top))
        .count();
    assert_eq!(run % 7, 0);
    assert!(run / 7 >= 3, "module is {} dots", run / 7);
}

#[test]
fn slovenian_glyphs_render_distinctly() {
    // A glyph missing from the font renders nothing, so `glyphs` would fail on it.
    let samples = ["C", "Č", "s", "š", "z", "ž", "E", "€"];
    let rendered: Vec<Raster> = samples.iter().map(|s| glyphs(s)).collect();
    for (i, a) in rendered.iter().enumerate() {
        for (j, b) in rendered.iter().enumerate().skip(i + 1) {
            assert_ne!(a, b, "{} and {} render the same", samples[i], samples[j]);
        }
    }
}

#[test]
fn rejects_empty_oversized_and_unfit_input() {
    let fonts = Fonts::bundled();
    let code = |media_id: &str, text_: &str, qr: Option<&str>| {
        text(p700(), media(media_id), text_, qr, &fonts)
            .unwrap_err()
            .code
    };
    assert_eq!(code("24", "  ", None), ErrorCode::EmptyLabel);
    assert_eq!(code("24", "", Some("")), ErrorCode::EmptyLabel);
    assert_eq!(code("24", &"x".repeat(2001), None), ErrorCode::TextTooLarge);
    assert_eq!(code("24", &"x\n".repeat(9), None), ErrorCode::TextTooLarge);
    assert_eq!(code("3.5", "a\nb\nc", None), ErrorCode::TextDoesNotFit);
    assert_eq!(
        code("24", &"W".repeat(400), None),
        ErrorCode::TextDoesNotFit
    );
    assert_eq!(
        code("6", "", Some("https://example.com/lots/2026-0042")),
        ErrorCode::QrDoesNotFit
    );
    assert_eq!(
        code("24", "", Some(&"x".repeat(2001))),
        ErrorCode::QrTooLarge
    );
    let none = Fonts::load(&[]).unwrap();
    let error = text(p700(), media("24"), "A", None, &none).unwrap_err();
    assert_eq!(error.code, ErrorCode::FontRequired);
}
