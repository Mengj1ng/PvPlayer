//! Display and export use the same image-relative paths. A point is in 1/10000
//! of the unzoomed image, never in device or letterbox coordinates.
use super::{Canvas, R};
use crate::notes::Region;
pub type Pos = [u16; 2];
// Stable color slots are part of the on-disk format. Use a fixed video
// palette so opening the report in a different OS theme preserves the marks.
use crate::skin::{DARK, LIGHT};
pub const COLORS: [u32; 5] = [0xff605f, 0xffcf56, 0x47dfb3, DARK.accent, LIGHT.bar];
pub const LABEL: u32 = DARK.on;
pub const LABEL_TEXT: u32 = LIGHT.bar;
pub fn weight(R(_, _, w, h): R) -> f64 {
    (w.min(h) as f64 / 80.).clamp(4., 18.)
}
pub fn head_width(unit: f64) -> f64 {
    unit * 0.58
}
pub const LIMIT: usize = 1024;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Cursor,
    Arrow,
    Box,
    Oval,
    Pen,
    Text,
}
impl Tool {
    pub const ALL: [(Self, &'static str); 6] = [
        (Self::Cursor, "指针"),
        (Self::Arrow, "箭头"),
        (Self::Box, "方框"),
        (Self::Oval, "椭圆"),
        (Self::Pen, "画笔"),
        (Self::Text, "文字"),
    ];
    pub fn title(self) -> &'static str {
        Self::ALL[self as usize].1
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub tool: Tool,
    pub ink: usize,
    pub points: Vec<Pos>,
    pub text: String,
}
pub fn clean(text: &str) -> String {
    text.trim().replace(['\n', '\t', '\r', '\0'], " ")
}
impl Mark {
    pub fn new(tool: Tool, ink: usize, p: Pos) -> Self {
        Self {
            tool,
            ink: ink.min(COLORS.len() - 1),
            points: vec![p],
            text: String::new(),
        }
    }
    pub fn rectangle(Region([x, y, a, b]): Region) -> Self {
        let mut m = Self::new(Tool::Box, 3, [x, y]);
        m.extend([a, b]);
        m
    }
    pub fn region(&self) -> Option<Region> {
        let [x, y] = self.points[0];
        let [a, b] = *self.points.last()?;
        (self.tool == Tool::Box && x != a && y != b).then_some(Region([
            x.min(a),
            y.min(b),
            x.max(a),
            y.max(b),
        ]))
    }
    pub fn extend(&mut self, p: Pos) {
        if self.tool == Tool::Text || self.points.last() == Some(&p) {
            return;
        }
        if self.tool != Tool::Pen {
            self.points.truncate(1);
        }
        if self.points.len() == LIMIT {
            let mut i = 0;
            self.points.retain(|_| {
                i += 1;
                i % 2 == 1
            });
        }
        self.points.push(p);
    }
    fn limits(&self) -> [Pos; 2] {
        let mut lo = [10000; 2];
        let mut hi = [0; 2];
        for p in &self.points {
            for axis in 0..2 {
                lo[axis] = lo[axis].min(p[axis]);
                hi[axis] = hi[axis].max(p[axis]);
            }
        }
        [lo, hi]
    }
    pub fn grips(&self) -> Vec<Pos> {
        match self.tool {
            Tool::Text => Vec::new(),
            Tool::Arrow => self.points.clone(),
            _ => {
                let [[x, y], [a, b]] = self.limits();
                vec![[x, y], [a, b], [x, b], [a, y]]
            }
        }
    }
    pub fn pick(&self, p: Pos, span: [f64; 2]) -> Option<usize> {
        let within = |q: Pos| (0..2).all(|i| q[i].abs_diff(p[i]) as f64 * span[i] <= 90000.);
        if let Some(index) = self.grips().into_iter().position(within) {
            return Some(index + 1);
        }
        let r = R(0, 0, span[0].round() as i32, span[1].round() as i32);
        let x = p[0] as f64 * span[0] / 10000.;
        let y = p[1] as f64 * span[1] / 10000.;
        let hit = match self.geometry(r, weight(r)) {
            Geometry::Text { r, .. } => r.hit((x as i32, y as i32)),
            Geometry::Lines { line, .. } => line.windows(2).any(|pair| {
                let (a, b) = pair[0];
                let (c, d) = pair[1];
                let (u, v) = ((c - a) as f64, (d - b) as f64);
                let (dx, dy) = (x - a as f64, y - b as f64);
                let t = ((dx * u + dy * v) / (u * u + v * v).max(1.)).clamp(0., 1.);
                (dx - t * u).hypot(dy - t * v) < weight(r) * 0.5 + 6.
            }),
        };
        hit.then_some(0)
    }
    pub fn transform(&self, grip: usize, start: Pos, end: Pos) -> Self {
        let mut changed = self.clone();
        let [lo, hi] = self.limits();
        if grip == 0 {
            for point in &mut changed.points {
                for i in 0..2 {
                    let delta = (end[i] as i32 - start[i] as i32)
                        .clamp(-(lo[i] as i32), 10000 - hi[i] as i32);
                    point[i] = (point[i] as i32 + delta) as u16;
                }
            }
        } else if self.tool == Tool::Arrow {
            changed.points[grip - 1] = end;
        } else {
            let corners = self.grips();
            let anchor = corners[(grip - 1) ^ 1];
            let from = corners[grip - 1];
            for point in &mut changed.points {
                for i in 0..2 {
                    let a = anchor[i] as f64;
                    let denom = from[i] as f64 - a;
                    if denom != 0. {
                        point[i] = (a + (point[i] as f64 - a) * (end[i] as f64 - a) / denom)
                            .round()
                            .clamp(0., 10000.) as u16;
                    }
                }
            }
        }
        if changed.valid() {
            changed
        } else {
            self.clone()
        }
    }
    pub fn valid(&self) -> bool {
        let len = self.points.len();
        if !(1..=LIMIT).contains(&len)
            || self.ink >= COLORS.len()
            || self.points.iter().flatten().any(|p| *p > 10000)
        {
            return false;
        }
        if self.tool == Tool::Text {
            return len == 1 && !self.text.is_empty() && self.text.chars().count() <= 120;
        }
        if len < 2 || !self.text.is_empty() {
            return false;
        }
        let [a, b] = self.points[0];
        let [x, y] = self.points[1];
        match self.tool {
            Tool::Box | Tool::Oval => len == 2 && x != a && y != b,
            Tool::Arrow => len == 2 && (x != a || y != b),
            Tool::Pen => true,
            _ => false,
        }
    }
    pub fn encode(&self) -> String {
        let pts = self
            .points
            .iter()
            .map(|[x, y]| format!("{x},{y}"))
            .collect::<Vec<_>>()
            .join(";");
        format!("M{}:{}:{pts}:{}", self.tool as usize, self.ink, self.text)
    }
    pub fn decode(field: &str) -> Option<Self> {
        let mut f = field.strip_prefix('M')?.splitn(4, ':');
        let tool = Tool::ALL.get(f.next()?.parse::<usize>().ok()?)?.0;
        let ink = f.next()?.parse().ok()?;
        let points = f
            .next()?
            .split(';')
            .take(LIMIT + 1)
            .map(|p| {
                let (x, y) = p.split_once(',')?;
                Some([x.parse().ok()?, y.parse().ok()?])
            })
            .collect::<Option<Vec<_>>>()?;
        let m = Self {
            tool,
            ink,
            points,
            text: clean(f.next()?),
        };
        m.valid().then_some(m)
    }
    pub fn geometry(&self, area: R, unit: f64) -> Geometry {
        let R(x, y, w, h) = area;
        let convert = |[a, b]: Pos| {
            (
                x + (a as f64 * w as f64 / 10000.).round() as i32,
                y + (b as f64 * h as f64 / 10000.).round() as i32,
            )
        };
        let mut line = self.points.iter().copied().map(convert).collect::<Vec<_>>();
        let (ax, ay) = line[0];
        let (bx, by) = *line.last().unwrap();
        let (dx, dy) = ((bx - ax) as f64, (by - ay) as f64);
        let mut head = None;
        match self.tool {
            Tool::Text => {
                // Wrap using full-width CJK cells and a half-width Latin estimate.
                let size = (unit * 3.8).round().clamp(14., 56.) as i32;
                let max = (w as f64 * 0.9 / size as f64).max(4.);
                let mut lines = vec![String::new()];
                let (mut width, mut widest) = (0., 0f64);
                for c in self.text.chars() {
                    let advance = if c.is_ascii() { 0.61 } else { 1.04 };
                    if width + advance > max {
                        width = 0.;
                        lines.push(String::new())
                    }
                    width += advance;
                    widest = widest.max(width);
                    lines.last_mut().unwrap().push(c);
                }
                let tw = ((widest + 1.) * size as f64).ceil() as i32;
                let th = lines.len() as i32 * (size + 4) + 8;
                return Geometry::Text {
                    r: R(ax.min(x + w - tw).max(x), ay.min(y + h - th).max(y), tw, th),
                    lines,
                    size,
                };
            }
            Tool::Arrow => {
                let length = dx.hypot(dy).max(1.);
                // Stop the shaft inside a solid head so no cap protrudes beyond the tip.
                let tip = (unit * 3.6).min(length * 0.62) / length;
                let wing = |sign: f64| {
                    (
                        (bx as f64 - tip * (dx + sign * dy * 0.55)).round() as i32,
                        (by as f64 - tip * (dy - sign * dx * 0.55)).round() as i32,
                    )
                };
                head = Some([wing(-1.), (bx, by), wing(1.)]);
                line[1] = wing(0.);
            }
            Tool::Box => {
                let radius = (unit * 2.).min(dx.abs().min(dy.abs()) * 0.22);
                let (l, r, t, b) = (
                    ax.min(bx) as f64,
                    ax.max(bx) as f64,
                    ay.min(by) as f64,
                    ay.max(by) as f64,
                );
                line.clear();
                for (i, (x, y)) in [
                    (r - radius, b - radius),
                    (l + radius, b - radius),
                    (l + radius, t + radius),
                    (r - radius, t + radius),
                ]
                .into_iter()
                .enumerate()
                {
                    for k in 0..=8 {
                        let (s, c) =
                            ((i as f64 + k as f64 / 8.) * std::f64::consts::FRAC_PI_2).sin_cos();
                        line.push((
                            (x + radius * c).round() as i32,
                            (y + radius * s).round() as i32,
                        ));
                    }
                }
                line.push(line[0]);
            }
            Tool::Oval => {
                line = (0..=96)
                    .map(|i| {
                        let (sin, cos) = (i as f64 * std::f64::consts::TAU / 96.).sin_cos();
                        (
                            ax + ((cos + 1.) * dx * 0.5).round() as i32,
                            ay + ((sin + 1.) * dy * 0.5).round() as i32,
                        )
                    })
                    .collect()
            }
            _ => {}
        }
        Geometry::Lines { line, head }
    }
    pub fn paint(&self, c: &Canvas, area: R, unit: f64) {
        let color = COLORS[self.ink];
        match self.geometry(area, unit) {
            Geometry::Text { r, lines, size } => {
                c.round(r, (size / 3).max(4), LABEL);
                c.round(
                    R(
                        r.0 + size / 5,
                        r.1 + size / 4,
                        (size / 7).max(2),
                        r.3 - size / 2,
                    ),
                    size / 12,
                    color,
                );
                for (i, line) in lines.iter().enumerate() {
                    c.raw_text(
                        R(
                            r.0 + size / 2,
                            r.1 + 4 + i as i32 * (size + 4),
                            r.2 - size / 2,
                            size + 4,
                        ),
                        line,
                        size,
                        LABEL_TEXT,
                        false,
                    );
                }
            }
            Geometry::Lines { line, head } => {
                c.stroke(&line, unit as f32, color);
                if let Some([a, b, d]) = head {
                    c.solid_triangle([a, b, d], color);
                    c.stroke(&[a, b, d, a], head_width(unit) as f32, color);
                }
            }
        }
    }
}
pub enum Geometry {
    Text {
        r: R,
        lines: Vec<String>,
        size: i32,
    },
    Lines {
        line: Vec<(i32, i32)>,
        head: Option<[(i32, i32); 3]>,
    },
}

#[test]
fn review_marks_match_the_same_video_space_at_every_scale() {
    let canvas = R(0, 0, 1280, 720);
    let u = weight(canvas);
    assert_eq!(u, 9.);
    assert!(weight(R(0, 0, 320, 160)) >= 4.);
    assert_eq!(weight(R(0, 0, 720, 1280)), u);
    let mut arrow = Mark::new(Tool::Arrow, 3, [0, 0]);
    arrow.extend([5000, 5000]);
    let Geometry::Lines {
        line,
        head: Some([a, tip, b]),
    } = arrow.geometry(canvas, u)
    else {
        panic!()
    };
    assert_eq!(tip, (640, 360));
    assert_ne!(a, b);
    assert!(line[1].0 < tip.0);
    let mut rect = Mark::new(Tool::Box, 3, [7500, 7500]);
    rect.extend([2500, 2500]);
    let Geometry::Lines { line, head: None } = rect.geometry(canvas, u) else {
        panic!()
    };
    assert_eq!(line.first(), line.last());
    assert!(line.len() > 16);
    assert!(
        line.iter()
            .all(|&(x, y)| (320..=960).contains(&x) && (180..=540).contains(&y))
    );
}

#[test]
fn edit_geometry_and_hit() {
    let m = Mark::rectangle(Region([100, 200, 4000, 6000]));
    assert_eq!(m.pick([100, 200], [1920., 1080.]), Some(1));
    let n = m.transform(0, [4000, 6000], [10000, 10000]);
    assert_eq!(n.limits(), [[6100, 4200], [10000, 10000]]);
    let v = n.transform(1, [6100, 4200], [1, 2]);
    assert_eq!(v.limits(), [[1, 2], [10000, 10000]]);
    assert!(v.valid());
}
