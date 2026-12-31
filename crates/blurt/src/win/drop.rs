//! Dropping text, links and files. A hand-written COM `IDropTarget`: one for the bar, one for the notes.
use super::{post, util::*, Mail};
use std::{ffi::c_void, ptr::null_mut};
use windows_sys::{
    core::{GUID, HRESULT},
    Win32::{
        Foundation::*,
        System::{Com::*, DataExchange::RegisterClipboardFormatW, Memory::*, Ole::*},
        UI::Shell::{DragQueryFileW, HDROP},
    },
};

type This = *mut Target;
type Object = *mut *const [*const c_void; 6];

#[repr(C)]
struct Target {
    table: *const Table,
    notes: bool,
}

#[repr(C)]
struct Table {
    query: unsafe extern "system" fn(This, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(This) -> u32,
    release: unsafe extern "system" fn(This) -> u32,
    enter: unsafe extern "system" fn(This, Object, u32, POINTL, *mut u32) -> HRESULT,
    over: unsafe extern "system" fn(This, u32, POINTL, *mut u32) -> HRESULT,
    leave: unsafe extern "system" fn(This) -> HRESULT,
    drop: unsafe extern "system" fn(This, Object, u32, POINTL, *mut u32) -> HRESULT,
}
static TABLE: Table = Table {
    query,
    add_ref: count,
    release: count,
    enter,
    over,
    leave,
    drop: dropped,
};

/// Accept drops on a window and its children. Call `RevokeDragDrop` when the window goes.
pub fn accept(h: HWND, notes: bool) {
    // Never freed: it is a few bytes, and Windows may hold it until the window is gone.
    let t = Box::leak(Box::new(Target {
        table: &TABLE,
        notes,
    }));
    unsafe {
        RegisterDragDrop(h, (t as This).cast());
    }
}

unsafe extern "system" fn query(this: This, id: *const GUID, out: *mut *mut c_void) -> HRESULT {
    // IUnknown and IDropTarget share everything but the first field.
    let g = &*id;
    let ours = matches!(g.data1, 0 | 0x122)
        && g.data2 == 0
        && g.data3 == 0
        && g.data4 == [0xC0, 0, 0, 0, 0, 0, 0, 0x46];
    *out = if ours { this.cast() } else { null_mut() };
    if ours {
        S_OK
    } else {
        E_NOINTERFACE
    }
}
unsafe extern "system" fn count(_: This) -> u32 {
    1
}

/// Only ever copy or link, so the source never deletes its original.
unsafe fn offer(effect: *mut u32) {
    *effect = [DROPEFFECT_COPY, DROPEFFECT_LINK]
        .into_iter()
        .find(|e| *effect & e != 0)
        .unwrap_or(DROPEFFECT_NONE);
}
unsafe extern "system" fn enter(
    _: This,
    _: Object,
    _: u32,
    _: POINTL,
    effect: *mut u32,
) -> HRESULT {
    offer(effect);
    S_OK
}
unsafe extern "system" fn over(_: This, _: u32, _: POINTL, effect: *mut u32) -> HRESULT {
    offer(effect);
    S_OK
}
unsafe extern "system" fn leave(_: This) -> HRESULT {
    S_OK
}

unsafe extern "system" fn dropped(
    this: This,
    data: Object,
    _: u32,
    _: POINTL,
    effect: *mut u32,
) -> HRESULT {
    offer(effect);
    // The other program waits for us, so only note what arrived and act on it afterwards.
    let mail = match (file(data), text(data)) {
        (Some(f), _) if !(*this).notes => Some(Mail::File(f)),
        (Some(f), _) => Some(Mail::ForNotes(f)),
        (None, Some(t)) if (*this).notes => Some(Mail::ForNotes(t)),
        (None, Some(t)) => Some(Mail::Text(t)),
        _ => None,
    };
    match mail {
        Some(m) => post(m),
        None => *effect = DROPEFFECT_NONE,
    }
    S_OK
}

unsafe fn get<R>(data: Object, format: u16, f: impl FnOnce(HGLOBAL) -> Option<R>) -> Option<R> {
    let get_data: unsafe extern "system" fn(Object, *const FORMATETC, *mut STGMEDIUM) -> HRESULT =
        std::mem::transmute((**data)[3]);
    let want = FORMATETC {
        cfFormat: format,
        ptd: null_mut(),
        dwAspect: DVASPECT_CONTENT,
        lindex: -1,
        tymed: TYMED_HGLOBAL as u32,
    };
    let mut got: STGMEDIUM = std::mem::zeroed();
    if get_data(data, &want, &mut got) < 0 {
        return None;
    }
    let r = if got.tymed == TYMED_HGLOBAL as u32 && !got.u.hGlobal.is_null() {
        f(got.u.hGlobal)
    } else {
        None
    };
    ReleaseStgMedium(&mut got);
    r
}
unsafe fn file(data: Object) -> Option<String> {
    get(data, 15 /* CF_HDROP */, |h| {
        let mut b = [0u16; 4096];
        let n = DragQueryFileW(h as HDROP, 0, b.as_mut_ptr(), b.len() as u32);
        (n > 0).then(|| unwide(&b))
    })
}
unsafe fn text(data: Object) -> Option<String> {
    // Browsers give a link's address here, and sometimes only its title as plain text.
    let link = RegisterClipboardFormatW(wide("UniformResourceLocatorW").as_ptr()) as u16;
    [link, 13 /* CF_UNICODETEXT */]
        .into_iter()
        .find_map(|format| {
            get(data, format, |h| {
                let p = GlobalLock(h) as *const u16;
                if p.is_null() {
                    return None;
                }
                let s = unwide(std::slice::from_raw_parts(p, GlobalSize(h) / 2));
                GlobalUnlock(h);
                (!s.trim().is_empty()).then_some(s)
            })
        })
}
