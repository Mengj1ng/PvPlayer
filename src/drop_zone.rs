//! STA IDropTarget. Only file paths are accepted, never streams or shell commands.
use super::*;
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
};
use windows_sys::{
    Win32::System::{
        Com::{FORMATETC, STGMEDIUM},
        Ole::*,
    },
    core::GUID,
};
type Ptr = *mut c_void;
type Callback = unsafe extern "system" fn(*mut Target, Ptr, u32, POINTL, *mut u32) -> i32;
#[repr(C)]
struct Vtable {
    query: unsafe extern "system" fn(*mut Target, *const GUID, *mut Ptr) -> i32,
    retain: unsafe extern "system" fn(*mut Target) -> u32,
    release: unsafe extern "system" fn(*mut Target) -> u32,
    enter: Callback,
    over: unsafe extern "system" fn(*mut Target, u32, POINTL, *mut u32) -> i32,
    leave: unsafe extern "system" fn(*mut Target) -> i32,
    drop: Callback,
}
#[repr(C)]
struct Target {
    vt: &'static Vtable,
    refs: Cell<u32>,
    paths: RefCell<Vec<PathBuf>>,
}
static VT: Vtable = Vtable {
    query,
    retain,
    release,
    enter,
    over,
    leave,
    drop: finish,
};
unsafe extern "system" fn query(p: *mut Target, id: *const GUID, out: *mut Ptr) -> i32 {
    unsafe {
        if out.is_null() || id.is_null() {
            return E_POINTER;
        }
        *out = null_mut();
        let g = &*id;
        if !matches!(g.data1, 0 | 0x122)
            || g.data2 != 0
            || g.data3 != 0
            || g.data4 != [192, 0, 0, 0, 0, 0, 0, 70]
        {
            return E_NOINTERFACE;
        }
        *out = p.cast();
        retain(p);
        S_OK
    }
}
unsafe extern "system" fn retain(p: *mut Target) -> u32 {
    unsafe {
        let n = (*p).refs.get() + 1;
        (*p).refs.set(n);
        n
    }
}
unsafe extern "system" fn release(p: *mut Target) -> u32 {
    unsafe {
        let n = (*p).refs.get() - 1;
        (*p).refs.set(n);
        if n == 0 {
            drop(Box::from_raw(p));
        }
        n
    }
}
unsafe fn files(obj: Ptr) -> Vec<PathBuf> {
    if obj.is_null() {
        return vec![];
    }
    unsafe {
        // IDataObject::GetData follows the three IUnknown slots.
        let table = *obj.cast::<*const Ptr>();
        let get: unsafe extern "system" fn(Ptr, *const FORMATETC, *mut STGMEDIUM) -> i32 =
            std::mem::transmute(*table.add(3));
        let fmt = FORMATETC {
            cfFormat: 15,
            dwAspect: 1,
            lindex: -1,
            tymed: 1,
            ..Default::default()
        };
        let mut m = STGMEDIUM::default();
        if get(obj, &fmt, &mut m) < 0 {
            return vec![];
        }
        let paths = if m.tymed == 1 && !m.u.hGlobal.is_null() {
            dropped(m.u.hGlobal)
        } else {
            vec![]
        };
        ReleaseStgMedium(&mut m);
        paths
    }
}
unsafe extern "system" fn enter(
    p: *mut Target,
    obj: Ptr,
    key: u32,
    pt: POINTL,
    e: *mut u32,
) -> i32 {
    unsafe {
        let paths = files(obj);
        (*p).paths.replace(paths);
        over(p, key, pt, e)
    }
}
fn update(f: impl FnOnce(&mut App)) {
    APP.with(|a| {
        if let Ok(mut cell) = a.try_borrow_mut()
            && let Some(a) = cell.as_mut()
        {
            f(a)
        }
    });
}
fn client(a: &App, pt: POINTL) -> POINT {
    let mut pt = POINT { x: pt.x, y: pt.y };
    unsafe {
        ScreenToClient(a.win, &mut pt);
    }
    pt
}
unsafe extern "system" fn over(p: *mut Target, _: u32, pt: POINTL, e: *mut u32) -> i32 {
    unsafe {
        let paths = (*p).paths.borrow();
        *e &= u32::from(!paths.is_empty());
        update(|a| {
            let pt = client(a, pt);
            let (x, y) = (
                (pt.x as f32 / a.v.scale) as i32,
                (pt.y as f32 / a.v.scale) as i32,
            );
            let v = a.v.viewport();
            let show = *e != 0
                && v.hit((x, y))
                && a.session.ready
                && a.session.st.w > 0
                && paths.len() == 1
                && crate::library::video(&paths[0]);
            if show {
                let w = (v.2 - 20).clamp(260, 484);
                let r = R((v.2 - w) / 2, v.1 + (v.3 - 90) / 2, w, 90);
                let state = Some((r, x >= v.2 / 2));
                if state != a.dropping {
                    if a.dropping.is_none() {
                        a.hide_preview();
                        if a.v.motion {
                            a.drop_fade.begin(a.popup_win, reveal::POPUP_MS);
                            a.timer = 16;
                            SetTimer(a.win, 1, 16, None);
                        }
                    }
                    a.dropping = state;
                    a.show_bubble(r);
                    InvalidateRect(a.popup_win, null(), 0);
                }
            } else {
                a.end_drop();
            }
        });
        S_OK
    }
}
unsafe extern "system" fn leave(p: *mut Target) -> i32 {
    unsafe {
        (*p).paths.borrow_mut().clear();
    }
    update(App::end_drop);
    S_OK
}
unsafe extern "system" fn finish(p: *mut Target, obj: Ptr, _: u32, pt: POINTL, e: *mut u32) -> i32 {
    unsafe {
        let paths = files(obj);
        (*p).paths.borrow_mut().clear();
        let allowed = *e & 1;
        *e = 0;
        update(|a| {
            let pt = client(a, pt);
            a.end_drop();
            if allowed != 0 && !paths.is_empty() {
                a.receive(paths, true, pt);
                a.refresh();
                *e = 1;
            }
        });
        S_OK
    }
}
pub struct Registration(HWND);
impl Drop for Registration {
    fn drop(&mut self) {
        unsafe {
            RevokeDragDrop(self.0);
            OleUninitialize();
        }
    }
}
pub fn register(win: HWND) -> Option<Registration> {
    unsafe {
        if OleInitialize(null()) < 0 {
            return None;
        }
        let t = Box::into_raw(Box::new(Target {
            vt: &VT,
            refs: Cell::new(1),
            paths: RefCell::default(),
        }));
        DragAcceptFiles(win, 0);
        let ok = RegisterDragDrop(win, t.cast()) >= 0;
        release(t);
        if ok {
            Some(Registration(win))
        } else {
            OleUninitialize();
            DragAcceptFiles(win, 1);
            None
        }
    }
}
impl App {
    fn end_drop(&mut self) {
        if self.dropping.take().is_some() {
            self.hide_preview();
        }
    }
    pub(super) fn receive(&mut self, paths: Vec<PathBuf>, client: bool, pt: POINT) {
        self.v.entry = None;
        self.hide_preview();
        let scale = self.v.scale;
        let point = ((pt.x as f32 / scale) as i32, (pt.y as f32 / scale) as i32);
        let R(_, top, video_w, _) = self.v.viewport();
        let queue = client
            && self.v.panel == Panel::Queue
            && point.0 >= video_w
            && (top..self.v.h
                - if video_w < 560 {
                    self.v.bottom_height()
                } else {
                    0
                })
                .contains(&point.1);
        let edge = client
            && self.v.viewport().hit(point)
            && self.session.ready
            && paths.len() == 1
            && point.0 >= video_w / 2
            && self.session.st.w > 0
            && crate::library::video(&paths[0])
            && !paths[0].is_dir()
            && !pvplayer::app::media_ext::is_subtitle(&paths[0]);
        if queue {
            let added = self.session.enqueue(paths);
            if added > 0 {
                self.v.offset = self.session.queue.len().saturating_sub(1);
                self.v.reveal_current = true;
            }
        } else if edge {
            self.compare_file(paths[0].clone())
        } else {
            self.end_input(true);
            if self.session.notes.dirty()
                && paths
                    .iter()
                    .any(|p| !pvplayer::app::media_ext::is_subtitle(p))
            {
                self.session.notice = Some("请先保存当前批注".into());
                return;
            }
            self.session.open(paths);
        }
    }
}
