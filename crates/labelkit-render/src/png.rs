//! Preview PNG encoding and the strict decoder for externally supplied PNGs.
//!
//! A preview is a 1-bit grayscale PNG (0 = black = ink) at the model's resolution, with
//! its model, media, and source in `labelkit:*` iTXt chunks before the image data. The
//! decoder reads metadata only from chunks before the image data.

use std::collections::HashMap;
use std::io::Cursor;

use labelkit::{Error, ErrorCode, Label, Media, Model, Raster, Result, models};
use png::text_metadata::ITXtChunk;
use png::{BitDepth, ColorType, Decoder, Encoder, Info, PixelDimensions, Transformations, Unit};

use crate::{Preview, Source};

const MODEL: &str = "labelkit:model";
const MEDIA: &str = "labelkit:media";
const TEXT: &str = "labelkit:text";
const QR: &str = "labelkit:qr";
const SVG: &str = "labelkit:svg";
const FONTS: &str = "labelkit:fonts";

/// Encode `preview` as its PNG bytes.
pub(crate) fn encode(preview: &Preview) -> Result<Vec<u8>, png::EncodingError> {
    let label = &preview.label;
    let raster = label.raster();
    let mut bytes = Vec::new();
    let mut encoder = Encoder::new(&mut bytes, raster.width(), raster.height());
    encoder.set_color(ColorType::Grayscale);
    encoder.set_depth(BitDepth::One);
    let per_metre = (f64::from(label.model().dpi) / 0.0254).round();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a u16 dpi in dots per metre fits u32"
    )]
    let per_metre = per_metre as u32;
    encoder.set_pixel_dims(Some(PixelDimensions {
        xppu: per_metre,
        yppu: per_metre,
        unit: Unit::Meter,
    }));
    let mut writer = encoder.write_header()?;
    for chunk in metadata(preview)? {
        writer.write_text_chunk(&chunk)?;
    }
    let paper: Vec<u8> = raster.packed().iter().map(|byte| !byte).collect();
    writer.write_image_data(&paper)?;
    writer.finish()?;
    Ok(bytes)
}

fn metadata(preview: &Preview) -> Result<Vec<ITXtChunk>, png::EncodingError> {
    let source = &preview.source;
    let mut chunks = vec![
        ITXtChunk::new(MODEL, preview.label.model().id),
        ITXtChunk::new(MEDIA, preview.label.media().id),
        ITXtChunk::new(TEXT, source.text.as_str()),
    ];
    if let Some(qr) = &source.qr {
        chunks.push(ITXtChunk::new(QR, qr.as_str()));
    }
    if let Some(svg) = &source.svg {
        let mut chunk = ITXtChunk::new(SVG, svg.as_str());
        chunk.compress_text()?;
        chunks.push(chunk);
    }
    let fonts = serde_json::to_string(&source.fonts).unwrap_or_else(|_| "[]".to_owned());
    chunks.push(ITXtChunk::new(FONTS, fonts));
    Ok(chunks)
}

/// Decode and validate a preview PNG; see [`Preview::from_png`].
pub(crate) fn decode(bytes: &[u8], model: Option<&str>, media: Option<&str>) -> Result<Preview> {
    decode_with(bytes, model, media, || Ok(None))
}

pub(crate) fn decode_with(
    bytes: &[u8],
    model: Option<&str>,
    media: Option<&str>,
    detect: impl FnOnce() -> Result<Option<(String, String)>>,
) -> Result<Preview> {
    let mut decoder = Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(Transformations::IDENTITY);
    let header = decoder
        .read_header_info()
        .map_err(|error| not_png(&error))?;
    guard_dimensions(header.width, header.height)?;
    let mut reader = decoder.read_info().map_err(|error| not_png(&error))?;
    let info = reader.info();
    if info.animation_control.is_some() {
        return Err(Error::new(
            ErrorCode::InvalidFormat,
            "Expected a single-frame PNG, not an APNG.",
        ));
    }
    let mut text = texts(info)?;
    let id = agreed(
        ErrorCode::ModelConflict,
        text.get(MODEL).map(String::as_str),
        model,
    )?;
    let stock = agreed(
        ErrorCode::MediaConflict,
        text.get(MEDIA).map(String::as_str),
        media,
    )?;
    let target = if id.is_none() || stock.is_none() {
        detect()?
    } else {
        None
    };
    let model = match agreed(
        ErrorCode::ModelConflict,
        id,
        target.as_ref().map(|t| t.0.as_str()),
    )? {
        Some(id) => models::find(id)?,
        None => models::default_model(),
    };
    check_image(model, info)?;
    let media = resolve_media(model, stock, target.as_ref().map(|t| t.1.as_str()))?;
    let (width, height) = (info.width, info.height);
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| invalid_image(model))?;
    let mut buffer = vec![0; size];
    let frame = reader
        .next_frame(&mut buffer)
        .map_err(|error| not_png(&error))?;
    let packed = buffer[..frame.buffer_size()]
        .iter()
        .map(|byte| !byte)
        .collect();
    let raster = Raster::from_packed(width, height, packed).ok_or_else(|| invalid_image(model))?;
    let label = Label::new(model, media, raster)?;
    let fonts = match text.remove(FONTS) {
        Some(json) => serde_json::from_str(&json).map_err(|_| {
            Error::new(
                ErrorCode::InvalidFormat,
                "labelkit:fonts is not a JSON array of names.",
            )
        })?,
        None => Vec::new(),
    };
    Ok(Preview {
        label,
        source: Source {
            text: text.remove(TEXT).unwrap_or_default(),
            qr: text.remove(QR),
            svg: text.remove(SVG),
            fonts,
        },
    })
}

/// Fail fast on dimensions no registered model accepts, before any allocation.
fn guard_dimensions(width: u32, height: u32) -> Result<()> {
    let all = models::all();
    if !all.iter().any(|model| u32::from(model.head_pins) == height) {
        return Err(invalid_image(models::default_model()));
    }
    let longest = all.iter().map(|model| model.max_columns).max().unwrap_or(0);
    if !(1..=longest).contains(&width) {
        return Err(Error::new(
            ErrorCode::InvalidLength,
            format!("PNG is {width} columns; the longest label is {longest}."),
        ));
    }
    Ok(())
}

fn check_image(model: &Model, info: &Info<'_>) -> Result<()> {
    if info.trns.is_some() {
        return Err(Error::new(
            ErrorCode::TransparentImage,
            "PNG transparency is not a physical print preview.",
        ));
    }
    if info.color_type != ColorType::Grayscale
        || info.bit_depth != BitDepth::One
        || info.height != u32::from(model.head_pins)
    {
        return Err(invalid_image(model));
    }
    if !(1..=model.max_columns).contains(&info.width) {
        return Err(Error::new(
            ErrorCode::InvalidLength,
            format!(
                "PNG is {} columns; {} accepts 1 through {}.",
                info.width, model.name, model.max_columns
            ),
        ));
    }
    Ok(())
}

fn resolve_media(
    model: &Model,
    saved: Option<&str>,
    given: Option<&str>,
) -> Result<&'static Media> {
    match agreed(ErrorCode::MediaConflict, saved, given)? {
        Some(id) => model.media(id),
        None => Err(Error::new(
            ErrorCode::MediaRequired,
            "The PNG has no labelkit media metadata and no media was given.",
        )),
    }
}

/// The saved value or the given one; both present must be equal.
fn agreed<'a>(
    conflict: ErrorCode,
    saved: Option<&'a str>,
    given: Option<&'a str>,
) -> Result<Option<&'a str>> {
    match (saved, given) {
        (Some(saved), Some(given)) if saved != given => Err(Error::new(
            conflict,
            format!("{given:?} conflicts with the preview's {saved:?}."),
        )),
        (saved, given) => Ok(saved.or(given)),
    }
}

/// `labelkit:*` text chunks, first occurrence of each keyword wins.
fn texts(info: &Info<'_>) -> Result<HashMap<String, String>> {
    let mut found = HashMap::new();
    let mut keep = |keyword: &str, text: Result<String, png::DecodingError>| {
        if keyword.starts_with("labelkit:") && !found.contains_key(keyword) {
            let text = text.map_err(|error| {
                Error::new(
                    ErrorCode::InvalidFormat,
                    format!("Unreadable PNG text {keyword}: {error}"),
                )
            })?;
            found.insert(keyword.to_owned(), text);
        }
        Ok::<_, Error>(())
    };
    for chunk in &info.uncompressed_latin1_text {
        keep(&chunk.keyword, Ok(chunk.text.clone()))?;
    }
    let ours = |keyword: &str| keyword.starts_with("labelkit:");
    for chunk in info
        .compressed_latin1_text
        .iter()
        .filter(|c| ours(&c.keyword))
    {
        let mut chunk = chunk.clone();
        keep(
            &chunk.keyword.clone(),
            chunk.decompress_text().and_then(|()| chunk.get_text()),
        )?;
    }
    for chunk in info.utf8_text.iter().filter(|c| ours(&c.keyword)) {
        let mut chunk = chunk.clone();
        keep(
            &chunk.keyword.clone(),
            chunk.decompress_text().and_then(|()| chunk.get_text()),
        )?;
    }
    Ok(found)
}

fn invalid_image(model: &Model) -> Error {
    Error::new(
        ErrorCode::InvalidImage,
        format!(
            "Expected a 1-bit grayscale PNG exactly {} pixels high.",
            model.head_pins
        ),
    )
}

fn not_png(error: &png::DecodingError) -> Error {
    Error::new(
        ErrorCode::InvalidFormat,
        format!("Not a readable PNG: {error}"),
    )
}
