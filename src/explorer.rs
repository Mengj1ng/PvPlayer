//! Explorer integration is per-user and only runs from the explicit menu command.
use super::*;
use std::{io, path::Path};
use windows_sys::Win32::System::{Ole::DROPEFFECT_COPY, Registry::*};

const GROUPS: [&str; 2] = [
    r"Software\Classes\SystemFileAssociations\image\shell\PvPlayer.Preview",
    r"Software\Classes\SystemFileAssociations\video\shell\PvPlayer.Preview",
];
fn check(e: u32) -> io::Result<()> {
    if e == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(e as i32))
    }
}
fn string(sub: &str, name: &str, text: &str) -> io::Result<()> {
    unsafe {
        let mut key = null_mut();
        check(RegCreateKeyExW(
            HKEY_CURRENT_USER,
            wide(sub).as_ptr(),
            0,
            null(),
            0,
            KEY_SET_VALUE,
            null(),
            &mut key,
            null_mut(),
        ))?;
        let val = wide(text);
        let e = RegSetValueExW(
            key,
            wide(name).as_ptr(),
            0,
            REG_SZ,
            val.as_ptr().cast(),
            (val.len() * 2) as u32,
        );
        RegCloseKey(key);
        check(e)
    }
}
pub fn register(on: bool) -> io::Result<()> {
    let exe = std::env::current_exe()?;
    for root in GROUPS {
        let sub = format!(r"{root}\command");
        if on {
            string(&sub, "", &format!("\"{}\" --preview \"%1\"", exe.display()))?;
            string(root, "", "PvPlayer · 快速预览")?;
            string(root, "Icon", &format!("\"{}\",0", exe.display()))?;
            string(root, "MultiSelectModel", "Single")?;
        } else {
            for path in [&sub, root] {
                let e = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, wide(path).as_ptr()) };
                if !matches!(e, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) {
                    check(e)?
                }
            }
        }
    }
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, null(), null());
    }
    Ok(())
}
pub fn enabled() -> bool {
    GROUPS.iter().all(|p| unsafe {
        let mut k = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide(p).as_ptr(), 0, KEY_READ, &mut k) != 0 {
            return false;
        }
        RegCloseKey(k);
        true
    })
}

struct ShellData(*mut std::ffi::c_void);
impl Drop for ShellData {
    fn drop(&mut self) {
        unsafe {
            #[repr(C)]
            struct Vtable {
                query: usize,
                retain: usize,
                release: unsafe extern "system" fn(*mut std::ffi::c_void) -> u32,
            }
            let vt = *self.0.cast::<*const Vtable>();
            ((*vt).release)(self.0);
        }
    }
}
fn shell_data(file: &Path) -> Option<ShellData> {
    if !file.is_absolute() || file.to_string_lossy().starts_with('\\') || !file.is_file() {
        return None;
    }
    let iid = windows_sys::core::GUID::from_u128(0x0000010e_0000_0000_c000_000000000046);
    unsafe {
        let mut full = null_mut();
        if SHParseDisplayName(wide(file).as_ptr(), null_mut(), &mut full, 0, null_mut()) < 0
            || full.is_null()
        {
            return None;
        }
        let parent = ILClone(full);
        let mut obj = null_mut();
        if !parent.is_null() {
            if ILRemoveLastID(parent) != 0 {
                let child = ILFindLastID(full).cast_const();
                let _ = SHCreateDataObject(parent, 1, &child, null_mut(), &iid, &mut obj);
            }
            ILFree(parent);
        }
        ILFree(full);
        if obj.is_null() {
            None
        } else {
            Some(ShellData(obj))
        }
    }
}
pub fn drag(win: HWND, path: &Path) {
    if let Some(obj) = shell_data(path) {
        // Offer COPY only. The shell must never move or delete a source file.
        unsafe {
            SHDoDragDrop(win, obj.0, null_mut(), DROPEFFECT_COPY, &mut 0);
        }
    }
}
#[cfg(test)]
pub fn accepts(path: &Path) -> bool {
    shell_data(path).is_some()
}
