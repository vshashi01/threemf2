//! A renderer for tests.

use std::sync::{Mutex, OnceLock};

use threemf2_viewer::{Renderer, request_device};

/// Runs a test with the renderer that all tests of a file share, one at a time. Returns `None` without a GPU.
pub fn with_renderer<R>(test: impl FnOnce(&mut Renderer) -> R) -> Option<R> {
    static RENDERER: OnceLock<Option<Mutex<Renderer>>> = OnceLock::new();
    let renderer = RENDERER.get_or_init(|| {
        pollster::block_on(async {
            let instance =
                wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let adapter = instance.request_adapter(&Default::default()).await.ok()?;
            let (device, queue) = request_device(&adapter).await.ok()?;
            let format = wgpu::TextureFormat::Rgba8Unorm;
            Some(Mutex::new(Renderer::new(device, queue, format)))
        })
    });
    let Some(renderer) = renderer else {
        eprintln!("skipped: there is no GPU");
        return None;
    };
    // A failed test does not break the renderer
    let mut renderer = renderer.lock().unwrap_or_else(|error| error.into_inner());
    Some(test(&mut renderer))
}
