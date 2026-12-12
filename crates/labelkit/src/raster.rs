//! Exact 1-bit pixels.

/// A 1-bit bitmap: `width` columns along the medium by `height` rows across the head.
///
/// Rows are packed most-significant bit first; a set bit is ink. The raster is never
/// resized, dithered, or resampled by labelkit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Raster {
    width: u32,
    height: u32,
    bits: Vec<u8>,
}

/// Inclusive-exclusive bounds of the inked pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InkBounds {
    /// First inked column.
    pub left: u32,
    /// One past the last inked column.
    pub right: u32,
    /// First inked row.
    pub top: u32,
    /// One past the last inked row.
    pub bottom: u32,
}

impl Raster {
    /// A blank (all paper) raster.
    pub fn new(width: u32, height: u32) -> Self {
        let stride = width.div_ceil(8) as usize;
        Self {
            width,
            height,
            bits: vec![0; stride * height as usize],
        }
    }

    /// Wrap packed rows (MSB first, set bit is ink); padding bits past `width` are cleared.
    /// Returns `None` when the length does not match `ceil(width / 8) * height`.
    pub fn from_packed(width: u32, height: u32, mut bits: Vec<u8>) -> Option<Self> {
        let stride = width.div_ceil(8) as usize;
        if bits.len() != stride * height as usize {
            return None;
        }
        let used = width % 8;
        if used != 0 && stride > 0 {
            let mask = 0xffu8 << (8 - used);
            for row in bits.chunks_mut(stride) {
                row[stride - 1] &= mask;
            }
        }
        Some(Self {
            width,
            height,
            bits,
        })
    }

    /// Columns along the medium.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Rows across the head.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Packed rows, MSB first, set bit is ink.
    pub fn packed(&self) -> &[u8] {
        &self.bits
    }

    /// Bytes per packed row.
    pub fn stride(&self) -> usize {
        self.width.div_ceil(8) as usize
    }

    /// Whether the pixel is ink. Out-of-range pixels are paper.
    pub fn ink(&self, x: u32, y: u32) -> bool {
        if x >= self.width || y >= self.height {
            return false;
        }
        let (index, mask) = self.locate(x, y);
        self.bits[index] & mask != 0
    }

    /// Set a pixel to ink or paper. Out-of-range pixels are ignored.
    pub fn set(&mut self, x: u32, y: u32, ink: bool) {
        if x >= self.width || y >= self.height {
            return;
        }
        let (index, mask) = self.locate(x, y);
        if ink {
            self.bits[index] |= mask;
        } else {
            self.bits[index] &= !mask;
        }
    }

    /// Copy the ink of `other` onto this raster with its top-left corner at `(x, y)`.
    pub fn draw(&mut self, other: &Raster, x: u32, y: u32) {
        for oy in 0..other.height {
            for ox in 0..other.width {
                if other.ink(ox, oy) {
                    self.set(x + ox, y + oy, true);
                }
            }
        }
    }

    /// The sub-raster `width` by `height` starting at `(x, y)`.
    #[must_use]
    pub fn crop(&self, x: u32, y: u32, width: u32, height: u32) -> Raster {
        let mut out = Raster::new(width, height);
        for oy in 0..height {
            for ox in 0..width {
                if self.ink(x + ox, y + oy) {
                    out.set(ox, oy, true);
                }
            }
        }
        out
    }

    /// Bounds of all ink, or `None` for a blank raster.
    pub fn ink_bounds(&self) -> Option<InkBounds> {
        let stride = self.stride();
        let mut bounds: Option<InkBounds> = None;
        for (y, row) in (0..self.height).zip(self.bits.chunks(stride.max(1))) {
            let Some(first) = row.iter().position(|&b| b != 0) else {
                continue;
            };
            let last = row.iter().rposition(|&b| b != 0).unwrap_or(first);
            let left = first_bit(first, row[first]);
            let right = last_bit(last, row[last]) + 1;
            bounds = Some(match bounds {
                None => InkBounds {
                    left,
                    right,
                    top: y,
                    bottom: y + 1,
                },
                Some(b) => InkBounds {
                    left: b.left.min(left),
                    right: b.right.max(right),
                    top: b.top,
                    bottom: y + 1,
                },
            });
        }
        bounds
    }

    /// One column as head bytes: row 0 is byte 0's most significant bit.
    pub fn column(&self, x: u32) -> Vec<u8> {
        let mut line = vec![0; self.height.div_ceil(8) as usize];
        for y in 0..self.height {
            if self.ink(x, y) {
                line[(y / 8) as usize] |= 0x80 >> (y % 8);
            }
        }
        line
    }

    fn locate(&self, x: u32, y: u32) -> (usize, u8) {
        let index = y as usize * self.stride() + (x / 8) as usize;
        (index, 0x80 >> (x % 8))
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "byte index fits u32 because widths are u32"
)]
fn first_bit(byte_index: usize, byte: u8) -> u32 {
    byte_index as u32 * 8 + byte.leading_zeros()
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "byte index fits u32 because widths are u32"
)]
fn last_bit(byte_index: usize, byte: u8) -> u32 {
    byte_index as u32 * 8 + 7 - byte.trailing_zeros()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ink_bounds_cover_every_set_pixel() {
        let mut raster = Raster::new(20, 10);
        assert_eq!(raster.ink_bounds(), None);
        raster.set(3, 2, true);
        raster.set(17, 7, true);
        assert_eq!(
            raster.ink_bounds(),
            Some(InkBounds {
                left: 3,
                right: 18,
                top: 2,
                bottom: 8
            })
        );
    }

    #[test]
    fn column_puts_row_zero_in_the_top_bit() {
        let mut raster = Raster::new(2, 16);
        raster.set(1, 0, true);
        raster.set(1, 15, true);
        assert_eq!(raster.column(0), vec![0, 0]);
        assert_eq!(raster.column(1), vec![0x80, 0x01]);
    }

    #[test]
    fn crop_and_draw_round_trip() {
        let mut raster = Raster::new(9, 3);
        raster.set(8, 1, true);
        let piece = raster.crop(8, 1, 1, 1);
        assert!(piece.ink(0, 0));
        let mut target = Raster::new(4, 4);
        target.draw(&piece, 2, 3);
        assert!(target.ink(2, 3));
        assert!(Raster::from_packed(9, 3, vec![0; 5]).is_none());
        let padded = Raster::from_packed(9, 1, vec![0, 0xff]).unwrap();
        assert_eq!(padded.packed(), &[0, 0x80]);
    }
}
