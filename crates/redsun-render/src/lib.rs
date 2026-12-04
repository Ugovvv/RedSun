//! Deterministic software renderer and image output for `RedSun`.
//!
//! This crate is the first rendering backend. It uses integer math only, so the
//! same scene produces byte-identical images on every platform. It needs no
//! GPU, window or driver, which makes it usable for headless AI feedback and
//! for image regression tests in CI.

pub mod d3;
pub mod diff;
pub mod drawlist;
pub mod framebuffer;
pub mod png;
pub mod renderer;
pub mod scene2d;

use std::fmt;

/// Rendering or image encoding failure.
#[derive(Debug, Eq, PartialEq)]
pub enum RenderError {
    /// Width or height is zero or above [`framebuffer::MAX_DIMENSION`].
    InvalidDimensions {
        /// Requested width in pixels.
        width: u32,
        /// Requested height in pixels.
        height: u32,
    },
    /// The encoded image does not fit the PNG chunk size limit.
    ImageTooLarge,
    /// A graphics backend failed; the text says why.
    Backend(String),
}

impl fmt::Display for RenderError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDimensions { width, height } => write!(
                formatter,
                "invalid image size {width}x{height}; each side must be 1..={}",
                framebuffer::MAX_DIMENSION
            ),
            Self::ImageTooLarge => write!(formatter, "image is too large to encode as PNG"),
            Self::Backend(message) => write!(formatter, "graphics backend: {message}"),
        }
    }
}

impl std::error::Error for RenderError {}
