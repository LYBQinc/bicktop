use super::*;

pub(super) const MAX_RECYCLED_FRAME_BYTES: usize = 64 * 1024 * 1024;
const MAX_CACHED_ICON_BITMAPS: usize = 512;
const MAX_CACHED_GLASS_TILE_OVERLAYS: usize = 64;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) struct GlassOverlayKey {
    pub w: u32,
    pub h: u32,
    pub r_q: u16,
    pub bevel_q: u16,
    pub disp_q: u16,
    pub glare_q: u16,
    pub is_tile: bool,
}

thread_local! {
    pub(super) static RENDER_CACHE: RefCell<Option<RenderCache>> = const { RefCell::new(None) };
}

pub(crate) struct RenderResources {
    pub(super) factory: ID2D1Factory,
    pub(super) solid: ID2D1SolidColorBrush,
    pub(super) left_bg: ID2D1LinearGradientBrush,
    pub(super) hover_spotlight: ID2D1RadialGradientBrush,
    pub(super) hover_layer: ID2D1Layer,
    pub(super) start_layer: ID2D1Layer,
    pub(super) window_mask_layer: ID2D1Layer,
    pub(super) flow_mask_layer: ID2D1Layer,
    pub(super) window_mask_geom: RefCell<Option<(u32, u32, u32, ID2D1RoundedRectangleGeometry)>>,
    pub(super) icon_bitmaps: RefCell<HashMap<u64, ID2D1Bitmap>>,
    pub(super) glass_panel_overlay: RefCell<Option<(GlassOverlayKey, ID2D1Bitmap)>>,
    pub(super) glass_tile_overlays: RefCell<HashMap<GlassOverlayKey, ID2D1Bitmap>>,
    pub(super) wallpaper_bitmap: Option<(u64, ID2D1Bitmap)>,
}

impl RenderResources {
    pub(crate) fn new(target: &ID2D1RenderTarget, height: u32) -> Result<Self, String> {
        let initial = color(0, 0, 0);
        // SAFETY: `target` is live and `initial` is a valid color value.
        let solid = unsafe { target.CreateSolidColorBrush(&initial, None) }
            .map_err(|error| format!("创建 Direct2D 实色画刷失败：{error}"))?;
        let left_bg = gradient_brush(target, BG_LEFT_TOP, BG_LEFT_BOTTOM, height as f32)?;
        // SAFETY: The render target is live and exposes its factory.
        let factory = unsafe { target.GetFactory() }
            .map_err(|error| format!("读取 Direct2D 工厂失败：{error}"))?;
        let spotlight_stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: color(255, 255, 255),
            },
            D2D1_GRADIENT_STOP {
                position: 0.35,
                color: fade(color(255, 255, 255), 0.46),
            },
            D2D1_GRADIENT_STOP {
                position: 0.70,
                color: fade(color(255, 255, 255), 0.12),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: fade(color(255, 255, 255), 0.0),
            },
        ];
        // SAFETY: The stops are contiguous and belong to this target.
        let spotlight_collection = unsafe {
            target.CreateGradientStopCollection(
                &spotlight_stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )
        }
        .map_err(|error| format!("创建悬停光斑渐变失败：{error}"))?;
        let spotlight_properties = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
            center: Vector2::new(0.0, 0.0),
            gradientOriginOffset: Vector2::new(0.0, 0.0),
            radiusX: 1.0,
            radiusY: 1.0,
        };
        // SAFETY: Properties and stop collection belong to the same live target.
        let hover_spotlight = unsafe {
            target.CreateRadialGradientBrush(&spotlight_properties, None, &spotlight_collection)
        }
        .map_err(|error| format!("创建悬停光斑画刷失败：{error}"))?;
        // SAFETY: Target-sized layers are owned by this single-threaded target.
        let hover_layer = unsafe { target.CreateLayer(None) }
            .map_err(|error| format!("创建磁贴裁剪图层失败：{error}"))?;
        let start_layer = unsafe { target.CreateLayer(None) }
            .map_err(|error| format!("创建开始模式动画图层失败：{error}"))?;
        let window_mask_layer = unsafe { target.CreateLayer(None) }
            .map_err(|error| format!("创建窗口圆角遮罩图层失败：{error}"))?;
        let flow_mask_layer = unsafe { target.CreateLayer(None) }
            .map_err(|error| format!("创建流入动画遮罩图层失败：{error}"))?;
        Ok(Self {
            factory,
            solid,
            left_bg,
            hover_spotlight,
            hover_layer,
            start_layer,
            window_mask_layer,
            flow_mask_layer,
            window_mask_geom: RefCell::new(None),
            icon_bitmaps: RefCell::new(HashMap::new()),
            glass_panel_overlay: RefCell::new(None),
            glass_tile_overlays: RefCell::new(HashMap::new()),
            wallpaper_bitmap: None,
        })
    }

    pub(super) fn get_or_create_glass_overlay(
        &self,
        target: &ID2D1RenderTarget,
        key: GlassOverlayKey,
        builder: impl FnOnce() -> Vec<u8>,
    ) -> Result<ID2D1Bitmap, String> {
        if key.is_tile {
            if let Some(bmp) = self.glass_tile_overlays.borrow().get(&key) {
                return Ok(bmp.clone());
            }
        } else if let Some((k, bmp)) = self.glass_panel_overlay.borrow().as_ref()
            && *k == key
        {
            return Ok(bmp.clone());
        }
        let pixels = builder();
        let properties = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let bitmap = unsafe {
            target.CreateBitmap(
                D2D_SIZE_U {
                    width: key.w.max(1),
                    height: key.h.max(1),
                },
                Some(pixels.as_ptr().cast()),
                key.w.max(1).saturating_mul(4),
                &properties,
            )
        }
        .map_err(|error| format!("创建液态玻璃光学边缘位图失败：{error}"))?;
        if key.is_tile {
            let mut map = self.glass_tile_overlays.borrow_mut();
            if map.len() >= MAX_CACHED_GLASS_TILE_OVERLAYS {
                map.clear();
            }
            map.insert(key, bitmap.clone());
        } else {
            *self.glass_panel_overlay.borrow_mut() = Some((key, bitmap.clone()));
        }
        Ok(bitmap)
    }

    pub(crate) fn resize_height(
        &mut self,
        target: &ID2D1RenderTarget,
        height: u32,
    ) -> Result<(), String> {
        self.left_bg = gradient_brush(target, BG_LEFT_TOP, BG_LEFT_BOTTOM, height as f32)?;
        *self.window_mask_geom.borrow_mut() = None;
        Ok(())
    }

    pub(super) fn get_or_create_icon_bitmap(
        &self,
        target: &ID2D1RenderTarget,
        image: &IconPixels,
    ) -> Result<ID2D1Bitmap, String> {
        let cache_id = image.cache_id;
        if cache_id != 0
            && let Some(cached) = self.icon_bitmaps.borrow().get(&cache_id)
        {
            return Ok(cached.clone());
        }
        let properties = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let size = D2D_SIZE_U {
            width: image.width,
            height: image.height,
        };
        let pitch = image.width.saturating_mul(4);
        // SAFETY: `image` contains `width * height * 4` premultiplied BGRA bytes.
        let bitmap = unsafe {
            target.CreateBitmap(size, Some(image.pixels.as_ptr().cast()), pitch, &properties)
        }
        .map_err(|error| format!("创建 Direct2D 图标位图失败：{error}"))?;
        if cache_id != 0 {
            let mut map = self.icon_bitmaps.borrow_mut();
            if map.len() >= MAX_CACHED_ICON_BITMAPS {
                map.clear();
            }
            map.insert(cache_id, bitmap.clone());
        }
        Ok(bitmap)
    }

    pub(super) fn window_mask_geometry(
        &self,
        width: u32,
        height: u32,
        radius_px: f32,
    ) -> Result<ID2D1RoundedRectangleGeometry, String> {
        let radius = radius_px.clamp(0.0, width.min(height) as f32 * 0.5);
        let key = (width, height, radius.to_bits());
        if let Some((w, h, r, geom)) = self.window_mask_geom.borrow().as_ref()
            && (*w, *h, *r) == key
        {
            return Ok(geom.clone());
        }
        let rounded = D2D1_ROUNDED_RECT {
            rect: rect(0.0, 0.0, width as f32, height as f32),
            radiusX: radius,
            radiusY: radius,
        };
        // SAFETY: Factory is live and `rounded` has finite bounds.
        let geom = unsafe { self.factory.CreateRoundedRectangleGeometry(&rounded) }
            .map_err(|error| format!("创建窗口圆角几何体失败：{error}"))?;
        *self.window_mask_geom.borrow_mut() = Some((key.0, key.1, key.2, geom.clone()));
        Ok(geom)
    }

    pub(crate) fn sync_wallpaper(
        &mut self,
        target: &ID2D1RenderTarget,
        model: &RenderModel<'_>,
    ) -> Result<(), String> {
        let Some(background) = model
            .wallpaper
            .as_deref()
            .filter(|_| !model.system_material)
        else {
            self.wallpaper_bitmap = None;
            return Ok(());
        };
        if self
            .wallpaper_bitmap
            .as_ref()
            .is_some_and(|(generation, _)| *generation == background.generation)
        {
            return Ok(());
        }
        let properties = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        // SAFETY: The pixel buffer is tightly packed BGRA and stays live for CreateBitmap.
        let bitmap = unsafe {
            target.CreateBitmap(
                D2D_SIZE_U {
                    width: background.width,
                    height: background.height,
                },
                Some(background.pixels.as_ptr().cast()),
                background.width.saturating_mul(4),
                &properties,
            )
        }
        .map_err(|error| format!("上传壁纸背景失败：{error}"))?;
        self.wallpaper_bitmap = Some((background.generation, bitmap));
        Ok(())
    }
}

pub(super) struct RenderCache {
    pub(super) surface: RenderSurface,
    pub(super) text: TextRenderer,
    pub(super) resources: RenderResources,
    pub(super) recycled_pixels: Vec<u8>,
    // Declared last so device resources drop before the COM apartment reference.
    _com: ComGuard,
}

impl RenderCache {
    pub(super) fn new(width: u32, height: u32) -> Result<Self, String> {
        let com = ComGuard::new();
        let surface = RenderSurface::new(width, height)?;
        let text = TextRenderer::new()?;
        let resources = RenderResources::new(surface.target(), height)?;
        Ok(Self {
            surface,
            text,
            resources,
            recycled_pixels: Vec::new(),
            _com: com,
        })
    }
}

pub(crate) fn shutdown_render_cache() {
    RENDER_CACHE.with(|slot| {
        *slot.borrow_mut() = None;
    });
}
