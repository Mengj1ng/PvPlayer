//! Deterministic boundary sweeps. No filesystem, media backend, or display.
use pvplayer::{
    app::{
        media_ext::{
            SEQUENCE_IMAGES, SUBTITLE_EXTENSIONS, SUPPORTED_MEDIA_EXTENSIONS, is_sequence_image,
            is_subtitle, is_supported_media, media_dialog_filter_spec,
        },
        play_queue::PlayQueue,
    },
    quality,
    timecode::Timeline,
};
use std::path::PathBuf;

#[test]
fn reject_offsets_between_different_nominal_grids() {
    // At the rounding boundary a tiny fps difference changes the number
    // of labels per day. One side otherwise wraps against the wrong day.
    for base in 1..240 {
        let boundary = base as f64 + 0.5;
        let a = Timeline::new(boundary - 0.00001, "00:00:00:00").unwrap();
        let b = Timeline::new(boundary + 0.00001, "23:59:59:00").unwrap();
        assert!(a.sourced && b.sourced);
        assert_eq!(a.offset_to(b), None);
        assert_eq!(b.offset_to(a), None);
    }
}

#[cfg(windows)]
#[test]
fn queue_keys_preserve_every_unpaired_utf16_unit() {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    let batch = |suffix: &str| {
        PlayQueue::from_paths((0xd800..=0xdfff).map(|unit| {
            let mut name = OsString::from_wide(&[unit]);
            name.push(suffix);
            PathBuf::from(name)
        }))
    };
    let mut q = batch(".mP4");
    assert_eq!(q.len(), 2048);
    assert!(q.select(2047));
    assert_eq!(q.append(batch(".Mp4")), 0);
    assert_eq!(q.cursor(), 2047);
}

#[test]
fn all_extensions_roundtrip_through_dialog_and_queue() {
    let spec = media_dialog_filter_spec();
    for ext in SUPPORTED_MEDIA_EXTENSIONS
        .iter()
        .chain(SEQUENCE_IMAGES)
        .chain(SUBTITLE_EXTENSIONS)
    {
        let expect_sub = SUBTITLE_EXTENSIONS.contains(ext);
        let expect_sequence = SEQUENCE_IMAGES.contains(ext);
        let filter = format!("*.{ext}");
        assert_eq!(spec.split(';').filter(|p| *p == filter).count(), 1);
        for mask in 0..(1 << ext.len()) {
            let suffix: String = ext
                .chars()
                .enumerate()
                .map(|(i, c)| {
                    if mask & (1 << i) == 0 {
                        c
                    } else {
                        c.to_ascii_uppercase()
                    }
                })
                .collect();
            let p = PathBuf::from(format!(r"序列.v1\PV 🧭.001.{suffix}"));
            assert_eq!(is_sequence_image(&p), expect_sequence);
            assert_eq!(is_supported_media(&p), !expect_sub);
            assert_eq!(is_subtitle(&p), expect_sub);
            let mut queue = PlayQueue::from_paths([p.clone(), p.clone(), p.with_extension("bak")]);
            assert_eq!(queue.len(), usize::from(!expect_sub));
            assert!(!queue.select(usize::MAX));
            assert_eq!(queue.current(), (!expect_sub).then_some(p.as_path()));
        }
    }
}

#[test]
fn transfer_and_colour_error_sweep() {
    // Signal domain checks only. Physical display validation requires an instrument.
    let mut previous = [0.0, 0.0];
    for i in 0..=65535 {
        let v = f64::from(i) / 65535.;
        let next = [quality::pq(v * 10000.), quality::hlg(v)];
        for (n, p) in next.iter().zip(previous) {
            assert!(n.is_finite() && *n >= p && *n <= 1.000001);
        }
        previous = next;
    }
    let mut seed = 0x706f7465_746f00a1_u64;
    let mut sample = || {
        quality::lab(quality::xyz([(); 3].map(|_| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            (seed >> 54) as f64 / 1023.
        })))
    };
    for _ in 0..32768 {
        let a = sample();
        let b = sample();
        let d = quality::delta(a, b);
        assert!(d.is_finite() && d >= 0.);
        assert_eq!(quality::delta(a, a), 0.);
        assert!((quality::delta(b, a) - d).abs() < 1e-9);
    }
}
