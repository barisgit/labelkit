//! QR codes drawn module by module at an integer scale; never resampled.

use labelkit::{Error, ErrorCode, Raster, Result};
use qrcode::{Color, EcLevel, QrCode};

const MAX_PAYLOAD_BYTES: usize = 2000;
const QUIET_ZONE: usize = 4;
const MIN_SCALE: usize = 3;

/// A QR code (error correction M) with a 4-module quiet zone, as large as fits `height`.
pub(crate) fn qr(payload: &str, height: u16) -> Result<Raster> {
    let too_large = || {
        Error::new(
            ErrorCode::QrTooLarge,
            format!("QR payload exceeds {MAX_PAYLOAD_BYTES} bytes."),
        )
    };
    if payload.len() > MAX_PAYLOAD_BYTES {
        return Err(too_large());
    }
    let code = QrCode::with_error_correction_level(payload, EcLevel::M).map_err(|_| too_large())?;
    let modules = code.width();
    let total = modules + 2 * QUIET_ZONE;
    let scale = usize::from(height) / total;
    if scale < MIN_SCALE {
        return Err(Error::new(
            ErrorCode::QrDoesNotFit,
            format!(
                "A {modules}-module QR needs {} rows at {MIN_SCALE} dots per module; the band has {height}.",
                total * MIN_SCALE
            ),
        ));
    }
    let side = to_u32(total * scale);
    let mut raster = Raster::new(side, side);
    for y in 0..modules {
        for x in 0..modules {
            if code[(x, y)] == Color::Dark {
                fill(
                    &mut raster,
                    (QUIET_ZONE + x) * scale,
                    (QUIET_ZONE + y) * scale,
                    scale,
                );
            }
        }
    }
    Ok(raster)
}

fn fill(raster: &mut Raster, left: usize, top: usize, scale: usize) {
    for y in top..top + scale {
        for x in left..left + scale {
            raster.set(to_u32(x), to_u32(y), true);
        }
    }
}

/// Every coordinate here is below the band height, a `u16`.
fn to_u32(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modules_are_integer_squares_inside_the_quiet_zone() {
        let raster = qr("LOT-2026-0042", 120).unwrap();
        let side = raster.width();
        assert_eq!(raster.height(), side);
        assert!(side <= 120);
        let bounds = raster.ink_bounds().unwrap();
        let scale = bounds.left / 4;
        assert!(scale >= 3);
        assert_eq!(side % scale, 0);
        assert_eq!((bounds.left, bounds.top), (4 * scale, 4 * scale));
        assert_eq!(bounds.right, side - 4 * scale);
    }

    #[test]
    fn rejects_oversized_payloads_and_small_bands() {
        assert_eq!(
            qr(&"x".repeat(2001), 128).unwrap_err().code,
            ErrorCode::QrTooLarge
        );
        assert_eq!(
            qr("https://example.com/a", 32).unwrap_err().code,
            ErrorCode::QrDoesNotFit
        );
    }
}
