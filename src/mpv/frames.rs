//! Seekable, read-only in-process sources. mpv never supplies a filesystem path.
//! stream_cb.h serializes callbacks per cookie. No callback calls back into mpv.
use super::Mpv;
use std::{
    collections::HashMap,
    ffi::{CStr, c_char, c_void},
    io::{Read, Seek, SeekFrom},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, LazyLock, Mutex, Weak,
        atomic::{AtomicU64, Ordering},
    },
};

pub trait Source: Read + Seek + Send {}
impl<T: Read + Seek + Send> Source for T {}
type Factory = dyn Fn() -> Box<dyn Source> + Send + Sync;
static STREAMS: LazyLock<Mutex<HashMap<u64, Weak<Factory>>>> = LazyLock::new(Default::default);

pub struct Ticket {
    id: u64,
    _keep: Arc<Factory>,
}
impl Ticket {
    pub fn new(open: impl Fn() -> Box<dyn Source> + Send + Sync + 'static) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let open: Arc<Factory> = Arc::new(open);
        STREAMS.lock().unwrap().insert(id, Arc::downgrade(&open));
        Self { id, _keep: open }
    }
    pub fn url(&self) -> String {
        format!("pvframes://{}", self.id)
    }
}
impl Drop for Ticket {
    fn drop(&mut self) {
        if let Ok(mut streams) = STREAMS.lock() {
            streams.remove(&self.id);
        }
    }
}
struct State {
    data: Box<dyn Source>,
    len: i64,
}
type Ptr = *mut c_void;
pub type Open = unsafe extern "C" fn(Ptr, *mut c_char, *mut Info) -> i32;
#[repr(C)]
pub struct Info {
    cookie: Ptr,
    read: unsafe extern "C" fn(Ptr, *mut c_char, u64) -> i64,
    seek: unsafe extern "C" fn(Ptr, i64) -> i64,
    size: unsafe extern "C" fn(Ptr) -> i64,
    close: unsafe extern "C" fn(Ptr),
    cancel: Option<unsafe extern "C" fn(Ptr)>,
}
pub(super) fn register(m: &Mpv) -> Result<(), String> {
    let code = unsafe {
        (m.api.mpv_stream_cb_add_ro)(m.raw(), c"pvframes".as_ptr(), std::ptr::null_mut(), open)
    };
    if code < 0 {
        return Err(m.error_string(code));
    }
    Ok(())
}
unsafe extern "C" fn open(_: Ptr, uri: *mut c_char, out: *mut Info) -> i32 {
    catch_unwind(|| {
        let name = unsafe { CStr::from_ptr(uri) }.to_str().ok()?;
        let id = name.strip_prefix("pvframes://")?.parse::<u64>().ok()?;
        let factory = STREAMS.lock().ok()?.get(&id)?.upgrade()?;
        let mut data = factory();
        let len = i64::try_from(data.seek(SeekFrom::End(0)).ok()?).ok()?;
        data.rewind().ok()?;
        let cookie = Box::into_raw(Box::new(State { data, len })).cast();
        unsafe {
            out.write(Info {
                cookie,
                read,
                seek,
                size,
                close,
                cancel: None,
            })
        }
        Some(0)
    })
    .ok()
    .flatten()
    .unwrap_or(-13)
}
unsafe extern "C" fn read(ptr: Ptr, dst: *mut c_char, n: u64) -> i64 {
    if n == 0 {
        return 0;
    }
    if dst.is_null() || n > isize::MAX as u64 {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let stream = unsafe { &mut *ptr.cast::<State>() };
        let buf = unsafe { std::slice::from_raw_parts_mut(dst.cast(), n as usize) };
        stream.data.read(buf).map_or(-1, |v| v as i64)
    }))
    .unwrap_or(-1)
}
unsafe extern "C" fn seek(ptr: Ptr, pos: i64) -> i64 {
    if pos < 0 {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let stream = unsafe { &mut *ptr.cast::<State>() };
        stream
            .data
            .seek(SeekFrom::Start(pos as u64))
            .map_or(-1, |v| v as i64)
    }))
    .unwrap_or(-1)
}
unsafe extern "C" fn size(ptr: Ptr) -> i64 {
    unsafe { (*ptr.cast::<State>()).len }
}
unsafe extern "C" fn close(ptr: Ptr) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        drop(unsafe { Box::from_raw(ptr.cast::<State>()) })
    }));
}
