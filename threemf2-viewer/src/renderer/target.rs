//! The images that are drawn into, and memory of the GPU that is freed in time.

use std::ops::Deref;

use super::Renderer;
use crate::Error;

/// The format that a pass over the scene is drawn in. The colors are sRGB,
/// also while they are lit and averaged, as in the thumbnails.
pub(super) const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// The sum of the passes, as light instead of sRGB values. The alpha counts them.
pub(super) const SUM_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// The weighted colors of the see-through surfaces, and how much light they let through.
pub(super) const LAYER_FORMATS: [wgpu::TextureFormat; 2] = [
    wgpu::TextureFormat::Rgba16Float,
    wgpu::TextureFormat::R8Unorm,
];
pub(super) const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// A view of a texture that is freed with it.
///
/// Browsers otherwise keep the memory until they collect garbage. They don't know how much memory of the
/// GPU that would free, so it can run out first.
pub(super) struct OwnedView(pub(super) wgpu::TextureView);

impl Deref for OwnedView {
    type Target = wgpu::TextureView;

    fn deref(&self) -> &wgpu::TextureView {
        &self.0
    }
}

impl Drop for OwnedView {
    fn drop(&mut self) {
        // What was submitted before still finishes
        self.0.texture().destroy();
    }
}

/// A buffer whose memory is freed with it, see [`OwnedView`].
pub(super) struct OwnedBuffer(pub(super) wgpu::Buffer);

impl Deref for OwnedBuffer {
    type Target = wgpu::Buffer;

    fn deref(&self) -> &wgpu::Buffer {
        &self.0
    }
}

impl Drop for OwnedBuffer {
    fn drop(&mut self) {
        self.0.destroy();
    }
}

/// The images that the scene is drawn into.
pub(super) struct Target {
    pub(super) size: [u32; 2],
    pub(super) color: OwnedView,
    pub(super) add: wgpu::BindGroup,
    pub(super) sum: OwnedView,
    pub(super) depth: OwnedView,
    /// Where the selected objects are, with a depth of its own.
    pub(super) selection: Option<[OwnedView; 2]>,
    /// What the see-through surfaces are added up in.
    pub(super) layers: Option<([OwnedView; 2], wgpu::BindGroup)>,
    /// Stands in for the selection without an outline.
    pub(super) _no_selection: Option<OwnedView>,
    pub(super) resolve: wgpu::BindGroup,
}

impl Renderer {
    pub(super) fn owned_view(
        &self,
        size: [u32; 2],
        format: wgpu::TextureFormat,
        usage: wgpu::TextureUsages,
    ) -> OwnedView {
        let descriptor = texture_descriptor(size, format, usage);
        let texture = self.device.create_texture(&descriptor);
        OwnedView(texture.create_view(&Default::default()))
    }

    /// Creates a buffer to read values from.
    pub(super) fn readable_buffer(&self, size: u64) -> OwnedBuffer {
        OwnedBuffer(self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("values to read"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        }))
    }

    /// Copies an image with 4 bytes per pixel to a new buffer, for [`read_image`].
    pub(super) fn copy_image(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        texture: &wgpu::Texture,
    ) -> OwnedBuffer {
        let row = padded_row(texture.width());
        let buffer = self.readable_buffer(u64::from(row) * u64::from(texture.height()));
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            texture.size(),
        );
        buffer
    }

    pub(super) fn create_target(
        &self,
        size: [u32; 2],
        has_outline: bool,
        is_see_through: bool,
    ) -> Target {
        let view = |size, format, usage| self.owned_view(size, format, usage);
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let color_usage = usage | wgpu::TextureUsages::TEXTURE_BINDING;
        let color = view(size, COLOR_FORMAT, color_usage);
        let sum = view(size, SUM_FORMAT, color_usage);
        let add = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sum"),
            layout: &self.resolve.sum.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&color),
            }],
        });
        // Without an outline, there still has to be an image
        let selection_size = if has_outline { size } else { [1, 1] };
        let selection = view(selection_size, COLOR_FORMAT, color_usage);
        let resolve = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("resolve"),
            layout: &self.resolve.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&sum),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.resolve.settings.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&selection),
                },
            ],
        });
        let layers = is_see_through.then(|| {
            let views = LAYER_FORMATS.map(|format| view(size, format, color_usage));
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("see-through"),
                layout: &self.see_through.get_bind_group_layout(0),
                entries: &[0, 1].map(|i| wgpu::BindGroupEntry {
                    binding: i as u32,
                    resource: wgpu::BindingResource::TextureView(&views[i]),
                }),
            });
            (views, bind_group)
        });
        let (selection, no_selection) = if has_outline {
            let depth = view(selection_size, DEPTH_FORMAT, usage);
            (Some([selection, depth]), None)
        } else {
            (None, Some(selection))
        };
        Target {
            size,
            layers,
            color,
            add,
            sum,
            depth: view(size, DEPTH_FORMAT, usage),
            selection,
            _no_selection: no_selection,
            resolve,
        }
    }
}

/// The bytes of a row of an image with 4 bytes per pixel in a buffer. Its end can be unused.
fn padded_row(width: u32) -> u32 {
    (4 * width).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
}

/// Returns the bytes in a buffer, which has to be mapped.
pub(super) fn read_buffer(buffer: &wgpu::Buffer) -> Result<wgpu::BufferView, Error> {
    let bytes = buffer.get_mapped_range(..);
    bytes.map_err(|error| Error::NoGpu(error.to_string()))
}

/// Returns the pixels of an image from [`Renderer::copy_image`], whose buffer has to be mapped.
pub(super) fn read_image(buffer: &wgpu::Buffer, width: u32) -> Result<Vec<u8>, Error> {
    let bytes = read_buffer(buffer)?;
    Ok(bytes
        .chunks_exact(padded_row(width) as usize)
        .flat_map(|row| &row[..4 * width as usize])
        .copied()
        .collect())
}

pub(super) fn scene_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    color: &wgpu::TextureView,
    depth: &wgpu::TextureView,
    background: wgpu::Color,
) -> wgpu::RenderPass<'e> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("scene"),
        color_attachments: &[Some(attachment(color, background))],
        depth_stencil_attachment: Some(depth_attachment(depth, wgpu::LoadOp::Clear(1.0))),
        ..Default::default()
    })
}

pub(super) fn depth_attachment(
    view: &wgpu::TextureView,
    load: wgpu::LoadOp<f32>,
) -> wgpu::RenderPassDepthStencilAttachment<'_> {
    wgpu::RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(wgpu::Operations {
            load,
            store: wgpu::StoreOp::Store,
        }),
        stencil_ops: None,
    }
}

pub(super) fn attachment(
    view: &wgpu::TextureView,
    background: wgpu::Color,
) -> wgpu::RenderPassColorAttachment<'_> {
    wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: wgpu::Operations {
            load: wgpu::LoadOp::Clear(background),
            store: wgpu::StoreOp::Store,
        },
    }
}

pub(super) fn texture_descriptor(
    [width, height]: [u32; 2],
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::TextureDescriptor<'static> {
    wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
        texture_binding_view_dimension: None,
    }
}
