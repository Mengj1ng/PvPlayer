use super::{
    Audit, Batch, direct, fs, io, measure, publish, report,
    spec::{self, Metric::*, Standard},
};
use std::{
    io::{Cursor, Write},
    path::{Path, PathBuf},
    process::Stdio,
    sync::atomic::AtomicBool,
};

const VIDEO: &str = "codec_type=video|width=1920|height=1080|codec_name=h264|pix_fmt=yuv420p|color_primaries=bt709|color_space=bt709|color_range=tv|color_transfer=bt709|avg_frame_rate=24000/1001|bit_rate=8000000";
const AUDIO: &str = "codec_type=audio|codec_name=aac|sample_rate=48000|channels=2|bit_rate=128000";

#[test]
fn missing_tags_are_not_assumed() {
    let reference = spec::parse_metadata(VIDEO, false).unwrap();
    let actual = VIDEO
        .replace("24000/1001", "48000/2002")
        .replace("1080", "720")
        .replace("color_primaries=bt709", "color_primaries=unknown");
    let mut audit = Audit {
        facts: spec::parse_metadata(&actual, false).unwrap(),
        ..Default::default()
    };
    Standard::parse(spec::TEMPLATE)
        .unwrap()
        .check(&reference, &mut audit);
    assert_eq!(audit.review.len(), 2);
    assert!(audit.review[0].contains("720"));
    assert!(audit.review[1].contains("未标记"));
    assert!(audit.fail.is_empty());
}

#[test]
fn custom_targets_include_bounds_and_do_not_substitute_total_bitrate() {
    let example = spec::TEMPLATE
        .lines()
        .filter(|l| l.starts_with("# ") && l.contains('=') && l.is_ascii())
        .map(|l| l.trim_start_matches("# "))
        .collect::<Vec<_>>()
        .join("\n");
    let standard = Standard::parse(&format!(
        "reference=no\n{}",
        example.replace("24000/1001", "23.976")
    ))
    .unwrap();
    let mut audit = Audit {
        facts: spec::parse_metadata(
            &format!("{VIDEO}\n{AUDIO}\nduration=1.0|bit_rate=8200000"),
            false,
        )
        .unwrap(),
        ..Default::default()
    };
    audit
        .facts
        .extend([(Loudness, "-24.0".into()), (Peak, "-1.0".into())]);
    standard.check(&Default::default(), &mut audit);
    assert!(
        audit.review.is_empty() && audit.fail.is_empty(),
        "{:?} {:?}",
        audit.review,
        audit.fail
    );
    audit.facts.remove(&Bitrate);
    audit.facts.extend([
        (Loudness, "-21.9".into()),
        (Peak, "-0.9".into()),
        (Alpha, "yes".into()),
        (Fps, "24/1".into()),
    ]);
    standard.check(&Default::default(), &mut audit);
    assert_eq!(audit.fail.len(), 4);
    assert_eq!(audit.review.len(), 1);
    assert!(audit.review[0].contains("视频码率"));
    assert_eq!(audit.facts[&TotalRate], "8200.000");
}

#[test]
fn parse_rejects_typos_silent_disabling_and_invalid_bounds() {
    for line in [
        "reference=no",
        "fps=nan",
        "fps=30/0",
        "width=0",
        "weight=2",
        "alpha=maybe",
        "min_lufs=-14\nmax_lufs=-16",
        "audio=no\nchannels=2",
        "max_dbtp=inf",
        "width=1\nwidth=2",
        "min_video_kbps=-1",
    ] {
        assert!(Standard::parse(line).is_err(), "{line}")
    }
}

#[test]
fn ignores_attached_art_and_uses_first_audio_track() {
    let data = format!(
        "codec_type=video|width=8|height=8|disposition:attached_pic=1\n{AUDIO}\ncodec_type=audio|codec_name=mp3"
    );
    let facts = spec::parse_metadata(&data, false).unwrap();
    assert_eq!(facts[&AudioCodec], "aac");
    assert!(!facts.contains_key(&Width));
    let still = spec::parse_metadata(VIDEO, true).unwrap();
    assert!(!still.contains_key(&Fps) && !still.contains_key(&Audio));
    let alpha = spec::parse_metadata(&format!("{VIDEO}|tag:ALPHA_MODE=1"), false).unwrap();
    assert_eq!(alpha[&Alpha], "yes");
}

#[test]
fn variable_measures_show_deltas_without_unrequested_tolerances() {
    let reference = [
        (Bitrate, "8000.000".to_owned()),
        (Loudness, "-23.0".to_owned()),
        (Peak, "-inf".to_owned()),
    ]
    .into();
    assert_eq!(Bitrate.delta("9000", &reference).unwrap(), "+12.50%");
    assert_eq!(Loudness.delta("-23.1", &reference).unwrap(), "-0.1 LU");
    assert!(Peak.delta("-12", &reference).is_none());
    let mut audit = Audit {
        facts: [
            (Bitrate, "9000.000".to_owned()),
            (Loudness, "-23.1".to_owned()),
        ]
        .into(),
        ..Default::default()
    };
    Standard::parse("").unwrap().check(&reference, &mut audit);
    assert!(audit.fail.is_empty() && audit.review.is_empty());
}

#[test]
fn escaped_offline_html_and_plain_text_include_all_severities() {
    for html in [false, true] {
        let mut output = Cursor::new(vec![]);
        let mut report = report::Report::start(
            &mut output,
            html,
            &["<script> · 材料".into()],
            Standard::parse("max_dbtp=-1").unwrap().targets(),
        )
        .unwrap();
        let file = Path::new(r"C:\private-folder\影&片.mp4");
        let mut audit = Audit {
            facts: spec::parse_metadata(VIDEO, false).unwrap(),
            raw: VIDEO.into(),
            ..Default::default()
        };
        for i in 1..=3 {
            if i == 2 {
                audit.review.push("<script> & 闪变 00:00:00.042".into())
            }
            if i == 3 {
                audit.fail.push("高度不符合".into())
            }
            report.entry(file, i, &audit, &audit.facts).unwrap();
        }
        let totals = report.finish().unwrap();
        assert_eq!((totals.pass, totals.review, totals.fail), (1, 1, 1));
        let s = String::from_utf8(output.into_inner()).unwrap();
        assert!(s.contains("00:00:00.042") && s.contains("高度不符合"));
        if html {
            assert!(
                !s.contains("private-folder")
                    && !s.contains("<script>")
                    && !s.contains("https://")
                    && !s.contains("http://")
            );
            assert!(
                s.contains("影&amp;片.mp4")
                    && s.contains("&lt;script&gt;")
                    && s.contains("default-src 'none'")
            );
            assert!(s.contains("已检查文件<b>3") && s.contains("</html>"));
            assert!(s.contains("未测得</td><td>≤ -1</td>"));
            assert_eq!(s.matches("<details ").count(), 3);
        } else {
            assert!(s.starts_with('\u{feff}') && s.contains("private-folder") && s.contains(VIDEO));
        }
    }
}

fn tmp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "pv-deliver-{}-{}-{name}",
        std::process::id(),
        std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos()
    ))
}

#[test]
fn counts_are_per_pixel_and_exr_runs_without_ffmpeg() {
    let file = tmp("检查.1001.exr");
    exr::prelude::write_rgba_file(&file, 4, 1, |x, _| -> (f32, f32, f32, f32) {
        [
            (f32::NAN, f32::INFINITY, 0., 1.),
            (0.000001, 0., 0., 0.),
            (2., 3., -1., 0.5),
            (0., 0., 0., 1.1),
        ][x]
    })
    .unwrap();
    let audit = measure::inspect(&file, None, None, &mut |_| Ok(()));
    fs::remove_file(file).unwrap();
    let details = [audit.review.join("\n"), audit.notes.join("\n")].join("\n");
    for note in [
        "非有限值 1，首处 (0, 0)",
        "RGB 残留 1，首处 (1, 0)",
        "负值 1，首处 (2, 0)",
        "超过 1 的像素 1",
        "半透明 1",
        "Alpha 越界 1，首处 (3, 0)",
    ] {
        assert!(details.contains(note), "{details}")
    }
    assert_eq!(audit.facts[&Format], "rgba32f");
    assert_eq!(audit.facts[&Alpha], "yes");
}

#[test]
fn sequence_holds_gaps_and_cancellation() {
    let a = tmp("渲染.1001.exr");
    let b = tmp("渲染.1003.exr");
    for path in [&a, &b] {
        exr::prelude::write_rgb_file(path, 1, 1, |_, _| (1f32, 0f32, 0f32)).unwrap()
    }
    let mut batch = Batch {
        paths: vec![a.clone(), a.clone(), b.clone()],
        reference: b.clone(),
        fps: Some(24.),
        gaps: 1,
        pass: None,
    };
    let dest = tmp("sequence.txt");
    let run = |batch: &mut Batch, cancel| {
        publish(&dest, |out| {
            batch
                .run(
                    out,
                    false,
                    &Standard::parse("fps=24")?,
                    &AtomicBool::new(cancel),
                    |_| {},
                )
                .map(|_| ())
        })
    };
    assert!(run(&mut batch, true).is_err());
    assert!(!dest.exists());
    run(&mut batch, false).unwrap();
    let text = fs::read_to_string(&dest).unwrap();
    assert!(text.contains("#1002 至 #1002") && text.contains("已检查文件 2"));
    for file in [a, b, dest] {
        fs::remove_file(file).unwrap()
    }
}

#[test]
#[ignore = "requires bundled FFmpeg and FFprobe"]
fn png16_lowest_bits_and_audio_only() -> io::Result<()> {
    let png = tmp("透明.png");
    let mut child = direct()?
        .args([
            "-f",
            "rawvideo",
            "-pixel_format",
            "rgba64be",
            "-video_size",
            "3x1",
            "-i",
            "pipe:0",
            "-frames:v",
            "1",
            "-update",
            "1",
            "-n",
        ])
        .arg(&png)
        .stdin(Stdio::piped())
        .spawn()?;
    let words = [1u16, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 65534];
    child.stdin.take().unwrap().write_all(
        &words
            .into_iter()
            .flat_map(u16::to_be_bytes)
            .collect::<Vec<_>>(),
    )?;
    assert!(child.wait()?.success());
    let audit = measure::inspect(&png, None, None, &mut |_| Ok(()));
    fs::remove_file(png)?;
    assert!(
        audit.review.join("").contains("残留 1，首处 (0, 0)"),
        "{:?}",
        audit.review
    );
    assert!(
        audit.notes.join("").contains("半透明 2")
            && audit.notes.join("").contains("原始值 [1, 0, 0, 0]")
            && audit.notes.join("").contains("Alpha 原始范围 0 ~ 65534"),
        "{:?}",
        audit.notes
    );
    let file = tmp("音频.wav");
    assert!(
        direct()?
            .args(["-f", "lavfi", "-i", "sine=d=1:r=48000", "-n"])
            .arg(&file)
            .status()?
            .success()
    );
    let audit = measure::inspect(&file, None, None, &mut |_| Ok(()));
    fs::remove_file(file)?;
    assert!(audit.review.is_empty(), "{:?}", audit.review);
    assert!(audit.facts.contains_key(&Loudness) && audit.facts.contains_key(&Peak));
    Ok(())
}

#[test]
#[ignore = "requires bundled FFmpeg and FFprobe"]
fn av_fixture_reports_position_and_enforces_audio_limits() -> io::Result<()> {
    let source = tmp("闪变 & 黑帧.mkv");
    let report = tmp("检查.html");
    let filter = "color=gray:s=64x36:r=10:d=1,drawbox=color=white:t=fill:enable='eq(n,2)',drawbox=color=black:t=fill:enable='gte(n,6)'";
    assert!(
        direct()?
            .args([
                "-f",
                "lavfi",
                "-i",
                filter,
                "-f",
                "lavfi",
                "-i",
                "sine=d=1:r=48000",
                "-c:v",
                "ffv1",
                "-c:a",
                "pcm_s16le",
                "-n"
            ])
            .arg(&source)
            .status()?
            .success()
    );
    let mut batch = Batch {
        paths: vec![source.clone()],
        reference: source.clone(),
        fps: None,
        gaps: 0,
        pass: None,
    };
    let standard = Standard::parse("alpha=no\nfps=10\nmax_dbtp=-80\nmin_lufs=-5")?;
    let totals = batch.run(&report, true, &standard, &AtomicBool::new(false), |_| {})?;
    let text = fs::read_to_string(&report)?;
    let cancelled = measure::inspect(&source, None, None, &mut |_| {
        Err(io::Error::other("cancelled"))
    });
    fs::remove_file(source)?;
    fs::remove_file(report)?;
    assert!(cancelled.review.join("").contains("cancelled"));
    assert_eq!(totals.fail, 1);
    for s in [
        "00:00:00.200　疑似单帧闪变",
        "00:00:00.600　黑帧开始",
        "dBTP 实测",
        "LUFS 实测",
        "闪变 &amp; 黑帧",
    ] {
        assert!(
            text.contains(s),
            "{s}\n{}",
            text.split("<main>").last().unwrap()
        )
    }
    Ok(())
}
