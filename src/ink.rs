//! Display and export use the same image-relative paths. A point is in 1/10000
//! of the unzoomed image, never in device or letterbox coordinates.
use super::{Canvas, R};
use crate::notes::Region;
pub type Pos = [u16; 2];
pub const COLORS: [u32; 5] = [0xff535a, 0xffcb45, 0x3dddac, 0x57caff, 0xffffff];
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
        let mut paths = Vec::new();
        match self.tool {
            Tool::Text => {
                // Wrap using full-width CJK cells and a half-width Latin estimate.
                let size = (unit * 6.).round().max(11.) as i32;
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
                let tip = (unit * 5.5).min(length * 0.48) / length;
                let wing = |sign: f64| {
                    (
                        (bx as f64 - tip * (dx + sign * dy * 0.52)).round() as i32,
                        (by as f64 - tip * (dy - sign * dx * 0.52)).round() as i32,
                    )
                };
                paths.push(vec![wing(-1.), (bx, by), wing(1.)]);
            }
            Tool::Box => line = vec![(ax, ay), (bx, ay), (bx, by), (ax, by), (ax, ay)],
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
        paths.push(line);
        Geometry::Lines(paths)
    }
    pub fn paint(&self, c: &Canvas, area: R, unit: f64) {
        let color = COLORS[self.ink];
        match self.geometry(area, unit) {
            Geometry::Text { r, lines, size } => {
                c.round(r, 5, 0x101923);
                c.rect(R(r.0, r.1 + 4, 3, r.3 - 8), color);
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
                        color,
                        false,
                    );
                }
            }
            Geometry::Lines(lines) => {
                for (w, col) in [(unit + 2., 0x141921), (unit, color)] {
                    for line in lines.iter().filter(|l| l.len() > 1) {
                        c.stroke(line, w as f32, col)
                    }
                }
            }
        }
    }
}
pub enum Geometry {
    Text { r: R, lines: Vec<String>, size: i32 },
    Lines(Vec<Vec<(i32, i32)>>),
}
