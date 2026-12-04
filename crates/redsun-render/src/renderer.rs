//! The `RedSun` rendering interface (RHI) and the software backend.

use crate::RenderError;
use crate::drawlist::DrawList;
use crate::framebuffer::Framebuffer;

/// A rendering backend that turns a [`DrawList`] into pixels.
///
/// Backends differ in how they draw (CPU, Vulkan, DX12, ...), not in what they
/// draw. Game and editor code talks to this trait and never to a graphics API.
pub trait Renderer {
    /// Human-readable backend description, for logs and bug reports.
    fn description(&self) -> String;

    /// Renders one frame and returns its pixels.
    ///
    /// # Errors
    ///
    /// Returns a [`RenderError`] when the backend cannot produce the frame.
    fn render(&mut self, list: &DrawList) -> Result<Framebuffer, RenderError>;
}

/// Deterministic CPU backend. It is the reference other backends are compared with.
#[derive(Clone, Copy, Debug, Default)]
pub struct SoftwareRenderer;

impl Renderer for SoftwareRenderer {
    fn description(&self) -> String {
        "software (CPU, deterministic reference)".to_owned()
    }

    fn render(&mut self, list: &DrawList) -> Result<Framebuffer, RenderError> {
        let mut image = Framebuffer::new(list.width(), list.height())?;
        image.clear(list.clear_color());
        for rect in list.rects() {
            image.fill_rect(
                i64::from(rect.x0),
                i64::from(rect.y0),
                i64::from(rect.x1),
                i64::from(rect.y1),
                rect.color,
            );
        }
        Ok(image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::framebuffer::Rgba;

    #[test]
    fn later_rectangles_cover_earlier_ones() {
        let mut list = DrawList::new(4, 4, Rgba::opaque(0, 0, 0)).unwrap();
        let (red, blue) = (Rgba::opaque(255, 0, 0), Rgba::opaque(0, 0, 255));
        list.push_rect(0, 0, 3, 3, red);
        list.push_rect(1, 1, 4, 4, blue);
        let image = SoftwareRenderer.render(&list).unwrap();
        assert_eq!(image.pixel(0, 0), Some(red));
        assert_eq!(image.pixel(1, 1), Some(blue));
        assert_eq!(image.pixel(3, 3), Some(blue));
        assert_eq!(image.pixel(3, 0), Some(Rgba::opaque(0, 0, 0)));
    }
}
