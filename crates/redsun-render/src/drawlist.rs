//! Backend-neutral description of one 2D frame.
//!
//! A [`DrawList`] is already in pixel space: scene code decides what to draw and
//! where, and every backend only has to fill axis-aligned rectangles in order.
//! This keeps the software and GPU backends comparable pixel for pixel.

use crate::RenderError;
use crate::framebuffer::{MAX_DIMENSION, Rgba};

/// An opaque, axis-aligned rectangle covering pixels `[x0, x1) x [y0, y1)`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FilledRect {
    /// Left edge, inclusive.
    pub x0: u32,
    /// Top edge, inclusive.
    pub y0: u32,
    /// Right edge, exclusive.
    pub x1: u32,
    /// Bottom edge, exclusive.
    pub y1: u32,
    /// Fill colour. Alpha is ignored: rectangles are opaque.
    pub color: Rgba,
}

/// A frame: a clear colour followed by rectangles drawn in order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DrawList {
    width: u32,
    height: u32,
    clear: Rgba,
    rects: Vec<FilledRect>,
}

impl DrawList {
    /// Creates an empty frame.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError::InvalidDimensions`] when a side is zero or too large.
    pub fn new(width: u32, height: u32, clear: Rgba) -> Result<Self, RenderError> {
        if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
            return Err(RenderError::InvalidDimensions { width, height });
        }
        Ok(Self {
            width,
            height,
            clear,
            rects: Vec::new(),
        })
    }

    /// Frame width in pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Frame height in pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Colour every pixel has before the first rectangle.
    #[must_use]
    pub const fn clear_color(&self) -> Rgba {
        self.clear
    }

    /// Rectangles in drawing order; later ones cover earlier ones.
    #[must_use]
    pub fn rects(&self) -> &[FilledRect] {
        &self.rects
    }

    /// Adds the half-open rectangle `[x0, x1) x [y0, y1)`, clipped to the frame.
    /// Rectangles that end up empty are dropped.
    pub fn push_rect(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, color: Rgba) {
        let clip = |value: i64, limit: u32| -> u32 {
            u32::try_from(value.clamp(0, i64::from(limit))).unwrap_or(0)
        };
        let (x0, x1) = (clip(x0, self.width), clip(x1, self.width));
        let (y0, y1) = (clip(y0, self.height), clip(y1, self.height));
        if x0 < x1 && y0 < y1 {
            self.rects.push(FilledRect {
                x0,
                y0,
                x1,
                y1,
                color,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangles_are_clipped_and_empty_ones_dropped() {
        let mut list = DrawList::new(4, 4, Rgba::opaque(0, 0, 0)).unwrap();
        let white = Rgba::opaque(255, 255, 255);
        list.push_rect(-5, -5, 2, 100, white);
        list.push_rect(10, 0, 20, 4, white);
        list.push_rect(1, 1, 1, 3, white);
        assert_eq!(
            list.rects(),
            &[FilledRect {
                x0: 0,
                y0: 0,
                x1: 2,
                y1: 4,
                color: white
            }]
        );
    }

    #[test]
    fn invalid_sizes_are_rejected() {
        assert!(DrawList::new(0, 1, Rgba::opaque(0, 0, 0)).is_err());
        assert!(DrawList::new(1, MAX_DIMENSION + 1, Rgba::opaque(0, 0, 0)).is_err());
    }
}
