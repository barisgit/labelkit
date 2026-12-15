//! Templates use the device geometry and archive the expanded SVG, never the recipe.
use labelkit::{ErrorCode, models};
use labelkit_render::{Fonts, Preview, Template};
use serde_json::json;

const SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{{ canvas.view_box }}"><title>{{ title }}</title>{{ fit_text(title, 2, printable.top + 1, canvas.width - 4, printable.height - 2) }}</svg>"#;

#[test]
fn exact_tape_geometry_and_safe_content() {
    let model = models::find("pt-p710bt").unwrap();
    for tape in ["3.5", "9", "12", "18", "24"] {
        let t = Template::new(
            model,
            model.media(tape).unwrap(),
            50.,
            SVG,
            Fonts::bundled(),
        )
        .unwrap();
        let name = "A & B <test> / 000123456";
        let preview = t.render(&json!({"title":name})).unwrap();
        assert_eq!(preview.source.text, name);
        assert_eq!(preview.label.raster().width(), 354);
        let svg = preview.source.svg.as_ref().unwrap();
        assert!(svg.contains("&amp;") && !svg.contains("<test>") && !svg.contains("{{"));
        assert_eq!(
            Preview::from_png(&preview.to_png(), None, None).unwrap(),
            preview
        );
    }
}

#[test]
fn strict_data_and_geometry() {
    let model = models::default_model();
    let media = model.media("9").unwrap();
    let t = Template::new(model, media, 50., SVG, Fonts::bundled()).unwrap();
    for data in [json!({}), json!({"title":"ok","dpi":1}), json!(true)] {
        assert_eq!(
            t.render(&data).unwrap_err().code,
            ErrorCode::InvalidTemplate
        );
    }
}

#[test]
fn actual_geometry_and_xml_escaping_survive_expansion() {
    let model = models::find("pt-p710bt").unwrap();
    let source = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {{ canvas.width }} {{ canvas.height }}">
    {% if tape.mm == 3.5 and dpi == 180 %}<rect y="{{ printable.top }}" width="4" height="{{ printable.height }}"/>{% endif %}
    <title data-name="{{ name }}">{{ name }}</title></svg>"#;
    let template = Template::new(
        model,
        model.media("3.5").unwrap(),
        50.,
        source,
        Fonts::bundled(),
    )
    .unwrap();
    let name = "\"/><script> & '";
    let p = template.render(&json!({"name":name})).unwrap();
    let ink = p.label.raster().ink_bounds().unwrap();
    assert_eq!((ink.top, ink.bottom), (52, 76));
    let doc = roxmltree::Document::parse(p.source.svg.as_deref().unwrap()).unwrap();
    let title = doc.root_element().last_element_child().unwrap();
    assert_eq!(title.attribute("data-name"), Some(name));
    assert_eq!(title.text(), Some(name));
}

#[test]
fn generated_svg_still_obeys_resource_and_length_rules() {
    let model = models::default_model();
    for (content, expected) in [
        (
            r#"<image href="https://example.com/image.png"/>"#,
            ErrorCode::ExternalResource,
        ),
        (
            r#"<rect y="60" width="5" height="5"/>"#,
            ErrorCode::InvalidTemplate,
        ),
    ] {
        let source = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 128">{content}</svg>"#
        );
        let t = Template::new(
            model,
            model.media("9").unwrap(),
            50.,
            &source,
            Fonts::bundled(),
        )
        .unwrap();
        assert_eq!(t.render(&json!({})).unwrap_err().code, expected);
    }
}

#[test]
fn a_visible_border_must_not_hide_an_invalid_field() {
    let model = models::default_model();
    let source = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{{ canvas.view_box }}"><rect y="60" width="5" height="5"/>{{ fit_text(name,10,40,20,35) }}</svg>"#;
    let t = Template::new(
        model,
        model.media("9").unwrap(),
        50.,
        source,
        Fonts::bundled(),
    )
    .unwrap();
    for value in [
        json!("1".repeat(40)),
        json!(null),
        json!([]),
        json!({}),
        json!(false),
    ] {
        assert_eq!(
            t.render(&json!({"name":value})).unwrap_err().code,
            ErrorCode::InvalidTemplate
        );
    }
}

#[test]
fn stylesheet_cannot_resize_fitted_text() {
    let model = models::default_model();
    let styled = SVG.replace(
        "<title>",
        "<style>text { font-size: 200px; }</style><title>",
    );
    let render = |src: &str| {
        Template::new(model, model.media("9").unwrap(), 50., src, Fonts::bundled())
            .unwrap()
            .render(&json!({"title":"ASD"}))
    };
    assert_eq!(render(&styled).unwrap().label, render(SVG).unwrap().label);
}
