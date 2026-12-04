//! GPU backend for `RedSun` built on wgpu (Vulkan, DX12 and OpenGL ES paths).
//!
//! The backend draws a [`DrawList`] into an offscreen texture and reads it back,
//! so it works with no window. It implements the same [`Renderer`] trait as the
//! software backend, which is what lets tests compare the two.

use redsun_render::RenderError;
use redsun_render::drawlist::DrawList;
use redsun_render::framebuffer::{Framebuffer, Rgba};
use redsun_render::renderer::Renderer;
use wgpu::util::DeviceExt;

const SHADER: &str = "
struct Output {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vertex_main(@location(0) position: vec2<f32>, @location(1) color: vec4<f32>) -> Output {
    var output: Output;
    output.position = vec4<f32>(position, 0.0, 1.0);
    output.color = color;
    return output;
}

@fragment
fn fragment_main(input: Output) -> @location(0) vec4<f32> {
    return input.color;
}
";

/// Bytes per vertex: two `f32` coordinates and four colour bytes.
pub(crate) const VERTEX_SIZE: usize = 12;
const OUTPUT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

pub mod window;

/// Description of one graphics adapter found on this computer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GpuInfo {
    /// Adapter name reported by the driver.
    pub name: String,
    /// Graphics API in use, such as `Vulkan`, `Dx12` or `Gl`.
    pub backend: String,
    /// `DiscreteGpu`, `IntegratedGpu`, `VirtualGpu`, `Cpu` or `Other`.
    pub device_type: String,
    /// Driver name.
    pub driver: String,
    /// Driver version text.
    pub driver_info: String,
    /// PCI vendor identifier.
    pub vendor: u32,
    /// PCI device identifier.
    pub device: u32,
}

impl GpuInfo {
    fn from_wgpu(info: &wgpu::AdapterInfo) -> Self {
        Self {
            name: info.name.clone(),
            backend: format!("{:?}", info.backend),
            device_type: format!("{:?}", info.device_type),
            driver: info.driver.clone(),
            driver_info: info.driver_info.clone(),
            vendor: info.vendor,
            device: info.device,
        }
    }
}

impl std::fmt::Display for GpuInfo {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "{} [{} / {}] driver: {} {} (vendor {:#06x}, device {:#06x})",
            self.name,
            self.backend,
            self.device_type,
            self.driver,
            self.driver_info,
            self.vendor,
            self.device
        )
    }
}

pub(crate) fn instance() -> wgpu::Instance {
    wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env())
}

/// Lists every adapter wgpu can see, across all compiled-in graphics APIs.
#[must_use]
pub fn list_adapters() -> Vec<GpuInfo> {
    pollster::block_on(instance().enumerate_adapters(wgpu::Backends::all()))
        .iter()
        .map(|adapter| GpuInfo::from_wgpu(&adapter.get_info()))
        .collect()
}

/// Builds the rectangle pipeline for a colour target of the given format.
fn create_pipeline(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("redsun-rects"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("redsun-rects-layout"),
        bind_group_layouts: &[],
        immediate_size: 0,
    });
    let attributes = [
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x2,
            offset: 0,
            shader_location: 0,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Unorm8x4,
            offset: 8,
            shader_location: 1,
        },
    ];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("redsun-rects-pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vertex_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: VERTEX_SIZE as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &attributes,
            })],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            cull_mode: None,
            ..wgpu::PrimitiveState::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fragment_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// Clears `view` and draws the vertices (a buffer and its vertex count) if any.
fn record_pass(
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::RenderPipeline,
    view: &wgpu::TextureView,
    clear: Rgba,
    vertices: Option<(&wgpu::Buffer, u32)>,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("redsun-pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color {
                    r: f64::from(clear.r) / 255.0,
                    g: f64::from(clear.g) / 255.0,
                    b: f64::from(clear.b) / 255.0,
                    a: 1.0,
                }),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    if let Some((buffer, count)) = vertices {
        pass.set_pipeline(pipeline);
        pass.set_vertex_buffer(0, buffer.slice(..));
        pass.draw(0..count, 0..1);
    }
}

pub(crate) fn backend_error(message: impl std::fmt::Display) -> RenderError {
    RenderError::Backend(message.to_string())
}

/// Offscreen GPU renderer.
pub struct WgpuRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    info: GpuInfo,
}

impl WgpuRenderer {
    /// Opens the best available adapter.
    ///
    /// Set `WGPU_BACKEND` (for example `vulkan`, `dx12` or `gl`) to force an API.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError::Backend`] when no adapter or device is available.
    pub fn new() -> Result<Self, RenderError> {
        Self::open(false)
    }

    /// Opens a fallback (software) adapter if the system offers one.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError::Backend`] when no fallback adapter is available.
    pub fn new_fallback() -> Result<Self, RenderError> {
        Self::open(true)
    }

    fn open(force_fallback_adapter: bool) -> Result<Self, RenderError> {
        let instance = instance();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            force_fallback_adapter,
            ..wgpu::RequestAdapterOptions::default()
        }))
        .map_err(|error| backend_error(format!("no usable graphics adapter: {error}")))?;
        let info = GpuInfo::from_wgpu(&adapter.get_info());
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .map_err(|error| backend_error(format!("cannot open {}: {error}", info.name)))?;

        let pipeline = create_pipeline(&device, OUTPUT_FORMAT);
        Ok(Self {
            device,
            queue,
            pipeline,
            info,
        })
    }

    /// The adapter this renderer is using.
    #[must_use]
    pub const fn adapter(&self) -> &GpuInfo {
        &self.info
    }
}

/// Converts pixel-space rectangles to triangles in normalised device coordinates.
///
/// Image sides are at most 8192 pixels, so every `u32 -> f32` conversion here is exact.
#[allow(clippy::cast_precision_loss)]
pub(crate) fn vertex_bytes(list: &DrawList) -> Vec<u8> {
    let (width, height) = (list.width() as f32, list.height() as f32);
    let mut bytes = Vec::with_capacity(list.rects().len() * 6 * VERTEX_SIZE);
    for rect in list.rects() {
        let left = rect.x0 as f32 / width * 2.0 - 1.0;
        let right = rect.x1 as f32 / width * 2.0 - 1.0;
        let top = 1.0 - rect.y0 as f32 / height * 2.0;
        let bottom = 1.0 - rect.y1 as f32 / height * 2.0;
        let color = [rect.color.r, rect.color.g, rect.color.b, 255];
        for (x, y) in [
            (left, top),
            (right, top),
            (left, bottom),
            (right, top),
            (right, bottom),
            (left, bottom),
        ] {
            bytes.extend_from_slice(&x.to_le_bytes());
            bytes.extend_from_slice(&y.to_le_bytes());
            bytes.extend_from_slice(&color);
        }
    }
    bytes
}

impl WgpuRenderer {
    /// Waits for the GPU, maps the readback buffer and copies its rows into `image`.
    fn read_pixels(
        &self,
        readback: &wgpu::Buffer,
        padded_row: u32,
        row_bytes: u32,
        image: &mut Framebuffer,
    ) -> Result<(), RenderError> {
        let (sender, receiver) = std::sync::mpsc::channel();
        readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|error| backend_error(format!("waiting for the GPU failed: {error}")))?;
        receiver
            .recv()
            .map_err(|_| backend_error("the GPU readback callback never ran"))?
            .map_err(|error| backend_error(format!("reading the image back failed: {error}")))?;
        {
            let mapped = readback
                .slice(..)
                .get_mapped_range()
                .map_err(|error| backend_error(format!("mapping the image failed: {error}")))?;
            image.copy_rows_from(&mapped, padded_row as usize, row_bytes as usize);
        }
        readback.unmap();
        Ok(())
    }
}

impl Renderer for WgpuRenderer {
    fn description(&self) -> String {
        format!("wgpu: {}", self.info)
    }

    fn render(&mut self, list: &DrawList) -> Result<Framebuffer, RenderError> {
        let (width, height) = (list.width(), list.height());
        let mut image = Framebuffer::new(width, height)?;
        let extent = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("redsun-target"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: OUTPUT_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        let row_bytes = width * 4;
        let padded_row = row_bytes.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("redsun-readback"),
            size: u64::from(padded_row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let vertices = vertex_bytes(list);
        let vertex_count = u32::try_from(vertices.len() / VERTEX_SIZE)
            .map_err(|_| backend_error("too many vertices"))?;
        let vertex_buffer = (!vertices.is_empty()).then(|| {
            self.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("redsun-vertices"),
                    contents: &vertices,
                    usage: wgpu::BufferUsages::VERTEX,
                })
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("redsun-frame"),
            });
        record_pass(
            &mut encoder,
            &self.pipeline,
            &view,
            list.clear_color(),
            vertex_buffer.as_ref().map(|buffer| (buffer, vertex_count)),
        );
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: Some(height),
                },
            },
            extent,
        );
        self.queue.submit([encoder.finish()]);

        self.read_pixels(&readback, padded_row, row_bytes, &mut image)?;
        Ok(image)
    }
}
