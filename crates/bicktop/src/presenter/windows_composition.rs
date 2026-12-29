use std::cell::{Cell, RefCell};
use std::sync::Mutex;

use bicktop_core::StartAnimation;
use windows::Foundation::Numerics::{Matrix3x2, Vector2, Vector3};
use windows::Foundation::{PropertyValue, Size, TypedEventHandler};
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource};
use windows::System::DispatcherQueueController;
use windows::UI::Color;
use windows::UI::Composition::{
    AnimationStopBehavior, CompositionBackdropBrush, CompositionBatchCompletedEventArgs,
    CompositionBatchTypes, CompositionBrush, CompositionDrawingSurface,
    CompositionEffectSourceParameter, CompositionGraphicsDevice, CompositionScopedBatch,
    CompositionSurfaceBrush, Compositor, ContainerVisual, Desktop::DesktopWindowTarget, DropShadow,
    SpriteVisual,
};
use windows::Win32::Foundation::{E_INVALIDARG, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_BORDER_MODE_HARD, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1DisplacementMap, CLSID_D2D1GaussianBlur, D2D1_CHANNEL_SELECTOR_G,
    D2D1_CHANNEL_SELECTOR_R, D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED, D2D1_ROUNDED_RECT,
    ID2D1DeviceContext,
};
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11DeviceContext};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute};
use windows::Win32::Graphics::Dxgi::IDXGISwapChain1;
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::WinRT::Composition::{
    ICompositionDrawingSurfaceInterop, ICompositorDesktopInterop, ICompositorInterop,
};
use windows::Win32::System::WinRT::Graphics::Direct2D::{
    GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT, IGraphicsEffectD2D1Interop,
    IGraphicsEffectD2D1Interop_Impl,
};
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{GUID, HSTRING, IUnknown, Interface, Result, implement, s, w};

struct EffectSourcePointer(*mut std::ffi::c_void);

// The COM object owns a counted IGraphicsEffectSource reference. Composition
// calls the effect's methods under its own synchronization and the source is
// agile, so moving the pointer between apartment-safe interface calls is
// valid. Rust's generated Windows interface types do not implement Send/Sync
// in this crate version.
unsafe impl Send for EffectSourcePointer {}
unsafe impl Sync for EffectSourcePointer {}

impl EffectSourcePointer {
    fn new(source: IGraphicsEffectSource) -> Self {
        Self(source.into_raw())
    }

    fn clone_interface(&self) -> Result<IGraphicsEffectSource> {
        // SAFETY: The stored pointer is a live counted reference for the
        // lifetime of this object. ManuallyDrop keeps this borrowing view from
        // releasing that reference; Clone performs the required AddRef.
        let borrowed = std::mem::ManuallyDrop::new(unsafe { IUnknown::from_raw(self.0) });
        borrowed.clone().cast()
    }
}

impl Drop for EffectSourcePointer {
    fn drop(&mut self) {
        // SAFETY: The pointer was produced by IGraphicsEffectSource::into_raw
        // and is released exactly once with this wrapper.
        unsafe {
            drop(IGraphicsEffectSource::from_raw(self.0));
        }
    }
}

/// A Windows Composition effect that blurs the live host backdrop. The effect
/// is consumed by the system compositor; it never reads an app-owned bitmap.
#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct BackdropBlurEffect {
    name: Mutex<HSTRING>,
    source: Mutex<Option<EffectSourcePointer>>,
    sigma: f32,
}

thread_local! {
    static DISPATCHER: RefCell<Option<DispatcherQueueController>> = const { RefCell::new(None) };
}

fn current_thread_dispatcher() -> Result<DispatcherQueueController> {
    DISPATCHER.with(|slot| {
        if let Some(controller) = slot.borrow().as_ref() {
            return Ok(controller.clone());
        }
        let options = DispatcherQueueOptions {
            dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        };
        // SAFETY: The UI thread initialized a single-threaded COM apartment
        // before the presenter is created, and options is fully initialized.
        let controller = unsafe { CreateDispatcherQueueController(options) }?;
        *slot.borrow_mut() = Some(controller.clone());
        Ok(controller)
    })
}

impl windows::Graphics::Effects::IGraphicsEffectSource_Impl for BackdropBlurEffect_Impl {}

impl windows::Graphics::Effects::IGraphicsEffect_Impl for BackdropBlurEffect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        self.name
            .lock()
            .map(|name| name.clone())
            .map_err(|_| windows::core::Error::from(E_INVALIDARG))
    }

    fn SetName(&self, name: &HSTRING) -> Result<()> {
        let mut slot = self
            .name
            .lock()
            .map_err(|_| windows::core::Error::from(E_INVALIDARG))?;
        *slot = name.clone();
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for BackdropBlurEffect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(CLSID_D2D1GaussianBlur)
    }

    fn GetNamedPropertyMapping(
        &self,
        name: &windows::core::PCWSTR,
        index: *mut u32,
        mapping: *mut windows::Win32::System::WinRT::Graphics::Direct2D::GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        // The graph has one property. Win2D's public name is BlurAmount while
        // Direct2D calls it StandardDeviation; accept both and reject unrelated
        // metadata queries so the effect factory can distinguish properties.
        let name = unsafe { name.to_string() }.unwrap_or_default();
        if !matches!(
            name.as_str(),
            "BlurAmount" | "StandardDeviation" | "Optimization" | "BorderMode"
        ) {
            return Err(windows::core::Error::from(E_INVALIDARG));
        }
        if index.is_null() || mapping.is_null() {
            return Err(windows::core::Error::from(E_INVALIDARG));
        }
        // SAFETY: Both pointers were checked above and are supplied by the
        // compositor for the duration of this callback.
        unsafe {
            *index = 0;
            *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
        }
        Ok(())
    }

    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(3)
    }

    fn GetProperty(&self, index: u32) -> Result<windows::Foundation::IPropertyValue> {
        match index {
            0 => PropertyValue::CreateSingle(self.sigma)?.cast(),
            1 => PropertyValue::CreateUInt32(D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED.0 as u32)?
                .cast(),
            2 => PropertyValue::CreateUInt32(D2D1_BORDER_MODE_HARD.0 as u32)?.cast(),
            _ => Err(windows::core::Error::from(E_INVALIDARG)),
        }
    }

    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        if index != 0 {
            return Err(windows::core::Error::from(E_INVALIDARG));
        }
        self.source
            .lock()
            .map_err(|_| windows::core::Error::from(E_INVALIDARG))?
            .as_ref()
            .map(EffectSourcePointer::clone_interface)
            .transpose()?
            .ok_or_else(|| windows::core::Error::from(E_INVALIDARG))
    }

    fn GetSourceCount(&self) -> Result<u32> {
        Ok(1)
    }
}

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct LiquidDisplacementEffect {
    name: Mutex<HSTRING>,
    sources: Mutex<[Option<EffectSourcePointer>; 2]>,
    scale: f32,
}

impl windows::Graphics::Effects::IGraphicsEffectSource_Impl for LiquidDisplacementEffect_Impl {}

impl windows::Graphics::Effects::IGraphicsEffect_Impl for LiquidDisplacementEffect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        self.name
            .lock()
            .map(|name| name.clone())
            .map_err(|_| windows::core::Error::from(E_INVALIDARG))
    }

    fn SetName(&self, name: &HSTRING) -> Result<()> {
        let mut slot = self
            .name
            .lock()
            .map_err(|_| windows::core::Error::from(E_INVALIDARG))?;
        *slot = name.clone();
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for LiquidDisplacementEffect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(CLSID_D2D1DisplacementMap)
    }

    fn GetNamedPropertyMapping(
        &self,
        _name: &windows::core::PCWSTR,
        index: *mut u32,
        mapping: *mut windows::Win32::System::WinRT::Graphics::Direct2D::GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        if index.is_null() || mapping.is_null() {
            return Err(windows::core::Error::from(E_INVALIDARG));
        }
        // SAFETY: Both output pointers come from the live effect factory.
        unsafe {
            *index = 0;
            *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
        }
        Ok(())
    }

    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(3)
    }

    fn GetProperty(&self, index: u32) -> Result<windows::Foundation::IPropertyValue> {
        match index {
            0 => PropertyValue::CreateSingle(self.scale)?.cast(),
            1 => PropertyValue::CreateUInt32(D2D1_CHANNEL_SELECTOR_R.0 as u32)?.cast(),
            2 => PropertyValue::CreateUInt32(D2D1_CHANNEL_SELECTOR_G.0 as u32)?.cast(),
            _ => Err(windows::core::Error::from(E_INVALIDARG)),
        }
    }

    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        let sources = self
            .sources
            .lock()
            .map_err(|_| windows::core::Error::from(E_INVALIDARG))?;
        sources
            .get(index as usize)
            .and_then(Option::as_ref)
            .map(EffectSourcePointer::clone_interface)
            .transpose()?
            .ok_or_else(|| windows::core::Error::from(E_INVALIDARG))
    }

    fn GetSourceCount(&self) -> Result<u32> {
        Ok(2)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowSpec {
    pub blur_radius_px: f32,
    pub corner_radius_px: f32,
    pub opacity: f32,
    pub offset_y: f32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WindowMotionStart {
    Animated,
    Settled,
    Unsupported,
}

pub(super) struct WindowsCompositionSurface {
    _dispatcher: DispatcherQueueController,
    compositor: Compositor,
    d3d_device: ID3D11Device,
    d3d_context: ID3D11DeviceContext,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    backdrop: Option<SpriteVisual>,
    content: SpriteVisual,
    shadow_visual: SpriteVisual,
    drop_shadow: DropShadow,
    graphics_device: CompositionGraphicsDevice,
    shadow_mask_surface: RefCell<Option<CompositionDrawingSurface>>,
    shadow_mask_brush: RefCell<Option<CompositionSurfaceBrush>>,
    shadow_mask_failed_key: Cell<Option<(u32, u32, u32)>>,
    lens: RefCell<Option<super::liquid_lens::LensDisplacementSurface>>,
    pub(super) swap_chain: IDXGISwapChain1,
    hwnd: HWND,
    downlevel_acrylic: bool,
    width: u32,
    height: u32,
    content_offset: Cell<(i32, i32)>,
    shadow_spec: Cell<Option<ShadowSpec>>,
    blur_sigma: Cell<f32>,
    refraction_strength: Cell<f32>,
    corner_radius_px: Cell<f32>,
    last_motion: Cell<Option<(f32, f32, f32)>>,
    active_motion_target: Cell<Option<(f32, f32, f32)>>,
    active_batch: RefCell<Option<CompositionScopedBatch>>,
    active_motion_generation: Cell<u64>,
}

impl WindowsCompositionSurface {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        hwnd: HWND,
        d3d_device: &ID3D11Device,
        d3d_context: &ID3D11DeviceContext,
        swap_chain: IDXGISwapChain1,
        width: u32,
        height: u32,
        material: Option<(f32, f32, f32)>,
        content_offset: (i32, i32),
        shadow: Option<ShadowSpec>,
    ) -> Result<Self> {
        let dispatcher = current_thread_dispatcher()?;
        let force_downlevel = std::env::var_os("BICKTOP_FORCE_DOWNLEVEL_BACKDROP").is_some();
        let host_backdrop_enabled = if material.is_some() && !force_downlevel {
            let enable_host_backdrop = windows::core::BOOL(1);
            unsafe {
                DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_USE_HOSTBACKDROPBRUSH,
                    (&enable_host_backdrop as *const windows::core::BOOL).cast(),
                    std::mem::size_of_val(&enable_host_backdrop) as u32,
                )
            }
            .is_ok()
        } else {
            false
        };
        let downlevel_acrylic = material.is_some() && !host_backdrop_enabled;
        if downlevel_acrylic {
            enable_downlevel_acrylic_backdrop(hwnd);
        }
        let compositor = Compositor::new()?;
        let desktop: ICompositorDesktopInterop = compositor.cast()?;
        let target = unsafe { desktop.CreateDesktopWindowTarget(hwnd, false) }?;
        let interop: ICompositorInterop = compositor.cast()?;
        let source_surface = unsafe { interop.CreateCompositionSurfaceForSwapChain(&swap_chain) }?;
        let content_brush = compositor.CreateSurfaceBrushWithSurface(&source_surface)?;
        let graphics_device = unsafe { interop.CreateGraphicsDevice(d3d_device) }?;

        let (sigma, refraction, material_radius) = material
            .unwrap_or_else(|| (0.0, 0.0, shadow.map_or(0.0, |spec| spec.corner_radius_px)));
        let lens = if refraction > 0.001 {
            super::liquid_lens::LensDisplacementSurface::create(
                &compositor,
                d3d_device,
                d3d_context,
                width,
                height,
                material_radius,
            )
            .ok()
        } else {
            None
        };
        let panel_size = Vector2 {
            x: width as f32,
            y: height as f32,
        };
        let panel_offset = Vector3 {
            x: content_offset.0 as f32,
            y: content_offset.1 as f32,
            z: 0.0,
        };
        let root = compositor.CreateContainerVisual()?;
        root.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;

        let backdrop = if material.is_some() {
            let backdrop = compositor.CreateSpriteVisual()?;
            backdrop.SetSize(panel_size)?;
            backdrop.SetOffset(panel_offset)?;
            let disp_brush = lens.as_ref().map(|l| &l.brush);
            backdrop.SetBrush(&backdrop_material_brush(
                &compositor,
                sigma,
                refraction,
                disp_brush,
            )?)?;
            Some(backdrop)
        } else {
            None
        };
        let content = compositor.CreateSpriteVisual()?;
        content.SetSize(panel_size)?;
        content.SetOffset(panel_offset)?;
        content.SetBrush(&content_brush)?;

        let shadow_visual = compositor.CreateSpriteVisual()?;
        shadow_visual.SetSize(panel_size)?;
        shadow_visual.SetOffset(panel_offset)?;
        let transparent = compositor.CreateColorBrush()?;
        transparent.SetColor(Color {
            A: 0,
            R: 0,
            G: 0,
            B: 0,
        })?;
        shadow_visual.SetBrush(&transparent)?;
        let drop_shadow = compositor.CreateDropShadow()?;
        drop_shadow.SetColor(Color {
            A: 255,
            R: 0,
            G: 0,
            B: 0,
        })?;
        shadow_visual.SetShadow(&drop_shadow)?;
        shadow_visual.SetOpacity(0.0)?;

        let children = root.Children()?;
        children.InsertAtBottom(&shadow_visual)?;
        if let Some(backdrop) = &backdrop {
            children.InsertAbove(backdrop, &shadow_visual)?;
        }
        children.InsertAtTop(&content)?;
        target.SetRoot(&root)?;

        let surface = Self {
            _dispatcher: dispatcher,
            compositor,
            d3d_device: d3d_device.clone(),
            d3d_context: d3d_context.clone(),
            _target: target,
            root,
            backdrop,
            content,
            shadow_visual,
            drop_shadow,
            graphics_device,
            shadow_mask_surface: RefCell::new(None),
            shadow_mask_brush: RefCell::new(None),
            shadow_mask_failed_key: Cell::new(None),
            lens: RefCell::new(lens),
            swap_chain,
            hwnd,
            downlevel_acrylic,
            width,
            height,
            content_offset: Cell::new((i32::MIN, i32::MIN)),
            shadow_spec: Cell::new(None),
            blur_sigma: Cell::new(sigma),
            refraction_strength: Cell::new(refraction),
            corner_radius_px: Cell::new(-1.0),
            last_motion: Cell::new(Some((0.0, 1.0, 1.0))),
            active_motion_target: Cell::new(None),
            active_batch: RefCell::new(None),
            active_motion_generation: Cell::new(0),
        };
        surface.set_content_offset(content_offset.0, content_offset.1);
        surface.set_corner_radius(material_radius);
        surface.configure_shadow(shadow);
        Ok(surface)
    }

    pub(super) fn set_material(&self, sigma: f32, refraction: f32, corner_radius_px: f32) {
        let prev_radius = self.corner_radius_px.get();
        self.set_corner_radius(corner_radius_px);
        let radius_changed = (prev_radius - self.corner_radius_px.get()).abs() > 0.25;
        let wants_lens = refraction > 0.001;
        let needs_lens_rebuild = wants_lens && {
            let guard = self.lens.borrow();
            guard.as_ref().is_none_or(|l| {
                l.width != self.width
                    || l.height != self.height
                    || (l.corner_radius_px - corner_radius_px).abs() > 0.5
            })
        };
        if !radius_changed
            && !needs_lens_rebuild
            && (self.blur_sigma.get() - sigma).abs() <= f32::EPSILON
            && (self.refraction_strength.get() - refraction).abs() <= f32::EPSILON
        {
            return;
        }
        if wants_lens {
            if needs_lens_rebuild {
                let rebuilt = super::liquid_lens::LensDisplacementSurface::create(
                    &self.compositor,
                    &self.d3d_device,
                    &self.d3d_context,
                    self.width,
                    self.height,
                    corner_radius_px,
                )
                .ok();
                *self.lens.borrow_mut() = rebuilt;
            }
        } else {
            *self.lens.borrow_mut() = None;
        }
        let guard = self.lens.borrow();
        let disp_brush = guard.as_ref().map(|l| &l.brush);
        match backdrop_material_brush(&self.compositor, sigma, refraction, disp_brush) {
            Ok(brush) => {
                let updated = self
                    .backdrop
                    .as_ref()
                    .is_some_and(|backdrop| backdrop.SetBrush(&brush).is_ok());
                if updated {
                    self.blur_sigma.set(sigma);
                    self.refraction_strength.set(refraction);
                } else {
                    crate::logging::event("backdrop.blur.update.failed", &[]);
                }
            }
            Err(_) => {
                crate::logging::event("backdrop.blur.effect.failed", &[]);
            }
        }
    }

    pub(super) fn set_content_offset(&self, x: i32, y: i32) {
        if self.content_offset.get() == (x, y) {
            return;
        }
        self.content_offset.set((x, y));
        let offset = Vector3 {
            x: x as f32,
            y: y as f32,
            z: 0.0,
        };
        let _ = self.content.SetOffset(offset);
        let _ = self.shadow_visual.SetOffset(offset);
        if let Some(backdrop) = &self.backdrop {
            let _ = backdrop.SetOffset(offset);
        }
        self.update_center_point();
    }

    fn update_center_point(&self) {
        let (offset_x, offset_y) = self.content_offset.get();
        let _ = self.root.SetCenterPoint(Vector3 {
            x: offset_x as f32 + self.width as f32 * 0.5,
            y: offset_y as f32 + self.height as f32 * 0.5,
            z: 0.0,
        });
    }

    pub(super) fn set_shadow(&self, shadow: Option<ShadowSpec>) {
        self.configure_shadow(shadow);
    }

    fn configure_shadow(&self, spec: Option<ShadowSpec>) {
        let Some(spec) = spec else {
            self.shadow_spec.set(None);
            self.shadow_mask_failed_key.set(None);
            let _ = self.shadow_visual.SetOpacity(0.0);
            return;
        };
        let mask_key = self.shadow_mask_key(spec.corner_radius_px);
        if self.shadow_mask_failed_key.get() == Some(mask_key) {
            self.shadow_spec.set(Some(spec));
            let _ = self.shadow_visual.SetOpacity(0.0);
            return;
        }
        let has_mask = self.shadow_mask_brush.borrow().is_some();
        if has_mask && self.shadow_spec.get() == Some(spec) {
            return;
        }
        let corner_changed = self.shadow_spec.get().is_none_or(|previous| {
            (previous.corner_radius_px - spec.corner_radius_px).abs() > 0.25
        });
        if (corner_changed || !has_mask)
            && let Err(error) = self.rebuild_shadow_mask(spec.corner_radius_px)
        {
            crate::logging::event("shadow.composition.mask.failed", &[]);
            let _ = error;
            self.mark_shadow_mask_failed(spec, mask_key);
            return;
        }
        let mask = self
            .shadow_mask_brush
            .borrow()
            .as_ref()
            .and_then(|brush| brush.cast::<CompositionBrush>().ok());
        let Some(mask) = mask else {
            crate::logging::event("shadow.composition.mask.failed", &[]);
            self.mark_shadow_mask_failed(spec, mask_key);
            return;
        };
        let _ = self.drop_shadow.SetMask(&mask);
        let _ = self.drop_shadow.SetBlurRadius(spec.blur_radius_px.max(0.0));
        let _ = self.drop_shadow.SetOffset(Vector3 {
            x: 0.0,
            y: spec.offset_y,
            z: 0.0,
        });
        let _ = self.drop_shadow.SetOpacity(spec.opacity.clamp(0.0, 1.0));
        let _ = self.shadow_visual.SetOpacity(1.0);
        self.shadow_spec.set(Some(spec));
        self.shadow_mask_failed_key.set(None);
    }

    fn shadow_mask_key(&self, corner_radius_px: f32) -> (u32, u32, u32) {
        let radius = corner_radius_px
            .max(0.0)
            .min(self.width.min(self.height) as f32 * 0.5);
        (self.width, self.height, radius.to_bits())
    }

    fn mark_shadow_mask_failed(&self, spec: ShadowSpec, mask_key: (u32, u32, u32)) {
        *self.shadow_mask_surface.borrow_mut() = None;
        *self.shadow_mask_brush.borrow_mut() = None;
        self.shadow_spec.set(Some(spec));
        self.shadow_mask_failed_key.set(Some(mask_key));
        let _ = self.shadow_visual.SetOpacity(0.0);
    }

    pub(super) fn uses_composition_shadow(&self) -> bool {
        self.shadow_spec.get().is_some() && self.shadow_mask_brush.borrow().is_some()
    }

    fn rebuild_shadow_mask(&self, corner_radius_px: f32) -> Result<()> {
        let surface = self.graphics_device.CreateDrawingSurface(
            Size {
                Width: self.width as f32,
                Height: self.height as f32,
            },
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            DirectXAlphaMode::Premultiplied,
        )?;
        let interop: ICompositionDrawingSurfaceInterop = surface.cast()?;
        let mut update_offset = POINT::default();
        let context: ID2D1DeviceContext = unsafe { interop.BeginDraw(None, &mut update_offset) }?;
        let draw_result = (|| -> Result<()> {
            let transform = Matrix3x2::translation(update_offset.x as f32, update_offset.y as f32);
            // SAFETY: The drawing context belongs to the live composition drawing
            // surface and is only used between BeginDraw and EndDraw.
            unsafe {
                context.SetTransform(&transform);
                context.BeginDraw();
                context.Clear(Some(&D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.0,
                }));
                let brush = context.CreateSolidColorBrush(
                    &D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 1.0,
                    },
                    None,
                )?;
                let radius = corner_radius_px
                    .max(0.0)
                    .min(self.width.min(self.height) as f32 * 0.5);
                let rounded = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: self.width as f32,
                        bottom: self.height as f32,
                    },
                    radiusX: radius,
                    radiusY: radius,
                };
                context.FillRoundedRectangle(&rounded, &brush);
                context.EndDraw(None, None)?;
            }
            Ok(())
        })();
        // SAFETY: Matches BeginDraw above. EndDraw is called even if drawing failed.
        let surface_result = unsafe { interop.EndDraw() };
        draw_result?;
        surface_result?;
        let brush = self.compositor.CreateSurfaceBrushWithSurface(&surface)?;
        *self.shadow_mask_surface.borrow_mut() = Some(surface);
        *self.shadow_mask_brush.borrow_mut() = Some(brush);
        self.shadow_mask_failed_key.set(None);
        Ok(())
    }

    fn set_corner_radius(&self, corner_radius_px: f32) {
        let clamped = corner_radius_px
            .max(0.0)
            .min(self.width.min(self.height) as f32 * 0.5);
        if (self.corner_radius_px.get() - clamped).abs() <= 0.25 {
            return;
        }
        let applied = if clamped <= 0.5 {
            self.backdrop
                .as_ref()
                .is_none_or(|backdrop| backdrop.SetClip(None).is_ok())
        } else {
            self.compositor
                .CreateRoundedRectangleGeometry()
                .and_then(|geometry| {
                    geometry.SetSize(Vector2 {
                        x: self.width as f32,
                        y: self.height as f32,
                    })?;
                    geometry.SetCornerRadius(Vector2 {
                        x: clamped,
                        y: clamped,
                    })?;
                    let clip = self.compositor.CreateGeometricClipWithGeometry(&geometry)?;
                    if let Some(backdrop) = &self.backdrop {
                        backdrop.SetClip(&clip)
                    } else {
                        Ok(())
                    }
                })
                .is_ok()
        };
        if applied {
            if self.downlevel_acrylic
                && self.content_offset.get() == (0, 0)
                && self.shadow_spec.get().is_none()
            {
                apply_downlevel_corner_region(self.hwnd, self.width, self.height, clamped);
            }
            self.corner_radius_px.set(clamped);
        }
    }

    pub(super) fn resize(&mut self, width: u32, height: u32) {
        self.width = width.max(1);
        self.height = height.max(1);
        let panel_size = Vector2 {
            x: self.width as f32,
            y: self.height as f32,
        };
        let _ = self.content.SetSize(panel_size);
        let _ = self.shadow_visual.SetSize(panel_size);
        if let Some(backdrop) = &self.backdrop {
            let _ = backdrop.SetSize(panel_size);
        }
        let radius = self.corner_radius_px.get().max(0.0);
        self.corner_radius_px.set(-1.0);
        self.set_corner_radius(radius);
        let refraction = self.refraction_strength.get();
        if refraction > 0.001 {
            let rebuilt = super::liquid_lens::LensDisplacementSurface::create(
                &self.compositor,
                &self.d3d_device,
                &self.d3d_context,
                self.width,
                self.height,
                radius,
            )
            .ok();
            *self.lens.borrow_mut() = rebuilt;
            let guard = self.lens.borrow();
            if let Ok(brush) = backdrop_material_brush(
                &self.compositor,
                self.blur_sigma.get(),
                refraction,
                guard.as_ref().map(|l| &l.brush),
            ) && let Some(backdrop) = &self.backdrop
            {
                let _ = backdrop.SetBrush(&brush);
            }
        }
        self.shadow_mask_failed_key.set(None);
        let shadow = self.shadow_spec.get();
        if shadow.is_some() {
            *self.shadow_mask_surface.borrow_mut() = None;
            *self.shadow_mask_brush.borrow_mut() = None;
            self.shadow_spec.set(None);
            self.configure_shadow(shadow);
        }
        self.update_center_point();
        if !self.motion_animation_active()
            && let Some((offset_y, scale, opacity)) = self.last_motion.get()
        {
            let _ = self.write_motion(offset_y, scale, opacity);
        }
    }

    pub(super) fn motion_animation_active(&self) -> bool {
        self.active_motion_generation.get() != 0
    }

    pub(super) fn finish_motion(&self, generation: u64) {
        if generation == 0 || self.active_motion_generation.get() != generation {
            return;
        }
        self.stop_motion_animations();
        if let Some((offset_y, scale, opacity)) = self.active_motion_target.get() {
            self.last_motion
                .set(Some(self.write_motion(offset_y, scale, opacity)));
        } else {
            self.last_motion.set(None);
        }
        self.clear_motion_state();
    }

    pub(super) fn cancel_active_motion(&self) {
        let generation = self.active_motion_generation.get();
        if generation != 0 {
            self.cancel_motion(generation);
        }
    }

    pub(super) fn cancel_motion(&self, generation: u64) {
        if generation == 0 || self.active_motion_generation.get() != generation {
            return;
        }
        self.stop_motion_animations();
        let fallback = self.last_motion.get().unwrap_or((0.0, 1.0, 1.0));
        let live = self.live_motion_or(fallback);
        self.last_motion
            .set(Some(self.write_motion(live.0, live.1, live.2)));
        self.clear_motion_state();
    }

    pub(super) fn set_motion(&self, offset_y: f32, scale: f32, opacity: f32) {
        if self.motion_animation_active() {
            return;
        }
        self.apply_motion_base(offset_y, scale, opacity);
    }

    fn stop_motion_animations(&self) {
        for property in ["Offset", "Scale", "Opacity"] {
            let _ = self.root.StopAnimation(&HSTRING::from(property));
        }
    }

    fn clear_motion_state(&self) {
        self.active_motion_generation.set(0);
        self.active_motion_target.set(None);
        self.active_batch.borrow_mut().take();
    }

    fn live_motion_or(&self, fallback: (f32, f32, f32)) -> (f32, f32, f32) {
        let offset_y = self.root.Offset().map_or(fallback.0, |offset| offset.y);
        let scale = self.root.Scale().map_or(fallback.1, |scale| scale.x);
        let opacity = self.root.Opacity().unwrap_or(fallback.2).clamp(0.0, 1.0);
        (offset_y, scale, opacity)
    }

    fn write_motion(&self, offset_y: f32, scale: f32, opacity: f32) -> (f32, f32, f32) {
        let opacity = opacity.clamp(0.0, 1.0);
        self.update_center_point();
        let _ = self.root.SetOffset(Vector3 {
            x: 0.0,
            y: offset_y,
            z: 0.0,
        });
        let _ = self.root.SetScale(Vector3 {
            x: scale,
            y: scale,
            z: 1.0,
        });
        let _ = self.root.SetOpacity(opacity);
        (offset_y, scale, opacity)
    }

    fn apply_motion_base(&self, offset_y: f32, scale: f32, opacity: f32) {
        let opacity = opacity.clamp(0.0, 1.0);
        if let Some((prev_y, prev_scale, prev_opacity)) = self.last_motion.get()
            && (prev_y - offset_y).abs() <= 0.05
            && (prev_scale - scale).abs() <= 0.0005
            && (prev_opacity - opacity).abs() <= 0.002
        {
            return;
        }
        let applied = self.write_motion(offset_y, scale, opacity);
        self.last_motion.set(Some(applied));
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn animate_motion(
        &self,
        from: (f32, f32, f32),
        to: (f32, f32, f32),
        duration_ms: u32,
        animation_scale: f32,
        style: StartAnimation,
        opening: bool,
        generation: u64,
        completion_message: u32,
    ) -> WindowMotionStart {
        match self.try_animate_motion(
            from,
            to,
            duration_ms,
            animation_scale,
            style,
            opening,
            generation,
            completion_message,
        ) {
            Ok(start) => start,
            Err(error) => {
                crate::logging::event("motion.composition.start.failed", &[("code", 1)]);
                let _ = error;
                self.stop_motion_animations();
                let fallback = self.last_motion.get().unwrap_or(from);
                let live = self.live_motion_or(fallback);
                self.last_motion
                    .set(Some(self.write_motion(live.0, live.1, live.2)));
                self.clear_motion_state();
                WindowMotionStart::Unsupported
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn try_animate_motion(
        &self,
        from: (f32, f32, f32),
        to: (f32, f32, f32),
        duration_ms: u32,
        animation_scale: f32,
        style: StartAnimation,
        opening: bool,
        generation: u64,
        completion_message: u32,
    ) -> Result<WindowMotionStart> {
        // Stop with LeaveCurrentValue first so the compositor snapshots the
        // in-flight frame into each property's base value. Reading afterwards
        // makes a rapid reverse start from the exact frame currently on screen
        // instead of the previous logical endpoint or an already-reset value.
        self.stop_motion_animations();
        let live = self.live_motion_or(from);
        self.clear_motion_state();
        self.last_motion
            .set(Some(self.write_motion(live.0, live.1, live.2)));
        if generation == 0 {
            return Ok(WindowMotionStart::Unsupported);
        }
        if duration_ms == 0 || matches!(style, StartAnimation::None) {
            self.last_motion
                .set(Some(self.write_motion(to.0, to.1, to.2)));
            return Ok(WindowMotionStart::Settled);
        }

        let batch = self
            .compositor
            .CreateScopedBatch(CompositionBatchTypes::Animation)?;
        if matches!(style, StartAnimation::Spring)
            && opening
            && animation_scale.is_finite()
            && animation_scale > 0.0
        {
            self.start_spring_animations(live, to, duration_ms, animation_scale)?;
        } else {
            self.start_keyframe_animations(live, to, duration_ms, opening)?;
        }

        let hwnd_raw = self.hwnd.0 as usize;
        let handler = TypedEventHandler::<
            windows::core::IInspectable,
            CompositionBatchCompletedEventArgs,
        >::new(move |_, _| {
            let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
            // SAFETY: Posting to an HWND is thread-safe; if the window has
            // already been destroyed PostMessageW simply reports failure.
            let _ = unsafe {
                PostMessageW(
                    Some(hwnd),
                    completion_message,
                    WPARAM(generation as usize),
                    LPARAM(0),
                )
            };
            Ok(())
        });
        batch.Completed(&handler)?;
        // Publish the batch and generation before closing it. Completion is
        // delivered asynchronously through the window message queue, and this
        // ordering also guarantees the outer error path can unwind every
        // already-started property animation if Close fails.
        *self.active_batch.borrow_mut() = Some(batch);
        self.active_motion_target
            .set(Some((to.0, to.1, to.2.clamp(0.0, 1.0))));
        self.active_motion_generation.set(generation);
        self.active_batch
            .borrow()
            .as_ref()
            .expect("composition batch was stored above")
            .Close()?;
        Ok(WindowMotionStart::Animated)
    }

    fn start_keyframe_animations(
        &self,
        from: (f32, f32, f32),
        to: (f32, f32, f32),
        duration_ms: u32,
        opening: bool,
    ) -> Result<()> {
        let (p1, p2) = if opening {
            (Vector2 { x: 0.16, y: 1.0 }, Vector2 { x: 0.3, y: 1.0 })
        } else {
            (Vector2 { x: 0.7, y: 0.0 }, Vector2 { x: 0.84, y: 0.0 })
        };
        let easing = self.compositor.CreateCubicBezierEasingFunction(p1, p2)?;
        let duration = time_span_ms(duration_ms);

        let offset = self.compositor.CreateVector3KeyFrameAnimation()?;
        offset.SetStopBehavior(AnimationStopBehavior::LeaveCurrentValue)?;
        offset.SetDuration(duration)?;
        offset.InsertKeyFrameWithEasingFunction(
            0.0,
            Vector3 {
                x: 0.0,
                y: from.0,
                z: 0.0,
            },
            &easing,
        )?;
        offset.InsertKeyFrameWithEasingFunction(
            1.0,
            Vector3 {
                x: 0.0,
                y: to.0,
                z: 0.0,
            },
            &easing,
        )?;
        self.root
            .StartAnimation(&HSTRING::from("Offset"), &offset)?;

        let scale = self.compositor.CreateVector3KeyFrameAnimation()?;
        scale.SetStopBehavior(AnimationStopBehavior::LeaveCurrentValue)?;
        scale.SetDuration(duration)?;
        scale.InsertKeyFrameWithEasingFunction(
            0.0,
            Vector3 {
                x: from.1,
                y: from.1,
                z: 1.0,
            },
            &easing,
        )?;
        scale.InsertKeyFrameWithEasingFunction(
            1.0,
            Vector3 {
                x: to.1,
                y: to.1,
                z: 1.0,
            },
            &easing,
        )?;
        self.root.StartAnimation(&HSTRING::from("Scale"), &scale)?;

        self.start_opacity_animation(from.2, to.2, duration, &easing)
    }

    fn start_spring_animations(
        &self,
        from: (f32, f32, f32),
        to: (f32, f32, f32),
        duration_ms: u32,
        animation_scale: f32,
    ) -> Result<()> {
        // App animation scale shortens the fallback duration by dividing it,
        // so the natural-motion period must scale the same way. Keep a floor so
        // unusually large user scales never produce a zero-length period.
        let period_ms = (147.0 / animation_scale).round().max(1.0) as u32;
        self.start_spring_vector(
            "Offset",
            Vector3 {
                x: 0.0,
                y: to.0,
                z: 0.0,
            },
            period_ms,
        )?;
        self.start_spring_vector(
            "Scale",
            Vector3 {
                x: to.1,
                y: to.1,
                z: 1.0,
            },
            period_ms,
        )?;
        let easing = self.compositor.CreateCubicBezierEasingFunction(
            Vector2 { x: 0.16, y: 1.0 },
            Vector2 { x: 0.3, y: 1.0 },
        )?;
        self.start_opacity_animation(from.2, to.2, time_span_ms(duration_ms), &easing)
    }

    fn start_spring_vector(
        &self,
        property: &str,
        final_value: Vector3,
        period_ms: u32,
    ) -> Result<()> {
        let spring = self.compositor.CreateSpringVector3Animation()?;
        // Matches the renderer's damped-spring fallback closely enough that a
        // reverse gesture can hand off from the current visual value cleanly.
        spring.SetStopBehavior(AnimationStopBehavior::LeaveCurrentValue)?;
        spring.SetDampingRatio(0.585)?;
        spring.SetPeriod(time_span_ms(period_ms))?;
        let final_value: windows::Foundation::IReference<Vector3> = final_value.into();
        spring.SetFinalValue(&final_value)?;
        self.root.StartAnimation(&HSTRING::from(property), &spring)
    }

    fn start_opacity_animation(
        &self,
        from: f32,
        to: f32,
        duration: windows::Foundation::TimeSpan,
        easing: &windows::UI::Composition::CubicBezierEasingFunction,
    ) -> Result<()> {
        let opacity = self.compositor.CreateScalarKeyFrameAnimation()?;
        opacity.SetStopBehavior(AnimationStopBehavior::LeaveCurrentValue)?;
        opacity.SetDuration(duration)?;
        opacity.InsertKeyFrameWithEasingFunction(0.0, from.clamp(0.0, 1.0), easing)?;
        opacity.InsertKeyFrameWithEasingFunction(1.0, to.clamp(0.0, 1.0), easing)?;
        self.root
            .StartAnimation(&HSTRING::from("Opacity"), &opacity)
    }
}

impl Drop for WindowsCompositionSurface {
    fn drop(&mut self) {
        self.stop_motion_animations();
        self.clear_motion_state();
    }
}

fn time_span_ms(milliseconds: u32) -> windows::Foundation::TimeSpan {
    windows::Foundation::TimeSpan {
        duration: i64::from(milliseconds) * 10_000,
    }
}

#[repr(C)]
struct AccentPolicy {
    state: i32,
    flags: i32,
    gradient_color: u32,
    animation_id: i32,
}

#[repr(C)]
struct WindowCompositionAttributeData {
    attribute: i32,
    data: *mut std::ffi::c_void,
    size: usize,
}

fn apply_downlevel_corner_region(hwnd: HWND, width: u32, height: u32, radius_px: f32) {
    // SAFETY: hwnd is live on the UI thread. On success SetWindowRgn takes
    // ownership of the HRGN; when radius is zero, passing None clears any
    // previous clipping region.
    unsafe {
        if radius_px <= 0.5 {
            let _ = SetWindowRgn(hwnd, None, true);
        } else {
            let diameter = (radius_px * 2.0).round() as i32;
            let region = CreateRoundRectRgn(
                0,
                0,
                width as i32 + 1,
                height as i32 + 1,
                diameter,
                diameter,
            );
            if !region.is_invalid() {
                let _ = SetWindowRgn(hwnd, Some(region), true);
            }
        }
    }
}

fn enable_downlevel_acrylic_backdrop(hwnd: HWND) {
    const WCA_ACCENT_POLICY: i32 = 19;
    const ACCENT_ENABLE_ACRYLICBLURBEHIND: i32 = 4;
    type SetWindowCompositionAttribute =
        unsafe extern "system" fn(HWND, *mut WindowCompositionAttributeData) -> i32;

    // SAFETY: user32 is already loaded into this process. The exported symbol
    // exists on Windows 10 1803 and later; absence simply leaves the window
    // transparent instead of substituting an app-generated screenshot.
    let Ok(module) = (unsafe { GetModuleHandleW(w!("user32.dll")) }) else {
        return;
    };
    // SAFETY: The module is live and the symbol name is NUL-terminated.
    let Some(procedure) = (unsafe { GetProcAddress(module, s!("SetWindowCompositionAttribute")) })
    else {
        return;
    };
    // SAFETY: The documented export has this calling convention and ABI.
    let set_attribute: SetWindowCompositionAttribute = unsafe { std::mem::transmute(procedure) };
    let mut policy = AccentPolicy {
        state: ACCENT_ENABLE_ACRYLICBLURBEHIND,
        flags: 2,
        // A single alpha step activates the system blur. The visible tint is
        // rendered by Bicktop at the user-selected opacity, avoiding a second
        // dark wash on top of the material.
        gradient_color: 0x0100_0000,
        animation_id: 0,
    };
    let mut data = WindowCompositionAttributeData {
        attribute: WCA_ACCENT_POLICY,
        data: (&mut policy as *mut AccentPolicy).cast(),
        size: std::mem::size_of_val(&policy),
    };
    // SAFETY: Both pointers reference stack values that live through the call
    // and hwnd belongs to this UI thread.
    let _ = unsafe { set_attribute(hwnd, &mut data) };
}

fn backdrop_material_brush(
    compositor: &Compositor,
    sigma: f32,
    refraction: f32,
    displacement_brush: Option<&windows::UI::Composition::CompositionSurfaceBrush>,
) -> Result<CompositionBrush> {
    let host_backdrop: CompositionBackdropBrush = compositor.CreateHostBackdropBrush()?;
    // True zero-blur clear glass: bind the live host backdrop directly.
    if sigma <= 0.05 && refraction <= 0.001 {
        return host_backdrop.cast();
    }
    let fallback: CompositionBrush = host_backdrop.cast()?;
    let effect_brush = (|| -> Result<CompositionBrush> {
        let source_parameter = CompositionEffectSourceParameter::Create(&HSTRING::from("source"))?;
        let source: IGraphicsEffectSource = source_parameter.cast()?;
        let use_lens = refraction > 0.001 && displacement_brush.is_some();
        // Liquid Glass stays crystal clear in the center with a light watery blur;
        // Acrylic uses stronger Gaussian frosting.
        let blur_sigma = if use_lens {
            (sigma.max(0.0) * 0.08).clamp(1.5, 4.5)
        } else {
            (sigma.max(0.0) * 0.25).max(0.01)
        };
        let gaussian_effect = BackdropBlurEffect {
            name: Mutex::new(HSTRING::from("GaussianBlurEffect")),
            source: Mutex::new(Some(EffectSourcePointer::new(source))),
            sigma: blur_sigma,
        };
        let gaussian_graph: IGraphicsEffect = gaussian_effect.into();
        let graphics_effect = if use_lens {
            let gaussian_source: IGraphicsEffectSource = gaussian_graph.cast()?;
            let disp_param =
                CompositionEffectSourceParameter::Create(&HSTRING::from("displacement"))?;
            let disp_source: IGraphicsEffectSource = disp_param.cast()?;
            let displacement: IGraphicsEffect = LiquidDisplacementEffect {
                name: Mutex::new(HSTRING::from("LiquidDisplacement")),
                sources: Mutex::new([
                    Some(EffectSourcePointer::new(gaussian_source)),
                    Some(EffectSourcePointer::new(disp_source)),
                ]),
                scale: (refraction * 38.0).clamp(0.0, 76.0),
            }
            .into();
            displacement
        } else {
            gaussian_graph
        };
        let factory = compositor.CreateEffectFactory(&graphics_effect)?;
        let brush = factory.CreateBrush()?;
        brush.SetSourceParameter(&HSTRING::from("source"), &host_backdrop)?;
        if use_lens && let Some(disp) = displacement_brush {
            brush.SetSourceParameter(&HSTRING::from("displacement"), disp)?;
        }
        brush.cast()
    })();
    match effect_brush {
        Ok(brush) => Ok(brush),
        Err(_) => {
            // Keep the live backdrop visible even when this Windows build
            // rejects the custom effect graph. Returning Ok lets the caller
            // cache the fallback parameters and avoid rebuilding every frame.
            crate::logging::event("backdrop.blur.effect.failed", &[]);
            Ok(fallback)
        }
    }
}
