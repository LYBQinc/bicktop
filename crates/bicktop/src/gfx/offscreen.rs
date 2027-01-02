use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
#[cfg(test)]
use std::path::PathBuf;
use std::ptr;

use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, HGLOBAL};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
    GUID_WICPixelFormat32bppPBGRA, IWICBitmapEncoder, IWICBitmapFrameEncode, IWICFormatConverter,
    IWICImagingFactory, IWICPalette, WICBitmapDitherTypeNone, WICBitmapEncoderNoCache,
    WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::StructuredStorage::{
    CreateStreamOnHGlobal, GetHGlobalFromStream, IPropertyBag2,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, STREAM_SEEK_CUR};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::core::PCWSTR;

use crate::gfx::ComGuard;
use crate::gfx::d2d::BGRA_BYTES_PER_PIXEL;
use crate::render::Frame;

#[derive(Clone, Debug)]
pub struct PngReadback {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl PngReadback {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0 || self.pixels.is_empty()
    }
}

/// Writes a complete BGRA frame as a PNG using the Windows Imaging Component.
pub fn write_png(frame: &Frame, path: &Path) -> Result<(), String> {
    if path.as_os_str().is_empty() {
        return Err("PNG 输出路径为空".to_owned());
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|error| format!("创建 PNG 父目录 {} 失败：{error}", parent.display()))?;
    }

    let _com = ComGuard::new();
    let factory = imaging_factory()?;
    let width = frame.width();
    let height = frame.height();
    let stride = u32::try_from(width as usize * BGRA_BYTES_PER_PIXEL)
        .map_err(|_| format!("PNG 行跨度溢出：{width}"))?;

    // SAFETY: `frame.pixels()` is a live slice of exactly stride * height
    // bytes and the pixel format GUID matches its 32-bit BGRA layout.
    let bitmap = unsafe {
        factory.CreateBitmapFromMemory(
            width,
            height,
            &GUID_WICPixelFormat32bppPBGRA,
            stride,
            frame.pixels(),
        )
    }
    .map_err(|error| format!("创建 PNG 源位图失败：{error}"))?;

    // SAFETY: COM has been initialized and the factory is live.
    let stream = unsafe { factory.CreateStream() }
        .map_err(|error| format!("创建 PNG 输出流失败：{error}"))?;
    let wide_path = null_terminated_path(path);
    // SAFETY: The path is NUL-terminated UTF-16 and the stream is uninitialized.
    unsafe {
        stream
            .InitializeFromFilename(PCWSTR(wide_path.as_ptr()), GENERIC_WRITE.0)
            .map_err(|error| format!("打开 PNG 输出文件 {} 失败：{error}", path.display()))?;
    }

    // SAFETY: Both PNG container and pixel-format GUIDs are static.
    let encoder: IWICBitmapEncoder =
        // SAFETY: Both PNG container and pixel-format GUIDs are static.
        unsafe { factory.CreateEncoder(&GUID_ContainerFormatPng, ptr::null()) }
            .map_err(|error| format!("创建 PNG 编码器失败：{error}"))?;
    // SAFETY: `stream` remains live until the encoder is committed below.
    unsafe { encoder.Initialize(&stream, WICBitmapEncoderNoCache) }
        .map_err(|error| format!("初始化 PNG 编码器失败：{error}"))?;

    let mut frame_encoder: Option<IWICBitmapFrameEncode> = None;
    let mut property_bag: Option<IPropertyBag2> = None;
    // SAFETY: Both out pointers are valid and optional values are initialized.
    unsafe { encoder.CreateNewFrame(&mut frame_encoder, &mut property_bag) }
        .map_err(|error| format!("创建 PNG 帧失败：{error}"))?;
    let frame_encoder = frame_encoder.ok_or_else(|| "WIC 未返回 PNG 帧编码器".to_owned())?;
    // SAFETY: A null property bag selects encoder defaults.
    unsafe { frame_encoder.Initialize(None::<&IPropertyBag2>) }
        .map_err(|error| format!("初始化 PNG 帧失败：{error}"))?;
    // SAFETY: The frame encoder is live and accepts the explicit dimensions.
    unsafe {
        frame_encoder
            .SetSize(width, height)
            .map_err(|error| format!("设置 PNG 尺寸失败：{error}"))?;
        frame_encoder
            .SetResolution(96.0, 96.0)
            .map_err(|error| format!("设置 PNG DPI 失败：{error}"))?;
    }
    let mut pixel_format = GUID_WICPixelFormat32bppPBGRA;
    // SAFETY: `pixel_format` is a valid in/out GUID for the selected WIC format.
    unsafe { frame_encoder.SetPixelFormat(&mut pixel_format) }
        .map_err(|error| format!("设置 PNG 像素格式失败：{error}"))?;
    // SAFETY: Source bitmap dimensions and pixel format match the frame.
    unsafe { frame_encoder.WriteSource(&bitmap, ptr::null()) }
        .map_err(|error| format!("写入 PNG 像素失败：{error}"))?;
    // SAFETY: Called exactly once on the live frame encoder.
    unsafe { frame_encoder.Commit() }.map_err(|error| format!("提交 PNG 帧失败：{error}"))?;
    // SAFETY: Called once after every frame was committed and the stream is live.
    unsafe { encoder.Commit() }.map_err(|error| format!("提交 PNG 文件失败：{error}"))?;

    drop(frame_encoder);
    drop(encoder);
    drop(stream);
    drop(bitmap);

    let readback = read_png(path)?;
    if readback.width != width || readback.height != height || readback.is_empty() {
        return Err(format!(
            "PNG 回读校验失败：期望 {width}x{height}，实际 {}x{}",
            readback.width, readback.height
        ));
    }
    Ok(())
}

/// Encodes straight 32-bit BGRA pixels as in-memory PNG bytes via WIC.
pub fn encode_png_bytes(width: u32, height: u32, bgra: &[u8]) -> Result<Vec<u8>, String> {
    let stride = u32::try_from(width as usize * BGRA_BYTES_PER_PIXEL)
        .map_err(|_| format!("PNG 行跨度溢出：{width}"))?;
    let expected = (stride as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| format!("PNG 缓冲区大小溢出：{width}x{height}"))?;
    if bgra.len() < expected {
        return Err(format!(
            "PNG 输入像素不足：期望 {expected}，实际 {}",
            bgra.len()
        ));
    }

    let _com = ComGuard::new();
    let factory = imaging_factory()?;
    // SAFETY: `bgra` has at least `stride * height` bytes in 32-bit BGRA layout.
    let bitmap = unsafe {
        factory.CreateBitmapFromMemory(
            width,
            height,
            &GUID_WICPixelFormat32bppBGRA,
            stride,
            &bgra[..expected],
        )
    }
    .map_err(|error| format!("创建 PNG 源位图失败：{error}"))?;

    // SAFETY: Passing default HGLOBAL allocates a movable memory block owned by the stream.
    let stream = unsafe { CreateStreamOnHGlobal(HGLOBAL::default(), true) }
        .map_err(|error| format!("创建内存 PNG 流失败：{error}"))?;
    // SAFETY: Static PNG container GUID and live factory.
    let encoder: IWICBitmapEncoder =
        unsafe { factory.CreateEncoder(&GUID_ContainerFormatPng, ptr::null()) }
            .map_err(|error| format!("创建 PNG 编码器失败：{error}"))?;
    // SAFETY: `stream` stays alive until `encoder` is dropped.
    unsafe { encoder.Initialize(&stream, WICBitmapEncoderNoCache) }
        .map_err(|error| format!("初始化 PNG 编码器失败：{error}"))?;

    let mut frame_encoder: Option<IWICBitmapFrameEncode> = None;
    let mut property_bag: Option<IPropertyBag2> = None;
    unsafe { encoder.CreateNewFrame(&mut frame_encoder, &mut property_bag) }
        .map_err(|error| format!("创建 PNG 帧失败：{error}"))?;
    let frame_encoder = frame_encoder.ok_or_else(|| "WIC 未返回 PNG 帧编码器".to_owned())?;
    unsafe { frame_encoder.Initialize(None::<&IPropertyBag2>) }
        .map_err(|error| format!("初始化 PNG 帧失败：{error}"))?;
    unsafe {
        frame_encoder
            .SetSize(width, height)
            .map_err(|error| format!("设置 PNG 尺寸失败：{error}"))?;
        frame_encoder
            .SetResolution(96.0, 96.0)
            .map_err(|error| format!("设置 PNG DPI 失败：{error}"))?;
    }
    let mut pixel_format = GUID_WICPixelFormat32bppBGRA;
    unsafe { frame_encoder.SetPixelFormat(&mut pixel_format) }
        .map_err(|error| format!("设置 PNG 像素格式失败：{error}"))?;
    unsafe { frame_encoder.WriteSource(&bitmap, ptr::null()) }
        .map_err(|error| format!("写入 PNG 像素失败：{error}"))?;
    unsafe { frame_encoder.Commit() }.map_err(|error| format!("提交 PNG 帧失败：{error}"))?;
    unsafe { encoder.Commit() }.map_err(|error| format!("提交 PNG 文件失败：{error}"))?;

    let mut written_pos = 0_u64;
    unsafe { stream.Seek(0, STREAM_SEEK_CUR, Some(&mut written_pos)) }
        .map_err(|error| format!("读取 PNG 流长度失败：{error}"))?;
    let hglobal = unsafe { GetHGlobalFromStream(&stream) }
        .map_err(|error| format!("获取 PNG 内存句柄失败：{error}"))?;
    let alloc_size = unsafe { GlobalSize(hglobal) };
    let copy_len = usize::try_from(written_pos)
        .map_err(|_| "PNG 流长度超出平台范围".to_owned())?
        .min(alloc_size);
    if copy_len == 0 {
        return Err("PNG 编码输出为空".to_owned());
    }
    let ptr = unsafe { GlobalLock(hglobal) } as *const u8;
    if ptr.is_null() {
        return Err("锁定 PNG 内存句柄失败".to_owned());
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, copy_len) }.to_vec();
    let _ = unsafe { GlobalUnlock(hglobal) };
    Ok(bytes)
}

/// Decodes a PNG through WIC and returns its size plus 32-bit PBGRA pixels.
pub fn read_png(path: &Path) -> Result<PngReadback, String> {
    let _com = ComGuard::new();
    let factory = imaging_factory()?;
    let wide_path = null_terminated_path(path);
    // SAFETY: The path is NUL-terminated and `factory` is live.
    let decoder = unsafe {
        factory.CreateDecoderFromFilename(
            PCWSTR(wide_path.as_ptr()),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnLoad,
        )
    }
    .map_err(|error| format!("打开 PNG 回读解码器 {} 失败：{error}", path.display()))?;

    // SAFETY: A valid empty PNG has at least frame zero.
    let decoded =
        // SAFETY: The decoder is live and a valid empty PNG has at least frame zero.
        unsafe { decoder.GetFrame(0) }.map_err(|error| format!("读取 PNG 帧失败：{error}"))?;
    let mut width = 0_u32;
    let mut height = 0_u32;
    // SAFETY: Both pointers are valid size outputs.
    unsafe { decoded.GetSize(&mut width, &mut height) }
        .map_err(|error| format!("读取 PNG 尺寸失败：{error}"))?;

    // SAFETY: The factory is live and no source object is required yet.
    let converter: IWICFormatConverter = unsafe { factory.CreateFormatConverter() }
        .map_err(|error| format!("创建 PNG 回读格式转换器失败：{error}"))?;
    // SAFETY: Source frame and converter are live; the destination format is a
    // static 32-bit premultiplied BGRA GUID.
    unsafe {
        converter
            .Initialize(
                &decoded,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None::<&IWICPalette>,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .map_err(|error| format!("初始化 PNG 回读转换器失败：{error}"))?;
    }

    let row_bytes = (width as usize)
        .checked_mul(BGRA_BYTES_PER_PIXEL)
        .ok_or_else(|| format!("PNG 回读行跨度溢出：{width}"))?;
    let byte_len = row_bytes
        .checked_mul(height as usize)
        .ok_or_else(|| format!("PNG 回读尺寸溢出：{width}x{height}"))?;
    let stride = u32::try_from(row_bytes)
        .map_err(|_| format!("PNG 回读行跨度超出 WIC 限制：{row_bytes}"))?;
    let mut pixels = vec![0_u8; byte_len];
    // SAFETY: `pixels` is sized for the full decoded frame.
    unsafe { converter.CopyPixels(ptr::null(), stride, &mut pixels) }
        .map_err(|error| format!("复制 PNG 回读像素失败：{error}"))?;

    Ok(PngReadback {
        width,
        height,
        pixels,
    })
}

fn imaging_factory() -> Result<IWICImagingFactory, String> {
    // SAFETY: COM is initialized by ComGuard and the class/interface GUIDs are
    // static WIC definitions.
    unsafe {
        CoCreateInstance(
            &CLSID_WICImagingFactory,
            None::<&windows::core::IUnknown>,
            CLSCTX_INPROC_SERVER,
        )
    }
    .map_err(|error| format!("创建 WIC 工厂失败：{error}"))
}

fn null_terminated_path(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

#[must_use]
#[cfg(test)]
pub fn unique_temp_png(label: &str) -> PathBuf {
    let current = std::thread::current();
    let thread = current.name().unwrap_or("thread");
    let thread: String = thread
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '-'
            }
        })
        .collect();
    std::env::temp_dir().join(format!(
        "bicktop-{label}-{}-{}.png",
        std::process::id(),
        thread
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wic_png_round_trip_preserves_dimensions_and_pixels() {
        let frame = Frame::spike_pattern(96, 64).expect("frame");
        let expected = frame.pixels().to_vec();
        let path = unique_temp_png("wic-round-trip");
        write_png(&frame, &path).expect("write png");
        let decoded = read_png(&path).expect("read png");
        let _ = fs::remove_file(&path);
        assert_eq!((decoded.width, decoded.height), (96, 64));
        assert_eq!(decoded.pixels, expected);
    }
}
