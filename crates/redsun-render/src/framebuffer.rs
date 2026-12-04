//! CPU pixel buffer.

use crate::RenderError;

/// Largest accepted width or height, in pixels.
pub const MAX_DIMENSION: u32 = 8192;

/// An 8-bit RGBA colour.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rgba {
    /// Red channel.
    pub r: u8,
    /// Green channel.
    pub g: u8,
    /// Blue channel.
    pub b: u8,
    /// Alpha channel.
    pub a: u8,
}

impl Rgba {
    /// Creates a fully opaque colour.
    #[must_use]
    pub const fn opaque(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }
}

/// A row-major RGBA8 image, top row first.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Framebuffer {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Framebuffer {
    /// Creates a transparent black image.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError::InvalidDimensions`] when a side is zero or too large.
    pub fn new(width: u32, height: u32) -> Result<Self, RenderError> {
        if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
            return Err(RenderError::InvalidDimensions { width, height });
        }
        let length = (width as usize) * (height as usize) * 4;
        Ok(Self {
            width,
            height,
            pixels: vec![0; length],
        })
    }

    /// Image width in pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Image height in pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Raw RGBA8 bytes, row-major, top row first.
    #[must_use]
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Returns one pixel, or `None` outside the image.
    #[must_use]
    pub fn pixel(&self, x: u32, y: u32) -> Option<Rgba> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let index = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        let bytes = &self.pixels[index..index + 4];
        Some(Rgba {
            r: bytes[0],
            g: bytes[1],
            b: bytes[2],
            a: bytes[3],
        })
    }

    /// Copies image rows from a buffer whose rows start `stride` bytes apart and
    /// hold `row_len` bytes of pixels each. Used to read back GPU memory, where
    /// rows are padded. Missing data is left untouched.
    pub fn copy_rows_from(&mut self, source: &[u8], stride: usize, row_len: usize) {
        let own = self.width as usize * 4;
        let take = row_len.min(own);
        for (row, destination) in self.pixels.chunks_exact_mut(own).enumerate() {
            let start = row * stride;
            if let Some(bytes) = source.get(start..start + take) {
                destination[..take].copy_from_slice(bytes);
            }
        }
    }

    /// Fills the whole image.
    pub fn clear(&mut self, color: Rgba) {
        for pixel in self.pixels.chunks_exact_mut(4) {
            pixel.copy_from_slice(&[color.r, color.g, color.b, color.a]);
        }
    }

    /// Fills the half-open rectangle `[x0, x1) x [y0, y1)`, clipped to the image.
    pub fn fill_rect(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, color: Rgba) {
        let clip = |value: i64, limit: u32| -> usize {
            usize::try_from(value.clamp(0, i64::from(limit))).unwrap_or(0)
        };
        let (left, right) = (clip(x0, self.width), clip(x1, self.width));
        let (top, bottom) = (clip(y0, self.height), clip(y1, self.height));
        let stride = self.width as usize;
        for y in top..bottom {
            for x in left..right {
                let index = (y * stride + x) * 4;
                self.pixels[index..index + 4]
                    .copy_from_slice(&[color.r, color.g, color.b, color.a]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_and_oversized_images() {
        assert!(Framebuffer::new(0, 4).is_err());
        assert!(Framebuffer::new(4, 0).is_err());
        assert!(Framebuffer::new(MAX_DIMENSION + 1, 4).is_err());
        assert!(Framebuffer::new(MAX_DIMENSION, 1).is_ok());
    }

    #[test]
    fn fill_rect_is_clipped_and_half_open() {
        let mut image = Framebuffer::new(4, 4).unwrap();
        let red = Rgba::opaque(255, 0, 0);
        image.fill_rect(-10, 1, 2, 100, red);
        assert_eq!(image.pixel(0, 1), Some(red));
        assert_eq!(image.pixel(1, 3), Some(red));
        assert_eq!(image.pixel(2, 1).unwrap().a, 0);
        assert_eq!(image.pixel(0, 0).unwrap().a, 0);
        assert_eq!(image.pixel(4, 0), None);
    }
}
