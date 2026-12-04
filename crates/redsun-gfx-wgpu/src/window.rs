//! Presenting frames to a window surface.

use redsun_render::RenderError;
use redsun_render::drawlist::DrawList;
use wgpu::util::DeviceExt as _;

use crate::{
    GpuInfo, VERTEX_SIZE, backend_error, create_pipeline, instance, record_pass, vertex_bytes,
};

/// Result of asking a window renderer to draw one frame.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Presented {
    /// The frame was drawn and queued for display.
    Shown,
    /// Nothing was drawn (window hidden, minimised or being resized); try again.
    Skipped,
}

/// Draws [`DrawList`]s to a window.
///
/// The surface format is chosen non-sRGB so colours reach the screen with the
/// same values the offscreen and software backends produce.
pub struct WindowRenderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    config: wgpu::SurfaceConfiguration,
    info: GpuInfo,
    vertices: Option<(wgpu::Buffer, u64)>,
}

impl WindowRenderer {
    /// Creates a renderer for a window (anything wgpu accepts as a surface
    /// target, such as an `Arc<winit::window::Window>`).
    ///
    /// # Errors
    ///
    /// Returns [`RenderError::Backend`] when the surface, adapter or device
    /// cannot be created.
    pub fn new(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
    ) -> Result<Self, RenderError> {
        let instance = instance();
        let surface = instance
            .create_surface(target)
            .map_err(|error| backend_error(format!("cannot create the window surface: {error}")))?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..wgpu::RequestAdapterOptions::default()
        }))
        .map_err(|error| backend_error(format!("no adapter can draw to this window: {error}")))?;
        let info = GpuInfo::from_wgpu(&adapter.get_info());
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .map_err(|error| backend_error(format!("cannot open {}: {error}", info.name)))?;

        let capabilities = surface.get_capabilities(&adapter);
        let format = capabilities
            .formats
            .iter()
            .copied()
            .find(|format| !format.is_srgb())
            .or_else(|| capabilities.formats.first().copied())
            .ok_or_else(|| backend_error("the window surface supports no colour format"))?;
        let mut config = surface
            .get_default_config(&adapter, width.max(1), height.max(1))
            .ok_or_else(|| backend_error("the window surface cannot be configured"))?;
        config.format = format;
        surface.configure(&device, &config);
        let pipeline = create_pipeline(&device, format);
        Ok(Self {
            surface,
            device,
            queue,
            pipeline,
            config,
            info,
            vertices: None,
        })
    }

    /// The adapter in use.
    #[must_use]
    pub const fn adapter(&self) -> &GpuInfo {
        &self.info
    }

    /// Surface format in use, for diagnostics.
    #[must_use]
    pub fn format(&self) -> String {
        format!("{:?}", self.config.format)
    }

    /// Current surface size in pixels.
    #[must_use]
    pub const fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// Reconfigures the surface after the window changed size. Zero sizes
    /// (minimised windows) are ignored.
    pub fn resize(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 && (width, height) != self.size() {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
        }
    }

    /// Draws a frame. The list should be as large as the surface.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError::Backend`] on unrecoverable surface errors.
    pub fn present(&mut self, list: &DrawList) -> Result<Presented, RenderError> {
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                return Ok(Presented::Skipped);
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(Presented::Skipped);
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err(backend_error("the surface reported a validation error"));
            }
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let bytes = vertex_bytes(list);
        let count = u32::try_from(bytes.len() / VERTEX_SIZE)
            .map_err(|_| backend_error("too many vertices"))?;
        let uploaded = self.upload(&bytes);

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("redsun-window-frame"),
            });
        record_pass(
            &mut encoder,
            &self.pipeline,
            &view,
            list.clear_color(),
            self.vertices
                .as_ref()
                .filter(|_| uploaded)
                .map(|(buffer, _)| (buffer, count)),
        );
        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);
        Ok(Presented::Shown)
    }

    /// Copies vertex bytes into a buffer that is kept between frames and only
    /// reallocated (at the next power of two) when it is too small. Returns whether
    /// there was anything to upload.
    fn upload(&mut self, bytes: &[u8]) -> bool {
        if bytes.is_empty() {
            return false;
        }
        let needed = bytes.len() as u64;
        if self
            .vertices
            .as_ref()
            .is_none_or(|(_, size)| *size < needed)
        {
            let capacity = needed.next_power_of_two();
            let buffer = self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("redsun-window-vertices"),
                    contents: &vec![0; usize::try_from(capacity).unwrap_or(bytes.len())],
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                });
            self.vertices = Some((buffer, capacity));
        }
        if let Some((buffer, _)) = &self.vertices {
            self.queue.write_buffer(buffer, 0, bytes);
        }
        true
    }
}
