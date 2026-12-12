//! What an SVG must satisfy before the renderer sees it.
//!
//! The policy rejects external resources before resvg runs. It is not a process sandbox:
//! hostile SVG can still spend CPU inside resvg.

use labelkit::{Error, ErrorCode, Model, Result};
use roxmltree::{Document, Node, NodeType, ParsingOptions};

use super::css;

const MAX_SVG_BYTES: usize = 1 << 20;
const MAX_ELEMENTS: usize = 20_000;
pub(super) const MAX_DEPTH: usize = 64;
const SVG_NS: &str = "http://www.w3.org/2000/svg";
const UNSUPPORTED: &[&str] = &[
    "script",
    "foreignObject",
    "animate",
    "animateMotion",
    "animateTransform",
    "set",
    "discard",
];

/// Facts about an SVG that passed the policy.
#[derive(Debug)]
pub(super) struct Checked {
    /// Columns: `W` of the root `viewBox`.
    pub width: u32,
    /// Whether any `<text>` element exists.
    pub has_text: bool,
    /// Each `<text>` element's character content, one per line.
    pub text: String,
}

pub(super) fn invalid(message: impl Into<String>) -> Error {
    Error::new(ErrorCode::InvalidSvg, message)
}

pub(super) fn external(place: &str) -> Error {
    Error::new(
        ErrorCode::ExternalResource,
        format!("SVG references a non-fragment resource in {place}."),
    )
}

/// Validate `svg` for `model`.
pub(super) fn check(model: &Model, svg: &str) -> Result<Checked> {
    if svg.len() > MAX_SVG_BYTES {
        return Err(invalid("SVG exceeds 1 MiB.").with_hint("Simplify or outline the artwork."));
    }
    let options = ParsingOptions {
        allow_dtd: false,
        ..ParsingOptions::default()
    };
    let document = Document::parse_with_options(svg, options).map_err(|error| {
        invalid(format!("SVG is not safe, well-formed XML: {error}"))
            .with_hint("Remove any DOCTYPE or entities and save as UTF-8.")
    })?;
    if document
        .root()
        .descendants()
        .any(|node| node.node_type() == NodeType::PI)
    {
        return Err(invalid(
            "XML processing instructions (stylesheets) are not allowed.",
        ));
    }
    let root = document.root_element();
    let width = check_dimensions(model, root)?;
    let has_text = check_tree(root)?;
    Ok(Checked {
        width,
        has_text,
        text: text_content(root),
    })
}

fn check_dimensions(model: &Model, root: Node<'_, '_>) -> Result<u32> {
    let pins = model.head_pins;
    let max = model.max_columns;
    if root.tag_name().name() != "svg" || root.tag_name().namespace() != Some(SVG_NS) {
        return Err(invalid("Root element must be <svg> in the SVG namespace."));
    }
    let numbers: Vec<Option<i64>> = root
        .attribute("viewBox")
        .unwrap_or_default()
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|part| !part.is_empty())
        .map(integral)
        .collect();
    let width = match numbers.as_slice() {
        [Some(0), Some(0), Some(w), Some(h)]
            if *h == i64::from(pins) && (1..=i64::from(max)).contains(w) =>
        {
            u32::try_from(*w).unwrap_or(max)
        }
        _ => {
            return Err(invalid(format!(
                "viewBox must be \"0 0 W {pins}\" with integer W from 1 to {max}; \
                 one unit is one printer dot."
            ))
            .with_hint("Run labelkit canvas for the exact viewBox and band."));
        }
    };
    for (name, expected) in [("width", width), ("height", u32::from(pins))] {
        let Some(stated) = root.attribute(name) else {
            continue;
        };
        if integral(stated.strip_suffix("px").unwrap_or(stated)) != Some(i64::from(expected)) {
            return Err(invalid(format!(
                "Root {name}={stated:?} conflicts with the viewBox; omit it or use {expected}."
            )));
        }
    }
    Ok(width)
}

/// An SVG number that is a whole value, including decimal and exponent spellings.
fn integral(value: &str) -> Option<i64> {
    let digits = value
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.' | b'e' | b'E'));
    let number: f64 = value.parse().ok().filter(|_| digits)?;
    // Beyond 2^53 every f64 is whole; such values fail the range checks anyway.
    let whole = number.is_finite() && number.fract() == 0.0 && number.abs() < 9.0e15;
    #[expect(
        clippy::cast_possible_truncation,
        reason = "whole and below 2^53, so exact in i64"
    )]
    whole.then_some(number as i64)
}

/// Apply element limits and resource checks; return whether `<text>` occurs.
fn check_tree(root: Node<'_, '_>) -> Result<bool> {
    let mut has_text = false;
    let mut count = 0;
    let mut stack = vec![(root, 1)];
    while let Some((element, depth)) = stack.pop() {
        count += 1;
        if count > MAX_ELEMENTS || depth > MAX_DEPTH {
            return Err(invalid(format!(
                "SVG exceeds {MAX_ELEMENTS} elements or nesting depth {MAX_DEPTH}."
            ))
            .with_hint("Simplify the drawing; reuse repeated artwork with <use>."));
        }
        check_element(element)?;
        has_text |= element.tag_name().name() == "text";
        stack.extend(
            element
                .children()
                .filter(Node::is_element)
                .map(|child| (child, depth + 1)),
        );
    }
    Ok(has_text)
}

fn check_element(element: Node<'_, '_>) -> Result<()> {
    let local = element.tag_name().name();
    if UNSUPPORTED.contains(&local) {
        return Err(Error::new(
            ErrorCode::UnsupportedSvg,
            format!("<{local}> is not supported in printable labels."),
        ));
    }
    if local == "style" {
        let css: String = element
            .children()
            .filter(Node::is_text)
            .filter_map(|node| node.text())
            .collect();
        css::check(&css, "<style>")?;
    }
    for attribute in element.attributes() {
        let (name, value) = (attribute.name(), attribute.value());
        match name {
            "href" if !value.starts_with('#') => {
                let shown: String = value.chars().take(60).collect();
                return Err(external(&format!("href={shown:?}")));
            }
            "href" => {}
            "style" => css::check(value, "a style attribute")?,
            _ => css::check(value, name)?,
        }
    }
    Ok(())
}

fn text_content(root: Node<'_, '_>) -> String {
    root.descendants()
        .filter(|node| node.has_tag_name((SVG_NS, "text")))
        .map(|text| {
            text.descendants()
                .filter(Node::is_text)
                .filter_map(|node| node.text())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}
