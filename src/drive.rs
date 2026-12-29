//! Local media policy. Query the volume, never infer spindle type from a
//! letter, file extension, or the speed of a single (possibly cached) read.
use crate::prefs;
use std::{
    mem::size_of,
    os::windows::ffi::OsStrExt,
    path::{Component, Path, Prefix},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{
        CreateFileW, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDriveTypeW,
        GetVolumeNameForVolumeMountPointW, GetVolumePathNameW, OPEN_EXISTING,
    },
    System::{
        IO::DeviceIoControl,
        Ioctl::{
            DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery,
            STORAGE_PROPERTY_QUERY, StorageDeviceSeekPenaltyProperty,
        },
        WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE},
    },
};

pub(super) fn rotational(path: &Path) -> Option<bool> {
    let full = std::path::absolute(path).ok()?;
    let Some(Component::Prefix(prefix)) = full.components().next() else {
        return None;
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return None;
    };
    let root = [letter as u16, 58, 92, 0];
    let path: Vec<_> = full.as_os_str().encode_wide().chain([0]).collect();
    let mut mount = vec![0u16; path.len().max(260) + 1];
    let mut volume = [0u16; 64];
    // A zero-access volume handle only queries device metadata. Some USB
    // bridges and virtual volumes don't expose it. Leave those on standard I/O.
    unsafe {
        if !matches!(GetDriveTypeW(root.as_ptr()), DRIVE_FIXED | DRIVE_REMOVABLE)
            || GetVolumePathNameW(path.as_ptr(), mount.as_mut_ptr(), mount.len() as u32) == 0
            || GetVolumeNameForVolumeMountPointW(
                mount.as_ptr(),
                volume.as_mut_ptr(),
                volume.len() as u32,
            ) == 0
        {
            return None;
        }
        let last = volume.iter().position(|x| *x == 0)?.checked_sub(1)?;
        if volume[last] != 92 {
            return None;
        }
        volume[last] = 0;
        let handle = CreateFileW(
            volume.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            null(),
            OPEN_EXISTING,
            0,
            null_mut(),
        );
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }
        let query = STORAGE_PROPERTY_QUERY {
            PropertyId: StorageDeviceSeekPenaltyProperty,
            QueryType: PropertyStandardQuery,
            ..Default::default()
        };
        let mut descriptor = DEVICE_SEEK_PENALTY_DESCRIPTOR::default();
        let mut bytes = 0;
        let size = size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>() as u32;
        let ok = DeviceIoControl(
            handle,
            IOCTL_STORAGE_QUERY_PROPERTY,
            (&raw const query).cast(),
            size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            (&raw mut descriptor).cast(),
            size,
            &mut bytes,
            null_mut(),
        );
        CloseHandle(handle);
        (ok != 0 && bytes >= size && descriptor.Size >= size)
            .then_some(descriptor.IncursSeekPenalty)
    }
}

pub(super) fn enabled(path: &Path, cfg: &prefs::Prefs) -> bool {
    match cfg[prefs::disk_mode] {
        1 => true,
        2 => false,
        _ => rotational(path).unwrap_or(false),
    }
}

pub(crate) fn ahead(cfg: &prefs::Prefs, hdd: bool, drag: bool) -> &'static str {
    if hdd && drag {
        return "0.10";
    }
    if hdd && cfg[prefs::prefetch] == 0 {
        return if cfg[prefs::workload] == 3 { "3" } else { "12" };
    }
    ["1.5", "3", "6", "10"][cfg[prefs::prefetch]]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn read_ahead_tracks_transport_and_respects_manual_choices() {
        let mut c = prefs::Prefs::default();
        assert_eq!(ahead(&c, false, false), "1.5");
        assert_eq!(ahead(&c, true, false), "12");
        assert_eq!(ahead(&c, true, true), "0.10");
        assert_eq!(ahead(&c, false, true), "1.5");
        c[prefs::workload] = 3;
        assert_eq!(ahead(&c, true, false), "3");
        for i in 1..4 {
            c[prefs::prefetch] = i;
            assert_eq!(ahead(&c, true, false), ahead(&c, false, false));
        }
    }
    #[test]
    #[ignore = "real Windows volumes, pass media paths via PV_HDD and PV_SSD"]
    fn storage_probe() {
        for (name, expected) in [("PV_HDD", true), ("PV_SSD", false)] {
            if let Some(file) = std::env::var_os(name) {
                let at = std::time::Instant::now();
                let actual = rotational(Path::new(&file));
                eprintln!("{name}: {actual:?} in {:?}", at.elapsed());
                assert_eq!(actual, Some(expected));
            }
        }
    }
}
