use std::time::{Duration, Instant};

use labelkit::{ErrorCode, Label, Raster};
use labelkit_render::{Fonts, Preview, Source, render_svg};
use png::{BitDepth, ColorType, Encoder};

use super::{media, p700};

fn preview() -> Preview {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 128"><rect x="4" y="30" width="10" height="60"/><text x="20" y="80" font-size="30">Žé</text></svg>"#;
    render_svg(p700(), media("18"), svg, &Fonts::bundled()).unwrap()
}

/// A 1-bit grayscale PNG without labelkit metadata.
fn plain_png(
    width: u32,
    height: u32,
    configure: impl FnOnce(&mut Encoder<&mut Vec<u8>>),
) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = Encoder::new(&mut bytes, width, height);
    encoder.set_color(ColorType::Grayscale);
    encoder.set_depth(BitDepth::One);
    configure(&mut encoder);
    let mut writer = encoder.write_header().unwrap();
    let mut row = vec![0xff; width.div_ceil(8) as usize];
    row[0] = 0x0f;
    writer
        .write_image_data(&row.repeat(height as usize))
        .unwrap();
    writer.finish().unwrap();
    bytes
}

fn code(bytes: &[u8], media: Option<&str>) -> ErrorCode {
    Preview::from_png(bytes, None, media).unwrap_err().code
}

#[test]
fn round_trip_preserves_digest_and_source() {
    let original = preview();
    let bytes = original.to_png();
    let decoded = Preview::from_png(&bytes, None, None).unwrap();
    assert_eq!(decoded.label.digest(), original.label.digest());
    assert_eq!(decoded.source, original.source);
    assert_eq!(decoded.source.text, "Žé");
    assert!(decoded.source.svg.is_some());
    assert_eq!(
        Preview::from_png(&bytes, None, Some("18")).unwrap(),
        original
    );
    let same_model = Preview::from_png(&bytes, Some("pt-p700"), None).unwrap();
    assert_eq!(same_model, original);
    let conflict = Preview::from_png(&bytes, Some("other"), None).unwrap_err();
    assert_eq!(conflict.code, ErrorCode::ModelConflict);

    let info = png::Decoder::new(std::io::Cursor::new(&bytes))
        .read_info()
        .unwrap()
        .info()
        .clone();
    assert_eq!(
        (info.color_type, info.bit_depth),
        (ColorType::Grayscale, BitDepth::One)
    );
    assert_eq!(info.pixel_dims.unwrap().xppu, 7087);
}

#[test]
fn media_comes_from_metadata_or_the_caller_never_both_differing() {
    let bytes = preview().to_png();
    assert_eq!(code(&bytes, Some("24")), ErrorCode::MediaConflict);
    let plain = plain_png(40, 128, |_| {});
    assert_eq!(code(&plain, None), ErrorCode::MediaRequired);
    assert_eq!(code(&plain, Some("13")), ErrorCode::UnknownMedia);
    let label = Preview::from_png(&plain, None, Some("24")).unwrap();
    assert_eq!(label.source, Source::default());
    assert_eq!(label.label.raster().ink_bounds().unwrap().right, 4);
}

#[test]
fn rejects_non_png_animation_transparency_and_wrong_pixels() {
    assert_eq!(code(b"GIF89a", Some("24")), ErrorCode::InvalidFormat);
    let animated = plain_png(40, 128, |encoder| encoder.set_animated(1, 0).unwrap());
    assert_eq!(code(&animated, Some("24")), ErrorCode::InvalidFormat);
    let transparent = plain_png(40, 128, |encoder| encoder.set_trns(vec![0, 0]));
    assert_eq!(code(&transparent, Some("24")), ErrorCode::TransparentImage);
    assert_eq!(
        code(&plain_png(40, 64, |_| {}), Some("24")),
        ErrorCode::InvalidImage
    );
    let eight_bit = plain_png(1, 128, |encoder| encoder.set_depth(BitDepth::Eight));
    assert_eq!(code(&eight_bit, Some("24")), ErrorCode::InvalidImage);
    assert_eq!(
        code(&plain_png(2001, 128, |_| {}), Some("24")),
        ErrorCode::InvalidLength
    );
}

#[test]
fn huge_header_fails_fast_without_decoding() {
    let mut bytes = Vec::new();
    let mut encoder = Encoder::new(&mut bytes, 20_000, 20_000);
    encoder.set_color(ColorType::Grayscale);
    encoder.set_depth(BitDepth::One);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_chunk(
            png::chunk::IDAT,
            &[0x78, 0x9c, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01],
        )
        .unwrap();
    drop(writer);
    let start = Instant::now();
    assert_eq!(code(&bytes, Some("24")), ErrorCode::InvalidImage);
    assert!(start.elapsed() < Duration::from_millis(100));
}

#[test]
fn save_never_overwrites() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("label.png");
    let preview = preview();
    let saved = preview.save(Some(&path)).unwrap();
    assert!(saved.is_absolute());
    assert_eq!(
        Preview::from_png(&std::fs::read(&saved).unwrap(), None, None).unwrap(),
        preview
    );

    let mut raster = Raster::new(30, 128);
    raster.set(5, 60, true);
    let other = Preview {
        label: Label::new(p700(), media("24"), raster).unwrap(),
        source: Source::default(),
    };
    assert_eq!(
        other.save(Some(&path)).unwrap_err().code,
        ErrorCode::OutputExists
    );
    assert_eq!(
        Preview::from_png(&std::fs::read(&path).unwrap(), None, None).unwrap(),
        preview
    );
}
