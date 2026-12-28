//! Explorer shell-data-object drop target for the left tile canvas.
//!
//! OLE callbacks run on the UI STA but may be nested inside a window
//! procedure. They therefore never borrow `App`; extracted paths are handed
//! back through a bounded thread-local queue and a posted window message.

use std::cell::RefCell;
use std::ffi::{OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};

use windows::Win32::Foundation::{
    E_NOINTERFACE, E_POINTER, HWND, LPARAM, POINT, POINTL, S_OK, WPARAM,
};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{
    DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL,
};
use windows::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Vtbl,
    RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface, Result as WindowsResult};

pub const WM_APP_DROPPED_PATHS: u32 = WM_APP + 4;

const MAX_DROPPED_PATHS_PER_OPERATION: usize = 4_096;
const MAX_PENDING_DROPPED_PATHS: usize = 8_192;
const MAX_DROPPED_PATH_UTF16_UNITS: usize = 32_768;
const HDROP_QUERY_FILE_COUNT: u32 = u32::MAX;

thread_local! {
    static PENDING_DROPPED_PATHS: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

/// Latest left-pane geometry consumed by OLE callbacks on the UI thread.
pub struct DropRegion {
    left_edge_px: AtomicI32,
    height_px: AtomicI32,
    origin_x_px: AtomicI32,
    origin_y_px: AtomicI32,
}

impl DropRegion {
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            left_edge_px: AtomicI32::new(0),
            height_px: AtomicI32::new(0),
            origin_x_px: AtomicI32::new(0),
            origin_y_px: AtomicI32::new(0),
        })
    }

    #[cfg(test)]
    pub fn update(&self, left_edge_px: i32, height_px: i32) {
        self.update_with_origin(left_edge_px, height_px, 0, 0);
    }

    pub fn update_with_origin(
        &self,
        left_edge_px: i32,
        height_px: i32,
        origin_x_px: i32,
        origin_y_px: i32,
    ) {
        self.left_edge_px
            .store(left_edge_px.max(0), Ordering::Release);
        self.height_px.store(height_px.max(0), Ordering::Release);
        self.origin_x_px.store(origin_x_px, Ordering::Release);
        self.origin_y_px.store(origin_y_px, Ordering::Release);
    }

    #[must_use]
    pub fn contains_client_point(&self, x: i32, y: i32) -> bool {
        let left_edge = self.left_edge_px.load(Ordering::Acquire);
        let height = self.height_px.load(Ordering::Acquire);
        let x = x - self.origin_x_px.load(Ordering::Acquire);
        let y = y - self.origin_y_px.load(Ordering::Acquire);
        x >= 0 && y >= 0 && x < left_edge && y < height
    }
}

/// Owns a registered `IDropTarget` for the lifetime of the UI window.
pub struct RegisteredDropTarget {
    _target: IDropTarget,
    hwnd: HWND,
    registered: bool,
}

impl RegisteredDropTarget {
    pub fn register(hwnd: HWND, region: Arc<DropRegion>) -> WindowsResult<Self> {
        let target = create_drop_target(hwnd, region);
        // SAFETY: `hwnd` is the live UI-thread window and `target` remains
        // alive in this guard until after the window is destroyed/revoked.
        unsafe { RegisterDragDrop(hwnd, &target) }?;
        Ok(Self {
            _target: target,
            hwnd,
            registered: true,
        })
    }

    pub fn revoke(&mut self) {
        if !self.registered {
            return;
        }
        self.registered = false;
        // SAFETY: This guard registered the target on this exact live HWND.
        let _ = unsafe { RevokeDragDrop(self.hwnd) };
    }
}

impl Drop for RegisteredDropTarget {
    fn drop(&mut self) {
        self.revoke();
    }
}

#[repr(C)]
struct DropTargetObject {
    vtable: *const IDropTarget_Vtbl,
    references: AtomicU32,
    state: DropTargetState,
}

struct DropTargetState {
    hwnd_bits: usize,
    region: Arc<DropRegion>,
    accepts_hdrop: AtomicBool,
}

impl DropTargetState {
    fn new(hwnd: HWND, region: Arc<DropRegion>) -> Self {
        Self {
            hwnd_bits: hwnd.0 as usize,
            region,
            accepts_hdrop: AtomicBool::new(false),
        }
    }

    fn hwnd(&self) -> HWND {
        HWND(self.hwnd_bits as *mut c_void)
    }

    fn drag_enter(&self, data_object: Option<&IDataObject>, point: POINTL) -> DROPEFFECT {
        let accepts_hdrop = data_object.is_some_and(supports_hdrop);
        self.accepts_hdrop.store(accepts_hdrop, Ordering::Release);
        if accepts_hdrop {
            drop_effect_for_screen_point(self.hwnd(), &self.region, &point)
        } else {
            DROPEFFECT_NONE
        }
    }

    fn drag_over(&self, point: POINTL) -> DROPEFFECT {
        if self.accepts_hdrop.load(Ordering::Acquire) {
            drop_effect_for_screen_point(self.hwnd(), &self.region, &point)
        } else {
            DROPEFFECT_NONE
        }
    }

    fn drag_leave(&self) {
        self.accepts_hdrop.store(false, Ordering::Release);
    }

    fn drop_data(&self, data_object: Option<&IDataObject>, point: POINTL) -> DROPEFFECT {
        let entered_for_hdrop = self.accepts_hdrop.swap(false, Ordering::AcqRel);
        let accepts_hdrop = entered_for_hdrop && data_object.is_some_and(supports_hdrop);
        let effect = if accepts_hdrop {
            drop_effect_for_screen_point(self.hwnd(), &self.region, &point)
        } else {
            DROPEFFECT_NONE
        };

        if effect == DROPEFFECT_COPY
            && let Some(data_object) = data_object
            && let Ok(paths) = extract_paths(data_object)
            && !paths.is_empty()
        {
            queue_dropped_paths(self.hwnd(), paths);
        }
        effect
    }
}

fn create_drop_target(hwnd: HWND, region: Arc<DropRegion>) -> IDropTarget {
    let object = Box::new(DropTargetObject {
        vtable: &DROP_TARGET_VTABLE,
        references: AtomicU32::new(1),
        state: DropTargetState::new(hwnd, region),
    });
    let raw = Box::into_raw(object).cast::<c_void>();
    // SAFETY: `raw` points to a live `DropTargetObject` whose first field is
    // the `IDropTarget` vtable pointer, and the initial reference is
    // transferred to the returned owning interface wrapper.
    unsafe { <IDropTarget as Interface>::from_raw(raw) }
}

static DROP_TARGET_VTABLE: IDropTarget_Vtbl = IDropTarget_Vtbl {
    base__: IUnknown_Vtbl {
        QueryInterface: drop_target_query_interface,
        AddRef: drop_target_add_ref,
        Release: drop_target_release,
    },
    DragEnter: drop_target_drag_enter,
    DragOver: drop_target_drag_over,
    DragLeave: drop_target_drag_leave,
    Drop: drop_target_drop,
};

fn add_target_reference(object: &DropTargetObject) -> u32 {
    object
        .references
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
            count.checked_add(1)
        })
        .map_or(u32::MAX, |previous| previous + 1)
}

unsafe extern "system" fn drop_target_query_interface(
    this: *mut c_void,
    iid: *const GUID,
    interface: *mut *mut c_void,
) -> HRESULT {
    if interface.is_null() {
        return E_POINTER;
    }
    // SAFETY: `interface` was validated as non-null and OLE supplies it as a
    // writable out-pointer for the duration of this callback.
    unsafe {
        *interface = null_mut();
    }
    if this.is_null() || iid.is_null() {
        return E_POINTER;
    }
    // SAFETY: Both pointers were validated as non-null and OLE guarantees the
    // IID pointer remains readable for this callback.
    let iid = unsafe { *iid };
    if iid != <IUnknown as Interface>::IID && iid != <IDropTarget as Interface>::IID {
        return E_NOINTERFACE;
    }
    // SAFETY: `this` came from a live `DropTargetObject` and this single-vtable
    // implementation has identical pointers for IUnknown and IDropTarget.
    let object = unsafe { &*this.cast::<DropTargetObject>() };
    let _ = add_target_reference(object);
    // SAFETY: `interface` is non-null and writable, and the AddRef above
    // transfers a counted reference to the caller.
    unsafe {
        *interface = this;
    }
    S_OK
}

unsafe extern "system" fn drop_target_add_ref(this: *mut c_void) -> u32 {
    if this.is_null() {
        return 0;
    }
    // SAFETY: COM only invokes AddRef with a live interface pointer created by
    // `create_drop_target`.
    let object = unsafe { &*this.cast::<DropTargetObject>() };
    add_target_reference(object)
}

unsafe extern "system" fn drop_target_release(this: *mut c_void) -> u32 {
    if this.is_null() {
        return 0;
    }
    // SAFETY: COM only invokes Release with a live interface pointer created by
    // `create_drop_target`. The decrement completes before destruction.
    let object = unsafe { &*this.cast::<DropTargetObject>() };
    let Ok(previous) = object
        .references
        .try_update(Ordering::AcqRel, Ordering::Acquire, |count| {
            count.checked_sub(1)
        })
    else {
        return 0;
    };
    if previous == 1 {
        // SAFETY: The atomic transition from 1 to 0 proves this call owns the
        // final reference; the Box was allocated by `create_drop_target`.
        unsafe {
            drop(Box::from_raw(this.cast::<DropTargetObject>()));
        }
    }
    previous - 1
}

unsafe extern "system" fn drop_target_drag_enter(
    this: *mut c_void,
    data_object: *mut c_void,
    _key_state: MODIFIERKEYS_FLAGS,
    point: POINTL,
    effect: *mut DROPEFFECT,
) -> HRESULT {
    if this.is_null() || effect.is_null() {
        return E_POINTER;
    }
    // SAFETY: OLE invokes this vtable method on the live object allocated by
    // `create_drop_target`.
    let object = unsafe { &*this.cast::<DropTargetObject>() };
    let data_object_raw = data_object;
    // SAFETY: A non-null OLE data-object pointer is valid for this callback;
    // `from_raw_borrowed` adds no reference and the borrow ends before return.
    let data_object = unsafe { <IDataObject as Interface>::from_raw_borrowed(&data_object_raw) };
    let result = object.state.drag_enter(data_object, point);
    // SAFETY: `effect` was validated as non-null and OLE supplies it as a
    // writable out-pointer for this callback.
    unsafe {
        *effect = result;
    }
    S_OK
}

unsafe extern "system" fn drop_target_drag_over(
    this: *mut c_void,
    _key_state: MODIFIERKEYS_FLAGS,
    point: POINTL,
    effect: *mut DROPEFFECT,
) -> HRESULT {
    if this.is_null() || effect.is_null() {
        return E_POINTER;
    }
    // SAFETY: OLE invokes this vtable method on the live object allocated by
    // `create_drop_target`.
    let object = unsafe { &*this.cast::<DropTargetObject>() };
    let result = object.state.drag_over(point);
    // SAFETY: `effect` was validated as non-null and OLE supplies it as a
    // writable out-pointer for this callback.
    unsafe {
        *effect = result;
    }
    S_OK
}

unsafe extern "system" fn drop_target_drag_leave(this: *mut c_void) -> HRESULT {
    if this.is_null() {
        return E_POINTER;
    }
    // SAFETY: OLE invokes this vtable method on the live object allocated by
    // `create_drop_target`.
    let object = unsafe { &*this.cast::<DropTargetObject>() };
    object.state.drag_leave();
    S_OK
}

unsafe extern "system" fn drop_target_drop(
    this: *mut c_void,
    data_object: *mut c_void,
    _key_state: MODIFIERKEYS_FLAGS,
    point: POINTL,
    effect: *mut DROPEFFECT,
) -> HRESULT {
    if this.is_null() || effect.is_null() {
        return E_POINTER;
    }
    // SAFETY: OLE invokes this vtable method on the live object allocated by
    // `create_drop_target`.
    let object = unsafe { &*this.cast::<DropTargetObject>() };
    let data_object_raw = data_object;
    // SAFETY: A non-null OLE data-object pointer is valid for this callback;
    // `from_raw_borrowed` adds no reference and the borrow ends before return.
    let data_object = unsafe { <IDataObject as Interface>::from_raw_borrowed(&data_object_raw) };
    let result = object.state.drop_data(data_object, point);
    // SAFETY: `effect` was validated as non-null and OLE supplies it as a
    // writable out-pointer for this callback.
    unsafe {
        *effect = result;
    }
    S_OK
}

/// Drains paths queued by the most recent OLE drops on this UI thread.
#[must_use]
pub fn take_dropped_paths() -> Vec<PathBuf> {
    PENDING_DROPPED_PATHS.with(|queue| std::mem::take(&mut *queue.borrow_mut()))
}

fn queue_dropped_paths(hwnd: HWND, paths: Vec<PathBuf>) {
    let queued = PENDING_DROPPED_PATHS.with(|queue| {
        let mut queue = queue.borrow_mut();
        let remaining = MAX_PENDING_DROPPED_PATHS.saturating_sub(queue.len());
        let take = remaining.min(paths.len());
        queue.extend(paths.into_iter().take(take));
        take
    });
    if queued == 0 {
        return;
    }
    // SAFETY: `hwnd` belongs to this UI thread and the message only wakes the
    // window procedure; the data stays in this thread's bounded queue.
    if unsafe { PostMessageW(Some(hwnd), WM_APP_DROPPED_PATHS, WPARAM(0), LPARAM(0)) }.is_err() {
        PENDING_DROPPED_PATHS.with(|queue| queue.borrow_mut().clear());
    }
}

fn supports_hdrop(data_object: &IDataObject) -> bool {
    let format = hdrop_format();
    // SAFETY: `format` is a valid FORMATETC and `data_object` remains live for
    // the duration of this call.
    unsafe { data_object.QueryGetData(&format) }.is_ok()
}

fn hdrop_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

fn drop_effect_for_screen_point(hwnd: HWND, region: &DropRegion, point: &POINTL) -> DROPEFFECT {
    let mut client = POINT {
        x: point.x,
        y: point.y,
    };
    // SAFETY: `client` is a valid in/out POINT and `hwnd` is the live target.
    if !unsafe { ScreenToClient(hwnd, &mut client) }.as_bool() {
        return DROPEFFECT_NONE;
    }
    if region.contains_client_point(client.x, client.y) {
        DROPEFFECT_COPY
    } else {
        DROPEFFECT_NONE
    }
}

struct StgMediumGuard(STGMEDIUM);

impl Drop for StgMediumGuard {
    fn drop(&mut self) {
        // SAFETY: The medium was returned by IDataObject::GetData and has not
        // been released anywhere else; ReleaseStgMedium owns its cleanup.
        unsafe {
            ReleaseStgMedium(&mut self.0);
        }
    }
}

fn extract_paths(data_object: &IDataObject) -> WindowsResult<Vec<PathBuf>> {
    let format = hdrop_format();
    // SAFETY: `format` is a valid FORMATETC and `data_object` is live.
    let medium = unsafe { data_object.GetData(&format) }?;
    let medium = StgMediumGuard(medium);
    if medium.0.tymed != TYMED_HGLOBAL.0 as u32 {
        return Ok(Vec::new());
    }
    // SAFETY: The medium's discriminant was checked as TYMED_HGLOBAL, so the
    // union's `hGlobal` member is the active representation.
    let hglobal = unsafe { medium.0.u.hGlobal };
    Ok(extract_paths_from_hdrop(HDROP(hglobal.0)))
}

fn extract_paths_from_hdrop(hdrop: HDROP) -> Vec<PathBuf> {
    if hdrop.0.is_null() {
        return Vec::new();
    }
    // SAFETY: `hdrop` is a live HDROP handle; passing index u32::MAX queries
    // the item count without reading a destination buffer.
    let count = unsafe { DragQueryFileW(hdrop, HDROP_QUERY_FILE_COUNT, None) } as usize;
    let count = count.min(MAX_DROPPED_PATHS_PER_OPERATION);
    let mut paths = Vec::with_capacity(count);
    for index in 0..count {
        let index = u32::try_from(index).unwrap_or(u32::MAX);
        // SAFETY: `hdrop` is live and a null destination queries required
        // length for this existing item index.
        let length = unsafe { DragQueryFileW(hdrop, index, None) } as usize;
        if length == 0 || length >= MAX_DROPPED_PATH_UTF16_UNITS {
            continue;
        }
        let mut buffer = vec![0_u16; length + 1];
        // SAFETY: `buffer` is writable for its complete length and `hdrop` is
        // live for this UI-thread callback.
        let written = unsafe { DragQueryFileW(hdrop, index, Some(&mut buffer)) } as usize;
        if written == 0 {
            continue;
        }
        let end = buffer
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(written.min(buffer.len()));
        if end > 0 {
            paths.push(PathBuf::from(OsString::from_wide(&buffer[..end])));
        }
    }
    paths
}

#[cfg(test)]
mod tests {
    use std::mem::size_of;
    use std::os::windows::ffi::OsStrExt;

    use std::mem::ManuallyDrop;

    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::Com::STGMEDIUM_0;
    use windows::Win32::System::Memory::{GHND, GlobalAlloc, GlobalLock, GlobalUnlock};
    use windows::Win32::UI::Shell::DROPFILES;
    use windows::core::BOOL;

    use super::*;

    struct GlobalMemory(HGLOBAL);

    impl Drop for GlobalMemory {
        fn drop(&mut self) {
            let mut medium = STGMEDIUM {
                tymed: TYMED_HGLOBAL.0 as u32,
                u: STGMEDIUM_0 { hGlobal: self.0 },
                pUnkForRelease: ManuallyDrop::new(None),
            };
            // SAFETY: This test guard exclusively owns the GlobalAlloc handle
            // and transfers it once to the standard OLE medium releaser.
            unsafe { ReleaseStgMedium(&mut medium) };
        }
    }

    fn hdrop_from_paths(paths: &[&str]) -> GlobalMemory {
        let mut wide = Vec::<u16>::new();
        for path in paths {
            wide.extend(std::ffi::OsStr::new(path).encode_wide());
            wide.push(0);
        }
        wide.push(0);
        let header = DROPFILES {
            pFiles: u32::try_from(size_of::<DROPFILES>()).expect("header fits u32"),
            pt: POINT::default(),
            fNC: BOOL(0),
            fWide: BOOL(1),
        };
        let byte_len = size_of::<DROPFILES>() + wide.len() * size_of::<u16>();
        // SAFETY: GHND requests zero-initialized movable global memory.
        let handle = unsafe { GlobalAlloc(GHND, byte_len) }.expect("allocate test HDROP");
        let guard = GlobalMemory(handle);
        // SAFETY: The handle is live and unlocked until GlobalUnlock below.
        let locked = unsafe { GlobalLock(handle) };
        assert!(!locked.is_null());
        // SAFETY: `locked` has at least `byte_len` writable and aligned bytes.
        unsafe {
            std::ptr::copy_nonoverlapping(
                (&raw const header).cast::<u8>(),
                locked.cast::<u8>(),
                size_of::<DROPFILES>(),
            );
            std::ptr::copy_nonoverlapping(
                wide.as_ptr().cast::<u8>(),
                locked.cast::<u8>().add(size_of::<DROPFILES>()),
                wide.len() * size_of::<u16>(),
            );
        }
        // GlobalUnlock may return FALSE with NO_ERROR when the lock count hits
        // zero; the wrapper turns that into Err, so success is intentionally
        // ignored here.
        let _ = unsafe { GlobalUnlock(handle) };
        guard
    }

    #[test]
    fn drop_region_uses_half_open_left_pane_bounds_and_tracks_resize() {
        let region = DropRegion::new();
        assert!(!region.contains_client_point(0, 0));
        region.update(300, 200);
        assert!(region.contains_client_point(0, 0));
        assert!(region.contains_client_point(299, 199));
        assert!(!region.contains_client_point(-1, 0));
        assert!(!region.contains_client_point(300, 100));
        assert!(!region.contains_client_point(100, 200));
        region.update(420, 360);
        assert!(region.contains_client_point(419, 359));
        assert!(!region.contains_client_point(420, 359));
    }

    #[test]
    fn hdrop_format_requests_wide_content_as_global_memory() {
        let format = hdrop_format();
        assert_eq!(format.cfFormat, CF_HDROP.0);
        assert!(format.ptd.is_null());
        assert_eq!(format.dwAspect, DVASPECT_CONTENT.0);
        assert_eq!(format.lindex, -1);
        assert_eq!(format.tymed, TYMED_HGLOBAL.0 as u32);
    }

    #[test]
    fn hdrop_extraction_preserves_unicode_paths_in_order() {
        let memory = hdrop_from_paths(&[r"C:\资料\报告 2026.txt", r"D:\工具\示例文件夹"]);
        let paths = extract_paths_from_hdrop(HDROP(memory.0.0));
        assert_eq!(
            paths,
            vec![
                PathBuf::from(r"C:\资料\报告 2026.txt"),
                PathBuf::from(r"D:\工具\示例文件夹"),
            ]
        );
    }

    #[test]
    fn hdrop_extraction_rejects_null_handle_without_panicking() {
        assert!(extract_paths_from_hdrop(HDROP(null_mut())).is_empty());
    }

    #[test]
    fn queued_paths_drain_once_on_the_current_thread() {
        PENDING_DROPPED_PATHS.with(|queue| queue.borrow_mut().clear());
        PENDING_DROPPED_PATHS.with(|queue| {
            queue
                .borrow_mut()
                .push(PathBuf::from(r"C:\queue-test\once.txt"));
        });
        assert_eq!(
            take_dropped_paths(),
            vec![PathBuf::from(r"C:\queue-test\once.txt")]
        );
        assert!(take_dropped_paths().is_empty());
    }

    #[test]
    fn com_object_query_interface_and_reference_counting_follow_com_rules() {
        // The final manual Release below frees the object, so the owning
        // wrapper must not release a second time when it leaves scope.
        let target = ManuallyDrop::new(create_drop_target(HWND(null_mut()), DropRegion::new()));
        let raw = target.as_raw();
        // SAFETY: `raw` is the live object created above.
        let refcount = || unsafe {
            (*raw.cast::<DropTargetObject>())
                .references
                .load(Ordering::Acquire)
        };
        assert_eq!(refcount(), 1);

        let drop_target_iid = <IDropTarget as Interface>::IID;
        let unknown_iid = GUID::from_u128(0xDEAD_BEEF_0000_0000_0000_0000_0000_0001);
        let mut out: *mut c_void = null_mut();
        // SAFETY: The vtable entry is valid and null arguments must be
        // rejected without dereferencing them.
        unsafe {
            assert_eq!(drop_target_add_ref(null_mut()), 0);
            assert_eq!(drop_target_release(null_mut()), 0);
            assert_eq!(
                drop_target_query_interface(null_mut(), &drop_target_iid, &mut out),
                E_POINTER
            );
            assert!(out.is_null());
            assert_eq!(
                drop_target_query_interface(null_mut(), &drop_target_iid, null_mut()),
                E_POINTER
            );
        }

        // SAFETY: `raw` is live and every pointer argument below is valid for
        // the duration of its call.
        unsafe {
            assert_eq!(
                drop_target_query_interface(raw, &drop_target_iid, null_mut()),
                E_POINTER
            );
            assert_eq!(
                drop_target_query_interface(raw, &unknown_iid, &mut out),
                E_NOINTERFACE
            );
            assert!(out.is_null());
            assert_eq!(refcount(), 1);

            out = null_mut();
            assert_eq!(
                drop_target_query_interface(raw, std::ptr::null(), &mut out),
                E_POINTER
            );
            assert!(out.is_null());

            assert_eq!(drop_target_add_ref(raw), 2);
            assert_eq!(refcount(), 2);

            assert_eq!(
                drop_target_query_interface(raw, &drop_target_iid, &mut out),
                S_OK
            );
            assert_eq!(out, raw);
            assert_eq!(refcount(), 3);
            assert_eq!(drop_target_release(out), 2);

            let mut unknown_out: *mut c_void = null_mut();
            assert_eq!(
                drop_target_query_interface(raw, &<IUnknown as Interface>::IID, &mut unknown_out),
                S_OK
            );
            assert_eq!(unknown_out, raw);
            assert_eq!(refcount(), 3);
            assert_eq!(drop_target_release(unknown_out), 2);
            assert_eq!(refcount(), 2);

            assert_eq!(drop_target_release(raw), 1);
            assert_eq!(refcount(), 1);
            assert_eq!(drop_target_release(raw), 0);
        }
    }
}
