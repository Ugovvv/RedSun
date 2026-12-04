//! Pixel comparison between two renders, used to check one backend against another.

use crate::RenderError;
use crate::framebuffer::{Framebuffer, Rgba};

/// How two images of the same size differ.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ImageDiff {
    /// Total pixel count.
    pub pixels: usize,
    /// Pixels where any channel differs.
    pub differing_pixels: usize,
    /// Largest single-channel difference, 0..=255.
    pub max_channel_delta: u8,
}

impl ImageDiff {
    /// True when the images are byte-identical.
    #[must_use]
    pub const fn is_exact(&self) -> bool {
        self.differing_pixels == 0
    }
}

/// Compares two images.
///
/// # Errors
///
/// Returns [`RenderError::InvalidDimensions`] when the sizes differ.
pub fn compare(a: &Framebuffer, b: &Framebuffer) -> Result<ImageDiff, RenderError> {
    if a.width() != b.width() || a.height() != b.height() {
        return Err(RenderError::InvalidDimensions {
            width: b.width(),
            height: b.height(),
        });
    }
    let mut differing_pixels = 0;
    let mut max_channel_delta = 0;
    for (left, right) in a.pixels().chunks_exact(4).zip(b.pixels().chunks_exact(4)) {
        let delta = left
            .iter()
            .zip(right)
            .map(|(x, y)| x.abs_diff(*y))
            .max()
            .unwrap_or(0);
        if delta > 0 {
            differing_pixels += 1;
            max_channel_delta = max_channel_delta.max(delta);
        }
    }
    Ok(ImageDiff {
        pixels: a.pixels().len() / 4,
        differing_pixels,
        max_channel_delta,
    })
}

/// Builds a picture of where two images differ: red where they do, black elsewhere.
///
/// # Errors
///
/// Returns [`RenderError::InvalidDimensions`] when the sizes differ.
pub fn diff_image(a: &Framebuffer, b: &Framebuffer) -> Result<Framebuffer, RenderError> {
    compare(a, b)?;
    let mut image = Framebuffer::new(a.width(), a.height())?;
    image.clear(Rgba::opaque(0, 0, 0));
    for y in 0..a.height() {
        for x in 0..a.width() {
            if a.pixel(x, y) != b.pixel(x, y) {
                image.fill_rect(
                    i64::from(x),
                    i64::from(y),
                    i64::from(x) + 1,
                    i64::from(y) + 1,
                    Rgba::opaque(255, 0, 0),
                );
            }
        }
    }
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_images_are_exact_and_differences_are_measured() {
        let mut a = Framebuffer::new(2, 2).unwrap();
        a.clear(Rgba::opaque(10, 10, 10));
        let mut b = a.clone();
        assert!(compare(&a, &b).unwrap().is_exact());
        b.fill_rect(1, 1, 2, 2, Rgba::opaque(10, 14, 10));
        let diff = compare(&a, &b).unwrap();
        assert_eq!(
            diff,
            ImageDiff {
                pixels: 4,
                differing_pixels: 1,
                max_channel_delta: 4
            }
        );
        let picture = diff_image(&a, &b).unwrap();
        assert_eq!(picture.pixel(1, 1), Some(Rgba::opaque(255, 0, 0)));
        assert_eq!(picture.pixel(0, 0), Some(Rgba::opaque(0, 0, 0)));
    }

    #[test]
    fn different_sizes_are_an_error() {
        let a = Framebuffer::new(2, 2).unwrap();
        let b = Framebuffer::new(3, 2).unwrap();
        assert!(compare(&a, &b).is_err());
    }
}
