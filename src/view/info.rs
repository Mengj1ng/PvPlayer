//! The information tab uses one scroll range for metadata and diagnostics.
use super::*;

#[derive(Debug)]
enum Row {
    Section(&'static str, String),
    Field(&'static str, String),
    History,
    Sample,
    Seek,
}

fn rows(s: &Session, ext: &str) -> Vec<Row> {
    use Row::*;
    let t = &s.st;
    let mut rows = Vec::with_capacity(28);
    let still = s.single_image();
    let video = t.w > 0 && t.h > 0;
    let audio = t.hz > 0 || !t.audio.is_empty();
    if video {
        let kind = if still {
            "图像"
        } else if s.seq.is_some() {
            "图像序列"
        } else {
            "视频"
        };
        let codec = match t.codec.as_str() {
            "h264" => "H.264".into(),
            "hevc" => "HEVC / H.265".into(),
            _ => t.codec.to_uppercase(),
        };
        rows.push(Section(kind, codec));
        rows.push(Field("分辨率", format!("{} × {}", t.w, t.h)));
        if !still {
            rows.push(Field(
                "帧率",
                if t.fps > 0. {
                    format!("{:.3} fps", t.fps)
                } else {
                    "—".into()
                },
            ));
            if s.seq.is_none() {
                rows.push(Field("视频码率", s.video_rate.label(t)));
            }
        }
        let decoder = match t.hw.as_str() {
            "" | "no" => "CPU",
            other => other,
        };
        let format = if t.surface.is_empty() {
            &t.pix
        } else {
            &t.surface
        };
        rows.push(Field("解码", format!("{decoder}   {format}")));
        if !still && let Some(tc) = t.timeline() {
            rows.push(Field(
                "时间码",
                format!(
                    "{} · {}",
                    if tc.sourced { "源时码" } else { "相对" },
                    if tc.drop_frame() { "DF" } else { "NDF" }
                ),
            ));
            rows.push(Field(
                "帧序号",
                format!("#{}   /   {}", tc.frame(t.time()), tc.frame(t.dur)),
            ));
        }
        rows.push(Field(
            "Alpha",
            if t.has_alpha() {
                format!(
                    "{} · {}底",
                    s.monitor.interpretation.label(&t.alpha),
                    s.back.label()
                )
            } else {
                "未检测到".into()
            },
        ));
    }
    if audio {
        rows.push(Section("音频", t.audio.to_uppercase()));
        if t.hz > 0 {
            rows.push(Field("采样率", format!("{} Hz", t.hz)));
        }
        if !s.layout.is_empty() {
            rows.push(Field("声道", s.layout.clone()));
        }
        rows.push(Field("音频码率", t.bitrate(1)));
    }
    if video {
        rows.push(Section("色彩", t.hdr().into()));
        rows.push(Field(
            "源信号",
            s.seq
                .as_ref()
                .and_then(|q| q.exr_input())
                .unwrap_or_else(|| format!("{}   {}", t.prim, t.gamma)),
        ));
        rows.push(Field(
            "矩阵",
            if s.seq.as_ref().is_some_and(|seq| seq.gray_float()) {
                "Y → RGB   full".into()
            } else {
                format!("{}   {}", t.matrix, t.range)
            },
        ));
        if t.peak > 0. || t.cll > 0. {
            let nits = |n: f64| {
                if n > 0. {
                    format!("{n:.0} nit")
                } else {
                    "—".into()
                }
            };
            rows.push(Field(
                "亮度",
                format!("{}  ·  CLL {}", nits(t.peak), nits(t.cll)),
            ));
        }
        rows.push(Field("监看变换", s.profile.label().into()));
        rows.push(Field(
            "监看 LUT",
            if s.monitor.channel == crate::inspect::Channel::AlphaOnly {
                "灰度旁路".into()
            } else {
                s.monitor.name()
            },
        ));
        rows.push(Field(
            "渲染目标",
            format!("{}   {}", t.out_prim, t.out_gamma),
        ));
    }
    rows.push(Section("文件", ext.into()));
    if t.bytes > 0 {
        let size = if t.bytes < 100_000 {
            format!("{:.1} KB", t.bytes as f64 / 1e3)
        } else {
            format!("{:.1} MB", t.bytes as f64 / 1e6)
        };
        rows.push(Field("文件大小", size));
    }
    if !still && t.dur > 0. {
        rows.push(Field("时长", clock(t.dur)));
        if t.bytes > 0 && s.seq.is_none() {
            rows.push(Field("总平均码率", t.bitrate(2)));
        }
    }
    if !still {
        rows.push(Section("播放诊断", format!("{}×", t.rate)));
        rows.extend([History, Sample, Seek]);
        if video {
            if s.hdd {
                rows.push(Field("磁盘读取", "机械盘优化".into()));
            }
            if let Some(m) = &s.mov {
                if m.pace.automatic {
                    rows.push(Field(
                        "自动变速",
                        format!("{}×  /  {}×", t.rate, s.requested_rate),
                    ));
                }
                rows.push(Field("原片预读", format!("≤ {} MiB", m.plan.packets_mib)));
                if m.plan.frames > 0 {
                    rows.push(Field("解码队列", format!("≤ {} MiB", m.plan.frames_mib)));
                }
            }
            rows.push(Field("近 10 秒", s.health.summary()));
            rows.push(Field(
                "丢帧",
                format!("显示 {}    解码 {}", t.drops, t.decoder_drops),
            ));
            rows.push(Field(
                "预览调度",
                if s.quick.throttled {
                    "低负载 · 优先播放"
                } else if !s.adaptive {
                    "手动常开"
                } else if s.health.constrained() && !t.pause {
                    "降载 · 仅缓存"
                } else {
                    "自动"
                }
                .into(),
            ));
        }
    }
    rows
}

fn pagination(height: i32, count: usize, scroll: usize) -> (i32, usize, usize) {
    let step = (height / count.max(1) as i32).clamp(21, 25);
    let page = ((height / step).max(1) as usize).min(count);
    (step, page, scroll.min(count - page))
}
impl View {
    pub(super) fn media_info(&mut self, c: &Canvas, s: &Session, R(x, y, w, h): R) {
        if self.info_generation != s.generation {
            self.info_generation = s.generation;
            self.info_scroll = 0;
        }
        let ext = s
            .queue
            .current()
            .and_then(|p| p.extension())
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_uppercase();
        let rows = rows(s, &ext);
        let video = s.st.w > 0 && s.st.h > 0;
        let height = (h - if video { 52 } else { 8 }).max(1);
        let (step, page, offset) = pagination(height, rows.len(), self.info_scroll);
        self.info_scroll = offset;
        let width = w - 36;
        let label_width = (width / 3).clamp(82, 112);
        let stats = &s.health;
        let mut selected = 9;
        c.with_clip(R(x, y, w, height), || {
            for (i, row) in rows.iter().skip(offset).take(page).enumerate() {
                let top = y + i as i32 * step;
                let r = R(x + 18, top, width, step);
                let field = |label: &str, value: &str, accent: bool| {
                    c.text(
                        R(r.0, top, label_width - 4, step),
                        label,
                        12,
                        c.p.dim,
                        false,
                    );
                    c.text(
                        R(r.0 + label_width, top, width - label_width, step),
                        if value.trim().is_empty() {
                            "—"
                        } else {
                            value
                        },
                        13,
                        if accent { c.p.mint } else { c.p.ink },
                        false,
                    );
                };
                match row {
                    Row::Section(title, detail) => {
                        c.round(R(x + 10, top + 1, w - 20, step - 2), 4, c.p.bar);
                        c.text(R(r.0, top, width / 2, step), title, -12, c.p.accent, false);
                        let text = crate::locale::tr(detail);
                        let len = c.text_width(&text, 12, false).min(width / 2);
                        c.raw_text(
                            R(r.0 + width - len, top, len + 1, step),
                            &text,
                            12,
                            c.p.ink,
                            false,
                        );
                    }
                    Row::Field(k, v) => field(
                        k,
                        v,
                        matches!(*k, "源信号" | "渲染目标") || (*k == "Alpha" && s.st.has_alpha()),
                    ),
                    Row::History => {
                        for (j, data) in stats.history.iter().enumerate() {
                            let left = width * j as i32 / 10;
                            let col = R(r.0 + left, top, width * (j as i32 + 1) / 10 - left, step);
                            let hovered = col.hit(self.mouse);
                            if hovered {
                                selected = j;
                            }
                            let count = data.vo + data.decoder;
                            let bar = if count > 0 {
                                (5 + count.min(11) as i32).min(step - 6)
                            } else {
                                3
                            };
                            c.round(
                                R(col.0 + 1, top + step - 4 - bar, col.2 - 3, bar),
                                2,
                                if count > 0 {
                                    c.p.danger
                                } else if hovered || j == 9 {
                                    c.p.accent
                                } else {
                                    c.p.track
                                },
                            );
                        }
                    }
                    Row::Sample => {
                        let sample = stats.history[selected];
                        let delay = sample
                            .seconds
                            .map_or_else(|| "—".into(), |v| format!("{v:.2} s"));
                        let when = if selected == 9 {
                            "当前".into()
                        } else {
                            format!("{} 秒前", 9 - selected)
                        };
                        c.text(
                            r,
                            &format!(
                                "{when}   显示 +{}   解码 +{}   缓冲 {delay}",
                                sample.vo, sample.decoder
                            ),
                            12,
                            c.p.dim,
                            false,
                        );
                    }
                    Row::Seek => {
                        let seek = if selected == 9 {
                            stats.latest
                        } else {
                            stats.history[selected].seek_ms
                        };
                        field(
                            "定位耗时",
                            &seek.map_or_else(|| "—".into(), |n| format!("{n} ms")),
                            false,
                        );
                    }
                }
            }
        });
        if page < rows.len() {
            let grip = (page as i32 * height / rows.len() as i32)
                .max(XL)
                .min(height);
            let scroll = offset as i32 * (height - grip) / (rows.len() - page) as i32;
            c.pill(R(x + w - 6, y + scroll, 3, grip), c.p.faint);
        }
        if video {
            let r = R(x + 14, y + h - 44, w - 28, 34);
            self.hits.push((r, Action::Color));
            c.round(
                r,
                6,
                if r.hit(self.mouse) {
                    c.p.active
                } else {
                    c.p.hot
                },
            );
            c.text(
                r,
                &format!("色彩管理    ·    {}     ›", s.profile.label()),
                -13,
                c.p.mint,
                true,
            );
        }
    }
}

#[test]
fn short_panels_can_scroll_to_the_final_diagnostic() {
    for height in [18, 120, 278, 460, 580, 1100] {
        for count in 1..=32 {
            let (step, page, offset) = pagination(height, count, usize::MAX);
            assert_eq!(offset + page, count);
            assert!((21..=25).contains(&step));
            assert!(page > 0 && page as i32 * step <= height.max(step));
        }
    }
}
