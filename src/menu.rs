//! System cascading menu navigation, with a theme-aware owner-drawn surface.
use super::*;
use crate::draw::*;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_SELECTED, ODT_MENU};
#[derive(Clone)]
pub struct Item {
    name: String,
    action: Action,
    on: bool,
    icon: Option<ant::Glyph>,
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
    fn icon(mut self, glyph: ant::Glyph) -> Self {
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
        let n = self
            .name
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
            c.glyph(ant::CHECK, x + 17, y + 14, 13, c.p.accent);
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
        let end = if key.is_empty() { 27 } else { 79 };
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
            c.text(R(x + w - 81, y, 76, h), key, 12, c.p.dim, true);
        }
        if !self.child.is_empty() {
            c.glyph(ant::RIGHT, x + w - 22, y + 14, 11, c.p.dim);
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
pub fn choices(app: &App, a: Action) -> Vec<Item> {
    let s = &app.session;
    match a {
        Color => Profile::ALL
            .iter()
            .enumerate()
            .map(|(i, p)| cmd(p.description(), SetColor(i)).mark(*p == s.profile))
            .collect(),
        Speed => RATES
            .iter()
            .enumerate()
            .map(|(i, v)| cmd(format!("{v}×"), SetRate(i)).mark((s.st.rate - v).abs() < 0.001))
            .collect(),
        Alpha => Backdrop::ALL
            .iter()
            .enumerate()
            .map(|(i, b)| cmd(b.label(), SetBackground(i)).mark(*b == s.back))
            .collect(),
        _ => vec![],
    }
}
pub fn root(app: &App) -> Vec<Item> {
    let s = &app.session;
    let cfg = app.prefs;
    let step = cfg.step();
    vec![
        cmd("打开文件…\tF3", Open).icon(ant::PLAY_SQUARE),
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
        .icon(ant::FOLDER_OPEN),
        cmd("关闭播放\tF4", Stop).icon(ant::CLOSE_CIRCLE),
        sep(),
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
                        cmd("转到时间码…\tCtrl+G", Jump),
                    ],
                ),
                group("播放速度", choices(app, Speed)),
                cmd("单个循环\tR", Repeat).mark(s.repeat),
                cmd("设置 A / B 点或清除\tB", LoopAB),
                cmd("显示帧级时间码\tC", Time).mark(app.v.tc_mode),
                sep(),
                cmd("播放设置…", Options(2)),
            ],
        )
        .icon(ant::PLAY_CIRCLE),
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
        .icon(ant::FONT_SIZE),
        group(
            "视频",
            vec![
                group("色彩管理与 HDR", choices(app, Color)),
                group("透明背景", choices(app, Alpha)),
                cmd("顺时针旋转 90°", Rotate),
                cmd("画面调节…\tF7", Options(9)),
                sep(),
                cmd("视频设置…", Options(6)),
            ],
        )
        .icon(ant::VIDEO_CAMERA),
        group(
            "声音",
            vec![
                group("选择音轨", tracks(app, false)),
                cmd("增加音量\t↑", Gain(1)),
                cmd("减小音量\t↓", Gain(-1)),
                cmd("静音\tM", Mute).mark(s.st.mute),
                sep(),
                cmd("声音设置…", Options(7)),
            ],
        )
        .icon(ant::SOUND),
        group(
            "滤镜",
            vec![
                cmd("自动硬解（下次打开）", Hardware).mark(cfg[prefs::hw] == 0),
                cmd("去色带", Deband).mark(cfg.flag(prefs::deband)),
                sep(),
                cmd("滤镜设置…", Options(5)),
            ],
        )
        .icon(ant::FILTER),
        sep(),
        group(
            "画面比例",
            ["保持原始比例", "16:9", "4:3", "2.39:1"]
                .iter()
                .enumerate()
                .map(|(i, v)| cmd(*v, Aspect(i)).mark(cfg[prefs::ratio] == i))
                .collect(),
        )
        .icon(ant::COLUMN_WIDTH),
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
        .icon(ant::EXPAND),
        cmd("全屏\tEnter", Full)
            .mark(app.v.full)
            .icon(ant::FULLSCREEN),
        cmd("总在最前\tCtrl+T", Pin)
            .mark(app.v.pinned)
            .icon(ant::PUSHPIN),
        sep(),
        cmd("选项…\tF5", Options(0)).icon(ant::SETTING),
        cmd("播放列表\tF6", List)
            .mark(app.v.panel == Panel::Queue)
            .icon(ant::UNORDERED_LIST),
        cmd("播放信息\tTab", Info)
            .mark(app.v.panel == Panel::Media)
            .icon(ant::INFO_CIRCLE),
        cmd("快捷键…", Options(8)).icon(ant::THUNDERBOLT),
        cmd("关于与许可…\tF1", About).icon(ant::QUESTION_CIRCLE),
        sep(),
        cmd("退出\tAlt+F4", Close).icon(ant::POWEROFF),
    ]
}
thread_local! {static ROWS:RefCell<Vec<Item>>=const{RefCell::new(Vec::new())};}
fn create(rows: &[Item]) -> HMENU {
    unsafe {
        let menu = CreatePopupMenu();
        for item in rows {
            let key = ROWS.with(|v| {
                let mut a = v.borrow_mut();
                a.push(item.clone());
                a.len()
            });
            let (flags, id) = if !item.child.is_empty() {
                (MF_POPUP, create(&item.child) as usize)
            } else if item.action == Blank {
                (MF_DISABLED | MF_GRAYED, key)
            } else {
                (0, key)
            };
            AppendMenuW(menu, flags | MF_OWNERDRAW, id, key as *const u16);
        }
        menu
    }
}
pub fn show(hwnd: HWND, items: Vec<Item>) -> Option<Action> {
    unsafe {
        let handle = create(&items);
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        let id = TrackPopupMenu(
            handle,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            0,
            hwnd,
            null(),
        );
        DestroyMenu(handle);
        ROWS.with(|v| {
            let rows = v.take();
            rows.get((id as usize).checked_sub(1)?).map(|r| r.action)
        })
    }
}
pub unsafe fn owner_draw(win: HWND, msg: u32, l: isize) -> Option<isize> {
    unsafe {
        if l == 0 {
            return None;
        }
        let scale = GetDpiForWindow(win) as f32 / 96.;
        ROWS.with(|rows| {
            let rows = rows.try_borrow().ok()?;
            if msg == WM_MEASUREITEM {
                let m = &mut *(l as *mut MEASUREITEMSTRUCT);
                if m.CtlType != ODT_MENU {
                    return None;
                }
                let item = rows.get(m.itemData.checked_sub(1)?)?;
                m.itemHeight = (item.height() as f32 * scale).round() as u32;
                m.itemWidth = (item.width() as f32 * scale).round() as u32;
            } else {
                let d = &*(l as *const DRAWITEMSTRUCT);
                if d.CtlType != ODT_MENU {
                    return None;
                }
                let item = rows.get(d.itemData.checked_sub(1)?)?;
                let r = d.rcItem;
                let w = r.right - r.left;
                let h = r.bottom - r.top;
                let canvas = Canvas::new(d.hDC, (w, h), scale);
                item.paint(
                    &canvas,
                    0,
                    0,
                    (w as f32 / scale).ceil() as i32,
                    (h as f32 / scale).ceil() as i32,
                    d.itemState & ODS_SELECTED != 0,
                );
                canvas.blit(d.hDC, r.left, r.top);
            }
            Some(1)
        })
    }
}
#[cfg(test)]
pub fn test_tree(app: &App, dc: HDC, folder: Option<&std::ffi::OsStr>) {
    let tree = root(app);
    assert!(tree.iter().any(|i| i.action == Options(0)));
    assert!(tree.iter().any(|i| i.action == List));
    let play = &tree.iter().find(|i| i.name == "播放").unwrap().child;
    let sub = &play.iter().find(|i| i.name == "跳转").unwrap().child;
    assert!(sub.iter().any(|i| i.action == Jump));
    unsafe {
        let handle = create(&tree);
        assert_eq!(GetMenuItemCount(handle), tree.len() as i32);
        assert_eq!(GetMenuItemCount(GetSubMenu(handle, 4)), play.len() as i32);
        DestroyMenu(handle);
    }
    ROWS.with(|v| v.take());
    if let Some(path) = folder {
        let c = Canvas::new(dc, (724, 568), 1.);
        c.rect(R(0, 0, 724, 568), c.p.floor);
        for (x, top, rows, hot) in [
            (0, 0, &tree, "播放"),
            (242, 96, play, "跳转"),
            (484, 192, sub, "下一帧"),
        ] {
            let mut y = top;
            for item in rows {
                item.paint(
                    &c,
                    x,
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
