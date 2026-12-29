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

/// The requested speed belongs to the user. This controller only sets a
/// temporary upper bound, never a permanent preference or a new timebase.
pub(crate) struct Pace {
    pub applied: f64,
    pub initial: f64,
    pub automatic: bool,
    supply: f64,
    seed: f64,
    sample: Option<(f64, f64)>,
    last: Option<(f64, f64, i64)>,
    decode_fps: f64,
    credit: f64,
    hdd: bool,
}

impl Pace {
    fn new(movie: Movie, hdd: bool, automatic: bool) -> Self {
        // Start moving with the first decoded frame. A cautious seed lasts
        // only until we observe this file's actual media-time read rate.
        let supply = if hdd { 78. / movie.rate } else { 2. };
        let initial =
            ((supply * 0.74).min(if movie.cine { 0.50 } else { 1. }) * 100.).round() / 100.;
        Self {
            applied: 1.,
            initial: initial.max(0.04),
            automatic,
            supply,
            seed: supply,
            sample: None,
            last: None,
            decode_fps: 19.,
            credit: 0.,
            hdd,
        }
    }

    pub fn reset(&mut self) {
        self.supply = self.seed;
        self.last = None;
        self.sample = None;
        self.credit = 0.;
    }

    pub fn update(&mut self, st: &super::Status, seconds: f64, target: f64, frames: u32) -> f64 {
        let fps = st.fps;
        if !self.automatic || st.dur <= 0. || fps <= 0. || st.eof {
            return target;
        }
        let remain = (st.dur - st.pos).max(0.);
        let drops = st.drops + st.decoder_drops;
        let (t0, p0, prev_drops) = self.last.unwrap_or((seconds, st.pos, drops));
        let dt = seconds - t0;
        if self.last.is_some() && dt < 0.24 && st.pos >= p0 {
            return self.applied.min(target);
        }
        if st.pos + 0.01 < p0 || st.pos - p0 > dt * target + 0.5 {
            self.reset();
        }
        let read = if st.cache_end > 0. {
            st.cache_end
        } else {
            st.pos + st.buffer.unwrap_or_default()
        }
        .min(st.dur);
        let (at, old) = *self.sample.get_or_insert((seconds, read));
        let lead = (read - st.pos).max(0.);
        if seconds - at >= 1.15 {
            let input = ((read - old) / (seconds - at)).clamp(0., 4.);
            // A full packet queue intentionally stops reading. Do not
            // mistake a sleeping reader for a sudden collapse in disk speed.
            if input > 0. || lead < 0.4 {
                self.supply = 0.48 * self.supply + 0.52 * input;
            }
            self.sample = Some((seconds, read));
        }
        let mut limit = target;
        if self.hdd && read < st.dur - 1.1 / fps {
            // Reserve time for a slow revolution or a larger-than-usual
            // frame. Release the cap as soon as the tail can play through.
            let reserve = (self.supply * 1.6).clamp(0.24, 1.1);
            let safe = self.supply * 0.78;
            let covered = lead >= reserve && (remain - lead) * target <= (remain - reserve) * safe;
            if !covered {
                let correction = ((lead - reserve) / reserve * 0.18).clamp(-0.25, 1.);
                limit = limit.min(self.supply * (0.92 + correction));
                // A warm cache can race ahead before the first full
                // throughput sample. Spend at most half the available lead.
                if lead > 1.5 {
                    limit = limit.max(lead / 2.).min(target);
                }
            }
        }
        if frames > 0 {
            // A fast SSD can fill the packet cache before CineForm has
            // decoded it. Account separately for bounded decoder headroom.
            if drops > prev_drops {
                self.decode_fps = (self.applied * fps * 0.82).clamp(2., self.decode_fps);
                self.credit = 0.;
            } else if self.last.is_some() {
                self.credit = (self.credit + dt * self.decode_fps / fps - (st.pos - p0))
                    .clamp(0., (frames as f64 / fps).min(lead));
                // The demux reader can pull ahead of presentation. Discount
                // the decoder's own in-flight frames before granting credit.
                if let Some(packets) = st.buffer {
                    let queued = (lead - packets - 0.45).clamp(0., frames as f64 / fps);
                    self.credit = self.credit.max(queued);
                    if queued > 1. && dt <= 1. {
                        self.decode_fps =
                            (self.decode_fps + dt * (queued - 1.) * 1.5).min(fps.max(19.));
                    }
                }
            }
            let decode = self.decode_fps / fps;
            if self.credit < remain * (1. - decode / target) + 1. / fps
                && remain > 2. / fps
                && self.credit < 2.0
            {
                limit = limit.min(decode * 0.9);
            }
        }
        self.last = Some((seconds, st.pos, drops));
        if limit >= target {
            return target;
        }
        let rate = ((limit * 100.).round() / 100.).max(0.04).min(target);
        if (rate - self.applied).abs() < (self.applied * 0.09).max(0.009) {
            self.applied.min(target)
        } else {
            rate
        }
    }
}

pub(crate) struct Warmup {
    pub pace: Pace,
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
            pace: Pace::new(m, hdd, !full && !cfg.flag(prefs::bitstream)),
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
        assert!(
            Warmup::new(sample(false), &c, true, 64000)
                .unwrap()
                .pace
                .automatic
        );
        c[prefs::bitstream] = 1;
        assert!(
            !Warmup::new(sample(false), &c, true, 64000)
                .unwrap()
                .pace
                .automatic
        );
        c[prefs::bitstream] = 0;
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
        fn pace_bounds_and_tail_recovery(target in 0.2f64..=4., rate in 48u32..2048,
            fps in 24u32..=120, progress in 0f64..10., lead in 0f64..2., cine in proptest::bool::ANY) {
            let mut pace = Pace::new(Movie {rate: rate as f64, ..sample(cine)}, true, true);
            let mut st = super::super::Status {dur:12., fps:fps as f64, pos:progress,
                cache_end:progress+lead, ..Default::default()};
            let frames = if cine {60} else {0};
            for n in 0..8 {
                pace.applied = pace.update(&st, n as f64 * 0.3, target, frames);
                proptest::prop_assert!((0.04..=target).contains(&pace.applied));
            }
            st.cache_end = st.dur;
            st.pos = st.dur - 1. / st.fps;
            proptest::prop_assert_eq!(pace.update(&st, 3., target, frames), target);
        }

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
    fn pace_tracks_slow_read_and_releases_on_refill() {
        let mut pace = Pace::new(sample(false), true, true);
        let mut st = super::super::Status {
            dur: 12.,
            fps: 30.,
            ..Default::default()
        };
        for n in 0..20 {
            let time = n as f64 * 0.3;
            st.cache_end = 0.1 + time * 0.16;
            pace.applied = pace.update(&st, time, 1., 0);
            assert!((0.08..0.2).contains(&pace.applied));
            st.pos += pace.applied * 0.3;
            assert!(st.pos < st.cache_end);
        }
        st.cache_end = st.dur;
        assert_eq!(pace.update(&st, 6., 1., 0), 1.);
        pace.reset();
        assert_eq!(pace.supply, pace.seed);
        assert!(pace.last.is_none() && pace.sample.is_none());
        let mut cine = Pace::new(sample(true), false, true);
        cine.applied = cine.update(&st, 0., 1., 60);
        assert!(cine.applied < 1.);
        st.drops = 2;
        assert!(cine.update(&st, 0.4, 1., 60) < cine.applied);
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
