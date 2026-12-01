// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use std::sync::{Arc, Mutex};
use windows::core::{implement, BOOL, HRESULT};
use windows::Win32::Foundation::{
    DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, DV_E_FORMATETC, E_NOTIMPL,
    HWND, POINTL, S_FALSE, S_OK,
};
use windows::Win32::System::Com::{
    IDataObject, IDataObject_Impl, IEnumFORMATETC, IEnumFORMATETC_Impl, DVASPECT_CONTENT,
    FORMATETC, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT};
use windows::Win32::System::Ole::{
    DoDragDrop, IDropSource, IDropSource_Impl, IDropTarget, IDropTarget_Impl, RegisterDragDrop,
    RevokeDragDrop, CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE,
    DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, DROPFILES, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_SHELF_DRAG_OVER: u32 = WM_APP + 40;
pub const WM_APP_SHELF_DRAG_LEAVE: u32 = WM_APP + 41;
pub const WM_APP_SHELF_DROP: u32 = WM_APP + 42;

#[derive(Default)]
pub struct ShelfDropQueue {
    pub dropped_paths: Mutex<Vec<String>>,
    pub dragging_out: std::sync::atomic::AtomicBool,
}

#[implement(IDropTarget)]
struct IslandDropTarget {
    hwnd: isize,
    queue: Arc<ShelfDropQueue>,
}

impl IDropTarget_Impl for IslandDropTarget_Impl {
    fn DragEnter(
        &self,
        pdataobj: windows_core::Ref<'_, IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let ok = !self.queue.dragging_out.load(std::sync::atomic::Ordering::SeqCst)
            && pdataobj.as_ref().is_some_and(has_file_drop);
        unsafe {
            if !pdweffect.is_null() {
                *pdweffect = if ok {
                    let allowed = *pdweffect;
                    if (allowed & DROPEFFECT_LINK) != DROPEFFECT_NONE {
                        DROPEFFECT_LINK
                    } else {
                        DROPEFFECT_COPY
                    }
                } else {
                    DROPEFFECT_NONE
                };
            }
            if ok {
                let _ = PostMessageW(
                    Some(HWND(self.hwnd as *mut _)),
                    WM_APP_SHELF_DRAG_OVER,
                    Default::default(),
                    Default::default(),
                );
            }
        }
        Ok(())
    }

    fn DragOver(
        &self,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let dragging_out = self.queue.dragging_out.load(std::sync::atomic::Ordering::SeqCst);
        unsafe {
            if !pdweffect.is_null() {
                if dragging_out {
                    *pdweffect = DROPEFFECT_NONE;
                } else {
                    let allowed = *pdweffect;
                    *pdweffect = if (allowed & DROPEFFECT_LINK) != DROPEFFECT_NONE {
                        DROPEFFECT_LINK
                    } else {
                        DROPEFFECT_COPY
                    };
                }
            }
            if !dragging_out {
                let _ = PostMessageW(
                    Some(HWND(self.hwnd as *mut _)),
                    WM_APP_SHELF_DRAG_OVER,
                    Default::default(),
                    Default::default(),
                );
            }
        }
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        unsafe {
            let _ = PostMessageW(
                Some(HWND(self.hwnd as *mut _)),
                WM_APP_SHELF_DRAG_LEAVE,
                Default::default(),
                Default::default(),
            );
        }
        Ok(())
    }

    fn Drop(
        &self,
        pdataobj: windows_core::Ref<'_, IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let paths = pdataobj.as_ref().map(extract_file_drop).unwrap_or_default();
        if !paths.is_empty() && !self.queue.dragging_out.load(std::sync::atomic::Ordering::SeqCst) {
            if let Ok(mut g) = self.queue.dropped_paths.lock() {
                g.extend(paths);
            }
            unsafe {
                if !pdweffect.is_null() {
                    *pdweffect = DROPEFFECT_COPY;
                }
                let _ = PostMessageW(
                    Some(HWND(self.hwnd as *mut _)),
                    WM_APP_SHELF_DROP,
                    Default::default(),
                    Default::default(),
                );
            }
        } else {
            unsafe {
                if !pdweffect.is_null() {
                    *pdweffect = DROPEFFECT_NONE;
                }
                let _ = PostMessageW(
                    Some(HWND(self.hwnd as *mut _)),
                    WM_APP_SHELF_DRAG_LEAVE,
                    Default::default(),
                    Default::default(),
                );
            }
        }
        Ok(())
    }
}

pub struct DropRegistration {
    hwnd: HWND,
}

impl DropRegistration {
    pub fn register(hwnd: HWND, queue: Arc<ShelfDropQueue>) -> Option<Self> {
        let target: IDropTarget = IslandDropTarget {
            hwnd: hwnd.0 as isize,
            queue,
        }
        .into();
        unsafe {
            RegisterDragDrop(hwnd, &target).ok()?;
        }
        Some(Self { hwnd })
    }
}

impl Drop for DropRegistration {
    fn drop(&mut self) {
        unsafe {
            let _ = RevokeDragDrop(self.hwnd);
        }
    }
}

fn hdrop_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

fn has_file_drop(obj: &IDataObject) -> bool {
    let fmt = hdrop_format();
    unsafe { obj.QueryGetData(&fmt) == S_OK }
}

fn extract_file_drop(obj: &IDataObject) -> Vec<String> {
    let fmt = hdrop_format();
    let mut paths = Vec::new();
    unsafe {
        if let Ok(med) = obj.GetData(&fmt) {
            if med.tymed == TYMED_HGLOBAL.0 as u32 {
                let hdrop = HDROP(med.u.hGlobal.0);
                let count = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
                for i in 0..count {
                    let len = DragQueryFileW(hdrop, i, None);
                    let mut buf = vec![0u16; len as usize + 1];
                    DragQueryFileW(hdrop, i, Some(&mut buf));
                    let s = String::from_utf16_lossy(&buf[..len as usize]);
                    if !s.is_empty() {
                        paths.push(s);
                    }
                }
            }
            windows::Win32::System::Ole::ReleaseStgMedium(&med as *const STGMEDIUM as *mut STGMEDIUM);
        }
    }
    paths
}

// ---- Dragging files OUT of the shelf via OLE DoDragDrop

#[implement(IDropSource)]
struct SimpleDropSource;

impl IDropSource_Impl for SimpleDropSource_Impl {
    fn QueryContinueDrag(&self, fescape_pressed: BOOL, grfkeystate: MODIFIERKEYS_FLAGS) -> HRESULT {
        if fescape_pressed.as_bool() {
            return DRAGDROP_S_CANCEL;
        }
        // MK_LBUTTON == 1
        if (grfkeystate.0 & 1) == 0 {
            return DRAGDROP_S_DROP;
        }
        S_OK
    }

    fn GiveFeedback(&self, _dweffect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

#[implement(IEnumFORMATETC)]
struct SingleFormatEnum {
    done: std::sync::atomic::AtomicBool,
}

impl IEnumFORMATETC_Impl for SingleFormatEnum_Impl {
    fn Next(
        &self,
        celt: u32,
        rgelt: *mut FORMATETC,
        pceltfetched: *mut u32,
    ) -> HRESULT {
        if celt == 0 || rgelt.is_null() {
            return S_FALSE;
        }
        if self.done.swap(true, std::sync::atomic::Ordering::SeqCst) {
            unsafe {
                if !pceltfetched.is_null() {
                    *pceltfetched = 0;
                }
            }
            return S_FALSE;
        }
        unsafe {
            *rgelt = hdrop_format();
            if !pceltfetched.is_null() {
                *pceltfetched = 1;
            }
        }
        S_OK
    }

    fn Skip(&self, celt: u32) -> windows::core::Result<()> {
        if celt > 0 {
            self.done.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        Ok(())
    }

    fn Reset(&self) -> windows::core::Result<()> {
        self.done.store(false, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }

    fn Clone(&self) -> windows::core::Result<IEnumFORMATETC> {
        Ok(SingleFormatEnum {
            done: std::sync::atomic::AtomicBool::new(
                self.done.load(std::sync::atomic::Ordering::SeqCst),
            ),
        }
        .into())
    }
}

#[implement(IDataObject)]
struct FileDropDataObject {
    paths: Vec<String>,
}

impl IDataObject_Impl for FileDropDataObject_Impl {
    fn GetData(&self, pformatetcin: *const FORMATETC) -> windows::core::Result<STGMEDIUM> {
        unsafe {
            if pformatetcin.is_null() || (*pformatetcin).cfFormat != CF_HDROP.0 {
                return Err(DV_E_FORMATETC.into());
            }
            let mut wide_list: Vec<u16> = Vec::new();
            for p in &self.paths {
                wide_list.extend(p.encode_utf16());
                wide_list.push(0);
            }
            wide_list.push(0);

            let header_size = std::mem::size_of::<DROPFILES>();
            let total_bytes = header_size + wide_list.len() * 2;
            let hmem = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, total_bytes)?;
            let ptr = GlobalLock(hmem) as *mut u8;
            if ptr.is_null() {
                return Err(DV_E_FORMATETC.into());
            }
            let df = ptr as *mut DROPFILES;
            (*df).pFiles = header_size as u32;
            (*df).fWide = BOOL(1);
            std::ptr::copy_nonoverlapping(
                wide_list.as_ptr() as *const u8,
                ptr.add(header_size),
                wide_list.len() * 2,
            );
            let _ = GlobalUnlock(hmem);

            Ok(STGMEDIUM {
                tymed: TYMED_HGLOBAL.0 as u32,
                u: STGMEDIUM_0 { hGlobal: hmem },
                pUnkForRelease: std::mem::ManuallyDrop::new(None),
            })
        }
    }

    fn GetDataHere(
        &self,
        _pformatetc: *const FORMATETC,
        _pmedium: *mut STGMEDIUM,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn QueryGetData(&self, pformatetc: *const FORMATETC) -> HRESULT {
        unsafe {
            if !pformatetc.is_null()
                && (*pformatetc).cfFormat == CF_HDROP.0
                && ((*pformatetc).tymed & TYMED_HGLOBAL.0 as u32) != 0
            {
                S_OK
            } else {
                DV_E_FORMATETC
            }
        }
    }

    fn GetCanonicalFormatEtc(
        &self,
        _pformatectin: *const FORMATETC,
        pformatetcout: *mut FORMATETC,
    ) -> HRESULT {
        unsafe {
            if !pformatetcout.is_null() {
                (*pformatetcout).ptd = std::ptr::null_mut();
            }
        }
        HRESULT(0x00040130) // DATA_S_SAMEFORMATETC
    }

    fn SetData(
        &self,
        _pformatetc: *const FORMATETC,
        _pmedium: *const STGMEDIUM,
        _frelease: BOOL,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EnumFormatEtc(&self, _dwdirection: u32) -> windows::core::Result<IEnumFORMATETC> {
        Ok(SingleFormatEnum {
            done: std::sync::atomic::AtomicBool::new(false),
        }
        .into())
    }

    fn DAdvise(
        &self,
        _pformatetc: *const FORMATETC,
        _advf: u32,
        _padvsink: windows_core::Ref<'_, windows::Win32::System::Com::IAdviseSink>,
    ) -> windows::core::Result<u32> {
        Err(E_NOTIMPL.into())
    }

    fn DUnadvise(&self, _dwconnection: u32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EnumDAdvise(&self) -> windows::core::Result<windows::Win32::System::Com::IEnumSTATDATA> {
        Err(E_NOTIMPL.into())
    }
}

pub fn do_drag_drop_files(paths: Vec<String>) -> bool {
    if paths.is_empty() {
        return false;
    }
    let data: IDataObject = FileDropDataObject { paths }.into();
    let src: IDropSource = SimpleDropSource.into();
    let mut effect = DROPEFFECT_NONE;
    unsafe {
        let _ = DoDragDrop(
            &data,
            &src,
            DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK,
            &mut effect,
        );
    }
    effect != DROPEFFECT_NONE
}
