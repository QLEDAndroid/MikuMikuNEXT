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

    /// Creates a `wgpu` context paired with a window surface (`DX12 | VULKAN`).
    pub fn new_for_surface<'a>(
        target: impl Into<wgpu::SurfaceTarget<'a>>,
        width: u32,
        height: u32,
    ) -> Result<(Self, wgpu::Surface<'a>, wgpu::SurfaceConfiguration), RenderError> {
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
        let surface = instance
            .create_surface(target)
            .map_err(|_| RenderError::NoAdapter)?;

        let adapter = pollster::block_on(async {
            let hw = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    compatible_surface: Some(&surface),
                    force_fallback_adapter: false,
                })
                .await;
            if let Some(a) = hw {
                Some(a)
            } else {
                instance
                    .request_adapter(&wgpu::RequestAdapterOptions {
                        power_preference: wgpu::PowerPreference::LowPower,
                        compatible_surface: Some(&surface),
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

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .ok_or(RenderError::NoAdapter)?;
        let alpha_mode = caps
            .alpha_modes
            .first()
            .copied()
            .ok_or(RenderError::NoAdapter)?;
        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) {
            wgpu::PresentMode::Mailbox
        } else {
            wgpu::PresentMode::Fifo
        };
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: width.max(1),
            height: height.max(1),
            present_mode,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        Ok((
            Self {
                instance,
                adapter,
                device,
                queue,
            },
            surface,
            config,
        ))
    }

    /// Returns a human-readable summary of the active GPU/software adapter.
    pub fn adapter_summary(&self) -> String {
        let info = self.adapter.get_info();
        format!("{} ({:?}, {:?})", info.name, info.backend, info.device_type)
    }

    /// Returns `4` when 4x MSAA + resolve is supported for `color_format` and depth, else `1`.
    pub fn max_msaa_samples(&self, color_format: wgpu::TextureFormat) -> u32 {
        let color_flags = self.adapter.get_texture_format_features(color_format).flags;
        let depth_flags = self
            .adapter
            .get_texture_format_features(wgpu::TextureFormat::Depth32Float)
            .flags;
        let color_ok = color_flags.contains(
            wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4
                | wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE,
        );
        let depth_ok = depth_flags.contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4);
        if color_ok && depth_ok {
            4
        } else {
            1
        }
    }
}
