//! Real-time GPU Liquid Glass renderer powered by `MagBackdropCapturer`
//! (Windows `Magnification.dll` window exclusion; keeps window capturable by recorders)
//! and a runtime-compiled HLSL SM 5.0 pixel shader (`d3dcompiler_47.dll`).

use std::ptr;

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BLEND_DESC, D3D11_BUFFER_DESC, D3D11_COLOR_WRITE_ENABLE_ALL,
    D3D11_COMPARISON_NEVER, D3D11_CPU_ACCESS_WRITE, D3D11_CULL_NONE, D3D11_FILL_SOLID,
    D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_MAP_WRITE_DISCARD, D3D11_MAPPED_SUBRESOURCE,
    D3D11_RASTERIZER_DESC, D3D11_RENDER_TARGET_BLEND_DESC, D3D11_SAMPLER_DESC,
    D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_USAGE_DYNAMIC, D3D11_VIEWPORT, ID3D11BlendState,
    ID3D11Buffer, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader, ID3D11RasterizerState,
    ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11Texture2D,
    ID3D11VertexShader,
};
use windows::Win32::Graphics::Dxgi::IDXGISwapChain1;
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

use super::liquid_lens::BackdropMaterial;
use super::liquid_shader::{
    GlassParamsCbuf, MAX_GPU_TILES, TileRectsCbuf, blob_bytes, compile_hlsl,
};
use super::mag_capture::MagBackdropCapturer;
use crate::render::BackdropMotion;

pub(super) struct LiveLiquidGlassRenderer {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    cb_params: ID3D11Buffer,
    cb_tiles: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    blend_state: ID3D11BlendState,
    raster_state: ID3D11RasterizerState,
    capturer: Option<MagBackdropCapturer>,
    desktop_tex: Option<ID3D11Texture2D>,
    desktop_srv: Option<ID3D11ShaderResourceView>,
    capture_rect: RECT,
    pending_upload: bool,
}

impl LiveLiquidGlassRenderer {
    pub(super) fn new(
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
    ) -> Result<Self, String> {
        let vs_blob = compile_hlsl(b"vs_main\0", b"vs_5_0\0")?;
        let ps_blob = compile_hlsl(b"ps_main\0", b"ps_5_0\0")?;

        let mut vs = None;
        unsafe { device.CreateVertexShader(blob_bytes(&vs_blob), None, Some(&mut vs)) }
            .map_err(|e| format!("创建液态玻璃 VS 失败：{e}"))?;
        let vs = vs.ok_or_else(|| "CreateVertexShader 未返回对象".to_owned())?;

        let mut ps = None;
        unsafe { device.CreatePixelShader(blob_bytes(&ps_blob), None, Some(&mut ps)) }
            .map_err(|e| format!("创建液态玻璃 PS 失败：{e}"))?;
        let ps = ps.ok_or_else(|| "CreatePixelShader 未返回对象".to_owned())?;

        let cb_params = create_dynamic_cbuf(device, std::mem::size_of::<GlassParamsCbuf>() as u32)?;
        let cb_tiles = create_dynamic_cbuf(device, std::mem::size_of::<TileRectsCbuf>() as u32)?;

        let samp_desc = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            ComparisonFunc: D3D11_COMPARISON_NEVER,
            MaxLOD: f32::MAX,
            ..Default::default()
        };
        let mut sampler = None;
        unsafe { device.CreateSamplerState(&samp_desc, Some(&mut sampler)) }
            .map_err(|e| format!("创建采样器失败：{e}"))?;
        let sampler = sampler.ok_or_else(|| "CreateSamplerState 未返回对象".to_owned())?;

        let mut blend_desc = D3D11_BLEND_DESC::default();
        blend_desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: false.into(),
            RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            ..Default::default()
        };
        let mut blend_state = None;
        unsafe { device.CreateBlendState(&blend_desc, Some(&mut blend_state)) }
            .map_err(|e| format!("创建混合状态失败：{e}"))?;
        let blend_state = blend_state.ok_or_else(|| "CreateBlendState 未返回对象".to_owned())?;

        let raster_desc = D3D11_RASTERIZER_DESC {
            FillMode: D3D11_FILL_SOLID,
            CullMode: D3D11_CULL_NONE,
            DepthClipEnable: true.into(),
            ..Default::default()
        };
        let mut raster_state = None;
        unsafe { device.CreateRasterizerState(&raster_desc, Some(&mut raster_state)) }
            .map_err(|e| format!("创建光栅化状态失败：{e}"))?;
        let raster_state =
            raster_state.ok_or_else(|| "CreateRasterizerState 未返回对象".to_owned())?;

        Ok(Self {
            device: device.clone(),
            context: context.clone(),
            vs,
            ps,
            cb_params,
            cb_tiles,
            sampler,
            blend_state,
            raster_state,
            capturer: None,
            desktop_tex: None,
            desktop_srv: None,
            capture_rect: RECT::default(),
            pending_upload: false,
        })
    }

    fn ensure_capturer(&mut self, hwnd: HWND) -> Result<&mut MagBackdropCapturer, String> {
        if self.capturer.is_none() {
            self.capturer = Some(MagBackdropCapturer::new(hwnd)?);
        }
        Ok(self.capturer.as_mut().expect("capturer initialized"))
    }

    fn deactivate(&mut self) {
        if let Some(capturer) = self.capturer.as_mut() {
            capturer.deactivate();
        }
        self.desktop_tex = None;
        self.desktop_srv = None;
        self.pending_upload = false;
    }

    pub(super) fn poll_desktop_frame_changed(
        &mut self,
        hwnd: HWND,
        panel_insets: (i32, i32),
        width: u32,
        height: u32,
        min_interval_ms: u64,
    ) -> bool {
        let Some(cap_rect) =
            MagBackdropCapturer::compute_capture_rect(hwnd, panel_insets, width, height)
        else {
            return false;
        };
        let Ok(capturer) = self.ensure_capturer(hwnd) else {
            return false;
        };
        match capturer.capture_region(cap_rect, min_interval_ms.max(16)) {
            Ok((true, true)) => {
                self.capture_rect = cap_rect;
                self.pending_upload = true;
                true
            }
            _ => false,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_backdrop(
        &mut self,
        hwnd: HWND,
        panel_insets: (i32, i32),
        swap_chain: &IDXGISwapChain1,
        width: u32,
        height: u32,
        material: &BackdropMaterial,
        motion: BackdropMotion,
        min_capture_interval_ms: u64,
        fast_spectral: bool,
    ) -> Result<bool, String> {
        let Some(cap_rect) =
            MagBackdropCapturer::compute_capture_rect(hwnd, panel_insets, width, height)
        else {
            return Ok(false);
        };
        let capturer = self.ensure_capturer(hwnd)?;
        let (has_frame, changed) =
            capturer.capture_region(cap_rect, min_capture_interval_ms.max(16))?;
        if !has_frame {
            return Ok(false);
        }
        self.capture_rect = cap_rect;
        if changed || self.desktop_srv.is_none() || self.pending_upload {
            let capturer = self.capturer.as_ref().expect("capturer alive");
            capturer.upload_to_d3d(
                &self.device,
                &self.context,
                &mut self.desktop_tex,
                &mut self.desktop_srv,
            )?;
            self.pending_upload = false;
        }
        let Some(srv) = self.desktop_srv.as_ref() else {
            return Ok(false);
        };

        let mut win_rect = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut win_rect) }.is_err() {
            return Ok(false);
        }
        let panel_origin_x = (win_rect.left + panel_insets.0) as f32;
        let panel_origin_y = (win_rect.top + panel_insets.1) as f32;
        let cap_w = (self.capture_rect.right - self.capture_rect.left).max(1) as f32;
        let cap_h = (self.capture_rect.bottom - self.capture_rect.top).max(1) as f32;
        let tile_count = material.tile_lenses.len().min(MAX_GPU_TILES);

        let params = GlassParamsCbuf {
            panel_rect: [panel_origin_x, panel_origin_y, width as f32, height as f32],
            monitor_info: [
                self.capture_rect.left as f32,
                self.capture_rect.top as f32,
                cap_w,
                cap_h,
            ],
            optical1: [
                material.corner_radius_px.max(0.0),
                material.bevel_px.max(4.0),
                material.refraction.max(0.0),
                material.dispersion.max(0.0),
            ],
            optical2: [
                material.blur_sigma.max(0.0),
                material.glare_intensity.max(0.0),
                tile_count as f32,
                if fast_spectral { 1.0 } else { 0.0 },
            ],
            tint_color: [
                material.tint_rgb[0],
                material.tint_rgb[1],
                material.tint_rgb[2],
                material.tint_opacity,
            ],
            tile_optical1: [
                material.tile_bevel_px.max(4.0),
                material.tile_refraction.max(0.0),
                material.tile_dispersion.max(0.0),
                material.tile_blur_sigma.max(0.0),
            ],
            tile_optical2: [
                material.tile_glare_intensity.max(0.0),
                material.tile_tint_opacity.clamp(0.0, 1.0),
                motion.pivot_y,
                material.tile_glass_alpha.clamp(0.0, 1.0),
            ],
            motion_info: [
                motion.offset_y,
                motion.scale_x,
                motion.scale_y,
                motion.optical_boost,
            ],
            drag_bounds: material
                .drag_glass
                .map_or([0.0; 4], |d| [d.x, d.y, d.w, d.h]),
            drag_params: material.drag_glass.map_or([0.0; 4], |d| {
                [d.radius_px, d.tension_mode, d.smooth_k_px, d.merge_active]
            }),
            flow_params: if motion.flow.active {
                [
                    1.0,
                    motion.flow.front_u,
                    motion.flow.crest_u,
                    motion.flow.crest_sigma,
                ]
            } else {
                [0.0; 4]
            },
            flow_wave: if motion.flow.active {
                [
                    motion.flow.crest_amp,
                    motion.flow.mean_g,
                    motion.flow.meniscus_amp,
                    motion.flow.phase,
                ]
            } else {
                [0.0; 4]
            },
            mask_params: [
                material.compiled_filters.corner_mask.shader_code(),
                material.compiled_filters.dimming,
                material.compiled_filters.vignette,
                material.compiled_filters.curve_active,
            ],
            basic_color1: [
                material.compiled_filters.screen_rgb[0],
                material.compiled_filters.screen_rgb[1],
                material.compiled_filters.screen_rgb[2],
                material.compiled_filters.screen_opacity,
            ],
            basic_color2: [
                material.compiled_filters.saturation,
                material.compiled_filters.contrast,
                material.compiled_filters.temperature,
                material.compiled_filters.mist_amount,
            ],
            surface_fx: [
                material.compiled_filters.mist_softness,
                material.compiled_filters.scratch_amount,
                material.compiled_filters.scratch_density,
                material.compiled_filters.scratch_angle_rad,
            ],
            look_weights1: material.compiled_filters.look_weights_1,
            look_weights2: [
                material.compiled_filters.look_weights_2[0],
                material.compiled_filters.look_weights_2[1],
                material.compiled_filters.screen_tolerance,
                0.0,
            ],
            vol_mosaic: [
                material.compiled_filters.mosaic_strength,
                material.compiled_filters.mosaic_cell_px,
                material.compiled_filters.mosaic_bevel_ratio,
                material.compiled_filters.mosaic_refraction,
            ],
            vol_pebble: [
                material.compiled_filters.pebble_strength,
                material.compiled_filters.pebble_scale_px,
                material.compiled_filters.pebble_depth,
                material.compiled_filters.pebble_smoothness,
            ],
            vol_lens: [
                material.compiled_filters.lens_strength,
                material.compiled_filters.lens_curvature,
                material.compiled_filters.lens_center_x,
                material.compiled_filters.lens_center_y,
            ],
            curve_master: [
                material.compiled_filters.curve_master[1],
                material.compiled_filters.curve_master[2],
                material.compiled_filters.curve_master[3],
                material.compiled_filters.curve_master[4],
            ],
            curve_meta: [
                material.compiled_filters.curve_master[0],
                material.compiled_filters.curve_r[0],
                material.compiled_filters.curve_g[0],
                material.compiled_filters.curve_b[0],
            ],
            curve_r: [
                material.compiled_filters.curve_r[1],
                material.compiled_filters.curve_r[2],
                material.compiled_filters.curve_r[3],
                material.compiled_filters.curve_r[4],
            ],
            curve_g: [
                material.compiled_filters.curve_g[1],
                material.compiled_filters.curve_g[2],
                material.compiled_filters.curve_g[3],
                material.compiled_filters.curve_g[4],
            ],
            curve_b: [
                material.compiled_filters.curve_b[1],
                material.compiled_filters.curve_b[2],
                material.compiled_filters.curve_b[3],
                material.compiled_filters.curve_b[4],
            ],
        };
        write_cbuf(&self.context, &self.cb_params, &params)?;

        let mut tiles = TileRectsCbuf {
            bounds: [[0.0; 4]; MAX_GPU_TILES],
            meta: [[0.0; 4]; MAX_GPU_TILES],
        };
        for (i, t) in material.tile_lenses.iter().take(MAX_GPU_TILES).enumerate() {
            tiles.bounds[i] = [t.x, t.y, t.w, t.h];
            tiles.meta[i] = [t.radius_px, 0.0, 0.0, 0.0];
        }
        write_cbuf(&self.context, &self.cb_tiles, &tiles)?;

        let back_buffer: ID3D11Texture2D = unsafe { swap_chain.GetBuffer(0) }
            .map_err(|e| format!("获取交换链后台缓冲失败：{e}"))?;
        let mut rtv: Option<ID3D11RenderTargetView> = None;
        unsafe {
            self.device
                .CreateRenderTargetView(&back_buffer, None, Some(&mut rtv))
        }
        .map_err(|e| format!("创建液态玻璃 RTV 失败：{e}"))?;
        let rtv = rtv.ok_or_else(|| "CreateRenderTargetView 未返回对象".to_owned())?;

        let vp = D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: width as f32,
            Height: height as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        unsafe {
            self.context
                .OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            self.context
                .OMSetBlendState(Some(&self.blend_state), None, u32::MAX);
            self.context.RSSetState(Some(&self.raster_state));
            self.context.RSSetViewports(Some(&[vp]));
            self.context.IASetInputLayout(None);
            self.context
                .IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            self.context.VSSetShader(&self.vs, None);
            self.context.PSSetShader(&self.ps, None);
            self.context.PSSetConstantBuffers(
                0,
                Some(&[Some(self.cb_params.clone()), Some(self.cb_tiles.clone())]),
            );
            self.context
                .PSSetShaderResources(0, Some(&[Some(srv.clone())]));
            self.context
                .PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            self.context.Draw(3, 0);

            self.context.PSSetShaderResources(0, Some(&[None]));
            self.context.PSSetSamplers(0, Some(&[None]));
            self.context.OMSetRenderTargets(None, None);
        }
        drop(rtv);
        drop(back_buffer);
        Ok(true)
    }
}

fn create_dynamic_cbuf(device: &ID3D11Device, byte_width: u32) -> Result<ID3D11Buffer, String> {
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: byte_width,
        Usage: D3D11_USAGE_DYNAMIC,
        BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
        CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
        ..Default::default()
    };
    let mut buf = None;
    unsafe { device.CreateBuffer(&desc, None, Some(&mut buf)) }
        .map_err(|e| format!("创建常量缓冲失败：{e}"))?;
    buf.ok_or_else(|| "CreateBuffer 未返回对象".to_owned())
}

fn write_cbuf<T: Copy>(
    context: &ID3D11DeviceContext,
    buf: &ID3D11Buffer,
    value: &T,
) -> Result<(), String> {
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    unsafe { context.Map(buf, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped)) }
        .map_err(|e| format!("映射常量缓冲失败：{e}"))?;
    unsafe {
        ptr::copy_nonoverlapping(
            (value as *const T).cast::<u8>(),
            mapped.pData.cast::<u8>(),
            std::mem::size_of::<T>(),
        );
        context.Unmap(buf, 0);
    }
    Ok(())
}

/// Manages the lifecycle of `LiveLiquidGlassRenderer` and its active
/// `BackdropMaterial` on a `Presenter`. Never alters window display affinity,
/// so Bicktop remains fully capturable by screenshot and recording tools.
pub(super) struct LiveLiquidState {
    hwnd: HWND,
    panel_insets: (i32, i32),
    material: Option<BackdropMaterial>,
    renderer: Option<LiveLiquidGlassRenderer>,
    init_failed: bool,
}

impl LiveLiquidState {
    pub(super) fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            panel_insets: (0, 0),
            material: None,
            renderer: None,
            init_failed: false,
        }
    }

    pub(super) fn set_panel_insets(&mut self, left: i32, top: i32) {
        self.panel_insets = (left, top);
    }

    pub(super) fn set_material(&mut self, material: Option<&BackdropMaterial>) {
        let wants_liquid = material.is_some_and(|m| m.is_liquid);
        if !wants_liquid {
            self.release_live_capture();
            self.renderer = None;
            self.init_failed = false;
        }
        self.material = material.cloned();
    }

    pub(super) fn release_live_capture(&mut self) {
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.deactivate();
        }
    }

    pub(super) fn poll_desktop_changed(
        &mut self,
        width: u32,
        height: u32,
        min_interval_ms: u64,
    ) -> bool {
        if self.init_failed || self.material.as_ref().is_none_or(|m| !m.is_liquid) {
            return false;
        }
        self.renderer.as_mut().is_some_and(|renderer| {
            renderer.poll_desktop_frame_changed(
                self.hwnd,
                self.panel_insets,
                width,
                height,
                min_interval_ms,
            )
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn try_render(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        swap_chain: &IDXGISwapChain1,
        width: u32,
        height: u32,
        motion: BackdropMotion,
        min_capture_interval_ms: u64,
        fast_spectral: bool,
    ) -> bool {
        let Some(material) = self.material.clone() else {
            self.release_live_capture();
            return false;
        };
        if !material.is_liquid || self.init_failed {
            self.release_live_capture();
            return false;
        }
        if self.renderer.is_none() {
            match LiveLiquidGlassRenderer::new(device, context) {
                Ok(r) => self.renderer = Some(r),
                Err(err) => {
                    eprintln!("GPU Liquid Glass shader unavailable: {err}");
                    crate::logging::event("backdrop.liquid.shader.failed", &[]);
                    self.init_failed = true;
                    return false;
                }
            }
        }
        let Some(renderer) = self.renderer.as_mut() else {
            return false;
        };
        match renderer.render_backdrop(
            self.hwnd,
            self.panel_insets,
            swap_chain,
            width,
            height,
            &material,
            motion,
            min_capture_interval_ms,
            fast_spectral,
        ) {
            Ok(drawn) => drawn,
            Err(err) => {
                eprintln!("GPU Liquid Glass frame failed: {err}");
                crate::logging::event("backdrop.liquid.mag.failed", &[]);
                false
            }
        }
    }
}
