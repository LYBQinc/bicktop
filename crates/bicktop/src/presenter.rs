use std::ptr;

use windows::Win32::Foundation::{CloseHandle, HANDLE, HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_WRITE, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_MAP_WRITE_DISCARD, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DYNAMIC,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM,
    DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET,
    DXGI_MWA_NO_ALT_ENTER, DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
    DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIAdapter, IDXGIDevice,
    IDXGIFactory2, IDXGIOutput, IDXGISwapChain1, IDXGISwapChain2,
};
use windows::core::{Error, HRESULT, Interface, Result};

use crate::render::{BackdropMotion, Frame};
use bicktop_core::StartAnimation;

mod liquid_lens;
mod windows_composition;
pub use windows_composition::ShadowSpec;
pub(crate) use windows_composition::WindowMotionStart;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Strategy {
    WindowsComposition,
    DirectComposition,
    WindowSwapChain,
}

impl Strategy {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::WindowsComposition => "Windows Composition host backdrop",
            Self::DirectComposition => "DirectComposition",
            Self::WindowSwapChain => "DXGI HWND swap chain",
        }
    }
}

enum Surface {
    WindowsComposition {
        surface: Box<windows_composition::WindowsCompositionSurface>,
    },
    DirectComposition {
        // The target and visual must remain alive for as long as the swap
        // chain supplies pixels to the window.
        _device: IDCompositionDevice,
        _target: IDCompositionTarget,
        visual: IDCompositionVisual,
        swap_chain: IDXGISwapChain1,
    },
    Window {
        swap_chain: IDXGISwapChain1,
    },
}

struct FrameLatencyWaitable(HANDLE);

impl Drop for FrameLatencyWaitable {
    fn drop(&mut self) {
        // SAFETY: The handle is exclusively owned by this wrapper and was
        // returned by GetFrameLatencyWaitableObject, which transfers ownership
        // of a waitable kernel handle to the caller.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

struct PacedSwapChain {
    swap_chain: IDXGISwapChain1,
    flags: DXGI_SWAP_CHAIN_FLAG,
    frame_latency_waitable: Option<FrameLatencyWaitable>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PresentError {
    DeviceLost,
    Other(String),
}

/// Uploads Direct2D/WIC-rendered BGRA frames through DXGI.
///
/// On the raised Windows desktop, a composition swap chain is tried first so
/// pixels do not depend on the redirection surface of `Progman`. If that path
/// is rejected for the child window, the presenter falls back to a normal HWND
/// swap chain, still avoiding GDI window painting on the parentless surface.
pub struct Presenter {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    staging: ID3D11Texture2D,
    surface: Surface,
    width: u32,
    height: u32,
    content_offset: (i32, i32),
    has_system_backdrop: bool,
    strategy: Strategy,
    swap_chain_flags: DXGI_SWAP_CHAIN_FLAG,
    frame_latency_waitable: Option<FrameLatencyWaitable>,
}

impl Presenter {
    /// Creates the premultiplied DirectComposition surface required by the
    /// transparent start window. Unlike `create`, this path never substitutes
    /// an opaque HWND swap chain.
    #[allow(clippy::too_many_arguments)]
    pub fn create_transparent(
        hwnd: HWND,
        width: u32,
        height: u32,
        material: Option<(f32, f32, f32)>,
        content_offset: (i32, i32),
        shadow: Option<ShadowSpec>,
    ) -> std::result::Result<Self, String> {
        let width = width.max(1);
        let height = height.max(1);
        let (device, context) =
            create_device().map_err(|error| format!("D3D11 初始化失败：{error}"))?;
        let staging = create_staging_texture(&device, width, height)
            .map_err(|error| format!("创建上传纹理失败：{error}"))?;
        match create_paced_composition_swap_chain(&device, width, height).and_then(|paced| {
            let PacedSwapChain {
                swap_chain,
                flags,
                frame_latency_waitable,
            } = paced;
            let surface = windows_composition::WindowsCompositionSurface::new(
                hwnd,
                &device,
                &context,
                swap_chain,
                width,
                height,
                material,
                content_offset,
                shadow,
            )?;
            Ok((surface, flags, frame_latency_waitable))
        }) {
            Ok((surface, swap_chain_flags, frame_latency_waitable)) => {
                let presenter = Self {
                    device,
                    context,
                    staging,
                    surface: Surface::WindowsComposition {
                        surface: Box::new(surface),
                    },
                    width,
                    height,
                    content_offset,
                    has_system_backdrop: material.is_some(),
                    strategy: Strategy::WindowsComposition,
                    swap_chain_flags,
                    frame_latency_waitable,
                };
                return Ok(presenter);
            }
            Err(error) => {
                eprintln!("Windows Composition surface unavailable: {error}");
                crate::logging::event("backdrop.composition.fallback", &[]);
            }
        }
        let (dcomp_device, target, visual, paced) =
            create_composition_surface(&device, hwnd, width, height, content_offset)
                .map_err(|error| format!("创建透明 DirectComposition 表面失败：{error}"))?;
        let PacedSwapChain {
            swap_chain,
            flags: swap_chain_flags,
            frame_latency_waitable,
        } = paced;
        let presenter = Self {
            device,
            context,
            staging,
            surface: Surface::DirectComposition {
                _device: dcomp_device,
                _target: target,
                visual,
                swap_chain,
            },
            width,
            height,
            content_offset,
            has_system_backdrop: false,
            strategy: Strategy::DirectComposition,
            swap_chain_flags,
            frame_latency_waitable,
        };
        if !presenter.present_frame_placeholder() {
            return Err("DirectComposition 首帧提交失败".to_owned());
        }
        Ok(presenter)
    }

    pub fn create(hwnd: HWND, width: u32, height: u32) -> std::result::Result<Self, String> {
        let width = width.max(1);
        let height = height.max(1);
        let (device, context) =
            create_device().map_err(|error| format!("D3D11 初始化失败：{error}"))?;
        let staging = create_staging_texture(&device, width, height)
            .map_err(|error| format!("创建上传纹理失败：{error}"))?;

        let composition_error =
            match create_composition_surface(&device, hwnd, width, height, (0, 0)) {
                Ok((dcomp_device, target, visual, paced)) => {
                    let PacedSwapChain {
                        swap_chain,
                        flags: swap_chain_flags,
                        frame_latency_waitable,
                    } = paced;
                    let presenter = Self {
                        device,
                        context,
                        staging,
                        surface: Surface::DirectComposition {
                            _device: dcomp_device,
                            _target: target,
                            visual,
                            swap_chain,
                        },
                        width,
                        height,
                        content_offset: (0, 0),
                        has_system_backdrop: false,
                        strategy: Strategy::DirectComposition,
                        swap_chain_flags,
                        frame_latency_waitable,
                    };
                    // Prime the swap chain. If the first present fails, fall back
                    // to a fresh device and the simpler HWND-bound swap chain.
                    if presenter.present_frame_placeholder() {
                        return Ok(presenter);
                    }
                    "DirectComposition 首帧提交失败".to_owned()
                }
                Err(error) => error.to_string(),
            };

        let (device, context) =
            create_device().map_err(|error| format!("D3D11 初始化失败：{error}"))?;
        let staging = create_staging_texture(&device, width, height)
            .map_err(|error| format!("创建上传纹理失败：{error}"))?;
        let PacedSwapChain {
            swap_chain,
            flags: swap_chain_flags,
            frame_latency_waitable,
        } = create_window_surface(&device, hwnd, width, height).map_err(|error| {
            format!(
                "DirectComposition：{}；DXGI HWND 回退：{error}",
                composition_error
            )
        })?;

        Ok(Self {
            device,
            context,
            staging,
            surface: Surface::Window { swap_chain },
            width,
            height,
            content_offset: (0, 0),
            has_system_backdrop: false,
            strategy: Strategy::WindowSwapChain,
            swap_chain_flags,
            frame_latency_waitable,
        })
    }

    #[must_use]
    pub fn strategy(&self) -> Strategy {
        self.strategy
    }

    #[must_use]
    pub fn matches_dimensions(&self, width: u32, height: u32) -> bool {
        self.width == width && self.height == height
    }

    pub fn resize(&mut self, width: u32, height: u32) -> std::result::Result<(), String> {
        let width = width.max(1);
        let height = height.max(1);
        if self.matches_dimensions(width, height) {
            return Ok(());
        }
        if let Surface::WindowsComposition { surface } = &self.surface {
            surface.cancel_active_motion();
        }
        let swap_chain = match &self.surface {
            Surface::WindowsComposition { surface } => &surface.swap_chain,
            Surface::DirectComposition { swap_chain, .. } | Surface::Window { swap_chain } => {
                swap_chain
            }
        };
        // SAFETY: No back buffer reference is held outside `present`.
        unsafe {
            swap_chain.ResizeBuffers(
                0,
                width,
                height,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                self.swap_chain_flags,
            )
        }
        .map_err(|error| format!("调整交换链尺寸失败：{error}"))?;
        self.staging = create_staging_texture(&self.device, width, height)
            .map_err(|error| format!("重建上传纹理失败：{error}"))?;
        self.width = width;
        self.height = height;
        if let Surface::WindowsComposition { surface } = &mut self.surface {
            surface.resize(width, height);
        }
        Ok(())
    }

    #[must_use]
    pub const fn supports_live_backdrop(&self) -> bool {
        matches!(self.strategy, Strategy::WindowsComposition)
    }

    #[must_use]
    pub const fn supports_window_motion(&self) -> bool {
        matches!(self.strategy, Strategy::WindowsComposition)
    }

    #[must_use]
    pub fn uses_composition_shadow(&self) -> bool {
        matches!(
            &self.surface,
            Surface::WindowsComposition { surface } if surface.uses_composition_shadow()
        )
    }

    #[must_use]
    pub const fn has_system_backdrop(&self) -> bool {
        self.has_system_backdrop
    }

    #[must_use]
    pub fn frame_latency_waitable(&self) -> Option<HANDLE> {
        self.frame_latency_waitable
            .as_ref()
            .map(|waitable| waitable.0)
    }

    pub fn set_content_offset(&mut self, x: i32, y: i32) {
        if self.content_offset == (x, y) {
            return;
        }
        self.content_offset = (x, y);
        match &self.surface {
            Surface::WindowsComposition { surface } => surface.set_content_offset(x, y),
            Surface::DirectComposition { visual, .. } => {
                // SAFETY: `visual` belongs to the live DirectComposition target.
                let _ = unsafe {
                    visual
                        .SetOffsetX2(x as f32)
                        .and_then(|()| visual.SetOffsetY2(y as f32))
                };
            }
            Surface::Window { .. } => {}
        }
    }

    pub fn set_shadow(&self, shadow: Option<ShadowSpec>) {
        if let Surface::WindowsComposition { surface } = &self.surface {
            surface.set_shadow(shadow);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn animate_window_motion(
        &self,
        from: BackdropMotion,
        to: BackdropMotion,
        duration_ms: u32,
        animation_scale: f32,
        style: StartAnimation,
        opening: bool,
        generation: u64,
        completion_message: u32,
    ) -> WindowMotionStart {
        if let Surface::WindowsComposition { surface } = &self.surface {
            surface.animate_motion(
                (from.offset_y, from.scale, from.opacity),
                (to.offset_y, to.scale, to.opacity),
                duration_ms,
                animation_scale,
                style,
                opening,
                generation,
                completion_message,
            )
        } else {
            WindowMotionStart::Unsupported
        }
    }

    pub fn finish_window_motion(&self, generation: u64) {
        if let Surface::WindowsComposition { surface } = &self.surface {
            surface.finish_motion(generation);
        }
    }

    pub fn cancel_window_motion(&self, generation: u64) {
        if let Surface::WindowsComposition { surface } = &self.surface {
            surface.cancel_motion(generation);
        }
    }

    pub fn set_backdrop_material(
        &self,
        blur_sigma: f32,
        refraction_strength: f32,
        corner_radius_px: f32,
    ) {
        if let Surface::WindowsComposition { surface } = &self.surface {
            surface.set_material(blur_sigma, refraction_strength, corner_radius_px);
        }
    }

    pub fn present(&self, frame: &Frame) -> std::result::Result<(), PresentError> {
        self.present_internal(frame, 0)
    }

    /// Presents on the next display refresh. Normal application frames use
    /// this path while the message loop waits on DXGI's frame-latency object:
    /// the waitable paces CPU work to the compositor, and the sync interval
    /// keeps the visible flip aligned with vblank.
    pub fn present_synced(&self, frame: &Frame) -> std::result::Result<(), PresentError> {
        self.present_internal(frame, 1)
    }

    fn present_internal(
        &self,
        frame: &Frame,
        sync_interval: u32,
    ) -> std::result::Result<(), PresentError> {
        if frame.width() != self.width || frame.height() != self.height {
            return Err(PresentError::Other(
                "绘制帧尺寸与呈现器尺寸不匹配".to_owned(),
            ));
        }

        if let Surface::WindowsComposition { surface } = &self.surface {
            let action = if surface.motion_animation_active() {
                SurfaceMotionAction::Skip
            } else if frame.motion_baked_into_pixels() {
                SurfaceMotionAction::Identity
            } else {
                SurfaceMotionAction::Apply(frame.backdrop_motion())
            };
            match action {
                SurfaceMotionAction::Skip => {}
                SurfaceMotionAction::Identity => surface.set_motion(0.0, 1.0, 1.0),
                SurfaceMotionAction::Apply(motion) => {
                    surface.set_motion(motion.offset_y, motion.scale, motion.opacity)
                }
            }
        }

        // SAFETY: `self.staging` is a dynamic texture and remains alive through
        // the unmap call. Frame pixels contain width * height * 4 bytes.
        let mut mapped = windows::Win32::Graphics::Direct3D11::D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: The dynamic staging texture is live and mapped exactly once here.
        unsafe {
            self.context.Map(
                &self.staging,
                0,
                D3D11_MAP_WRITE_DISCARD,
                0,
                Some(&mut mapped),
            )
        }
        .map_err(|error| self.classify_error(error))?;

        let row_bytes = self.width as usize * 4;
        let src = frame.pixels();
        let src_stride = row_bytes;
        let dst = mapped.pData.cast::<u8>();
        let dst_stride = mapped.RowPitch as usize;
        for row in 0..self.height as usize {
            // SAFETY: Source and destination both have `height` rows. Each row
            // contains `width * 4` bytes and the mapped pitch is at least that.
            unsafe {
                ptr::copy_nonoverlapping(
                    src.as_ptr().add(row * src_stride),
                    dst.add(row * dst_stride),
                    row_bytes,
                );
            }
        }
        // SAFETY: The staging texture is mapped exactly once above.
        unsafe {
            self.context.Unmap(&self.staging, 0);
        }

        let swap_chain = match &self.surface {
            Surface::WindowsComposition { surface } => &surface.swap_chain,
            Surface::DirectComposition { swap_chain, .. } | Surface::Window { swap_chain } => {
                swap_chain
            }
        };
        // SAFETY: Both resources belong to the same D3D11 device and have the
        // same BGRA dimensions and format.
        let back_buffer: ID3D11Texture2D =
            // SAFETY: Swap-chain buffer zero is a live resource owned by this presenter.
            unsafe { swap_chain.GetBuffer(0) }.map_err(|error| self.classify_error(error))?;
        // SAFETY: Both resources belong to the same device and are live.
        unsafe {
            self.context.CopyResource(&back_buffer, &self.staging);
        }
        // SAFETY: Presentation is requested on the UI thread that owns `hwnd`.
        // Sync interval 1 requests the next vertical blank; initialization,
        // placeholder, and benchmark traffic use interval 0 via `present`.
        unsafe { swap_chain.Present(sync_interval, DXGI_PRESENT(0)) }
            .ok()
            .map_err(|error| self.classify_error(error))
    }

    fn present_frame_placeholder(&self) -> bool {
        let swap_chain = match &self.surface {
            Surface::WindowsComposition { surface } => &surface.swap_chain,
            Surface::DirectComposition { swap_chain, .. } | Surface::Window { swap_chain } => {
                swap_chain
            }
        };
        // SAFETY: The composition swap chain exists and has an initial black
        // buffer; presenting it verifies that the target accepts frames.
        unsafe { swap_chain.Present(0, DXGI_PRESENT(0)) }.is_ok()
    }

    fn classify_error(&self, error: Error) -> PresentError {
        if is_device_lost_code(error.code()) {
            return PresentError::DeviceLost;
        }
        // SAFETY: `device` is a live D3D11 device owned by this presenter.
        if let Err(reason) = unsafe { self.device.GetDeviceRemovedReason() }
            && is_device_lost_code(reason.code())
        {
            return PresentError::DeviceLost;
        }
        PresentError::Other(error.to_string())
    }
}

enum SurfaceMotionAction {
    Skip,
    Identity,
    Apply(BackdropMotion),
}

fn is_device_lost_code(code: HRESULT) -> bool {
    code == DXGI_ERROR_DEVICE_REMOVED
        || code == DXGI_ERROR_DEVICE_HUNG
        || code == DXGI_ERROR_DEVICE_RESET
}

fn create_device() -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let hardware = create_device_for_driver(D3D_DRIVER_TYPE_HARDWARE);
    if hardware.is_ok() {
        return hardware;
    }
    create_device_for_driver(D3D_DRIVER_TYPE_WARP)
}

fn create_device_for_driver(
    driver: windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE,
) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let mut device = None;
    let mut context = None;
    let mut feature_level = D3D_FEATURE_LEVEL::default();
    let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
    // SAFETY: Optional slices and out pointers are valid for the duration of
    // the call. D3D11 copies the requested feature-level array.
    let result = unsafe {
        D3D11CreateDevice(
            None::<&IDXGIAdapter>,
            driver,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            Some(&mut feature_level),
            Some(&mut context),
        )
    };
    let result = if result.is_err() {
        let fallback_levels = [D3D_FEATURE_LEVEL_11_0];
        // SAFETY: Same contract as above, retrying for Windows configurations
        // that reject feature level 11.1 during device creation.
        unsafe {
            D3D11CreateDevice(
                None::<&IDXGIAdapter>,
                driver,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&fallback_levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                Some(&mut feature_level),
                Some(&mut context),
            )
        }
    } else {
        result
    };
    result?;
    Ok((
        device.ok_or_else(|| Error::from(windows::Win32::Foundation::E_FAIL))?,
        context.ok_or_else(|| Error::from(windows::Win32::Foundation::E_FAIL))?,
    ))
}

fn create_staging_texture(
    device: &ID3D11Device,
    width: u32,
    height: u32,
) -> Result<ID3D11Texture2D> {
    let description = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DYNAMIC,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
        MiscFlags: 0,
    };
    let mut texture = None;
    // SAFETY: `description` is fully initialized; the out pointer is valid.
    unsafe { device.CreateTexture2D(&description, None, Some(&mut texture)) }?;
    texture.ok_or_else(|| Error::from(windows::Win32::Foundation::E_FAIL))
}

fn swap_chain_description(
    width: u32,
    height: u32,
    alpha_mode: windows::Win32::Graphics::Dxgi::Common::DXGI_ALPHA_MODE,
    flags: DXGI_SWAP_CHAIN_FLAG,
) -> DXGI_SWAP_CHAIN_DESC1 {
    DXGI_SWAP_CHAIN_DESC1 {
        Width: width,
        Height: height,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        Stereo: false.into(),
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: 2,
        Scaling: DXGI_SCALING_STRETCH,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
        AlphaMode: alpha_mode,
        Flags: flags.0 as u32,
    }
}

fn enable_frame_latency_waitable(swap_chain: IDXGISwapChain1) -> Result<PacedSwapChain> {
    let swap_chain2: IDXGISwapChain2 = swap_chain.cast()?;
    // SAFETY: The swap chain was created with the waitable-object flag and is
    // live. A maximum latency of one keeps at most one frame queued for the
    // compositor while still allowing the wait handle to pace the UI thread.
    unsafe { swap_chain2.SetMaximumFrameLatency(1) }?;
    // SAFETY: The swap chain was created with the waitable-object flag. DXGI
    // transfers ownership of the returned kernel handle to the caller.
    let waitable = unsafe { swap_chain2.GetFrameLatencyWaitableObject() };
    if waitable.0.is_null() {
        return Err(Error::from(windows::Win32::Foundation::E_FAIL));
    }
    Ok(PacedSwapChain {
        swap_chain,
        flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
        frame_latency_waitable: Some(FrameLatencyWaitable(waitable)),
    })
}

fn create_paced_swap_chain(
    create: impl FnOnce() -> Result<IDXGISwapChain1>,
    fallback: impl FnOnce() -> Result<IDXGISwapChain1>,
    label: &str,
) -> Result<PacedSwapChain> {
    match create().and_then(enable_frame_latency_waitable) {
        Ok(paced) => Ok(paced),
        Err(error) => {
            eprintln!("{label} frame-latency pacing unavailable: {error}");
            fallback().map(|swap_chain| PacedSwapChain {
                swap_chain,
                flags: DXGI_SWAP_CHAIN_FLAG(0),
                frame_latency_waitable: None,
            })
        }
    }
}

fn create_composition_surface(
    device: &ID3D11Device,
    hwnd: HWND,
    width: u32,
    height: u32,
    content_offset: (i32, i32),
) -> Result<(
    IDCompositionDevice,
    IDCompositionTarget,
    IDCompositionVisual,
    PacedSwapChain,
)> {
    let dxgi_device: IDXGIDevice = device.cast()?;
    let paced = create_paced_composition_swap_chain(device, width, height)?;
    let swap_chain = paced.swap_chain.clone();
    // SAFETY: The DXGI device is live and DCompositionCreateDevice
    // returns the requested composition-device interface.
    let composition_device: IDCompositionDevice =
        unsafe { DCompositionCreateDevice(&dxgi_device) }?;
    // SAFETY: The HWND belongs to this process and remains live while the
    // presenter is installed on it.
    let target = unsafe { composition_device.CreateTargetForHwnd(hwnd, true) }?;
    // SAFETY: The composition device creates and owns a new visual.
    let visual = unsafe { composition_device.CreateVisual() }?;
    // SAFETY: `swap_chain` implements the composition-caption source interface,
    // and the offsets place the panel inside the transparent motion margin.
    unsafe {
        visual.SetContent(&swap_chain)?;
        visual.SetOffsetX2(content_offset.0 as f32)?;
        visual.SetOffsetY2(content_offset.1 as f32)?;
    }
    // SAFETY: `visual` was created by `composition_device`.
    unsafe { target.SetRoot(&visual) }?;
    // SAFETY: Commit publishes the visual tree atomically for this target.
    unsafe { composition_device.Commit() }?;
    Ok((composition_device, target, visual, paced))
}

pub(super) fn create_composition_swap_chain(
    device: &ID3D11Device,
    width: u32,
    height: u32,
) -> Result<IDXGISwapChain1> {
    let dxgi_device: IDXGIDevice = device.cast()?;
    // SAFETY: The DXGI device is a live interface owned by this presenter.
    let adapter = unsafe { dxgi_device.GetAdapter() }?;
    // SAFETY: The adapter is live and exposes its DXGI factory parent.
    let factory: IDXGIFactory2 = unsafe { adapter.GetParent() }?;
    let description = swap_chain_description(
        width,
        height,
        DXGI_ALPHA_MODE_PREMULTIPLIED,
        DXGI_SWAP_CHAIN_FLAG(0),
    );
    // SAFETY: The device, descriptor, and optional output argument follow the
    // DXGI composition swap-chain requirements.
    unsafe { factory.CreateSwapChainForComposition(device, &description, None::<&IDXGIOutput>) }
}

fn create_paced_composition_swap_chain(
    device: &ID3D11Device,
    width: u32,
    height: u32,
) -> Result<PacedSwapChain> {
    create_paced_swap_chain(
        || {
            let dxgi_device: IDXGIDevice = device.cast()?;
            // SAFETY: The DXGI device is a live interface owned by this presenter.
            let adapter = unsafe { dxgi_device.GetAdapter() }?;
            // SAFETY: The adapter is live and exposes its DXGI factory parent.
            let factory: IDXGIFactory2 = unsafe { adapter.GetParent() }?;
            let description = swap_chain_description(
                width,
                height,
                DXGI_ALPHA_MODE_PREMULTIPLIED,
                DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
            );
            // SAFETY: The device, descriptor, and optional output argument
            // follow DXGI's composition swap-chain requirements.
            unsafe {
                factory.CreateSwapChainForComposition(device, &description, None::<&IDXGIOutput>)
            }
        },
        || create_composition_swap_chain(device, width, height),
        "DXGI composition swap chain",
    )
}

fn create_window_surface(
    device: &ID3D11Device,
    hwnd: HWND,
    width: u32,
    height: u32,
) -> Result<PacedSwapChain> {
    let create = |flags: DXGI_SWAP_CHAIN_FLAG| -> Result<IDXGISwapChain1> {
        let dxgi_device: IDXGIDevice = device.cast()?;
        // SAFETY: The DXGI device is a live interface owned by this presenter.
        let adapter = unsafe { dxgi_device.GetAdapter() }?;
        // SAFETY: The adapter is live and exposes its DXGI factory parent.
        let factory: IDXGIFactory2 = unsafe { adapter.GetParent() }?;
        let description = swap_chain_description(width, height, DXGI_ALPHA_MODE_IGNORE, flags);
        // SAFETY: `hwnd` is owned by the UI thread and the descriptor is valid.
        let swap_chain = unsafe {
            factory.CreateSwapChainForHwnd(device, hwnd, &description, None, None::<&IDXGIOutput>)
        }?;
        // SAFETY: The HWND belongs to this process. Suppressing DXGI's Alt+Enter
        // shortcut keeps windowed/desktop mode transitions under Bicktop's control.
        let _ = unsafe { factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER) };
        Ok(swap_chain)
    };
    create_paced_swap_chain(
        || create(DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT),
        || create(DXGI_SWAP_CHAIN_FLAG(0)),
        "DXGI HWND swap chain",
    )
}
