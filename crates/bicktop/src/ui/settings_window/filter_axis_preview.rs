//! Real GPU Liquid Glass filter previews using the embedded photographic backdrop
//! and the exact production HLSL SM 5.0 pixel shader (`liquid_shader.rs`).

use std::collections::HashMap;
use std::ptr;
use std::sync::{Mutex, OnceLock};

use bicktop_core::{
    GlassFilterKind, GlassFilterLayer, GlassFilterStack, RgbColor, WindowCornerMask,
};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_PROPERTIES, D2D1_LAYER_OPTIONS_NONE, D2D1_LAYER_PARAMETERS, D2D1_ROUNDED_RECT,
    ID2D1Geometry, ID2D1RenderTarget,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_11_1, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
    D3D11_BLEND_DESC, D3D11_BUFFER_DESC, D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_COMPARISON_NEVER,
    D3D11_CPU_ACCESS_READ, D3D11_CPU_ACCESS_WRITE, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_CULL_NONE, D3D11_FILL_SOLID, D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_MAP_READ,
    D3D11_MAP_WRITE_DISCARD, D3D11_MAPPED_SUBRESOURCE, D3D11_RASTERIZER_DESC,
    D3D11_RENDER_TARGET_BLEND_DESC, D3D11_SAMPLER_DESC, D3D11_SDK_VERSION, D3D11_SUBRESOURCE_DATA,
    D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_DYNAMIC,
    D3D11_USAGE_STAGING, D3D11_VIEWPORT, D3D11CreateDevice, ID3D11BlendState, ID3D11Buffer,
    ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader, ID3D11RasterizerState,
    ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11Texture2D,
    ID3D11VertexShader,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeHighQualityCubic,
    WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows::core::Interface;

use crate::presenter::liquid_shader::{
    GlassParamsCbuf, MAX_GPU_TILES, TileRectsCbuf, blob_bytes, compile_hlsl,
};

use super::layout::DipRect;

pub const PREVIEW_W: u32 = 480;
pub const PREVIEW_H: u32 = 300;
/// Left 2/3 (`x < 320`) shows the real shader result; right 1/3 shows original.
pub const SPLIT_X: u32 = (PREVIEW_W * 2) / 3;

const PREVIEW_BG_BYTES: &[u8] = include_bytes!("../../../assets/filter_preview_bg.jpg");

type PreviewCache = Mutex<HashMap<GlassFilterKind, Vec<u8>>>;

fn preview_cache() -> &'static PreviewCache {
    static CACHE: OnceLock<PreviewCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn offscreen_renderer() -> &'static Mutex<Option<OffscreenGlassPreview>> {
    static RENDERER: OnceLock<Mutex<Option<OffscreenGlassPreview>>> = OnceLock::new();
    RENDERER.get_or_init(|| Mutex::new(OffscreenGlassPreview::new(base_landscape_bgra()).ok()))
}

/// Embedded pure photographic landscape decoded to premultiplied BGRA (`480×300`).
pub fn base_landscape_bgra() -> &'static [u8] {
    static BASE: OnceLock<Vec<u8>> = OnceLock::new();
    BASE.get_or_init(decode_embedded_backdrop).as_slice()
}

/// Renders (and caches) a `480×300` split preview (`2:1` filtered : original)
/// using the exact production D3D11 HLSL Liquid Glass pixel shader.
pub fn render_filter_preview_bgra(kind: GlassFilterKind) -> Vec<u8> {
    if let Ok(guard) = preview_cache().lock()
        && let Some(cached) = guard.get(&kind)
    {
        return cached.clone();
    }
    let src = base_landscape_bgra();
    let stack = showcase_stack(kind);
    let rendered = offscreen_renderer()
        .lock()
        .ok()
        .and_then(|mut opt| opt.as_mut().and_then(|r| r.render(&stack).ok()));
    let out = match rendered {
        Some(filtered) => compose_split_2_1(&filtered, src, PREVIEW_W, PREVIEW_H, SPLIT_X),
        None => src.to_vec(),
    };
    if let Ok(mut guard) = preview_cache().lock() {
        guard.insert(kind, out.clone());
    }
    out
}

/// Draws a premultiplied BGRA buffer inside `bounds` using aspect-ratio-preserving
/// `cover` framing, optionally clipped to rounded corners.
pub fn draw_bgra_bitmap(
    t: &ID2D1RenderTarget,
    bounds: DipRect,
    width: u32,
    height: u32,
    pixels: &[u8],
    corner_radius_dip: f32,
    scale: f32,
) {
    if width == 0 || height == 0 || pixels.len() < (width * height * 4) as usize {
        return;
    }
    if bounds.width <= 0.5 || bounds.height <= 0.5 {
        return;
    }
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    let Ok(bitmap) = (unsafe {
        t.CreateBitmap(
            windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U { width, height },
            Some(pixels.as_ptr().cast()),
            width * 4,
            &props,
        )
    }) else {
        return;
    };
    let dest = D2D_RECT_F {
        left: bounds.x * scale,
        top: bounds.y * scale,
        right: bounds.right() * scale,
        bottom: bounds.bottom() * scale,
    };
    let src_rect = cover_src_rect(width as f32, height as f32, bounds.width, bounds.height);
    let radius = corner_radius_dip.max(0.0) * scale;
    if radius > 0.5
        && let Ok(factory) = unsafe { t.GetFactory() }
        && let Ok(geom) = unsafe {
            factory.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT {
                rect: dest,
                radiusX: radius,
                radiusY: radius,
            })
        }
        && let Ok(mask) = geom.cast::<ID2D1Geometry>()
        && let Ok(layer) = unsafe { t.CreateLayer(None) }
    {
        let mut params = D2D1_LAYER_PARAMETERS {
            contentBounds: dest,
            geometricMask: std::mem::ManuallyDrop::new(Some(mask)),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: 1.0,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
        };
        unsafe {
            t.PushLayer(&params, &layer);
            std::mem::ManuallyDrop::drop(&mut params.geometricMask);
            t.DrawBitmap(
                &bitmap,
                Some(&dest),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                Some(&src_rect),
            );
            t.PopLayer();
        }
        return;
    }
    unsafe {
        t.DrawBitmap(
            &bitmap,
            Some(&dest),
            1.0,
            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            Some(&src_rect),
        );
    }
}

/// Computes a centered source crop matching `dst_w / dst_h` (`object-fit: cover`).
pub fn cover_src_rect(src_w: f32, src_h: f32, dst_w: f32, dst_h: f32) -> D2D_RECT_F {
    let src_aspect = src_w / src_h.max(1.0);
    let dst_aspect = dst_w / dst_h.max(1.0);
    if dst_aspect > src_aspect {
        let crop_h = (src_w / dst_aspect).clamp(1.0, src_h);
        let top = (src_h - crop_h) * 0.5;
        D2D_RECT_F {
            left: 0.0,
            top,
            right: src_w,
            bottom: top + crop_h,
        }
    } else {
        let crop_w = (src_h * dst_aspect).clamp(1.0, src_w);
        let left = (src_w - crop_w) * 0.5;
        D2D_RECT_F {
            left,
            top: 0.0,
            right: left + crop_w,
            bottom: src_h,
        }
    }
}

fn compose_split_2_1(filtered: &[u8], original: &[u8], w: u32, h: u32, split_x: u32) -> Vec<u8> {
    let mut out = vec![0_u8; (w * h * 4) as usize];
    // Dark settings panel backdrop (#101318) shown under transparent mask cutouts.
    let bg_b = 24.0_f32;
    let bg_g = 19.0_f32;
    let bg_r = 16.0_f32;
    for y in 0..h {
        for x in 0..w {
            let idx = (y as usize * w as usize + x as usize) * 4;
            if x < split_x {
                let b = f32::from(filtered[idx]);
                let g = f32::from(filtered[idx + 1]);
                let r = f32::from(filtered[idx + 2]);
                let a = f32::from(filtered[idx + 3]) / 255.0;
                let inv = 1.0 - a;
                let mut ob = (b + bg_b * inv).clamp(0.0, 255.0);
                let mut og = (g + bg_g * inv).clamp(0.0, 255.0);
                let mut or = (r + bg_r * inv).clamp(0.0, 255.0);
                if x + 1 == split_x {
                    ob *= 0.62;
                    og *= 0.62;
                    or *= 0.62;
                }
                out[idx] = ob.round() as u8;
                out[idx + 1] = og.round() as u8;
                out[idx + 2] = or.round() as u8;
                out[idx + 3] = 255;
            } else {
                let mut ob = f32::from(original[idx]);
                let mut og = f32::from(original[idx + 1]);
                let mut or = f32::from(original[idx + 2]);
                if x == split_x {
                    ob = ob * 0.42 + 255.0 * 0.58;
                    og = og * 0.42 + 255.0 * 0.58;
                    or = or * 0.42 + 255.0 * 0.58;
                }
                out[idx] = ob.round().clamp(0.0, 255.0) as u8;
                out[idx + 1] = og.round().clamp(0.0, 255.0) as u8;
                out[idx + 2] = or.round().clamp(0.0, 255.0) as u8;
                out[idx + 3] = 255;
            }
        }
    }
    out
}

fn showcase_stack(kind: GlassFilterKind) -> GlassFilterStack {
    let mut layers = Vec::new();
    match kind {
        GlassFilterKind::ShapeMask => {
            let mut m = GlassFilterLayer::default_for(GlassFilterKind::ShapeMask);
            m.mask_style = WindowCornerMask::Squircle;
            m.param1 = 56.0;
            layers.push(m);
        }
        GlassFilterKind::EdgeBevel => {
            let mut m = GlassFilterLayer::default_for(GlassFilterKind::ShapeMask);
            m.mask_style = WindowCornerMask::Squircle;
            m.param1 = 30.0;
            let mut b = GlassFilterLayer::default_for(GlassFilterKind::EdgeBevel);
            b.intensity = 1.0;
            b.param1 = 44.0;
            b.param2 = 1.65;
            b.param3 = 1.85;
            let mut g = GlassFilterLayer::default_for(GlassFilterKind::GlareHighlight);
            g.intensity = 0.60;
            layers.extend([m, b, g]);
        }
        GlassFilterKind::GlareHighlight => {
            let mut m = GlassFilterLayer::default_for(GlassFilterKind::ShapeMask);
            m.mask_style = WindowCornerMask::Squircle;
            m.param1 = 26.0;
            let mut b = GlassFilterLayer::default_for(GlassFilterKind::EdgeBevel);
            b.intensity = 1.0;
            b.param1 = 40.0;
            b.param2 = 0.0;
            b.param3 = 0.0;
            let mut g = GlassFilterLayer::default_for(GlassFilterKind::GlareHighlight);
            g.intensity = 1.45;
            layers.extend([m, b, g]);
        }
        GlassFilterKind::ScreenBright => {
            let mut l = GlassFilterLayer::default_for(GlassFilterKind::ScreenBright);
            l.color = RgbColor::new(0x2E, 0x90, 0xFF);
            l.intensity = 0.95;
            l.param1 = 0.28;
            layers.push(l);
        }
        GlassFilterKind::Tint => {
            let mut l = GlassFilterLayer::default_for(GlassFilterKind::Tint);
            l.color = RgbColor::new(0x2E, 0x90, 0xFF);
            l.intensity = 0.90;
            layers.push(l);
        }
        GlassFilterKind::Dimming => {
            let mut l = GlassFilterLayer::default_for(GlassFilterKind::Dimming);
            l.intensity = 0.58;
            l.param1 = 0.72;
            layers.push(l);
        }
        GlassFilterKind::ColorBalance => {
            let mut l = GlassFilterLayer::default_for(GlassFilterKind::ColorBalance);
            l.intensity = 1.25;
            l.param1 = 1.68;
            l.param2 = 1.26;
            l.param3 = 0.30;
            layers.push(l);
        }
        GlassFilterKind::FrostedBlur => {
            let mut l = GlassFilterLayer::default_for(GlassFilterKind::FrostedBlur);
            l.intensity = 1.0;
            l.param1 = 6.5;
            layers.push(l);
        }
        GlassFilterKind::MistHaze => {
            let mut l = GlassFilterLayer::default_for(GlassFilterKind::MistHaze);
            l.intensity = 0.65;
            l.param1 = 0.65;
            layers.push(l);
        }
        GlassFilterKind::MicroScratch => {
            let mut l = GlassFilterLayer::default_for(GlassFilterKind::MicroScratch);
            l.intensity = 0.85;
            l.param1 = 1.4;
            l.param2 = 28.0;
            layers.push(l);
        }
        GlassFilterKind::OpticalMosaic => {
            let mut l = GlassFilterLayer::default_for(GlassFilterKind::OpticalMosaic);
            l.intensity = 1.0;
            l.param1 = 44.0;
            l.param2 = 0.22;
            l.param3 = 1.25;
            layers.push(l);
        }
        GlassFilterKind::PebbleRipple => {
            let mut l = GlassFilterLayer::default_for(GlassFilterKind::PebbleRipple);
            l.intensity = 0.95;
            l.param1 = 68.0;
            l.param2 = 1.25;
            l.param3 = 0.65;
            layers.push(l);
        }
        GlassFilterKind::MacroLens => {
            let mut l = GlassFilterLayer::default_for(GlassFilterKind::MacroLens);
            l.intensity = 1.0;
            l.param1 = 1.15;
            // Offset optical center slightly left so the lens peak sits inside the 2/3 filtered side.
            l.param2 = -0.22;
            l.param3 = 0.0;
            layers.push(l);
        }
        GlassFilterKind::ToneCurve => {
            let mut l = GlassFilterLayer::default_for(GlassFilterKind::ToneCurve);
            l.intensity = 1.0;
            l.curve_master = [0.0, 0.12, 0.54, 0.88, 1.0];
            layers.push(l);
        }
        look => {
            let mut l = GlassFilterLayer::default_for(look);
            l.intensity = 1.0;
            layers.push(l);
        }
    }
    let mut stack = GlassFilterStack { layers };
    stack.sanitize();
    stack
}

struct ScopedCom(bool);
impl ScopedCom {
    fn init() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self(hr.is_ok())
    }
}
impl Drop for ScopedCom {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn decode_embedded_backdrop() -> Vec<u8> {
    let _com = ScopedCom::init();
    decode_jpeg_wic(PREVIEW_BG_BYTES, PREVIEW_W, PREVIEW_H)
        .unwrap_or_else(|_| fallback_gradient_bgra(PREVIEW_W, PREVIEW_H))
}

fn decode_jpeg_wic(bytes: &[u8], out_w: u32, out_h: u32) -> Result<Vec<u8>, String> {
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("WIC factory failed: {e}"))?;
        let stream = factory
            .CreateStream()
            .map_err(|e| format!("WIC stream failed: {e}"))?;
        stream
            .InitializeFromMemory(bytes)
            .map_err(|e| format!("WIC InitializeFromMemory failed: {e}"))?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, ptr::null(), WICDecodeMetadataCacheOnLoad)
            .map_err(|e| format!("WIC decoder failed: {e}"))?;
        let frame = decoder
            .GetFrame(0)
            .map_err(|e| format!("WIC frame failed: {e}"))?;
        let scaler = factory
            .CreateBitmapScaler()
            .map_err(|e| format!("WIC scaler failed: {e}"))?;
        scaler
            .Initialize(
                &frame,
                out_w,
                out_h,
                WICBitmapInterpolationModeHighQualityCubic,
            )
            .map_err(|e| format!("WIC scaler init failed: {e}"))?;
        let converter = factory
            .CreateFormatConverter()
            .map_err(|e| format!("WIC converter failed: {e}"))?;
        converter
            .Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .map_err(|e| format!("WIC converter init failed: {e}"))?;
        let stride = out_w * 4;
        let mut pixels = vec![0_u8; (stride * out_h) as usize];
        converter
            .CopyPixels(ptr::null(), stride, &mut pixels)
            .map_err(|e| format!("WIC CopyPixels failed: {e}"))?;
        Ok(pixels)
    }
}

fn fallback_gradient_bgra(w: u32, h: u32) -> Vec<u8> {
    let mut out = vec![0_u8; (w * h * 4) as usize];
    for y in 0..h {
        let v = y as f32 / h.max(1) as f32;
        for x in 0..w {
            let u = x as f32 / w.max(1) as f32;
            let idx = (y as usize * w as usize + x as usize) * 4;
            out[idx] = ((1.0 - v) * 200.0 + u * 40.0) as u8;
            out[idx + 1] = ((1.0 - v) * 140.0 + v * 90.0) as u8;
            out[idx + 2] = (u * 180.0 + v * 60.0) as u8;
            out[idx + 3] = 255;
        }
    }
    out
}

struct OffscreenGlassPreview {
    context: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    cb_params: ID3D11Buffer,
    cb_tiles: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    blend_state: ID3D11BlendState,
    raster_state: ID3D11RasterizerState,
    desktop_srv: ID3D11ShaderResourceView,
    rt_tex: ID3D11Texture2D,
    rtv: ID3D11RenderTargetView,
    staging_tex: ID3D11Texture2D,
}

impl OffscreenGlassPreview {
    fn new(base_bgra: &[u8]) -> Result<Self, String> {
        let (device, context) = create_d3d_device()?;
        let vs_blob = compile_hlsl(b"vs_main\0", b"vs_5_0\0")?;
        let ps_blob = compile_hlsl(b"ps_main\0", b"ps_5_0\0")?;

        let mut vs = None;
        unsafe { device.CreateVertexShader(blob_bytes(&vs_blob), None, Some(&mut vs)) }
            .map_err(|e| format!("preview VS failed: {e}"))?;
        let vs = vs.ok_or_else(|| "preview VS missing".to_owned())?;

        let mut ps = None;
        unsafe { device.CreatePixelShader(blob_bytes(&ps_blob), None, Some(&mut ps)) }
            .map_err(|e| format!("preview PS failed: {e}"))?;
        let ps = ps.ok_or_else(|| "preview PS missing".to_owned())?;

        let cb_params = create_cbuf(&device, std::mem::size_of::<GlassParamsCbuf>() as u32)?;
        let cb_tiles = create_cbuf(&device, std::mem::size_of::<TileRectsCbuf>() as u32)?;
        let empty_tiles = TileRectsCbuf {
            bounds: [[0.0; 4]; MAX_GPU_TILES],
            meta: [[0.0; 4]; MAX_GPU_TILES],
        };
        write_cbuf(&context, &cb_tiles, &empty_tiles)?;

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
            .map_err(|e| format!("preview sampler failed: {e}"))?;
        let sampler = sampler.ok_or_else(|| "preview sampler missing".to_owned())?;

        let mut blend_desc = D3D11_BLEND_DESC::default();
        blend_desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: false.into(),
            RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            ..Default::default()
        };
        let mut blend_state = None;
        unsafe { device.CreateBlendState(&blend_desc, Some(&mut blend_state)) }
            .map_err(|e| format!("preview blend failed: {e}"))?;
        let blend_state = blend_state.ok_or_else(|| "preview blend missing".to_owned())?;

        let raster_desc = D3D11_RASTERIZER_DESC {
            FillMode: D3D11_FILL_SOLID,
            CullMode: D3D11_CULL_NONE,
            DepthClipEnable: true.into(),
            ..Default::default()
        };
        let mut raster_state = None;
        unsafe { device.CreateRasterizerState(&raster_desc, Some(&mut raster_state)) }
            .map_err(|e| format!("preview raster failed: {e}"))?;
        let raster_state = raster_state.ok_or_else(|| "preview raster missing".to_owned())?;

        let tex_desc = D3D11_TEXTURE2D_DESC {
            Width: PREVIEW_W,
            Height: PREVIEW_H,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let init_data = D3D11_SUBRESOURCE_DATA {
            pSysMem: base_bgra.as_ptr().cast(),
            SysMemPitch: PREVIEW_W * 4,
            SysMemSlicePitch: 0,
        };
        let mut desktop_tex = None;
        unsafe { device.CreateTexture2D(&tex_desc, Some(&init_data), Some(&mut desktop_tex)) }
            .map_err(|e| format!("preview src tex failed: {e}"))?;
        let desktop_tex = desktop_tex.ok_or_else(|| "preview src tex missing".to_owned())?;
        let mut desktop_srv = None;
        unsafe { device.CreateShaderResourceView(&desktop_tex, None, Some(&mut desktop_srv)) }
            .map_err(|e| format!("preview srv failed: {e}"))?;
        let desktop_srv = desktop_srv.ok_or_else(|| "preview srv missing".to_owned())?;

        let rt_desc = D3D11_TEXTURE2D_DESC {
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            ..tex_desc
        };
        let mut rt_tex = None;
        unsafe { device.CreateTexture2D(&rt_desc, None, Some(&mut rt_tex)) }
            .map_err(|e| format!("preview rt tex failed: {e}"))?;
        let rt_tex = rt_tex.ok_or_else(|| "preview rt tex missing".to_owned())?;
        let mut rtv = None;
        unsafe { device.CreateRenderTargetView(&rt_tex, None, Some(&mut rtv)) }
            .map_err(|e| format!("preview rtv failed: {e}"))?;
        let rtv = rtv.ok_or_else(|| "preview rtv missing".to_owned())?;

        let staging_desc = D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..tex_desc
        };
        let mut staging_tex = None;
        unsafe { device.CreateTexture2D(&staging_desc, None, Some(&mut staging_tex)) }
            .map_err(|e| format!("preview staging tex failed: {e}"))?;
        let staging_tex = staging_tex.ok_or_else(|| "preview staging tex missing".to_owned())?;

        Ok(Self {
            context,
            vs,
            ps,
            cb_params,
            cb_tiles,
            sampler,
            blend_state,
            raster_state,
            desktop_srv,
            rt_tex,
            rtv,
            staging_tex,
        })
    }

    fn render(&mut self, stack: &GlassFilterStack) -> Result<Vec<u8>, String> {
        let c = stack.compile(1.0);
        let params = GlassParamsCbuf {
            panel_rect: [0.0, 0.0, PREVIEW_W as f32, PREVIEW_H as f32],
            monitor_info: [0.0, 0.0, PREVIEW_W as f32, PREVIEW_H as f32],
            optical1: [
                c.corner_radius_px.max(0.0),
                c.bevel_px.max(4.0),
                c.refraction.max(0.0),
                c.dispersion.max(0.0),
            ],
            optical2: [
                c.blur_sigma_px.max(0.0),
                c.glare_intensity.max(0.0),
                0.0,
                0.0,
            ],
            tint_color: [c.tint_rgb[0], c.tint_rgb[1], c.tint_rgb[2], c.tint_opacity],
            tile_optical1: [0.0; 4],
            tile_optical2: [0.0, 0.0, 0.5, 0.0],
            motion_info: [0.0, 1.0, 1.0, 0.0],
            drag_bounds: [0.0; 4],
            drag_params: [0.0; 4],
            flow_params: [0.0; 4],
            flow_wave: [0.0; 4],
            mask_params: [
                c.corner_mask.shader_code(),
                c.dimming,
                c.vignette,
                c.curve_active,
            ],
            basic_color1: [
                c.screen_rgb[0],
                c.screen_rgb[1],
                c.screen_rgb[2],
                c.screen_opacity,
            ],
            basic_color2: [c.saturation, c.contrast, c.temperature, c.mist_amount],
            surface_fx: [
                c.mist_softness,
                c.scratch_amount,
                c.scratch_density,
                c.scratch_angle_rad,
            ],
            look_weights1: c.look_weights_1,
            look_weights2: [
                c.look_weights_2[0],
                c.look_weights_2[1],
                c.screen_tolerance,
                0.0,
            ],
            vol_mosaic: [
                c.mosaic_strength,
                c.mosaic_cell_px,
                c.mosaic_bevel_ratio,
                c.mosaic_refraction,
            ],
            vol_pebble: [
                c.pebble_strength,
                c.pebble_scale_px,
                c.pebble_depth,
                c.pebble_smoothness,
            ],
            vol_lens: [
                c.lens_strength,
                c.lens_curvature,
                c.lens_center_x,
                c.lens_center_y,
            ],
            curve_master: [
                c.curve_master[1],
                c.curve_master[2],
                c.curve_master[3],
                c.curve_master[4],
            ],
            curve_meta: [c.curve_master[0], c.curve_r[0], c.curve_g[0], c.curve_b[0]],
            curve_r: [c.curve_r[1], c.curve_r[2], c.curve_r[3], c.curve_r[4]],
            curve_g: [c.curve_g[1], c.curve_g[2], c.curve_g[3], c.curve_g[4]],
            curve_b: [c.curve_b[1], c.curve_b[2], c.curve_b[3], c.curve_b[4]],
        };
        write_cbuf(&self.context, &self.cb_params, &params)?;

        let vp = D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: PREVIEW_W as f32,
            Height: PREVIEW_H as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        unsafe {
            self.context
                .OMSetRenderTargets(Some(&[Some(self.rtv.clone())]), None);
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
                .PSSetShaderResources(0, Some(&[Some(self.desktop_srv.clone())]));
            self.context
                .PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            self.context.Draw(3, 0);
            self.context.PSSetShaderResources(0, Some(&[None]));
            self.context.OMSetRenderTargets(None, None);
            self.context.CopyResource(&self.staging_tex, &self.rt_tex);

            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&self.staging_tex, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .map_err(|e| format!("preview map failed: {e}"))?;
            let row_bytes = (PREVIEW_W * 4) as usize;
            let mut out = vec![0_u8; row_bytes * PREVIEW_H as usize];
            let src_ptr = mapped.pData.cast::<u8>();
            let pitch = mapped.RowPitch as usize;
            for y in 0..PREVIEW_H as usize {
                ptr::copy_nonoverlapping(
                    src_ptr.add(y * pitch),
                    out.as_mut_ptr().add(y * row_bytes),
                    row_bytes,
                );
            }
            self.context.Unmap(&self.staging_tex, 0);
            Ok(out)
        }
    }
}

fn create_d3d_device() -> Result<(ID3D11Device, ID3D11DeviceContext), String> {
    let levels: [D3D_FEATURE_LEVEL; 2] = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
    for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        let mut device = None;
        let mut context = None;
        let hr = unsafe {
            D3D11CreateDevice(
                None,
                driver,
                windows::Win32::Foundation::HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        };
        if hr.is_ok()
            && let (Some(d), Some(c)) = (device, context)
        {
            return Ok((d, c));
        }
    }
    Err("无法创建离屏 D3D11 预览设备".to_owned())
}

fn create_cbuf(device: &ID3D11Device, byte_width: u32) -> Result<ID3D11Buffer, String> {
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: byte_width,
        Usage: D3D11_USAGE_DYNAMIC,
        BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
        CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
        ..Default::default()
    };
    let mut buf = None;
    unsafe { device.CreateBuffer(&desc, None, Some(&mut buf)) }
        .map_err(|e| format!("preview cbuf failed: {e}"))?;
    buf.ok_or_else(|| "preview cbuf missing".to_owned())
}

fn write_cbuf<T: Copy>(
    context: &ID3D11DeviceContext,
    buf: &ID3D11Buffer,
    val: &T,
) -> Result<(), String> {
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    unsafe { context.Map(buf, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped)) }
        .map_err(|e| format!("preview cbuf map failed: {e}"))?;
    unsafe {
        ptr::copy_nonoverlapping(
            (val as *const T).cast::<u8>(),
            mapped.pData.cast::<u8>(),
            std::mem::size_of::<T>(),
        );
        context.Unmap(buf, 0);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_shader_previews_split_2_to_1_and_preserve_original_right_third() {
        let base = base_landscape_bgra();
        assert_eq!(base.len(), (PREVIEW_W * PREVIEW_H * 4) as usize);

        for kind in GlassFilterKind::ALL {
            let preview = render_filter_preview_bgra(kind);
            assert_eq!(preview.len(), base.len(), "size mismatch for {kind:?}");

            // Left 2/3 (excluding divider edge) must visually reflect the real HLSL shader.
            let mut left_diff = 0usize;
            for y in 4..(PREVIEW_H - 4) {
                for x in 4..(SPLIT_X - 2) {
                    let idx = (y as usize * PREVIEW_W as usize + x as usize) * 4;
                    if preview[idx..idx + 3] != base[idx..idx + 3] {
                        left_diff += 1;
                    }
                }
            }
            assert!(
                left_diff > 100,
                "expected real shader preview change on left 2/3 for {kind:?}, got {left_diff} px"
            );

            // Right 1/3 (after divider line at SPLIT_X) must match the original backdrop verbatim.
            let sample_idx =
                ((PREVIEW_H / 2) as usize * PREVIEW_W as usize + (SPLIT_X + 20) as usize) * 4;
            assert_eq!(
                &preview[sample_idx..sample_idx + 3],
                &base[sample_idx..sample_idx + 3],
                "right 1/3 original altered for {kind:?}"
            );
        }
    }

    #[test]
    fn cover_src_rect_crops_without_stretching() {
        // Portrait destination inside landscape source crops left/right symmetrically.
        let r = cover_src_rect(480.0, 300.0, 68.0, 112.0);
        let src_ratio = (r.right - r.left) / (r.bottom - r.top);
        let dst_ratio = 68.0 / 112.0;
        assert!((src_ratio - dst_ratio).abs() < 0.01);
        assert!(r.left > 100.0 && r.right < 380.0);
    }
}
