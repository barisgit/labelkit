use std::path::PathBuf;

use labelkit::ErrorCode;
use labelkit_render::{Fonts, Preview, render_svg};

use super::{media, p700};

fn render(svg: &str, fonts: &Fonts) -> Result<Preview, ErrorCode> {
    render_svg(p700(), media("24"), svg, fonts).map_err(|error| error.code)
}

fn code(svg: &str) -> Option<ErrorCode> {
    render(svg, &Fonts::bundled()).err()
}

fn with(attributes: &str, body: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" {attributes}>{body}</svg>"#
    )
}

fn body(body: &str) -> String {
    with(
        r#"viewBox="0 0 100 128""#,
        &format!(r#"<rect x="10" y="40" width="20" height="20"/>{body}"#),
    )
}

#[test]
fn rejects_unsafe_or_inexact_svg_before_rendering() {
    let cases = [
        (
            body(r#"<image href="https://x/a.png"/>"#),
            ErrorCode::ExternalResource,
        ),
        (
            body(r#"<image xlink:href="data:image/png;base64,AAAA"/>"#),
            ErrorCode::ExternalResource,
        ),
        (
            body(r#"<rect style="fill: \75 rl(p.svg)"/>"#),
            ErrorCode::ExternalResource,
        ),
        (
            body("<style>rect { fill: url('p.svg#g') }</style>"),
            ErrorCode::ExternalResource,
        ),
        (
            body("<style>@import url(#a);</style>"),
            ErrorCode::InvalidSvg,
        ),
        (
            format!(r#"<?xml-stylesheet href="a.css"?>{}"#, body("")),
            ErrorCode::InvalidSvg,
        ),
        (
            format!(r#"<!DOCTYPE svg [<!ENTITY x "y">]>{}"#, body("&x;")),
            ErrorCode::InvalidSvg,
        ),
        (body("<script>alert(1)</script>"), ErrorCode::UnsupportedSvg),
        (body("<foreignObject/>"), ErrorCode::UnsupportedSvg),
        (with(r#"viewBox="0 0 100 64""#, ""), ErrorCode::InvalidSvg),
        (
            with(r#"viewBox="0 0 100.5 128""#, ""),
            ErrorCode::InvalidSvg,
        ),
        (with(r#"viewBox="0 0 2001 128""#, ""), ErrorCode::InvalidSvg),
        (
            with(r#"viewBox="0 0 100 128" width="200""#, ""),
            ErrorCode::InvalidSvg,
        ),
        (
            with(r#"viewBox="0 0 100 128" height="18mm""#, ""),
            ErrorCode::InvalidSvg,
        ),
        (
            r#"<svg viewBox="0 0 100 128"/>"#.to_owned(),
            ErrorCode::InvalidSvg,
        ),
        (
            body(&format!("{}{}", "<g>".repeat(64), "</g>".repeat(64))),
            ErrorCode::InvalidSvg,
        ),
        (body(&"<g/>".repeat(20_000)), ErrorCode::InvalidSvg),
        ("x".repeat((1 << 20) + 1), ErrorCode::InvalidSvg),
    ];
    for (svg, expected) in cases {
        let shown: String = svg.chars().take(200).collect();
        assert_eq!(code(&svg), Some(expected), "{shown}");
    }
}

#[test]
fn accepts_restated_geometry_and_internal_references() {
    let svg = with(
        r#"viewBox="0,0 1.0e2 128" width="100px" height="128""#,
        r##"<defs><rect id="a" x="10" y="40" width="20" height="20"/></defs><use href="#a"/><rect x="40" y="40" width="9" height="9" fill="url(#a)"/>"##,
    );
    let preview = render(&svg, &Fonts::load(&[]).unwrap()).unwrap();
    assert_eq!(preview.label.raster().width(), 100);
    assert_eq!(preview.source.svg.as_deref(), Some(svg.as_str()));
}

#[test]
fn text_requires_a_font_and_is_searchable() {
    let svg = body(r#"<text x="40" y="70" font-size="20">Čš<tspan>ž</tspan></text>"#);
    assert_eq!(
        render(&svg, &Fonts::load(&[]).unwrap()).err(),
        Some(ErrorCode::FontRequired)
    );
    let preview = render(&svg, &Fonts::bundled()).unwrap();
    assert_eq!(preview.source.text, "Čšž");
    assert_eq!(preview.source.fonts, vec!["Roboto Mono".to_owned()]);
    let ink = preview.label.raster().ink_bounds().unwrap();
    assert!(ink.right > 45, "text rendered no ink: {ink:?}");
}

#[test]
fn ink_outside_the_band_keeps_the_core_error() {
    let svg = with(
        r#"viewBox="0 0 50 128""#,
        r#"<rect x="5" y="0" width="10" height="10"/>"#,
    );
    let error = render_svg(p700(), media("12"), &svg, &Fonts::bundled()).unwrap_err();
    assert_eq!(error.code, ErrorCode::InkOutsideBand);
}

#[test]
fn matches_the_python_helper_pixel_for_pixel() {
    let golden = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../labelkit/tests/golden");
    let svg = std::fs::read_to_string(golden.join("rects-18.svg")).unwrap();
    let expected = Preview::from_png(
        &std::fs::read(golden.join("rects-18.png")).unwrap(),
        None,
        Some("18"),
    )
    .unwrap();
    let actual = render_svg(p700(), media("18"), &svg, &Fonts::load(&[]).unwrap()).unwrap();
    assert!(
        actual.label.raster() == expected.label.raster(),
        "raster differs from rects-18.png"
    );
    assert_eq!(actual.label.digest(), expected.label.digest());
}
