//! A single UTF-8 document with no scripts or external resources. Stream the
//! rows and patch the fixed-width summary so a long sequence needn't fit in RAM.
use super::{
    Audit,
    spec::{Facts, Metric},
};
use std::{
    io::{self, Seek, SeekFrom, Write},
    path::Path,
};

const STYLE: &str = r#"
:root{--ok:#09614a;--warn:#905207;--bad:#ae2136}
body{font-variant-numeric:tabular-nums;overflow-wrap:anywhere}
header p{color:var(--dim)}
.counts{display:grid;grid-template-columns:repeat(4,1fr);margin-top:24px;border-block:1px solid var(--line);padding:16px 0;gap:8px}
.counts span{font-size:13px}
.counts b{display:block;font:600 25px/1.3 'Segoe UI',sans-serif}
.pass{color:var(--ok)}.warn{color:var(--warn)}.fail{color:var(--bad)}
summary{list-style:none;display:flex;align-items:baseline;gap:12px;padding:16px 0;cursor:pointer}
summary::after{content:'＋';margin-left:auto;color:var(--brand)}details[open] summary::after{content:'−'}
summary strong{font-size:15px;color:var(--fg)}summary span{font-size:13px;font-weight:600;white-space:nowrap}
summary:hover strong,summary:focus-visible strong{color:var(--brand);text-decoration:underline}
summary:focus-visible{outline:2px solid var(--brand)}
details+details{border-top:1px solid var(--line)}
section{padding:0 0 16px;color:var(--dim)}
ul{margin:0 0 12px;padding:8px 16px 8px 32px;font-size:14px;border-left:3px solid;background:var(--wash)}
li+li{margin-top:4px}
table{table-layout:fixed;border-collapse:collapse;width:100%;font-size:13px;text-align:left}
th,td{padding:5px 8px;border-bottom:1px solid var(--line);vertical-align:top}
thead{background:var(--wash)}tbody th{font-weight:400}td:first-of-type{color:var(--fg)}
a{color:var(--brand);text-underline-offset:4px}
footer{align-items:baseline}footer a{margin-left:auto}
@media screen{body:has(#pending:checked) main .pass{display:none}body:has(#pending:checked) main:not(:has(.warn,.fail))::before{content:'本次检查没有待复核或不符合的文件';display:block;padding:16px 0;color:var(--ok)}}
@media(max-width:580px){summary{gap:8px;flex-wrap:wrap}summary small{display:none}.counts span{font-size:12px}.counts b{font-size:22px}th,td{padding:4px}}
@media print{summary::after,footer a{display:none}summary{break-after:avoid}details::details-content{content-visibility:visible}li,tr{break-inside:avoid}.counts{margin-top:6px}}
"#;

const METHOD: &str = "视频按帧率重采样为 64×36 灰度图，黑帧和闪变时间从片头起算，变帧率位置为估计值。响度和真峰值取第一音轨。图片坐标从左上角 (0, 0) 起算。线性值超过 1 或透明区留有 RGB 可能符合创作意图。";
const POLICY: &str = "不符合表示超出自定义标准。参考差异、缺少要求的读数及疑似异常列为待复核。未发现异常仅涵盖本次检查。";

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

pub(super) fn name(path: &Path, html: bool) -> String {
    if html {
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    } else {
        path.display().to_string()
    }
}

#[derive(Default, Copy, Clone, Debug)]
pub(super) struct Totals {
    pub pass: usize,
    pub review: usize,
    pub fail: usize,
}
impl Totals {
    fn line(self, html: bool) -> String {
        let Self { pass, review, fail } = self;
        let n = pass + review + fail;
        if html {
            format!(
                r#"<div class="counts"><span>已检查文件<b>{n:<10}</b></span><span class="pass">未发现异常<b>{pass:<10}</b></span><span class="warn">待复核<b>{review:<10}</b></span><span class="fail">不符合<b>{fail:<10}</b></span></div>"#
            )
        } else {
            format!(
                "已检查文件 {n:<10} 未发现异常 {pass:<10} 待复核 {review:<10} 不符合 {fail:<10}"
            )
        }
    }
}

pub(super) struct Report<W> {
    out: W,
    html: bool,
    at: u64,
    totals: Totals,
    targets: Facts,
}
impl<W: Write + Seek> Report<W> {
    pub fn start(mut out: W, html: bool, info: &[String], targets: Facts) -> io::Result<Self> {
        let version = env!("CARGO_PKG_VERSION");
        if html {
            writeln!(
                out,
                r##"<!doctype html><html lang="zh-CN"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'"><title>交付检查 · PvPlayer</title><style>{}{STYLE}</style></head><body id="top">
<header><div><svg viewBox="0 0 32 32" aria-hidden="true"><rect width="32" height="32" rx="10" fill="#113e76"/><path d="M12 8L24 16L12 24Z" fill="white" stroke="white" stroke-linejoin="round" stroke-width="2"/></svg><b>PvPlayer</b><small>v{version}　/　离线报告</small></div><h1>交付检查</h1>"##,
                include_str!("../review.css")
            )?;
            for line in info {
                writeln!(out, "<p>{}</p>", escape(line))?
            }
            if !targets.is_empty() {
                writeln!(
                    out,
                    "<p>已启用 {} 项自定义标准，展开文件可核对目标值。</p>",
                    targets.len()
                )?;
            }
            writeln!(out, "</header>")?;
        } else {
            writeln!(
                out,
                "\u{feff}PvPlayer · 交付检查 v{version}\n{}\n{POLICY}\n{METHOD}\n",
                info.join("\n")
            )?;
            for (&key, value) in &targets {
                writeln!(out, "自定义标准 · {}    {value}", key.label())?;
            }
        }
        let at = out.stream_position()?;
        let totals = Totals::default();
        writeln!(out, "{}", totals.line(html))?;
        if html {
            writeln!(
                out,
                r#"<nav><label><input type="checkbox" id="pending">仅看待复核和不符合</label><span>展开文件查看检查结果</span></nav><main>"#
            )?;
        }
        Ok(Self {
            out,
            html,
            at,
            totals,
            targets,
        })
    }

    pub fn entry(
        &mut self,
        path: &Path,
        index: usize,
        audit: &Audit,
        reference: &Facts,
    ) -> io::Result<()> {
        let title = name(path, self.html);
        let (class, status) = if !audit.fail.is_empty() {
            self.totals.fail += 1;
            ("fail", "不符合")
        } else if !audit.review.is_empty() {
            self.totals.review += 1;
            ("warn", "待复核")
        } else {
            self.totals.pass += 1;
            ("pass", "未发现异常")
        };
        let out = &mut self.out;
        if !self.html {
            writeln!(out, "\n[{index:03} · {status}] {title}")?;
            for (label, items) in [("不符合", &audit.fail), ("待复核", &audit.review)] {
                for item in items {
                    writeln!(out, "  {label} · {item}")?
                }
            }
            for (&key, value) in &audit.facts {
                let delta = key
                    .delta(value, reference)
                    .map_or_else(String::new, |s| format!("    相对参考 {s}"));
                writeln!(out, "  {}    {}{delta}", key.label(), key.display(value))?
            }
            if !audit.notes.is_empty() {
                writeln!(out, "  {}", audit.notes.join(" · "))?
            }
            if !audit.raw.is_empty() {
                writeln!(out, "{}", audit.raw)?
            }
            return Ok(());
        }
        let open = if class != "pass" && self.totals.fail + self.totals.review <= 8 {
            " open"
        } else {
            ""
        };
        let size = match (
            audit.facts.get(&Metric::Width),
            audit.facts.get(&Metric::Height),
        ) {
            (Some(w), Some(h)) => format!("{w} × {h}"),
            _ => String::new(),
        };
        writeln!(
            out,
            r#"<details class="{class}" id="file-{index}"{open}><summary><small>{index:03}</small><span>{status}</span><strong>{}</strong><small>{}</small></summary><section>"#,
            escape(&title),
            escape(&size)
        )?;
        for (class, label, items) in [
            ("fail", "不符合", &audit.fail),
            ("warn", "待复核", &audit.review),
        ] {
            if !items.is_empty() {
                writeln!(out, r#"<ul class="{class}">"#)?;
                for item in items {
                    writeln!(out, "<li><b>{label}</b>　{}</li>", escape(item))?
                }
                writeln!(out, "</ul>")?;
            }
        }
        if !audit.facts.is_empty() || !self.targets.is_empty() {
            let col = if reference.is_empty() {
                ""
            } else {
                "<th>参考素材</th>"
            };
            let goal = if self.targets.is_empty() {
                ""
            } else {
                "<th>自定义标准</th>"
            };
            writeln!(
                out,
                "<table><thead><tr><th>指标</th><th>实测</th>{goal}{col}</tr></thead><tbody>"
            )?;
            let keys: std::collections::BTreeSet<_> = audit
                .facts
                .keys()
                .chain(self.targets.keys())
                .chain(reference.keys())
                .copied()
                .collect();
            for key in keys {
                let value = audit.facts.get(&key).map_or("未测得", String::as_str);
                write!(
                    out,
                    "<tr><th scope=\"row\">{}</th><td>{}",
                    key.label(),
                    escape(&key.display(value))
                )?;
                if let Some(delta) = key.delta(value, reference) {
                    write!(out, " <small>({delta})</small>")?;
                }
                write!(out, "</td>")?;
                if !self.targets.is_empty() {
                    write!(
                        out,
                        "<td>{}</td>",
                        self.targets
                            .get(&key)
                            .map_or_else(|| "—".into(), |s| escape(s))
                    )?;
                }
                if !reference.is_empty() {
                    write!(
                        out,
                        "<td>{}</td>",
                        reference
                            .get(&key)
                            .map_or_else(|| "—".into(), |s| escape(&key.display(s)))
                    )?;
                }
                writeln!(out, "</tr>")?;
            }
            writeln!(out, "</tbody></table>")?;
        }
        if !audit.notes.is_empty() {
            writeln!(out, "<p>{}</p>", escape(&audit.notes.join("　·　")))?
        }
        writeln!(out, "</section></details>")
    }

    pub fn finish(mut self) -> io::Result<Totals> {
        if self.html {
            writeln!(
                self.out,
                r##"</main><footer><p>{POLICY}</p><p>{METHOD}</p><a href="#top">返回顶部 ↑</a></footer></body></html>"##
            )?;
        }
        self.out.seek(SeekFrom::Start(self.at))?;
        write!(self.out, "{}", self.totals.line(self.html))?;
        self.out.flush()?;
        Ok(self.totals)
    }
}
