//! Local media policy. Query the volume, never infer spindle type from a
//! letter, file extension, or the speed of a single (possibly cached) read.
use crate::prefs;
use pvplayer::engine::MovieBuffer;
use std::time::Instant;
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

#[derive(Clone, Copy)]
pub(super) struct Movie {
    pub cine: bool,
    pub prores: bool,
    pub seconds: f64,
    pub pixels: u64,
    pub rate: f64, // MiB per media second, including audio
}

pub(crate) struct Warmup {
    pub plan: MovieBuffer,
    pub since: Option<Instant>,
    pub last_query: Option<Instant>,
    pub percent: u8,
    pub waiting: bool,
    target: f64,
    full: bool,
    initial_read: Option<f64>,
}

pub(super) fn prepare(path: &Path, cfg: &prefs::Prefs, hdd: bool) -> Option<Warmup> {
    if cfg[prefs::mov_buffer] == 2
        || cfg[prefs::workload] == 3
        || crate::studio::pressure(Instant::now()).0
    {
        return None;
    }
    let movie = super::video_rate::production_mov(path)?;
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut mem = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut mem) } == 0 {
        return None;
    }
    Warmup::new(movie, cfg, hdd, mem.ullAvailPhys >> 20)
}

impl Warmup {
    fn new(m: Movie, cfg: &prefs::Prefs, hdd: bool, available_mib: u64) -> Option<Self> {
        let full = cfg[prefs::mov_buffer] == 1;
        if !full && !hdd && !m.cine || available_mib < 3072 {
            return None;
        }
        let budget = (available_mib / 5).min(8192) as u32;
        let seconds = if cfg[prefs::prefetch] == 0 {
            12.
        } else {
            ahead(cfg, hdd, false).parse().ok()?
        };
        let bytes = ((m.seconds.min(seconds) * m.rate * 1.1).ceil() as u32).max(160);
        let packets_mib = match cfg[prefs::cache] {
            1 => 320,
            2 => 640,
            _ => bytes.min(if m.cine { budget / 3 } else { budget }),
        }
        .min(budget);
        let per_frame = (m.pixels * 8).div_ceil(1 << 20) as u32;
        let frames = if m.cine {
            ((budget - packets_mib) / per_frame).min(96)
        } else {
            0
        };
        let target = (packets_mib as f64 * 0.85 / m.rate)
            .min(seconds * 0.9)
            .min(m.seconds);
        Some(Self {
            plan: MovieBuffer {
                packets_mib,
                frames,
                frames_mib: frames * per_frame,
                slices: m.prores && hdd,
            },
            since: None,
            last_query: None,
            percent: 0,
            waiting: true,
            target,
            full,
            initial_read: None,
        })
    }
    // The first frame stays visible. Only the initial automatic play is
    // deferred. Manual pause, seek and step must never arm an auto-resume.
    pub(super) fn progress(&mut self, st: &super::Status, elapsed: f64) -> u8 {
        let read = st.cache_end.max(st.buffer.unwrap_or_default());
        if elapsed >= 0.1 {
            self.initial_read.get_or_insert(read);
        }
        let complete = read >= st.dur - 1.5 / st.fps;
        let mut io = if complete {
            1.
        } else {
            read / self.target.max(0.01)
        };
        if !self.full && elapsed >= 0.65 {
            // Fast or OS-cached source: start with a short lead. On a slow
            // spindle wait for the estimated deficit, with room for bursts.
            // Exclude packets already read before the first frame. Counting
            // them again misclassifies cold drives as warmed-up SSDs.
            let speed = ((read - self.initial_read.unwrap_or(read)) / elapsed).clamp(0., 1.4);
            let need = (st.dur * (1. - speed * 0.78)).max(0.8).min(self.target);
            io = io.max(read / need.max(0.01));
        }
        // Estimate time for decoding. libmpv does not report how many
        // frames are queued, so this is not a decoded frame counter.
        let queue = if self.plan.frames == 0 {
            1.
        } else {
            let count = (self.plan.frames as f64).min(st.dur * st.fps * 0.32);
            elapsed / (count / 18.).max(0.1)
        };
        self.percent = self
            .percent
            .max((100. * io.min(queue)).clamp(0., 100.) as u8);
        self.percent
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(cine: bool) -> Movie {
        Movie {
            cine,
            prores: !cine,
            seconds: 12.,
            pixels: 3840 * 2160,
            rate: 460.,
        }
    }
    #[test]
    fn mov_policy_preserves_fast_and_low_memory_paths() {
        let mut c = prefs::Prefs::default();
        assert!(Warmup::new(sample(false), &c, false, 64000).is_none());
        assert!(Warmup::new(sample(true), &c, true, 3000).is_none());
        c[prefs::mov_buffer] = 1;
        let p = Warmup::new(sample(false), &c, false, 64000).unwrap().plan;
        assert!(!p.slices && p.frames == 0);
        c[prefs::cache] = 1;
        assert_eq!(
            Warmup::new(sample(true), &c, true, 64000)
                .unwrap()
                .plan
                .packets_mib,
            320
        );
    }
    proptest::proptest! {
        #[test]
        fn bounded_mov_queues(available in 3072u64..200000, width in 2560u64..8193,
            rate in 48u32..2048, cine in proptest::bool::ANY, cache in 0usize..3) {
            let mut c = prefs::Prefs::default();
            c[prefs::cache] = cache;
            let m = Movie { pixels: width*2160, rate: rate as f64, ..sample(cine) };
            let p = Warmup::new(m, &c, true, available).unwrap().plan;
            proptest::prop_assert!(u64::from(p.frames_mib + p.packets_mib) <= (available / 5).min(8192));
            proptest::prop_assert!(p.frames <= 96 && (cine || p.frames == 0));
            proptest::prop_assert!(p.packets_mib >= 160);
        }
    }
    #[test]
    fn warmup_ignores_initial_packets_and_retains_progress() {
        let c = prefs::Prefs::default();
        let mut w = Warmup::new(sample(false), &c, true, 64000).unwrap();
        let mut st = super::super::Status {
            dur: 12.,
            fps: 30.,
            cache_end: 1.,
            ..Default::default()
        };
        let n = w.progress(&st, 0.15);
        assert!(n > 0 && n < 20);
        assert_eq!(w.progress(&st, 0.7), n);
        st.cache_end = 0.8;
        assert_eq!(w.progress(&st, 1.), n);
        st.cache_end = 11.97;
        assert_eq!(w.progress(&st, 4.), 100);
        let mut cine = Warmup::new(sample(true), &c, true, 64000).unwrap();
        assert!(cine.progress(&st, 1.) < 100);
        assert_eq!(cine.progress(&st, 6.), 100);
    }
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
