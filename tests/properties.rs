//! Regression properties spanning user-visible playback and review contracts.
use proptest::prelude::*;
use pvplayer::{app::play_queue::PlayQueue, engine, timecode::Timeline};
use std::path::PathBuf;
fn clip(n: u16) -> PathBuf {
    PathBuf::from(format!("片段{n}.mp4"))
}
proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: Some(Box::new(proptest::test_runner::FileFailurePersistence::WithSource("regressions"))),
        .. ProptestConfig::default()
    })]
    #[test]
    fn queue_append_preserves_cursor_and_is_idempotent(
        first in prop::collection::vec(0u16..100,1..40),
        extra in prop::collection::vec(0u16..100,0..40), pick in 0usize..40
    ){
        let mut q=PlayQueue::from_paths(first.iter().copied().map(clip));
        q.select(pick%q.len());
        let before=q.items().to_vec();
        let old=q.current().unwrap().to_owned();
        let incoming=||PlayQueue::from_paths(extra.iter().copied().map(clip));
        let added=q.append(incoming());
        prop_assert_eq!(before.len()+added,q.len());
        prop_assert_eq!(&q.items()[..before.len()],before.as_slice());
        prop_assert_eq!(q.current(),Some(old.as_path()));
        prop_assert_eq!(q.append(incoming()),0);
        prop_assert!(!q.select(q.len()));
        prop_assert_eq!(q.current(),Some(old.as_path()));
    }

    #[test]
    fn timecode_roundtrips_over_midnight(rate in prop::sample::select(vec![
        23.976,24.,25.,29.97,30.,48.,50.,59.94,60.,100.,120.,240.]),
        frame in 0u64..1_900_000, start in 0u64..20_000_000){
        let base=Timeline::new(rate,"").unwrap();
        let tc=Timeline::new(rate,&base.format(base.seconds(start))).unwrap();
        prop_assert!(tc.sourced);
        let label=tc.format(tc.seconds(frame));
        let digits:String=label.chars().filter(char::is_ascii_digit).collect();
        prop_assert_eq!(tc.frame(tc.address(&label).unwrap()),frame);
        prop_assert_eq!(tc.frame(tc.address(&digits).unwrap()),frame);
        prop_assert_eq!(tc.relative().format(tc.seconds(frame)),base.format(base.seconds(frame)));
    }

    #[test]
    fn signed_fields_are_never_timecode(rate in 1u32..241, field in 0usize..4, sign in prop::sample::select(vec!['+','-'])) {
        let mut tag="00:00:00:00".to_string();
        tag.replace_range(field*3..field*3+1,&sign.to_string());
        let tc=Timeline::new(rate as f64,&tag).unwrap();
        prop_assert!(!tc.sourced && tc.address(&tag).is_none());
    }
    #[test]
    fn half_day_alignment_is_antisymmetric(fps in 1u32..241,h in 0u32..12,min in 0u32..60) {
        let source=|hour|Timeline::new(fps as f64,&format!("{hour:02}:{min:02}:00:00")).unwrap();
        let (a,b)=(source(h),source(h+12));
        prop_assert_eq!(a.offset_to(b),Some(-43200.));
        prop_assert_eq!(b.offset_to(a),Some(43200.));
    }
    #[test]
    fn three_digit_subseconds_are_editable(fps in 101u32..241, f in 100u32..241) {
        let tc=Timeline::new(fps as f64,"").unwrap();
        let label=format!("000001{f:03}");
        let got=tc.address(&label).map(|t|tc.frame(t));
        prop_assert_eq!(got,(f<fps).then_some((fps+f) as u64));
    }
    #[test]
    fn paired_sources_offset_maps_to_same_label(fps in prop::sample::select(vec![23.976,24.,29.97,59.94,60.]),
        a in 0u64..1_000_000, b in 0u64..1_000_000, t in 0u64..1000){
        let base=Timeline::new(fps,"").unwrap();
        let source=|f|Timeline::new(fps,&base.format(base.seconds(f))).unwrap();
        let (left,right)=(source(a),source(b));
        let offset=left.offset_to(right).unwrap();
        let here=base.seconds(t)+offset.abs();
        prop_assert_eq!(left.format(here),right.format(here+offset));
    }

    #[test]
    fn alpha_requires_an_alpha_plane(bits in prop::sample::select(vec!["","10le","12le","16be","f32le"]),caps in any::<bool>()){
        for (name,alpha) in [("gbrp",false),("gbrap",true),("yuv444p",false),("yuva444p",true),("yuv420p",false),("yuva420p",true)]{
            let text=format!("{name}{bits}");
            let text=if caps{text.to_ascii_uppercase()}else{text};
            prop_assert_eq!(engine::alpha_format(&text),alpha);
        }
    }
}

// The drop-label pattern repeats after ten minutes. Exhaust every position
// in one period, both supported rates, and all invalid minute prefixes.
#[test]
fn every_drop_frame_residue() {
    for (n, drop) in [(30u64, 2), (60, 4)] {
        let tc = Timeline::new(n as f64 * 1000. / 1001., "").unwrap();
        for f in 0..600 * n - 9 * drop {
            let label = tc.format(tc.seconds(f));
            assert_eq!(tc.frame(tc.address(&label).unwrap()), f);
        }
        for minute in 1..10 {
            for f in 0..drop {
                assert!(tc.address(&format!("00:{minute:02}:00;{f:02}")).is_none());
            }
        }
    }
}
