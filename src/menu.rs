//! Borderless cascading menus with mouse and keyboard navigation.
use super::*;
use crate::draw::*;

#[derive(Clone)]
pub struct Item {
    name: String,
    action: Action,
    on: bool,
    icon: Option<icons::Glyph>,
    child: Vec<Item>,
}
fn cmd(name: impl Into<String>, action: Action) -> Item {
    Item {
        name: name.into(),
        action,
        on: false,
        icon: None,
        child: vec![],
    }
}
fn sep() -> Item {
    cmd("", Blank)
}
fn group(label: &str, items: Vec<Item>) -> Item {
    Item {
        child: items,
        ..cmd(label, Blank)
    }
}
impl Item {
    pub(super) fn remap(&mut self, changes: &[(String, String)]) {
        if let Some((label, key)) = self.name.split_once('\t')
            && let Some((_, new)) = changes.iter().find(|(old, _)| old == key)
        {
            self.name = format!("{label}\t{new}");
        }
        for item in &mut self.child {
            item.remap(changes);
        }
    }
    fn icon(mut self, glyph: icons::Glyph) -> Self {
        self.icon = Some(glyph);
        self
    }
    fn mark(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
    fn height(&self) -> i32 {
        if self.name.is_empty() { 9 } else { 29 }
    }
    fn width(&self) -> i32 {
        let n = crate::locale::tr(&self.name)
            .chars()
            .map(|c| if c.is_ascii() { 8 } else { 14 })
            .sum::<i32>();
        (n + 92).clamp(214, 440)
    }
    fn paint(&self, c: &Canvas, x: i32, y: i32, w: i32, h: i32, hover: bool) {
        c.rect(R(x, y, w, h), c.p.flyout);
        if self.name.is_empty() {
            c.rect(R(x + 10, y + h / 2, w - 20, 1), c.p.track);
            return;
        }
        if hover {
            c.round(R(x + 4, y + 1, w - 8, h - 2), 8, c.p.active);
        }
        if self.on {
            c.glyph(icons::CHECK, x + 17, y + 14, 13, c.p.accent);
        } else if let Some(icon) = self.icon {
            c.glyph(
                icon,
                x + 17,
                y + 14,
                15,
                if hover { c.p.accent } else { c.p.icon },
            );
        }
        let (name, key) = self.name.split_once('\t').unwrap_or((&self.name, ""));
        let end = if key.is_empty() {
            27
        } else {
            (key.chars().count() as i32 * 7 + 12).clamp(79, 142)
        };
        c.text(
            R(x + 33, y, w - end - 34, h),
            name,
            13,
            if self.action == Blank && self.child.is_empty() {
                c.p.dim
            } else {
                c.p.ink
            },
            false,
        );
        if !key.is_empty() {
            c.text(R(x + w - end - 2, y, end - 3, h), key, 12, c.p.dim, true);
        }
        if !self.child.is_empty() {
            c.glyph(icons::RIGHT, x + w - 22, y + 14, 11, c.p.dim);
        }
    }
}
pub fn tracks(app: &App, sub: bool) -> Vec<Item> {
    let mut list = Vec::new();
    for t in &app.session.st.tracks {
        let text = |key| t.get(key).and_then(Value::string).unwrap_or_default();
        if text("type") != if sub { "sub" } else { "audio" } {
            continue;
        }
        let id = t.get("id").and_then(Value::int).unwrap_or(0);
        let label = format!(
            "#{id}   {}   {}   {}",
            text("lang"),
            text("title"),
            text("codec")
        )
        .replace(['\t', '\n', '\r'], " ");
        list.push(
            cmd(label, SelectTrack(sub, id)).mark(t.get("selected").is_some_and(Value::flag)),
        );
    }
    if sub {
        list.push(cmd("关闭字幕", SelectTrack(true, 0)).mark(!list.iter().any(|p| p.on)));
        list.push(cmd("加载字幕…", Open));
    } else if list.is_empty() {
        list.push(cmd("没有可用音轨", Blank));
    }
    list
}
fn charts() -> Item {
    group(
        "打开色彩测试片",
        [
            "Rec.709 · 有限范围",
            "Rec.709 · 全范围",
            "BT.2020 · PQ 阶梯",
            "BT.2020 · HLG 阶梯",
        ]
        .iter()
        .enumerate()
        .map(|(i, name)| cmd(*name, ChartOpen(i)))
        .collect(),
    )
    .icon(icons::PICTURE)
}
pub fn choices(app: &App, a: Action) -> Vec<Item> {
    let s = &app.session;
    match a {
        Color => Profile::ALL
            .iter()
            .enumerate()
            .map(|(i, p)| cmd(p.description(), SetColor(i)).mark(*p == s.profile))
            .chain([
                sep(),
                cmd("色彩监看\tF9", Scopes).mark(app.displays.scopes.open),
                group("监看 LUT", lut_tools(s)),
                charts(),
            ])
            .collect(),
        Speed => RATES
            .iter()
            .enumerate()
            .map(|(i, v)| {
                cmd(format!("{v}×"), SetRate(i)).mark((s.requested_rate - v).abs() < 0.001)
            })
            .collect(),
        Alpha => Backdrop::ALL
            .iter()
            .enumerate()
            .map(|(i, b)| {
                cmd(format!("{}\tAlt+{}", b.label(), i + 1), SetBackground(i)).mark(*b == s.back)
            })
            .chain([sep(), group("通道与取样", channel_tools(s))])
            .collect(),
        _ => vec![],
    }
}
pub fn sequence_rates(s: &Session) -> Vec<Item> {
    let mut order: Vec<_> = (0..sequence::RATES.len()).collect();
    order.sort_by(|&a, &b| sequence::RATES[a].total_cmp(&sequence::RATES[b]));
    order
        .into_iter()
        .map(|i| {
            cmd(
                format!("{} fps", sequence::RATE_LABELS[i]),
                SetSequenceRate(i),
            )
            .mark(s.audio_cfg[prefs::img_rate] == i)
        })
        .collect()
}
pub fn passes(s: &Session) -> Vec<Item> {
    let Some(layers) = s.seq.as_ref().and_then(|q| q.layers.as_ref()) else {
        return vec![];
    };
    let items: Vec<_> = layers
        .list
        .iter()
        .enumerate()
        .map(|(i, p)| cmd(&p.name, SelectPass(i)).mark(i == layers.selected))
        .collect();
    if items.len() <= 14 {
        return items;
    }
    let mut groups = vec![];
    let mut chunk = vec![];
    for (i, item) in items.into_iter().enumerate() {
        chunk.push(item);
        if chunk.len() == 12 || i + 1 == layers.list.len() {
            let first = i + 1 - chunk.len();
            groups.push(
                group(
                    &format!("{} – {}   {}", first + 1, i + 1, layers.list[first].name),
                    std::mem::take(&mut chunk),
                )
                .mark((first..=i).contains(&layers.selected)),
            );
        }
    }
    groups
}
fn channel_tools(s: &Session) -> Vec<Item> {
    use inspect::{Channel::*, Interpretation::*};
    let m = &s.monitor;
    let mut v = vec![];
    if s.seq.is_some() && !s.single_image() {
        v.push(group("序列帧率", sequence_rates(s)));
    }
    if s.seq.as_ref().is_some_and(|q| q.layers.is_some()) {
        v.push(group("EXR 图层", passes(s)));
        v.push(sep())
    }
    for (key, label) in [
        (Composite, "合成"),
        (AlphaOnly, "仅 Alpha · 灰度\tShift+A"),
        (Rgb, "仅 RGB · 忽略透明度"),
    ] {
        v.push(cmd(label, ChannelView(key)).mark(m.channel == key));
    }
    v.push(sep());
    for (key, label) in [
        (Auto, "自动解释"),
        (Straight, "按直通合成"),
        (Premul, "按预乘合成"),
    ] {
        v.push(cmd(label, Interpret(key)).mark(m.interpretation == key));
    }
    v.push(sep());
    v.push(cmd("暂停后取样\tCtrl+Shift+X", Pixel).mark(m.probing));
    v
}
fn lut_tools(s: &Session) -> Vec<Item> {
    vec![
        cmd("载入 3D LUT…", LutOpen),
        cmd("启用监看 LUT\tShift+U", LutSwitch).mark(s.monitor.enabled),
        cmd("卸载 LUT", LutRemove),
    ]
}
pub fn review(app: &App) -> Vec<Item> {
    let s = &app.session;
    let mut cmp = vec![cmd("选择对比视频 B…\tShift+B", CompareOpen)];
    let choices = s
        .queue
        .items()
        .iter()
        .enumerate()
        .filter(|(i, p)| *i != s.queue.cursor() && crate::library::video(p))
        .take(50)
        .map(|(i, p)| {
            cmd(
                p.file_name().unwrap_or_default().to_string_lossy(),
                CompareItem(i),
            )
        })
        .collect::<Vec<_>>();
    if !choices.is_empty() {
        cmp.push(group("从播放列表选 B", choices));
    }
    if let Some(b) = &app.compare {
        use compare::Mode;
        if app.adjacent_b(true).is_some() {
            cmp.extend([
                cmd("上一个版本 B\tCtrl+PgUp", CompareStep(false)),
                cmd("下一个版本 B\tCtrl+PgDn", CompareStep(true)),
                sep(),
            ]);
        }
        for (mode, label) in [
            (Mode::Side, "左右并排"),
            (Mode::Diff, "绝对差值 · RGB"),
            (Mode::Wipe, "划像 · 拖动分界线"),
            (Mode::A, "仅看 A"),
            (Mode::B, "仅看 B"),
        ] {
            cmp.push(cmd(label, CompareMode(mode)).mark(b.mode == mode));
        }
        cmp.extend([
            cmd("瞬切 A / B\tShift+V", CompareFlip),
            cmd("设置 B 偏移帧数…", Offset),
            cmd("结束对比", CompareEnd),
        ]);
    }
    let mut qc = vec![cmd("素材质检面板\tShift+F8", QualityPanel)];
    if app.qc.running() {
        qc.extend([cmd("暂停 / 继续", PauseQc), cmd("取消扫描", CancelQc)]);
    } else {
        qc.extend([
            cmd("扫描当前视频", ScanQc),
            cmd("批量扫描播放列表", BatchQc),
        ]);
    }
    if app.qc.has_issues() {
        qc.extend([
            cmd("上一个待复核点\tCtrl+↑", StepQc(false)),
            cmd("下一个待复核点\tCtrl+↓", StepQc(true)),
        ]);
    }
    qc.push(cmd("测量最近音峰与当前帧的间隔", SyncPeak));
    qc.push(sep());
    if s.ready || std::sync::Arc::strong_count(&app.creator.checking) > 1 {
        qc.push(delivery_check(app));
    }
    qc.push(cmd("编辑交付标准…", Create(creator::Op::EditDelivery)));
    let mut notes = vec![
        cmd("批注面板\tCtrl+N", NotesPanel).mark(app.v.panel == Panel::Notes),
        cmd(
            if s.notes.start.is_some() {
                "结束区间并批注…\tShift+N"
            } else {
                "标记区间起点\tShift+N"
            },
            NoteRange,
        ),
        cmd("保存批注\tCtrl+S", WriteNotes),
        cmd("恢复上一次保存…", RecoverNotes(1)),
        cmd("恢复前两次保存…", RecoverNotes(2)),
        cmd("恢复前三次保存…", RecoverNotes(3)),
        cmd("导入批注备份…", ReviewFile(false)),
        cmd("复制当前画面\tCtrl+Shift+C", CopyFrame),
        cmd("添加或编辑当前帧…\tN", AddNote),
        cmd("导出原片帧 · 时码与批注 PNG…", ExportFrame),
    ];
    if app.v.review.transfer.is_some() {
        let mut paste = vec![
            cmd("按帧号粘贴", ReviewOp(review::Op::Apply(0))),
            cmd("按时间粘贴", ReviewOp(review::Op::Apply(i32::MIN))),
        ];
        for d in [-24, -12, -1, 1, 12, 24] {
            paste.push(cmd(
                format!("偏移 {d:+} 帧粘贴"),
                ReviewOp(review::Op::Apply(d)),
            ))
        }
        notes.push(group("粘贴旧版批注", paste));
    }
    if !s.notes.items.is_empty() {
        notes.extend([
            group("导出反馈", exports(app)),
            cmd("只播批注区间", ReviewOp(review::Op::Only)).mark(app.v.review.only),
            cmd("复制批注到新版", ReviewOp(review::Op::Transfer)),
            cmd("清除该片批注…", DeleteNotes),
            sep(),
        ]);
        for n in s.notes.items.iter().take(10) {
            notes.push(cmd(
                format!("#{}    {}", n.frame, n.summary()),
                NoteAt(n.frame),
            ));
        }
    }
    vec![
        cmd("色彩监看\tF9", Scopes)
            .icon(icons::LINE_CHART)
            .mark(app.displays.scopes.open),
        cmd("独立监看窗口\tShift+F9", FloatScope)
            .mark(app.displays.scopes.floating())
            .icon(icons::LINE_CHART),
        group("素材质检", qc).icon(icons::LINE_CHART),
        group(
            "画面缩放与平移",
            [
                "100%  ·  复位\tCtrl+0",
                "125%",
                "150%",
                "200%",
                "400%",
                "800%",
            ]
            .iter()
            .enumerate()
            .map(|(i, label)| cmd(*label, Zoom(i)).mark(app.prefs[prefs::video_zoom] == i))
            .collect(),
        ),
        group("双片对比", cmp).icon(icons::COLUMN_WIDTH),
        group("通道与取样", channel_tools(s)).icon(icons::GATEWAY),
        group("监看 LUT", lut_tools(s)).icon(icons::BG_COLORS),
        charts(),
        group("帧批注", notes).icon(icons::EDIT),
        cmd("镜头色带\tShift+K", ColorStrip)
            .icon(icons::PICTURE)
            .mark(s.strip_enabled),
        group(
            "分析与代理",
            [
                (prefs::scenes, "自动检测切镜"),
                (prefs::proxy, "逐帧代理预览"),
                (prefs::guides, "画面辅助线"),
            ]
            .into_iter()
            .map(|(key, label)| cmd(label, StudioToggle(key)).mark(app.prefs.flag(key)))
            .collect(),
        )
        .icon(icons::LINE_CHART),
        cmd("清空预览、代理与色带缓存", ClearCache).icon(icons::CLEAR),
        sep(),
        cmd("播放诊断\tTab", Info).icon(icons::LINE_CHART),
        cmd("审片设置…", Options(10)).icon(icons::SETTING),
    ]
}
pub fn captures() -> Vec<Item> {
    vec![
        cmd("导出当前源画面…\tCtrl+E", Capture(false)),
        cmd("导出显示画面…\tCtrl+Alt+E", Capture(true)),
    ]
}
pub fn loops() -> Vec<Item> {
    vec![
        cmd("设定起点\t[", Point(0)),
        cmd("设定止点\t]", Point(1)),
        cmd("清除区段", Point(2)),
        cmd("区段循环\t\\", LoopAB),
    ]
}
pub fn videos(app: &App) -> Vec<Item> {
    let mut out = Vec::new();
    for t in &app.session.st.tracks {
        if t.get("type").and_then(Value::string) != Some("video") {
            continue;
        }
        if let Some(id) = t.get("id").and_then(Value::int) {
            let codec = t.get("codec").and_then(Value::string).unwrap_or("");
            out.push(
                cmd(format!("#{id}   {codec}"), VideoTrack(id))
                    .mark(t.get("selected").is_some_and(Value::flag)),
            );
        }
    }
    if app.session.queue.current().is_some_and(engine::transport) {
        let st = &app.session.st;
        if st.editions.len() > 1 {
            out.push(group(
                "切换节目",
                st.editions
                    .iter()
                    .enumerate()
                    .map(|(i, v)| {
                        cmd(
                            format!(
                                "节目 {}   {}",
                                i + 1,
                                v.get("title").and_then(Value::string).unwrap_or("")
                            ),
                            Program(i),
                        )
                        .mark(st.edition == i)
                    })
                    .collect(),
            ));
        }
        out.push(cmd("TS 兼容模式 · 重新扫描", TsRetry));
    }
    if out.is_empty() {
        out.push(cmd("暂无视频轨", Blank));
    }
    out
}
pub fn bookmarks(s: &Session) -> Vec<Item> {
    let mut out = vec![cmd("添加帧批注\tN", AddNote)];
    for note in &s.notes.items {
        out.push(cmd(
            format!("#{}    {}", note.frame, note.summary()),
            NoteAt(note.frame),
        ));
    }
    for (i, chapter) in s.st.chapters.iter().enumerate() {
        let name = chapter
            .get("title")
            .and_then(Value::string)
            .unwrap_or("章节");
        out.push(cmd(format!("{}   {}", i + 1, name), Chapter(i)));
    }
    out
}
fn delivery_check(app: &App) -> Item {
    let label = if std::sync::Arc::strong_count(&app.creator.checking) > 1 {
        "取消交付检查"
    } else if let Some(seq) = &app.session.seq {
        if seq.files.len() == 1 {
            "检查当前图片并导出报告…"
        } else {
            "序列像素检查…"
        }
    } else {
        "检查列表并导出交付报告…"
    };
    cmd(label, Create(creator::Op::Inspect))
}
fn creator_tools(app: &App) -> Item {
    use creator::Op::*;
    use deliver::Kind::*;
    let s = &app.session;
    let make = |label: &str, op| cmd(label, Create(op));
    let shell_on = explorer::enabled();
    let mut items = vec![group(
        "性能模式",
        ["自动调度", "极速响应", "原画优先", "低资源"]
            .iter()
            .enumerate()
            .map(|(i, t)| make(t, Speed(i)).mark(app.prefs[prefs::workload] == i))
            .collect(),
    )];
    if s.ready {
        items.push(group(
            "文件与时间码",
            vec![
                make("复制当前文件\tCtrl+C", Copy(true)),
                make("复制完整路径\tCtrl+Alt+C", Copy(false)),
                make("定位到文件夹", Reveal),
                cmd("复制当前画面\tCtrl+Shift+C", CopyFrame),
                make("复制时间码", Stamp(false)),
                make("复制帧号", Stamp(true)),
            ],
        ));
        if s.seq.is_some() {
            let mut images = vec![
                make("自动识别", Images(0)),
                make("单张浏览", Images(1)),
                make("按编号打开整段", Images(2)),
                make("从当前帧开始", Images(3)),
                make("原始像素 / 适应窗口", Actual),
                group("序列帧率", sequence_rates(s)),
            ];
            images.push(group(
                "跟随渲染",
                ["关闭", "更新时保留当前帧", "更新时跳到最新帧"]
                    .iter()
                    .enumerate()
                    .map(|(i, t)| make(t, Watch(i)).mark(app.prefs[prefs::render_watch] == i))
                    .collect(),
            ));
            if let Some(seq) = s.seq.as_ref().filter(|q| q.transfer == "linear") {
                let i = app.prefs[prefs::img_ev];
                let mut choices = vec![];
                for step in [-1, 0, 1] {
                    let index = if step == 0 {
                        9
                    } else {
                        (i as i32 + step).clamp(0, 18) as usize
                    };
                    if step == 0 || index != i {
                        let label = if step == 0 {
                            "恢复 0 EV".to_owned()
                        } else {
                            format!("{:+} EV", crate::sequence::EV[index])
                        };
                        choices.push(make(&label, Exposure(step)));
                    }
                }
                images.push(group(&format!("线性曝光 · {:+} EV", seq.ev), choices));
            }
            items.push(group("图片与序列", images));
        } else if s.st.w > 0 {
            let mut versions = vec![
                make("对比上一版", Version(true)),
                make("同一时刻打开上一版", Version(false)),
                cmd("指定对比文件…", CompareOpen),
            ];
            if let Some(c) = &app.compare {
                versions.push(cmd("切换 A / B\t按住 \x60 查看 B", CompareFlip));
                versions.push(group(
                    "差值显示",
                    [
                        "原始差值",
                        "放大 2×",
                        "放大 4×",
                        "放大 8×",
                        "亮度差",
                        "Alpha 差",
                    ]
                    .iter()
                    .enumerate()
                    .map(|(i, t)| {
                        make(t, Diff(i as u8))
                            .mark(c.mode == compare::Mode::Diff && app.creator.diff == i as u8)
                    })
                    .collect(),
                ));
                versions.push(cmd("结束对比", CompareEnd));
            }
            items.push(group("版本对比", versions));
            let mut clip = vec![
                cmd("入点\t[", Point(0)),
                cmd("出点\t]", Point(1)),
                cmd("清除区间", Point(2)),
            ];
            if let Some((a, b)) = s.st.a.zip(s.st.b).filter(|(a, b)| b > a) {
                let frames =
                    s.st.timeline()
                        .map(|tc| format!(" · {} 帧", tc.frame(b).saturating_sub(tc.frame(a))))
                        .unwrap_or_default();
                clip.push(cmd(format!("{:.3} s{frames}", b - a), Blank));
                clip.extend([
                    make("收藏此区间", Save(true)),
                    make("快速截取 · 可能多出画面…", Export(Fast)),
                    make("精确截取 · 无损 FFV1…", Export(Exact)),
                ]);
            }
            items.push(group("循环与截取", clip));
            let mut cuts = vec![make("导出镜头总览图…", Export(Sheet))];
            cuts.extend(s.studio.cuts.iter().enumerate().take(100).map(|(i, t)| {
                cmd(
                    format!("{:02}    {}", i + 1, s.st.tc_label(*t)),
                    Create(Cut(i)),
                )
            }));
            items.push(group("镜头浏览", paged(cuts)));
        }
        if s.st.w > 0 {
            let mut channels: Vec<_> = [
                "恢复合成",
                "红通道",
                "绿通道",
                "蓝通道",
                "深度 · 对数压缩",
                "非有限像素",
                "半透明区域",
                "透明区域残色",
                "明暗溢出",
            ]
            .iter()
            .enumerate()
            .map(|(i, t)| make(t, Plane(i as u8)).mark(app.creator.plane == i as u8))
            .collect();
            channels.push(cmd("Alpha 灰度", ChannelView(inspect::Channel::AlphaOnly)));
            if s.seq.as_ref().is_some_and(|q| {
                q.files[0]
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("exr"))
            }) {
                channels.push(make("深度自动归一化", Depth).mark(app.creator.plane == 9));
            }
            channels.push(cmd("忽略 Alpha", ChannelView(inspect::Channel::Rgb)));
            items.push(group("通道检查", channels));
            items.push(group(
                "OCIO 视图",
                vec![
                    make("sRGB → ACES 2.0 SDR", Ocio),
                    cmd("加载监看 LUT…", LutOpen),
                    cmd("切换监看 LUT", LutSwitch),
                    cmd("移除监看 LUT", LutRemove),
                ],
            ));
            items.push(group(
                "透明底色",
                vec![
                    cmd("棋盘格", SetBackground(0)),
                    cmd("黑色", SetBackground(1)),
                    cmd("白色", SetBackground(2)),
                    cmd("绿色", SetBackground(3)),
                    make("中性灰", Back(0x808080)),
                    make("自定义颜色…", Back(u32::MAX)),
                    make("小格 · 8 px", Back(0x1000008)),
                    make("标准 · 16 px", Back(0x1000010)),
                    make("大格 · 32 px", Back(0x1000020)),
                ],
            ));
            items.push(group(
                "监看范围",
                vec![
                    make("输出 · 全画面", Scope(0)),
                    make("输出 · 中央 50%", Scope(1)),
                    make("解码画面 · 应用滤镜后", Scope(2)),
                    cmd("冻结 / 继续", ScopeHold),
                    cmd("像素放大镜\tX", Pixel),
                ],
            ));
            let mut out = vec![
                cmd("源画面…", Capture(false)),
                cmd("显示画面…", Capture(true)),
                make("16 位 PNG…", Export(Png)),
                make("Alpha 16 位 PNG…", Export(Matte)),
                make("浮点 EXR…", Export(Exr)),
                cmd("带时码和批注…", ExportFrame),
            ];
            if app.compare.is_some() {
                out.push(make("A/B 并排截图…", Export(Pair)))
            }
            items.push(group("导出当前帧", out));
            items.push(delivery_check(app));
        }
    }
    let mut entries = vec![];
    if s.ready {
        entries.push(make("收藏当前帧", Save(false)))
    }
    for (i, r) in app.creator.refs.iter().enumerate() {
        let text = if let Some(end) = r.end {
            format!("{} · {:.2} s", r.label, end - r.t)
        } else {
            r.label.clone()
        };
        entries.push(group(
            &text,
            vec![
                make("打开并定位", Recall(i)),
                make("修改名称与标签…", Tag(i)),
                make("移出收藏", Forget(i)),
            ],
        ));
    }
    if !entries.is_empty() {
        items.push(group("参考收藏", paged(entries)))
    }
    items.push(make(
        if shell_on {
            "移除资源管理器快速预览"
        } else {
            "添加资源管理器快速预览"
        },
        Explorer(!shell_on),
    ));
    group("创作工具", items)
}
fn paged(v: Vec<Item>) -> Vec<Item> {
    if v.len() <= 12 {
        return v;
    }
    v.chunks(10)
        .enumerate()
        .map(|(i, c)| {
            group(
                &format!("{} – {}", 1 + i * 10, i * 10 + c.len()),
                c.to_vec(),
            )
        })
        .collect()
}
pub fn root(app: &App) -> Vec<Item> {
    let s = &app.session;
    let cfg = app.prefs;
    let step = cfg.step();
    vec![
        cmd("打开文件…\tF3", Open).icon(icons::PLAY_SQUARE),
        group(
            "打开",
            vec![
                cmd("打开文件…\tF3", Open),
                cmd("打开文件夹…\tF2", Folder),
                cmd("加载字幕…", Open),
                sep(),
                cmd("重新打开\tCtrl+Y", Reload),
            ],
        )
        .icon(icons::FOLDER_OPEN),
        cmd("关闭播放\tF4", Stop).icon(icons::CLOSE_CIRCLE),
        creator_tools(app),
        sep(),
        if s.single_image() {
            group(
                "图片浏览",
                vec![
                    cmd("上一张\t↑", Photo(false)),
                    cmd("下一张\t↓", Photo(true)),
                    sep(),
                    cmd("重置缩放\tCtrl+0", Zoom(0)),
                    cmd("顺时针旋转 90°", Rotate),
                    group("透明背景", choices(app, Alpha)),
                ],
            )
            .icon(icons::PICTURE)
        } else {
            group(
                "播放",
                vec![
                    cmd(
                        if s.ready && !s.st.pause {
                            "暂停\tSpace"
                        } else {
                            "播放\tSpace"
                        },
                        Play,
                    ),
                    cmd("上一个文件\tPgUp", Prev),
                    cmd("下一个文件\tPgDn", Next),
                    sep(),
                    group(
                        "跳转",
                        vec![
                            cmd(format!("后退 {step} 秒\t←"), Step(-1)),
                            cmd(format!("前进 {step} 秒\t→"), Step(1)),
                            cmd("上一帧\tD", BackFrame),
                            cmd("下一帧\tF", ForwardFrame),
                            cmd("转到时间码…\tG", Jump),
                        ],
                    ),
                    group("播放速度", choices(app, Speed)),
                    cmd("单个循环\tShift+R", Repeat).mark(s.repeat),
                    group("区段循环\tB", loops()),
                    group("章节与书签\tH", bookmarks(s)),
                    cmd("切换时间显示\tShift+T", Time).mark(app.v.tc_mode != 0),
                    sep(),
                    cmd("播放设置…", Options(2)),
                ],
            )
            .icon(icons::PLAY_CIRCLE)
        },
        group(
            "字幕",
            vec![
                cmd("显示字幕", SubToggle).mark(cfg.flag(prefs::sub)),
                group("选择字幕", tracks(app, true)),
                cmd("加载字幕…", Open),
                sep(),
                cmd("提前 0.5 秒", SubShift(-1)),
                cmd("延后 0.5 秒", SubShift(1)),
                cmd("重置同步", SubShift(0)),
                sep(),
                cmd("字幕设置…", Options(4)),
            ],
        )
        .icon(icons::FONT_SIZE),
        group(
            "视频",
            vec![
                group("选择图像\tV", videos(app)),
                group("截取画面\tK", captures()),
                group("色彩管理与 HDR\tShift+H", choices(app, Color)),
                group("透明背景", choices(app, Alpha)),
                cmd("顺时针旋转 90°", Rotate),
                cmd("画面调节…\tF7", Options(9)),
                sep(),
                cmd("视频设置…", Options(6)),
            ],
        )
        .icon(icons::VIDEO_CAMERA),
        group(
            "声音",
            vec![
                group("选择音轨", tracks(app, false)),
                cmd(
                    if s.single_image() {
                        "增加音量"
                    } else {
                        "增加音量\t↑"
                    },
                    Gain(1),
                ),
                cmd(
                    if s.single_image() {
                        "减小音量"
                    } else {
                        "减小音量\t↓"
                    },
                    Gain(-1),
                ),
                cmd("静音\tM", Mute).mark(s.st.mute),
                sep(),
                cmd("音频波形\tShift+W", StudioToggle(prefs::waveform))
                    .icon(icons::LINE_CHART)
                    .mark(app.prefs.flag(prefs::waveform)),
                cmd("响度与频谱\tShift+M", AudioDock)
                    .icon(icons::SOUND)
                    .mark(app.displays.audio.open),
                sep(),
                cmd("声音设置…", Options(7)),
            ],
        )
        .icon(icons::SOUND),
        group(
            "滤镜",
            vec![
                cmd("自动硬解（下次打开）", Hardware).mark(cfg[prefs::hw] == 0),
                cmd("去色带", Deband).mark(cfg.flag(prefs::deband)),
                sep(),
                cmd("滤镜设置…", Options(5)),
            ],
        )
        .icon(icons::FILTER),
        sep(),
        group(
            "画面比例",
            ["保持原始比例", "16:9", "4:3", "2.39:1"]
                .iter()
                .enumerate()
                .map(|(i, v)| cmd(*v, Aspect(i)).mark(cfg[prefs::ratio] == i))
                .collect(),
        )
        .icon(icons::COLUMN_WIDTH),
        group(
            "窗口尺寸",
            vec![
                cmd("视频尺寸的 50%", Size(50)),
                cmd("原始尺寸", Size(100)),
                cmd("视频尺寸的 150%", Size(150)),
                cmd("视频尺寸的 200%", Size(200)),
                sep(),
                cmd("最大化 / 还原", Max),
            ],
        )
        .icon(icons::EXPAND),
        cmd("无边框模式\tCtrl+B", Frameless)
            .mark(app.v.frameless)
            .icon(icons::FRAMELESS),
        cmd("全屏\tEnter", Full)
            .mark(app.v.full)
            .icon(icons::FULLSCREEN),
        cmd("总在最前\tCtrl+T", Pin)
            .mark(app.v.pinned)
            .icon(icons::PUSHPIN),
        sep(),
        group("审片", review(app)).icon(icons::EYE),
        cmd("选项…\tF5", Options(0)).icon(icons::SETTING),
        cmd("播放列表\tF6", List)
            .mark(app.v.panel == Panel::Queue)
            .icon(icons::UNORDERED_LIST),
        cmd("播放信息\tTab", Info)
            .mark(app.v.panel == Panel::Media)
            .icon(icons::INFO_CIRCLE),
        cmd("快捷键…", Options(8)).icon(icons::THUNDERBOLT),
        cmd("关于 PvPlayer", About).icon(icons::QUESTION_CIRCLE),
        sep(),
        cmd("完全退出", Quit).icon(icons::POWEROFF),
    ]
}
// Borderless owned popups. The owner keeps capture and keyboard focus so the
// video event loop and native shortcuts keep running while a menu is open.
const PAD: i32 = 6;
// Keep type and hit targets stationary. Only the compositor animates opacity.
struct Layer {
    birth: Option<Instant>,
    hwnd: HWND,
    image: Box<Canvas>,
    items: Vec<Item>,
    rect: R,
    width: i32,
    height: i32,
    scale: f32,
    hot: Option<usize>,
    scroll: i32,
}
impl Drop for Layer {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            DestroyWindow(self.hwnd);
        }
    }
}
unsafe extern "system" fn surface(w: HWND, msg: u32, key: usize, l: isize) -> isize {
    unsafe {
        match msg {
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(w, &mut ps);
                let ptr = GetWindowLongPtrW(w, GWLP_USERDATA) as *const Canvas;
                if !ptr.is_null() {
                    (*ptr).present(dc);
                }
                EndPaint(w, &ps);
                0
            }
            _ => DefWindowProcW(w, msg, key, l),
        }
    }
}
impl Layer {
    fn y(&self, index: usize) -> i32 {
        PAD + self.items[..index].iter().map(Item::height).sum::<i32>() - self.scroll
    }
    fn max_scroll(&self) -> i32 {
        (2 * PAD + self.items.iter().map(Item::height).sum::<i32>() - self.height).max(0)
    }
    fn item_at(&self, y: i32) -> Option<usize> {
        let y = ((y - self.rect.1) as f32 / self.scale) as i32;
        let mut line = PAD - self.scroll;
        self.items.iter().position(|item| {
            let top = line;
            line += item.height();
            y >= top && y < line && !item.name.is_empty()
        })
    }
    fn advance(&mut self) {
        if let Some(at) = self.birth {
            let progress = (at.elapsed().as_secs_f32() / 0.10).min(1.);
            let alpha = (255. - 90. * (1. - crate::argus::theme::ease_out(progress))).round() as u8;
            unsafe {
                SetLayeredWindowAttributes(self.hwnd, 0, alpha, LWA_ALPHA);
            }
            if progress >= 1. {
                self.birth = None;
            }
        }
    }
    fn draw(&self) {
        let c = &self.image;
        c.rect(R(0, 0, self.width + 1, self.height + 1), c.p.flyout);
        let mut y = PAD - self.scroll;
        for (i, item) in self.items.iter().enumerate() {
            if y + item.height() > 0 && y < self.height {
                item.paint(c, 3, y, self.width - 6, item.height(), self.hot == Some(i))
            }
            y += item.height();
        }
        if self.max_scroll() > 0 {
            let h = self.height;
            c.pill(
                R(
                    self.width - 4,
                    8 + (h - 40) * self.scroll / self.max_scroll(),
                    2,
                    24,
                ),
                c.p.dim,
            );
        }
        unsafe {
            InvalidateRect(self.hwnd, null(), 0);
            UpdateWindow(self.hwnd);
        }
    }
    fn focus(&mut self, index: usize) {
        self.hot = Some(index);
        let y = self.y(index);
        self.scroll +=
            (y - PAD).min(0) + (y + self.items[index].height() + PAD - self.height).max(0);
        self.draw()
    }
}
pub struct Popup {
    owner: HWND,
    work: RECT,
    scale: f32,
    levels: Vec<Layer>,
    pending: Option<(Instant, usize, usize)>,
    pressed: bool,
    motion: bool,
}
pub enum Response {
    Pass,
    Eat,
    End(Option<Action>),
}
impl Popup {
    pub fn open(owner: HWND, items: Vec<Item>, motion: bool) -> Option<Self> {
        unsafe {
            let mut p = POINT::default();
            GetCursorPos(&mut p);
            let mut mi = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut mi);
            let mut popup = Self {
                owner,
                work: mi.rcWork,
                scale: GetDpiForWindow(owner) as f32 / 96.,
                levels: vec![],
                pending: None,
                pressed: false,
                motion,
            };
            popup.push(items, p.x, p.y, None)?;
            SetCapture(owner);
            Some(popup)
        }
    }
    fn push(&mut self, items: Vec<Item>, x: i32, y: i32, left: Option<i32>) -> Option<()> {
        let scale = self.scale;
        let px = |n: i32| (n as f32 * scale).round() as i32;
        let area = self.work;
        let width = items.iter().map(Item::width).max()?.max(228) + 12;
        let height = (items.iter().map(Item::height).sum::<i32>() + PAD * 2)
            .min(((area.bottom - area.top - 12) as f32 / scale) as i32);
        let (w, h) = (px(width), px(height));
        let x = if x + w > area.right && left.is_some() {
            left? - w + 2
        } else {
            x
        };
        let x = x.min(area.right - w - 4).max(area.left + 4);
        let y = y.min(area.bottom - h - 4).max(area.top + 4);
        unsafe {
            let name = wide("PvPlayer.Flyout");
            let instance = GetModuleHandleW(null());
            let wc = WNDCLASSW {
                lpfnWndProc: Some(surface),
                hInstance: instance,
                lpszClassName: name.as_ptr(),
                ..Default::default()
            };
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | if self.motion { WS_EX_LAYERED } else { 0 },
                name.as_ptr(),
                null(),
                WS_POPUP | WS_DISABLED,
                x,
                y,
                w,
                h,
                self.owner,
                null_mut(),
                instance,
                null(),
            );
            if hwnd.is_null() {
                return None;
            }
            let dc = GetDC(hwnd);
            let image = Box::new(Canvas::new(dc, (w, h), scale));
            ReleaseDC(hwnd, dc);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&*image as *const Canvas) as isize);
            let region = CreateRoundRectRgn(0, 0, w + 1, h + 1, px(16), px(16));
            if SetWindowRgn(hwnd, region, 0) == 0 {
                DeleteObject(region);
            }
            let mut layer = Layer {
                birth: self.motion.then(Instant::now),
                hwnd,
                image,
                items,
                rect: R(x, y, w, h),
                width,
                height,
                scale,
                hot: None,
                scroll: 0,
            };
            layer.advance();
            layer.draw();
            if IsWindowVisible(self.owner) != 0 {
                SetWindowPos(hwnd, HWND_TOP, x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                layer.draw();
            }
            self.levels.push(layer);
        }
        Some(())
    }
    fn choose(&mut self, d: usize, i: usize, keyboard: bool) -> Response {
        self.pending = None;
        self.levels.truncate(d + 1);
        let layer = &self.levels[d];
        let item = &layer.items[i];
        if item.child.is_empty() {
            if item.action != Blank {
                return Response::End(Some(item.action));
            }
        } else {
            let R(x, y, w, _) = layer.rect;
            let top = y + ((layer.y(i) - PAD) as f32 * self.scale) as i32;
            if self
                .push(item.child.clone(), x + w - 2, top, Some(x))
                .is_some()
                && keyboard
            {
                self.select_next(1)
            }
        }
        Response::Eat
    }
    fn select_next(&mut self, delta: i32) {
        let l = self.levels.last_mut().unwrap();
        let n = l.items.len() as i32;
        let start = l.hot.map_or(if delta > 0 { -1 } else { 0 }, |i| i as i32);
        for step in 1..=n {
            let i = (start + step * delta).rem_euclid(n) as usize;
            if l.items[i].action != Blank || !l.items[i].child.is_empty() {
                l.focus(i);
                return;
            }
        }
    }
    pub fn event(&mut self, msg: u32, w: usize) -> Response {
        use Response::*;
        match msg {
            WM_KILLFOCUS | WM_CANCELMODE | WM_CAPTURECHANGED | WM_SYSCOMMAND => return End(None),
            WM_ACTIVATEAPP if w == 0 => return End(None),
            WM_TIMER | WAKE => {
                if msg == WM_TIMER {
                    for layer in &mut self.levels {
                        layer.advance();
                    }
                }
                if let Some((at, d, i)) = self.pending
                    && at.elapsed() >= Duration::from_millis(96)
                {
                    self.pending = None;
                    self.levels.truncate(d + 1);
                    if !self.levels[d].items[i].child.is_empty() {
                        self.choose(d, i, false);
                    }
                }
                return Pass;
            }
            WM_KEYDOWN => {
                self.pending = None;
                let depth = self.levels.len() - 1;
                match w {
                    37 | 27 if depth > 0 => {
                        self.levels.pop();
                    }
                    27 => return End(None),
                    38 | 40 => self.select_next(if w == 38 { -1 } else { 1 }),
                    39 | 13 | 32 => {
                        if let Some(i) = self.levels[depth].hot
                            && (w != 39 || !self.levels[depth].items[i].child.is_empty())
                        {
                            return self.choose(depth, i, true);
                        }
                    }
                    _ => {}
                }
                return Eat;
            }
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP
            | WM_MOUSEWHEEL => {}
            _ => return Pass,
        }
        let mut p = POINT::default();
        unsafe {
            GetCursorPos(&mut p);
        }
        let down = matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN);
        let Some(d) = self.levels.iter().rposition(|l| l.rect.hit((p.x, p.y))) else {
            if down {
                return End(None);
            }
            return Eat;
        };
        let l = &mut self.levels[d];
        if msg == WM_MOUSEWHEEL {
            self.pending = None;
            l.scroll =
                (l.scroll - ((w >> 16) as i16 as i32).signum() * 72).clamp(0, l.max_scroll());
            l.hot = None;
            l.draw();
            self.levels.truncate(d + 1);
            return Eat;
        }
        if down {
            self.pressed = true;
        }
        if let Some(i) = l.item_at(p.y) {
            if l.hot != Some(i) {
                l.hot = Some(i);
                l.draw();
                self.pending = Some((Instant::now(), d, i));
            }
            if self.pressed && matches!(msg, WM_LBUTTONUP | WM_RBUTTONUP) {
                self.pressed = false;
                return self.choose(d, i, false);
            }
        }
        Eat
    }
}
#[cfg(test)]
pub fn test_tree(app: &App, dc: HDC, folder: Option<&std::ffi::OsStr>) {
    let tree = root(app);
    assert!(tree.iter().any(|i| i.action == Options(0)));
    assert!(tree.iter().any(|i| i.action == List));
    let sound = tree.iter().find(|i| i.name == "声音").unwrap();
    for action in [StudioToggle(prefs::waveform), AudioDock] {
        assert!(!choices(app, Color).iter().any(|i| i.action == action));
        assert_eq!(sound.child.iter().filter(|i| i.action == action).count(), 1);
    }
    let mut popup = Popup::open(app.win, tree.clone(), true).unwrap();
    unsafe {
        let win = popup.levels[0].hwnd;
        assert!(popup.levels[0].birth.is_some());
        popup.levels[0].birth = Some(Instant::now() - Duration::from_millis(150));
        popup.event(WM_TIMER, 1);
        assert!(popup.levels[0].birth.is_none());
        let mut opacity = 0;
        assert_ne!(
            GetLayeredWindowAttributes(win, null_mut(), &mut opacity, null_mut()),
            0
        );
        assert_eq!(opacity, 255);
        assert_eq!(
            GetWindowLongW(win, GWL_STYLE) as u32 & (WS_BORDER | WS_DLGFRAME | WS_THICKFRAME),
            0
        );
        let rgn = CreateRectRgn(0, 0, 0, 0);
        assert_ne!(GetWindowRgn(win, rgn), 0);
        assert_eq!(PtInRegion(rgn, 0, 0), 0);
        assert_ne!(PtInRegion(rgn, 25, 25), 0);
        DeleteObject(rgn);
        popup.levels[0].focus(tree.iter().position(|i| i.name == "播放").unwrap());
        popup.event(WM_KEYDOWN, 39);
        assert_eq!(popup.levels.len(), 2);
        popup.event(WM_KEYDOWN, 37);
        assert!(matches!(popup.event(WM_KEYDOWN, 27), Response::End(None)));
        if GetCapture() == app.win {
            ReleaseCapture();
        }
    }
    drop(popup);
    let reduced = Popup::open(app.win, tree.clone(), false).unwrap();
    assert!(reduced.levels[0].birth.is_none());
    drop(reduced);
    unsafe {
        if GetCapture() == app.win {
            ReleaseCapture();
        }
    }
    let play = &tree.iter().find(|i| i.name == "播放").unwrap().child;
    let sub = &play.iter().find(|i| i.name == "跳转").unwrap().child;
    assert!(sub.iter().any(|i| i.action == Jump));
    if let Some(path) = folder {
        let c = Canvas::new(dc, (746, 644), 1.);
        c.rect(R(0, 0, 746, 644), c.p.floor);
        for (x, top, rows, hot) in [
            (0, 0, &tree, "播放"),
            (249, 96, play, "跳转"),
            (498, 192, sub, "下一帧"),
        ] {
            c.round(
                R(x, top, 246, rows.iter().map(Item::height).sum::<i32>() + 12),
                13,
                c.p.flyout,
            );
            let mut y = top + 6;
            for item in rows {
                item.paint(
                    &c,
                    x + 3,
                    y,
                    240,
                    item.height(),
                    item.name.split('\t').next() == Some(hot),
                );
                y += item.height();
            }
        }
        c.save_frame(PathBuf::from(path).join("menus.bgr"));
    }
}

pub fn marker(app: &App, f: u64) -> Vec<Item> {
    let current = app
        .session
        .notes
        .items
        .iter()
        .find(|n| n.frame == f)
        .map_or(0, |n| n.color);
    vec![
        cmd("编辑批注", EditNote(f)),
        cmd("循环此处", LoopNote(f)),
        group(
            "标记颜色",
            [
                "默认",
                "红 · 修改",
                "黄 · 节奏",
                "绿 · 画面",
                "蓝 · 声音",
                "白 · 其他",
            ]
            .iter()
            .enumerate()
            .map(|(i, t)| cmd(*t, ReviewOp(review::Op::Color(f, i))).mark(i == current))
            .collect(),
        ),
        cmd("删除批注\tDelete", DeleteNote(f)),
    ]
}
pub fn exports(app: &App) -> Vec<Item> {
    use review::Op as O;
    let v = &app.v.review;
    let choose = |i: usize, label: &str, values: &[&str]| {
        group(
            &format!("{}  ·  {}", locale::tr(label), locale::tr(values[v.opt[i]])),
            values
                .iter()
                .enumerate()
                .map(|(k, t)| cmd(*t, ReviewOp(O::Choose(i, k))).mark(v.opt[i] == k))
                .collect(),
        )
    };
    let mut list = if let Some(j) = &v.job {
        vec![
            cmd(&j.detail, Blank),
            cmd("取消视频导出", ReviewOp(O::Cancel)),
        ]
    } else {
        vec![
            cmd("导出批注视频…", ReviewOp(O::Video)),
            choose(
                0,
                "画质",
                &["1080p MP4", "720p 快速", "原尺寸 MP4", "原尺寸 ProRes 422"],
            ),
            choose(1, "范围", &["全片", "仅批注 · 前后 1 秒", "A/B 区间"]),
            choose(2, "单帧", &["定格 2 秒", "连续显示 2 秒", "仅原帧"]),
            group(
                "烧录内容",
                ["文字", "图形", "时码", "编号", "保留原声"]
                    .iter()
                    .enumerate()
                    .map(|(i, t)| cmd(*t, ReviewOp(O::Flag(i))).mark(!v.off[i]))
                    .collect(),
            ),
        ]
    };
    if v.job.is_none()
        && let Some(outcome) = &v.last_export
    {
        let item = match outcome {
            Ok(_) => cmd("定位上次导出的视频", ReviewOp(O::Locate)),
            Err(e) => cmd(e, Blank),
        };
        list.insert(0, sep());
        list.insert(0, item);
    }
    list.extend([
        sep(),
        cmd("图文报告…", SaveReport),
        cmd("复制带标注画面", ReviewOp(O::Copy)),
        cmd("时码批注 PNG…", ExportFrame),
        cmd("可编辑备份…", ReviewFile(true)),
        group(
            "时间线标记",
            vec![
                cmd("After Effects · JSX…", ReviewOp(O::Exchange(true))),
                cmd("Premiere / Resolve · XML…", ReviewOp(O::Exchange(false))),
            ],
        ),
        sep(),
        choose(3, "回放留边", &["无", "12 帧", "24 帧", "1 秒"]),
        cmd("只播批注区间", ReviewOp(O::Only)).mark(v.only),
    ]);
    list
}
