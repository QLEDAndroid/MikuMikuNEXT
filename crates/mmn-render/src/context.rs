use thiserror::Error;

#[derive(Debug, Error)]
pub enum RenderError {
    #[error("no suitable wgpu GPU/software adapter found")]
    NoAdapter,
    #[error("failed to request wgpu device: {0}")]
    DeviceRequest(#[from] wgpu::RequestDeviceError),
    #[error("failed to map GPU readback buffer: {0}")]
    BufferMap(#[from] wgpu::BufferAsyncError),
    #[error("wgpu validation error: {0}")]
    Validation(String),
    #[error("image encoding error: {0}")]
    Image(#[from] image::ImageError),
    #[error("render dimensions must be non-zero, got {0}x{1}")]
    InvalidDimensions(u32, u32),
}

/// Shared `wgpu` device/queue context (DX12 primary, Vulkan fallback, software adapter fallback).
pub struct RenderContext {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl RenderContext {
    /// Creates a headless `wgpu` context without a window surface.
    pub fn new_headless() -> Result<Self, RenderError> {
        let flags = if cfg!(debug_assertions) {
            wgpu::InstanceFlags::VALIDATION
        } else {
            wgpu::InstanceFlags::default()
        };
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12 | wgpu::Backends::VULKAN,
            flags,
            ..Default::default()
        });

        let adapter = pollster::block_on(async {
            let hw = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    compatible_surface: None,
                    force_fallback_adapter: false,
                })
                .await;
            if let Some(a) = hw {
                Some(a)
            } else {
                instance
                    .request_adapter(&wgpu::RequestAdapterOptions {
                        power_preference: wgpu::PowerPreference::LowPower,
                        compatible_surface: None,
                        force_fallback_adapter: true,
                    })
                    .await
            }
        })
        .ok_or(RenderError::NoAdapter)?;

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("mmn-render-device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::default(),
            },
            None,
        ))?;

        Ok(Self {
            instance,
            adapter,
            device,
            queue,
        })
    }
}
