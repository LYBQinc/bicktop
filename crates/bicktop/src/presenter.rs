use std::cell::RefCell;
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

use crate::render::Frame;

mod backdrop_effects;
pub(crate) mod compositor_motion;
mod d2d_gpu;
mod liquid_gpu;
pub(crate) mod liquid_lens;
pub(crate) mod liquid_shader;
mod mag_capture;
pub(crate) use liquid_lens::{BackdropMaterial, DragGlassLens, TileLensRect};
mod windows_composition;

const DXGI_STATUS_OCCLUDED: HRESULT = HRESULT(0x087A_0001_u32 as i32);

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
        _visual: IDCompositionVisual,
        swap_chain: IDXGISwapChain1,
    },
    Window {
        swap_chain: IDXGISwapChain1,
    },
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
    staging: RefCell<Option<ID3D11Texture2D>>,
    gpu_d2d: Option<d2d_gpu::GpuDirect2D>,
    live_liquid: RefCell<liquid_gpu::LiveLiquidState>,
    surface: Surface,
    width: u32,
    height: u32,
    strategy: Strategy,
    waitable: bool,
    frame_latency_handle: Option<HANDLE>,
}

impl Drop for Presenter {
    fn drop(&mut self) {
        if let Some(handle) = self.frame_latency_handle.take()
            && !handle.is_invalid()
        {
            // SAFETY: Handle came from IDXGISwapChain2::GetFrameLatencyWaitableObject.
            unsafe {
                let _ = CloseHandle(handle);
            }
        }
    }
}

impl Presenter {
    #[allow(clippy::too_many_arguments)]
    fn assemble(
        hwnd: HWND,
        device: ID3D11Device,
        context: ID3D11DeviceContext,
        surface: Surface,
        width: u32,
        height: u32,
        strategy: Strategy,
        waitable: bool,
    ) -> Self {
        let frame_latency_handle = if waitable {
            let swap_chain = match &surface {
                Surface::WindowsComposition { surface } => &surface.swap_chain,
                Surface::DirectComposition { swap_chain, .. } | Surface::Window { swap_chain } => {
                    swap_chain
                }
            };
            configure_waitable_swap_chain(swap_chain)
        } else {
            None
        };
        let gpu_d2d = d2d_gpu::GpuDirect2D::new(&device, height).ok();
        Self {
            device,
            context,
            staging: RefCell::new(None),
            gpu_d2d,
            live_liquid: RefCell::new(liquid_gpu::LiveLiquidState::new(hwnd)),
            surface,
            width,
            height,
            strategy,
            waitable: frame_latency_handle.is_some(),
            frame_latency_handle,
        }
    }

    /// Creates the premultiplied DirectComposition surface required by the
    /// transparent start window. Unlike `create`, this path never substitutes
    /// an opaque HWND swap chain.
    pub fn create_transparent(
        hwnd: HWND,
        width: u32,
        height: u32,
        material: Option<&BackdropMaterial>,
    ) -> std::result::Result<Self, String> {
        let width = width.max(1);
        let height = height.max(1);
        let (device, context) =
            create_device().map_err(|error| format!("D3D11 初始化失败：{error}"))?;
        match create_composition_swap_chain(&device, width, height).and_then(
            |(swap_chain, waitable)| {
                windows_composition::WindowsCompositionSurface::new(
                    hwnd, &device, &context, swap_chain, width, height, material,
                )
                .map(|surface| (surface, waitable))
            },
        ) {
            Ok((surface, waitable)) => {
                let presenter = Self::assemble(
                    hwnd,
                    device,
                    context,
                    Surface::WindowsComposition {
                        surface: Box::new(surface),
                    },
                    width,
                    height,
                    Strategy::WindowsComposition,
                    waitable,
                );
                presenter.live_liquid.borrow_mut().set_material(material);
                return Ok(presenter);
            }
            Err(error) => {
                eprintln!("Windows Composition backdrop unavailable: {error}");
                crate::logging::event("backdrop.composition.fallback", &[]);
            }
        }
        let (dcomp_device, target, visual, swap_chain, waitable) =
            create_composition_surface(&device, hwnd, width, height)
                .map_err(|error| format!("创建透明 DirectComposition 表面失败：{error}"))?;
        let presenter = Self::assemble(
            hwnd,
            device,
            context,
            Surface::DirectComposition {
                _device: dcomp_device,
                _target: target,
                _visual: visual,
                swap_chain,
            },
            width,
            height,
            Strategy::DirectComposition,
            waitable,
        );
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

        let composition_error = match create_composition_surface(&device, hwnd, width, height) {
            Ok((dcomp_device, target, visual, swap_chain, waitable)) => {
                let presenter = Self::assemble(
                    hwnd,
                    device,
                    context,
                    Surface::DirectComposition {
                        _device: dcomp_device,
                        _target: target,
                        _visual: visual,
                        swap_chain,
                    },
                    width,
                    height,
                    Strategy::DirectComposition,
                    waitable,
                );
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
        let (swap_chain, waitable) =
            create_window_surface(&device, hwnd, width, height).map_err(|error| {
                format!(
                    "DirectComposition：{}；DXGI HWND 回退：{error}",
                    composition_error
                )
            })?;

        Ok(Self::assemble(
            hwnd,
            device,
            context,
            Surface::Window { swap_chain },
            width,
            height,
            Strategy::WindowSwapChain,
            waitable,
        ))
    }

    #[must_use]
    pub fn strategy(&self) -> Strategy {
        self.strategy
    }

    #[must_use]
    pub fn frame_latency_waitable_object(&self) -> Option<HANDLE> {
        self.frame_latency_handle
    }

    #[must_use]
    pub fn supports_gpu_direct_render(&self) -> bool {
        self.gpu_d2d.is_some()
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
        let swap_chain = match &self.surface {
            Surface::WindowsComposition { surface } => &surface.swap_chain,
            Surface::DirectComposition { swap_chain, .. } | Surface::Window { swap_chain } => {
                swap_chain
            }
        };
        let flags = if self.waitable {
            DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT
        } else {
            DXGI_SWAP_CHAIN_FLAG(0)
        };
        // SAFETY: No back buffer reference is held outside `present` / `present_live_gpu`.
        unsafe { swap_chain.ResizeBuffers(0, width, height, DXGI_FORMAT_B8G8R8A8_UNORM, flags) }
            .map_err(|error| format!("调整交换链尺寸失败：{error}"))?;
        *self.staging.borrow_mut() = None;
        self.width = width;
        self.height = height;
        if let Some(gpu) = self.gpu_d2d.as_mut()
            && gpu.resize(height).is_err()
        {
            self.gpu_d2d = None;
        }
        if let Surface::WindowsComposition { surface } = &mut self.surface {
            surface.resize(width, height);
        }
        Ok(())
    }

    #[must_use]
    pub fn supports_live_backdrop(&self) -> bool {
        matches!(&self.surface, Surface::WindowsComposition { surface } if surface.has_live_backdrop())
    }

    #[must_use]
    pub fn supports_compositor_motion(&self) -> bool {
        matches!(self.surface, Surface::WindowsComposition { .. })
    }

    #[must_use]
    pub fn uses_composition_shadow(&self) -> bool {
        matches!(self.surface, Surface::WindowsComposition { .. })
    }

    pub fn set_base_offset(&self, left: f32, top: f32) {
        self.live_liquid
            .borrow_mut()
            .set_panel_insets(left.round() as i32, top.round() as i32);
        if let Surface::WindowsComposition { surface } = &self.surface {
            surface.set_base_offset(left, top);
        }
    }

    pub fn set_composition_shadow(&self, shadow: Option<compositor_motion::ShadowConfig>) {
        if let Surface::WindowsComposition { surface } = &self.surface {
            surface.set_shadow(shadow);
        }
    }

    pub fn set_backdrop_mode(&self, material: Option<&BackdropMaterial>) {
        self.live_liquid.borrow_mut().set_material(material);
        if let Surface::WindowsComposition { surface } = &self.surface {
            surface.set_backdrop_mode(material);
            if material.is_none_or(|m| !m.is_liquid) {
                surface.set_backdrop_hidden_for_gpu_liquid(false);
            }
        }
    }

    pub fn start_compositor_motion(
        &self,
        params: compositor_motion::CompositorMotionParams,
        notify_hwnd: HWND,
        generation: usize,
    ) -> bool {
        if let Surface::WindowsComposition { surface } = &self.surface {
            surface.start_compositor_motion(params, notify_hwnd, generation)
        } else {
            false
        }
    }

    pub fn stop_compositor_motion(&self, motion: crate::render::BackdropMotion) {
        if let Surface::WindowsComposition { surface } = &self.surface {
            surface.stop_compositor_motion(
                motion.offset_y,
                motion.scale_x,
                motion.scale_y,
                motion.opacity,
                motion.pivot_y,
            );
        }
    }

    pub fn set_backdrop_material(&self, material: &BackdropMaterial) {
        self.set_backdrop_mode(Some(material));
    }

    pub fn poll_live_liquid_desktop_changed(&self, min_interval_ms: u64) -> bool {
        self.live_liquid
            .borrow_mut()
            .poll_desktop_changed(self.width, self.height, min_interval_ms)
    }

    pub fn release_live_liquid(&self) {
        self.live_liquid.borrow_mut().release_live_capture();
    }

    pub fn set_motion(&self, motion: crate::render::BackdropMotion) -> bool {
        if let Surface::WindowsComposition { surface } = &self.surface {
            surface.set_motion(
                motion.offset_y,
                motion.scale_x,
                motion.scale_y,
                motion.opacity,
                motion.pivot_y,
            );
            true
        } else {
            false
        }
    }

    /// Renders directly on GPU into the DXGI swap-chain back buffer and
    /// presents with optional hardware VSync (`Present(sync_interval, 0)`).
    pub fn present_live_gpu(
        &mut self,
        model: &mut crate::render::RenderModel<'_>,
        sync_interval: u32,
        min_capture_interval_ms: u64,
        fast_spectral: bool,
    ) -> std::result::Result<(), PresentError> {
        if model.width != self.width || model.height != self.height {
            return Err(PresentError::Other(
                "绘制帧尺寸与呈现器尺寸不匹配".to_owned(),
            ));
        }
        let Some(gpu) = self.gpu_d2d.as_mut() else {
            return Err(PresentError::Other("GPU Direct2D 不可用".to_owned()));
        };
        let swap_chain = match &self.surface {
            Surface::WindowsComposition { surface } => &surface.swap_chain,
            Surface::DirectComposition { swap_chain, .. } | Surface::Window { swap_chain } => {
                swap_chain
            }
        };
        let model_motion = crate::render::start_window_motion(model);
        let gpu_liquid_drawn = self.live_liquid.borrow_mut().try_render(
            &self.device,
            &self.context,
            swap_chain,
            self.width,
            self.height,
            model_motion,
            min_capture_interval_ms,
            fast_spectral,
        );
        if let Surface::WindowsComposition { surface } = &self.surface {
            surface.set_backdrop_hidden_for_gpu_liquid(gpu_liquid_drawn);
        }
        model.gpu_liquid_rendered = gpu_liquid_drawn;
        let motion = match gpu.render_to_swap_chain(
            &self.device,
            &self.context,
            swap_chain,
            model,
            !gpu_liquid_drawn,
        ) {
            Ok(motion) => motion,
            Err(d2d_gpu::GpuDrawError::Dxgi(error)) => {
                let classified = self.classify_error(error);
                if matches!(classified, PresentError::Other(_)) {
                    self.gpu_d2d = None;
                }
                return Err(classified);
            }
            Err(d2d_gpu::GpuDrawError::Render(msg)) => {
                self.gpu_d2d = None;
                return Err(PresentError::Other(msg));
            }
        };
        if let Surface::WindowsComposition { surface } = &self.surface
            && !surface.is_compositor_animating()
        {
            surface.set_motion(
                motion.offset_y,
                motion.scale_x,
                motion.scale_y,
                motion.opacity,
                motion.pivot_y,
            );
        }
        let hr = unsafe { swap_chain.Present(sync_interval.min(4), DXGI_PRESENT(0)) };
        if hr.is_ok() || hr == DXGI_STATUS_OCCLUDED {
            Ok(())
        } else {
            Err(self.classify_error(Error::from(hr)))
        }
    }

    pub fn present(&self, frame: &Frame) -> std::result::Result<(), PresentError> {
        self.present_with_sync(frame, false)
    }

    pub fn present_with_sync(
        &self,
        frame: &Frame,
        vsync: bool,
    ) -> std::result::Result<(), PresentError> {
        if frame.width() != self.width || frame.height() != self.height {
            return Err(PresentError::Other(
                "绘制帧尺寸与呈现器尺寸不匹配".to_owned(),
            ));
        }

        if let Surface::WindowsComposition { surface } = &self.surface {
            let motion = frame.backdrop_motion();
            surface.set_motion(
                motion.offset_y,
                motion.scale_x,
                motion.scale_y,
                motion.opacity,
                motion.pivot_y,
            );
        }

        let staging = {
            let mut slot = self.staging.borrow_mut();
            if slot.is_none() {
                let tex = create_staging_texture(&self.device, self.width, self.height)
                    .map_err(|error| self.classify_error(error))?;
                *slot = Some(tex);
            }
            slot.as_ref().expect("staging texture initialized").clone()
        };

        // SAFETY: `staging` is a dynamic texture and remains alive through
        // the unmap call. Frame pixels contain width * height * 4 bytes.
        let mut mapped = windows::Win32::Graphics::Direct3D11::D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: The dynamic staging texture is live and mapped exactly once here.
        unsafe {
            self.context
                .Map(&staging, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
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
            self.context.Unmap(&staging, 0);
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
            self.context.CopyResource(&back_buffer, &staging);
        }
        // SAFETY: Presentation is requested on the UI thread that owns `hwnd`.
        let hr = unsafe { swap_chain.Present(u32::from(vsync), DXGI_PRESENT(0)) };
        if hr.is_ok() || hr == DXGI_STATUS_OCCLUDED {
            Ok(())
        } else {
            Err(self.classify_error(Error::from(hr)))
        }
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

fn configure_waitable_swap_chain(swap_chain: &IDXGISwapChain1) -> Option<HANDLE> {
    let sc2: IDXGISwapChain2 = swap_chain.cast().ok()?;
    // Max latency 1 keeps input-to-photon lag minimal on 60–300 Hz displays.
    if unsafe { sc2.SetMaximumFrameLatency(1) }.is_err() {
        return None;
    }
    let handle = unsafe { sc2.GetFrameLatencyWaitableObject() };
    if handle.is_invalid() {
        None
    } else {
        Some(handle)
    }
}

fn swap_chain_description(
    width: u32,
    height: u32,
    alpha_mode: windows::Win32::Graphics::Dxgi::Common::DXGI_ALPHA_MODE,
    waitable: bool,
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
        Flags: if waitable {
            DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32
        } else {
            0
        },
    }
}

fn create_composition_surface(
    device: &ID3D11Device,
    hwnd: HWND,
    width: u32,
    height: u32,
) -> Result<(
    IDCompositionDevice,
    IDCompositionTarget,
    IDCompositionVisual,
    IDXGISwapChain1,
    bool,
)> {
    let dxgi_device: IDXGIDevice = device.cast()?;
    let (swap_chain, waitable) = create_composition_swap_chain(device, width, height)?;
    // SAFETY: The DXGI device is live and DCompositionCreateDevice
    // returns the requested composition-device interface.
    let composition_device: IDCompositionDevice =
        unsafe { DCompositionCreateDevice(&dxgi_device) }?;
    // SAFETY: The HWND belongs to this process and remains live while the
    // presenter is installed on it.
    let target = unsafe { composition_device.CreateTargetForHwnd(hwnd, true) }?;
    // SAFETY: The composition device creates and owns a new visual.
    let visual = unsafe { composition_device.CreateVisual() }?;
    // SAFETY: `swap_chain` implements the composition-caption source interface.
    unsafe { visual.SetContent(&swap_chain) }?;
    // SAFETY: `visual` was created by `composition_device`.
    unsafe { target.SetRoot(&visual) }?;
    // SAFETY: Commit publishes the visual tree atomically for this target.
    unsafe { composition_device.Commit() }?;
    Ok((composition_device, target, visual, swap_chain, waitable))
}

pub(super) fn create_composition_swap_chain(
    device: &ID3D11Device,
    width: u32,
    height: u32,
) -> Result<(IDXGISwapChain1, bool)> {
    let dxgi_device: IDXGIDevice = device.cast()?;
    // SAFETY: The DXGI device is a live interface owned by this presenter.
    let adapter = unsafe { dxgi_device.GetAdapter() }?;
    // SAFETY: The adapter is live and exposes its DXGI factory parent.
    let factory: IDXGIFactory2 = unsafe { adapter.GetParent() }?;
    let waitable_desc = swap_chain_description(width, height, DXGI_ALPHA_MODE_PREMULTIPLIED, true);
    // Prefer waitable swap chain for hardware VSync; gracefully fall back on older adapters.
    if let Ok(sc) = unsafe {
        factory.CreateSwapChainForComposition(device, &waitable_desc, None::<&IDXGIOutput>)
    } {
        return Ok((sc, true));
    }
    let fallback_desc = swap_chain_description(width, height, DXGI_ALPHA_MODE_PREMULTIPLIED, false);
    let sc = unsafe {
        factory.CreateSwapChainForComposition(device, &fallback_desc, None::<&IDXGIOutput>)
    }?;
    Ok((sc, false))
}

fn create_window_surface(
    device: &ID3D11Device,
    hwnd: HWND,
    width: u32,
    height: u32,
) -> Result<(IDXGISwapChain1, bool)> {
    let dxgi_device: IDXGIDevice = device.cast()?;
    // SAFETY: The DXGI device is a live interface owned by this presenter.
    let adapter = unsafe { dxgi_device.GetAdapter() }?;
    // SAFETY: The adapter is live and exposes its DXGI factory parent.
    let factory: IDXGIFactory2 = unsafe { adapter.GetParent() }?;
    let waitable_desc = swap_chain_description(width, height, DXGI_ALPHA_MODE_IGNORE, true);
    let (swap_chain, waitable) = match unsafe {
        factory.CreateSwapChainForHwnd(device, hwnd, &waitable_desc, None, None::<&IDXGIOutput>)
    } {
        Ok(sc) => (sc, true),
        Err(_) => {
            let fallback_desc =
                swap_chain_description(width, height, DXGI_ALPHA_MODE_IGNORE, false);
            let sc = unsafe {
                factory.CreateSwapChainForHwnd(
                    device,
                    hwnd,
                    &fallback_desc,
                    None,
                    None::<&IDXGIOutput>,
                )
            }?;
            (sc, false)
        }
    };
    // SAFETY: The HWND belongs to this process. Suppressing DXGI's Alt+Enter
    // shortcut keeps windowed/desktop mode transitions under Bicktop's control.
    let _ = unsafe { factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER) };
    Ok((swap_chain, waitable))
}
