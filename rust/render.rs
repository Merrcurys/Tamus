//! The desktop viewport, SVG, raster export and PDF printer share this scene.
//! All text metrics and rasterization use the bundled OFL font on every OS.
use crate::{
    Id,
    hierarchy::{Interface, Interfaces, Port},
    model::*,
    storage::escape,
};
use anyhow::{Context, Result, bail, ensure};
use resvg::usvg;
use std::fmt::Write as _;
use std::sync::{Arc, LazyLock};

pub mod batch;
#[cfg(feature = "desktop")]
pub mod canvas;
mod dfds;
mod emf;
pub(crate) mod pdf;
mod preview;
pub(crate) use pdf::pdf_pages;
pub use preview::LiveSheet;

pub const REGULAR: &[u8] = include_bytes!("fonts/LiberationSans-Regular.ttf");
pub const BOLD: &[u8] = include_bytes!("fonts/LiberationSans-Bold.ttf");
pub(crate) const FONT_DATA: [&[u8]; 4] = [
    REGULAR,
    BOLD,
    include_bytes!("fonts/LiberationSans-Italic.ttf"),
    include_bytes!("fonts/LiberationSans-BoldItalic.ttf"),
];
pub(crate) const FAMILIES: [[&[u8]; 4]; 3] = [
    FONT_DATA,
    [
        include_bytes!("fonts/LiberationSerif-Regular.ttf"),
        include_bytes!("fonts/LiberationSerif-Bold.ttf"),
        include_bytes!("fonts/LiberationSerif-Italic.ttf"),
        include_bytes!("fonts/LiberationSerif-BoldItalic.ttf"),
    ],
    [
        include_bytes!("fonts/LiberationMono-Regular.ttf"),
        include_bytes!("fonts/LiberationMono-Bold.ttf"),
        include_bytes!("fonts/LiberationMono-Italic.ttf"),
        include_bytes!("fonts/LiberationMono-BoldItalic.ttf"),
    ],
];
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Family {
    #[default]
    Sans,
    Serif,
    Mono,
}
impl Family {
    pub(crate) fn named(value: &str) -> Option<Family> {
        for font in value.split(',') {
            let font = font.trim().trim_matches(['\'', '"']);
            match font.to_ascii_lowercase().as_str() {
                "times new roman" | "times" | "liberation serif" | "georgia" | "serif"
                | "cambria" => {
                    return Some(Family::Serif);
                }
                "courier" | "courier new" | "monospaced" | "monospace" | "liberation mono"
                | "consolas" | "menlo" => return Some(Family::Mono),
                "arial" | "liberation sans" | "helvetica" | "tahoma" | "verdana" | "calibri"
                | "sans-serif" | "sansserif" => return Some(Family::Sans),
                _ => {}
            }
        }
        None
    }
    pub(crate) const ALL: [Self; 3] = [Self::Sans, Self::Serif, Self::Mono];
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Sans => "Liberation Sans",
            Self::Serif => "Liberation Serif",
            Self::Mono => "Liberation Mono",
        }
    }
}
impl Font {
    pub(crate) fn family(&self) -> Family {
        match self.name.as_str() {
            "Tahoma" | "Arial" | "Dialog" | "SansSerif" | "Liberation Sans" | "" => Family::Sans,
            "Times New Roman" | "Serif" | "Liberation Serif" => Family::Serif,
            "Courier New" | "Monospaced" | "Liberation Mono" => Family::Mono,
            _ => Family::named(&self.name).unwrap_or_default(),
        }
    }
}
static FACES: LazyLock<[[ttf_parser::Face<'static>; 4]; 3]> = LazyLock::new(|| {
    FAMILIES.map(|fonts| fonts.map(|data| ttf_parser::Face::parse(data, 0).unwrap()))
});
static FONT_DB: LazyLock<Arc<usvg::fontdb::Database>> = LazyLock::new(|| {
    let mut db = usvg::fontdb::Database::new();
    for data in FAMILIES.into_iter().flatten() {
        db.load_font_data(data.to_vec());
    }
    db.set_sans_serif_family("Liberation Sans");
    db.set_serif_family("Liberation Serif");
    db.set_monospace_family("Liberation Mono");
    Arc::new(db)
});

pub(crate) fn measure(s: &str, size: f64, style: i32) -> f64 {
    Family::Sans.measure(s, size, style)
}
impl Family {
    pub(crate) fn measure(self, s: &str, size: f64, style: i32) -> f64 {
        let face = &FACES[self as usize][(style & 3) as usize];
        let units = f64::from(face.units_per_em());
        s.chars()
            .map(|c| {
                face.glyph_index(c)
                    .and_then(|i| face.glyph_hor_advance(i))
                    .map_or(units / 2., f64::from)
            })
            .sum::<f64>()
            * size
            / units
    }

    pub(crate) fn wrap(self, s: &str, width: f64, size: f64, style: i32) -> Vec<String> {
        let measure = |s: &str, size, style| self.measure(s, size, style);
        let mut lines = vec![];
        let space = measure(" ", size, style);
        for line in s.lines() {
            let mut current = String::new();
            let mut x = 0.;
            for word in line.split_whitespace() {
                let w = measure(word, size, style);
                if !current.is_empty() && x + w + space > width {
                    lines.push(std::mem::take(&mut current));
                    x = 0.;
                }
                if !current.is_empty() {
                    current.push(' ');
                    x += space;
                }
                if w <= width {
                    x += w;
                    current.push_str(word);
                } else {
                    for c in word.chars() {
                        let cw = measure(&c.to_string(), size, style);
                        if !current.is_empty() && x + cw > width {
                            lines.push(std::mem::take(&mut current));
                            x = 0.;
                        }
                        current.push(c);
                        x += cw;
                    }
                }
            }
            lines.push(current);
        }
        lines
    }
}
pub(crate) fn wrap(s: &str, width: f64, size: f64, style: i32) -> Vec<String> {
    Family::Sans.wrap(s, width, size, style)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SheetStyle {
    #[default]
    Original,
    Dark,
    /// Personal on-screen paper. Never passed to file or print exports.
    Display {
        dark: bool,
        background: u32,
        secondary: u8,
    },
    /// White paper, keeping the model's colours.
    Paper,
    /// Black strokes and text with white fills.
    Monochrome,
}

impl SheetStyle {
    fn sheet(self) -> std::borrow::Cow<'static, str> {
        match self {
            Self::Original => "#ffffeb".into(),
            Self::Paper | Self::Monochrome => "#ffffff".into(),
            Self::Dark => "#1a2738".into(),
            Self::Display { background, .. } => format!("#{:06x}", background & 0xffffff).into(),
        }
    }
    fn line(self) -> &'static str {
        match self {
            Self::Dark | Self::Display { dark: true, .. } => "#aabdd4",
            _ => "black",
        }
    }
    fn cutout(self) -> std::borrow::Cow<'static, str> {
        match self {
            Self::Dark | Self::Display { dark: true, .. } => self.sheet(),
            _ => "white".into(),
        }
    }
    fn block(self, rgb: u32) -> u32 {
        match self {
            Self::Original | Self::Paper | Self::Display { dark: false, .. } => return rgb,
            Self::Monochrome => return 0xffffff,
            Self::Dark | Self::Display { dark: true, .. } => {}
        }
        if matches!(rgb, 0xffffff | 0xffffeb) {
            return 0x2d435f;
        }
        // Keep custom fills visibly distinct and sufficiently dark for labels.
        let [_, r, g, b] = rgb.to_be_bytes();
        let (r, g, b) = (17 + r / 4, 25 + g / 4, 34 + b / 4);
        // Keep saturated accents but limit the brightness of pastel fills
        // so their text remains legible after the dark-theme conversion.
        let luma = (54 * u32::from(r) + 183 * u32::from(g) + 19 * u32::from(b)) / 256;
        let shade = (luma.saturating_sub(65) as u8).min(r.min(g).min(b).saturating_sub(19));
        let tint = |v: u8| v - shade;
        u32::from_be_bytes([0, tint(r), tint(g), tint(b)])
    }
    fn ink(self, rgb: u32) -> u32 {
        match self {
            Self::Original | Self::Paper | Self::Display { dark: false, .. } => return rgb,
            Self::Monochrome => return 0,
            Self::Dark | Self::Display { dark: true, .. } => {}
        }
        if rgb == 0 {
            return 0xe2edfc;
        }
        let [_, r, g, b] = rgb.to_be_bytes();
        let luma = (54 * u32::from(r) + 183 * u32::from(g) + 19 * u32::from(b)) / 256;
        if luma >= 175 {
            return rgb;
        }
        // Mix dark pens with white, preserving hue and leaving bright pens alone.
        let brighten = |v| (255 - (255 - u32::from(v)) * 79 / (255 - luma)) as u8;
        u32::from_be_bytes([0, brighten(r), brighten(g), brighten(b)])
    }
}

#[derive(Default)]
pub(crate) struct Svg(pub String, pub SheetStyle);
impl Svg {
    pub(crate) fn rect(&mut self, r: Rect, fill: &str, stroke: &str, radius: f64) {
        write!(self.0,"<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{radius}\" fill=\"{fill}\" stroke=\"{stroke}\"/>",r.x,r.y,r.w,r.h).unwrap();
    }
    fn line(&mut self, a: Point, b: Point) {
        write!(self.0, "<path d=\"M{} {}L{} {}\"/>", a.x, a.y, b.x, b.y).unwrap();
    }
    pub(crate) fn text(
        &mut self,
        p: Point,
        anchor: &str,
        text: &str,
        size: f64,
        style: i32,
        color: u32,
    ) {
        let color = self.1.ink(color);
        let weight = if style & 1 != 0 { "bold" } else { "normal" };
        let slant = if style & 2 != 0 { "italic" } else { "normal" };
        write!(self.0,"<text x=\"{}\" y=\"{}\" text-anchor=\"{anchor}\" font-size=\"{size}\" font-weight=\"{weight}\" font-style=\"{slant}\" stroke=\"none\" fill=\"#{color:06x}\">{}</text>",p.x,p.y,escape(text)).unwrap();
    }
    /// Only known embedded names can become SVG attributes. The original
    /// RSF font name stays intact even if the family isn't installed.
    fn with_font(&mut self, font: &Font, run: impl FnOnce(&mut Self)) {
        let family = font.family();
        if family == Family::Sans {
            run(self);
            return;
        }
        write!(self.0, "<g font-family=\"{}\">", family.name()).unwrap();
        run(self);
        self.0.push_str("</g>");
    }
    fn field(&mut self, x: f64, y: f64, w: f64, anchor: &str, text: &str) {
        let size = 9.35;
        let mut s = String::new();
        let mut used = 0.;
        for c in text.chars() {
            used += measure(&c.to_string(), size, 0);
            if used > w {
                while measure(&s, size, 0) + size > w && !s.is_empty() {
                    s.pop();
                }
                s.push('…');
                break;
            }
            s.push(c);
        }
        self.text(Point::new(x, y), anchor, &s, size, 0, 0);
    }
    fn paragraph(&mut self, r: Rect, text: &str, font: &Font, color: u32, center: bool) {
        if !r.valid() {
            return;
        }
        let mut size = f64::from(font.size.clamp(4, 240));
        let width = (r.w - 3.).max(1.);
        let mut lines = font.family().wrap(text, width, size, font.style);
        if center {
            while lines.len() as f64 * size * (if lines.len() == 1 { 1.08 } else { 1.22 })
                > r.h + 0.001
                && size > 6.
            {
                size = (size * 0.9).max(6.);
                lines = font.family().wrap(text, width, size, font.style);
            }
        }
        let line_h = (size * 1.45)
            .min(r.h / lines.len().max(1) as f64)
            .max(size * 1.02);
        let y = if center {
            r.center().y - (lines.len() as f64 - 1.) * line_h / 2. + size * 0.34
        } else {
            r.y + size
        };
        for (i, s) in lines.iter().enumerate() {
            let pos = Point::new(
                if center { r.center().x } else { r.x + 1. },
                y + i as f64 * line_h,
            );
            if pos.y > r.max().y + size * 0.4 {
                break;
            }
            self.text(
                pos,
                if center { "middle" } else { "start" },
                s,
                size,
                font.style,
                color,
            );
        }
    }

    /// Keep long titles in the central footer cell and away from the label.
    fn frame_title(&mut self, sx: f64, y: f64, title: &str) {
        let label = "Название:";
        let left = 163. * sx;
        self.field(left, y + 18., 72. * sx, "start", label);
        let start = left + measure(label, 9.35, 0) + 6.;
        let width = 636. * sx - start;
        let mut size = 10.;
        let mut lines = wrap(title, width, size, 0);
        if lines.len() > 3 {
            size = 8.;
            lines = wrap(title, width, size, 0);
        }
        if lines.len() > 4 {
            lines.truncate(4);
            let last = &mut lines[3];
            let ellipsis = measure("…", size, 0);
            let mut used = measure(last, size, 0);
            while used + ellipsis > width {
                let Some(c) = last.pop() else { break };
                used -= measure(&c.to_string(), size, 0);
            }
            last.push('…');
        }
        let step = size * 1.25;
        let top = y + BOTTOM / 2. + size * 0.34 - step * (lines.len() as f64 - 1.) / 2.;
        for (i, line) in lines.iter().enumerate() {
            let at = Point::new(start + width / 2., top + i as f64 * step);
            self.text(at, "middle", line, size, 0, 0);
        }
    }

    fn frame(
        &mut self,
        m: &Model,
        p: &Page,
        node: &TreeNode,
        number: usize,
        defaults: crate::dates::Inherited<'_>,
    ) {
        let w = p.area().w;
        let y = TOP + p.area().h;
        let sx = w / 800.;
        self.rect(
            Rect::new(0., 0., w, y + BOTTOM),
            &self.1.sheet(),
            "none",
            0.,
        );
        self.rect(
            Rect::new(0.35, 0.35, w - 0.7, y + BOTTOM - 0.7),
            "none",
            self.1.line(),
            0.,
        );
        for top in [TOP, y] {
            self.line(Point::new(0., top), Point::new(w, top));
        }
        for x in [133.33, 400., 416.65, 551., 686.] {
            self.line(Point::new(x * sx, 0.), Point::new(x * sx, TOP));
        }
        // Ramus draws the four equal rows continuously through the
        // status and reader/date columns, including unfilled reader rows.
        for i in 1..=3 {
            let z = TOP / 4. * f64::from(i);
            self.line(Point::new(400. * sx, z), Point::new(686. * sx, z));
        }
        for x in [160. * sx, 640. * sx] {
            self.line(Point::new(x, y), Point::new(x, y + BOTTOM));
        }
        let show_other = p.status == 4;
        let mark = p.status.clamp(0, 3) as f64;
        self.rect(
            Rect::new(400. * sx, mark * TOP / 4., 16.65 * sx, TOP / 4.),
            self.1.line(),
            "none",
            0.,
        );
        let author = if p.author.is_empty() {
            defaults.author.unwrap_or(&m.author)
        } else {
            &p.author
        };
        let stamp = |page: &str, project: &str| {
            let date = if page.is_empty() { project } else { page };
            crate::dates::display(date)
        };
        self.field(3., 14., 127. * sx, "start", "ИСПОЛЬЗУЕТСЯ В:");
        self.field(66. * sx, 43., 128. * sx, "middle", &m.used_at);
        self.field(
            135. * sx,
            14.,
            162. * sx,
            "start",
            &format!("АВТОР: {author}"),
        );
        self.field(
            135. * sx,
            31.,
            162. * sx,
            "start",
            &format!("ПРОЕКТ: {}", m.project),
        );
        self.field(
            135. * sx,
            64.,
            263. * sx,
            "start",
            "ЗАМЕЧАНИЯ:  1  2  3  4  5  6  7  8  9  10",
        );
        self.field(299. * sx, 14., 45. * sx, "start", "ДАТА:");
        self.field(299. * sx, 31., 46. * sx, "start", "РЕВ.:");
        self.field(
            398. * sx,
            14.,
            54. * sx,
            "end",
            &stamp(&p.created, defaults.created.unwrap_or(&m.created)),
        );
        self.field(
            398. * sx,
            31.,
            54. * sx,
            "end",
            &stamp(&p.revised, defaults.revised.unwrap_or(&m.updated)),
        );
        for (i, s) in STATUSES[..4].iter().enumerate() {
            let label = if i == 3 && show_other {
                p.other_status.to_uppercase()
            } else {
                s.to_uppercase()
            };
            self.field(
                418. * sx,
                13.7 + 16.65 * i as f64,
                131. * sx,
                "start",
                &label,
            );
        }
        self.field(553. * sx, 14., 83. * sx, "start", "ЧИТАТЕЛЬ");
        self.field(684. * sx, 14., 49. * sx, "end", "ДАТА");
        let readers = &m.reader_source(p).readers;
        for (i, index) in frame_readers(readers).into_iter().enumerate() {
            let r = &readers[index];
            let yy = 30. + i as f64 * 16.65;
            self.field(553. * sx, yy, 79. * sx, "start", &r.name);
            self.field(684. * sx, yy, 51. * sx, "end", &stamp(&r.date, ""));
        }
        self.field(689. * sx, 14., 108. * sx, "start", "КОНТЕКСТ:");
        if let Some(parent) = m.pages.get(&node.parent) {
            let a = parent.area();
            for b in &parent.blocks {
                let r = b.rect;
                self.rect(
                    Rect::new(
                        (691. + r.x * 103. / a.w) * sx,
                        17. + r.y * 46. / a.h,
                        r.w * 103. * sx / a.w,
                        r.h * 46. / a.h,
                    ),
                    if b.id == node.id {
                        self.1.line()
                    } else {
                        "none"
                    },
                    self.1.line(),
                    0.,
                );
            }
        } else {
            self.field(743. * sx, 40., 105. * sx, "middle", "ВЕРХ");
        }
        self.field(
            3.,
            y + 18.,
            153. * sx,
            "start",
            &format!("Ветка: {}", node.code),
        );
        // Ramus ArrowPainter uses the first child of the context sheet.
        // On DFD this can also be an external entity or a data store.
        let title = if p.id == m.root && p.notation != Notation::Dfds {
            p.blocks.first().map_or(&node.name, |b| &b.name)
        } else {
            &node.name
        };
        self.frame_title(sx, y, title);
        self.field(
            644. * sx,
            y + 18.,
            149. * sx,
            "start",
            &format!("Номер: {number}"),
        );
    }

    fn block(&mut self, m: &Model, b: &Block, notation: Notation, leaf: bool, code: &str) {
        let r = b.rect;
        let fill = format!("#{:06x}", self.1.block(b.fill));
        let ink = format!("#{:06x}", self.1.ink(b.ink));
        let mut name_rect = r.expand(-3.);
        let dfd = notation == Notation::Dfd;
        write!(self.0, "<g stroke=\"{ink}\" stroke-width=\"0.7\">").unwrap();
        match b.kind {
            1001 => {
                self.rect(r, &fill, &ink, 0.);
                self.line(r.min() + Point::new(2., 2.), r.min() + Point::new(2., r.h));
                self.line(r.min() + Point::new(2., 2.), r.min() + Point::new(r.w, 2.));
            }
            1002 => {
                self.rect(r, &fill, "none", 0.);
                for y in [r.y, r.y + r.h] {
                    self.line(Point::new(r.x, y), Point::new(r.x + r.w, y));
                }
                for x in [r.x, r.x + 20.] {
                    self.line(Point::new(x, r.y), Point::new(x, r.y + r.h));
                }
                name_rect.x += 20.;
                name_rect.w -= 20.;
                self.text(
                    Point::new(r.x + 10., r.center().y + 4.),
                    "middle",
                    code,
                    10.,
                    0,
                    b.ink,
                );
            }
            1003 => {
                self.rect(r, &fill, &ink, 2.);
                if b.owner >= 0 && r.w > 8. && r.h > 8. {
                    self.rect(r.expand(-3.), "none", &ink, 0.);
                    name_rect = r.expand(-4.);
                }
                self.paragraph(name_rect, m.role_title(b), &b.font, b.ink, true);
                self.0.push_str("</g>");
                return;
            }
            _ if notation == Notation::Dfds => {
                self.rect(r, &fill, &ink, 0.);
                if leaf {
                    let top = Point::new(r.max().x, r.y);
                    let k = 4_f64.min(r.w).min(r.h);
                    self.line(top - Point::new(k, 0.), top + Point::new(0., k));
                }
                self.dfds_contents(m, b);
                self.0.push_str("</g>");
                return;
            }
            _ => {
                self.rect(r, &fill, &ink, if dfd { 10. } else { 0. });
                if leaf {
                    let k = if dfd { 15. } else { 5. };
                    self.line(Point::new(r.x + k, r.y), Point::new(r.x, r.y + k));
                }
                self.text(
                    r.max() - Point::new(if dfd { 3. } else { 2. }, 2.),
                    "end",
                    code,
                    if dfd {
                        f64::from(b.font.size.clamp(4, 240)).min((r.h * 0.3).max(5.))
                    } else {
                        11.
                    },
                    if dfd { b.font.style } else { 0 },
                    b.ink,
                );
                name_rect.h -= 8.;
                name_rect.y += 4.;
            }
        }
        self.paragraph(name_rect, &b.name, &b.font, b.ink, true);
        self.0.push_str("</g>");
    }

    fn arrow(
        &mut self,
        page: Id,
        e: &Arrow,
        pts: &[Point],
        interfaces: &Interfaces<'_>,
        nodes: &[TreeNode],
    ) {
        let ink = self.1.ink(e.color);
        let Some(first) = pts.first() else { return };
        let last = *pts.last().unwrap();
        let mut line = pts.to_vec();
        let mut head = None;
        // Ramus draws an 8 × 6 point head independently of line weight.
        // Leave the head clear of the repeating pattern and of wide strokes.
        if !matches!(e.b, End::Joint(..))
            && let Some(i) = pts.iter().rposition(|p| p.distance(last) > 0.01)
        {
            let v = pts[i];
            let length = last.distance(v);
            let dir = (last - v) * (1. / length);
            let normal = Point::new(dir.y, -dir.x) * 3.;
            // A saved elbow can be only one unit from the port. Ramus
            // still uses the full triangle; shortening it hides the tip
            // against the outline of the receiving block.
            let base = last - dir * 8.;
            head = Some((base + normal, base - normal));
            line.truncate(i + 1);
            if length > 8. + 1e-6 {
                line.push(base);
            }
        }
        let mut path = format!("M{} {}", first.x, first.y);
        let mut flat = vec![*first];
        let repeated = e.stroke.kind.repeated();
        for points in line.windows(3) {
            let (before, p, after) = (points[0], points[1], points[2]);
            let len = p.distance(before).min(p.distance(after));
            let r = 5_f64.min(len / 2.);
            let near = |q: Point| p + (q - p) * (r / p.distance(q).max(1e-8));
            let (a, b) = (near(before), near(after));
            if repeated {
                // Flatten the same short bend for a polygon stroke.
                flat.extend([a, (a + p * 2. + b) * 0.25, b]);
            } else {
                write!(path, " L{} {} Q{} {} {} {}", a.x, a.y, p.x, p.y, b.x, b.y).unwrap();
            }
        }
        let finish = *line.last().unwrap();
        write!(self.0, "<g stroke=\"#{:06x}\">", ink).unwrap();
        if repeated {
            flat.push(finish);
            e.stroke.pattern(&mut self.0, &flat, ink);
        } else if line.len() > 1 {
            write!(path, " L{} {}", finish.x, finish.y).unwrap();
            let dash = e
                .dash
                .split([',', ' '])
                .filter_map(|s| s.parse::<f64>().ok())
                .filter(|v| *v >= 0. && *v < 1e5)
                .collect::<Vec<_>>();
            let dash = if dash.iter().any(|d| *d > 0.) {
                format!(
                    " stroke-dasharray=\"{}\"",
                    dash.iter()
                        .map(|d| d.to_string())
                        .collect::<Vec<_>>()
                        .join(" ")
                )
            } else {
                String::new()
            };
            write!(
                self.0,
                "<path d=\"{path}\" stroke-width=\"{}\"{dash}{}/>",
                e.width,
                e.stroke.attributes()
            )
            .unwrap();
        }
        if let Some((a, b)) = head {
            write!(
                self.0,
                "<path d=\"M{} {}L{} {}L{} {}Z\" fill=\"#{:06x}\" stroke=\"none\"/>",
                last.x, last.y, a.x, a.y, b.x, b.y, ink
            )
            .unwrap();
        }
        for (i, end) in e.ends().into_iter().enumerate() {
            let p = if i == 0 { *first } else { last };
            let status = interfaces.state(Port::new(page, e.id, i));
            if matches!(
                status,
                Interface::Missing | Interface::Inherited | Interface::Hidden
            ) {
                let v = end.normal();
                let n = Point::new(-v.y, v.x);
                let rounded = status != Interface::Missing;
                let marker = if rounded { "tunnel" } else { "missing" };
                write!(
                    self.0,
                    "<g data-interface=\"{marker}\" stroke-width=\"0.6\">"
                )
                .unwrap();
                for k in [-1., 1.] {
                    let p1 = p + n * (5.5 * k);
                    let p2 = p1 + v * 11.;
                    let x1 = p1 - n * (2. * k);
                    let x2 = p2 - n * (2. * k);
                    if rounded {
                        let ctrl = (p1 + p2) * 0.5 + n * (3. * k);
                        write!(
                            self.0,
                            "<path d=\"M{} {}Q{} {} {} {}\"/>",
                            x1.x, x1.y, ctrl.x, ctrl.y, x2.x, x2.y
                        )
                        .unwrap();
                    } else {
                        write!(
                            self.0,
                            "<path d=\"M{} {}L{} {}L{} {}L{} {}\"/>",
                            x1.x, x1.y, p1.x, p1.y, p2.x, p2.y, x2.x, x2.y
                        )
                        .unwrap();
                    }
                }
                self.0.push_str("</g>");
            } else if let Interface::Through(dest) = status {
                let v = end.normal();
                let center = p + v * 5.;
                write!(
                    self.0,
                    "<circle data-interface=\"through\" cx=\"{}\" cy=\"{}\" r=\"5\" fill=\"{}\"/>",
                    center.x,
                    center.y,
                    self.1.cutout()
                )
                .unwrap();
                if let Some(target) = nodes.iter().find(|n| n.id == dest.page) {
                    let offset = if v.x == 0. {
                        Point::new(8., 3.)
                    } else {
                        Point::new(0., -7.)
                    };
                    self.text(
                        center + offset,
                        if v.x < 0. { "end" } else { "start" },
                        &target.code,
                        10.,
                        0,
                        ink,
                    );
                }
            } else if matches!(end, End::Joint(..)) {
                write!(
                    self.0,
                    "<circle cx=\"{}\" cy=\"{}\" r=\"1.3\" fill=\"#{:06x}\"/>",
                    p.x, p.y, ink
                )
                .unwrap();
            }
        }
        self.0.push_str("</g>");
    }

    fn label(&mut self, e: &Arrow, path: &crate::layout::ArrowGeometry) {
        let r = path.label;
        if e.hidden || e.name.is_empty() {
            return;
        }
        if !e.transparent {
            self.rect(r, &self.1.sheet(), "none", 0.);
        }
        if let Some((anchor, edge)) = path.callout() {
            let [_, a, b, _] = crate::layout::squiggle(anchor, edge);
            write!(
                self.0,
                "<path stroke=\"#{:06x}\" stroke-width=\"0.45\" d=\"M{} {}L{} {}L{} {}L{} {}\"/>",
                self.1.ink(e.color),
                anchor.x,
                anchor.y,
                a.x,
                a.y,
                b.x,
                b.y,
                edge.x,
                edge.y
            )
            .unwrap();
        }
        self.paragraph(
            r,
            &e.name,
            &e.font,
            e.color,
            e.name.lines().count() == 1
                && e.font
                    .family()
                    .measure(&e.name, e.font.size as f64, e.font.style)
                    < r.w,
        );
    }
}

pub fn svg(m: &Model, page: Id) -> Result<String> {
    Ok(svg_geometry(m, page)?.0)
}
pub fn svg_geometry(m: &Model, page: Id) -> Result<(String, Vec<crate::layout::ArrowGeometry>)> {
    let p = m.pages.get(&page).context("Нет листа для вывода")?;
    sheet_geometry(m, p)
}
/// Render transient geometry using the original tree, sheet numbers and
/// cross-sheet connections, without cloning or mutating the whole model.
pub fn sheet_geometry(m: &Model, p: &Page) -> Result<(String, Vec<crate::layout::ArrowGeometry>)> {
    display_sheet(m, p, SheetStyle::Original)
}

/// The interactive canvas can adapt its colours without modifying any stored
/// block, pen, caption or note. Printing can select a separate paper palette.
pub fn display_sheet(
    m: &Model,
    p: &Page,
    style: SheetStyle,
) -> Result<(String, Vec<crate::layout::ArrowGeometry>)> {
    compose(m, p, style, None)
}

// Capture byte ranges as we draw, so the interactive renderer can reuse the
// very same primitives, transforms, text and painter's order as the exporter.
fn compose(
    m: &Model,
    p: &Page,
    style: SheetStyle,
    mut parts: Option<&mut preview::Parts>,
) -> Result<(String, Vec<crate::layout::ArrowGeometry>)> {
    let page = p.id;
    let nodes = m.tree();
    let (node, defaults) = crate::dates::inherited(m, &nodes)
        .find(|(n, _)| n.id == page)
        .context("Диаграмма вне дерева")?;
    let number = nodes
        .iter()
        .take_while(|n| n.id != page)
        .filter(|n| m.pages.get(&n.id).is_some_and(Page::has_content))
        .count()
        + 1;
    let (w, h) = (p.area().w, p.area().h + (TOP + BOTTOM));
    let mut s = Svg(
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\" font-family=\"Liberation Sans, Arial, sans-serif\" stroke=\"{}\" stroke-width=\"0.6\" fill=\"none\"><title>{}</title>",
            style.line(),
            escape(&node.name)
        ),
        style,
    );
    if let Some(b) = &mut parts {
        b.header = s.0.len();
    }
    s.frame(m, p, node, number, defaults);
    if let Some(b) = &mut parts {
        b.frame = s.0.len();
    }
    write!(s.0, "<g transform=\"translate(0 {TOP})\">").unwrap();
    if let Some(b) = &mut parts {
        b.breaks.push(s.0.len());
    }
    let lines = p.arrow_geometry();
    let interfaces = Interfaces::new(m);
    for (a, path) in p.arrows.iter().zip(&lines) {
        s.arrow(page, a, &path.points, &interfaces, &nodes);
        if let Some(b) = &mut parts {
            b.breaks.push(s.0.len());
        }
    }
    let mut stores = 0;
    let mut processes = 0;
    for b in &p.blocks {
        let code = if b.kind == 1002 {
            stores += 1;
            format!("D{stores}")
        } else if b.process() && p.notation == Notation::Dfd {
            // The number drawn in DFD is local to this page. Stores and
            // external entities do not take part in the numbering.
            processes += 1;
            processes.to_string()
        } else if p.notation == Notation::Idef0 {
            nodes
                .iter()
                .find(|n| n.id == b.id)
                .map_or_else(String::new, |n| n.code.clone())
        } else {
            String::new()
        };
        let leaf = m
            .pages
            .get(&b.id)
            .is_none_or(|d| !d.blocks.iter().any(Block::process));
        s.with_font(&b.font, |s| s.block(m, b, p.notation, leaf, &code));
        if let Some(t) = &mut parts {
            t.breaks.push(s.0.len());
        }
    }
    for (a, path) in p.arrows.iter().zip(&lines) {
        s.with_font(&a.font, |s| s.label(a, path));
        if let Some(t) = &mut parts {
            t.breaks.push(s.0.len());
        }
    }
    for note in &p.notes {
        s.with_font(&note.font, |s| {
            s.paragraph(note.rect, &note.text, &note.font, note.color, false)
        });
        if let Some(t) = &mut parts {
            t.breaks.push(s.0.len());
        }
    }
    s.0.push_str("</g></svg>");
    Ok((s.0, lines))
}

fn tree(svg: &str) -> Result<usvg::Tree> {
    let options = usvg::Options {
        font_family: "Liberation Sans".to_string(),
        fontdb: FONT_DB.clone(),
        ..Default::default()
    };
    usvg::Tree::from_str(svg, &options).context("Ошибка построения SVG")
}

pub fn pixmap(svg: &str, scale: f32) -> Result<resvg::tiny_skia::Pixmap> {
    pixmap_bounded(svg, scale, u32::MAX)
}

/// Bound previews to the actual adapter texture limit, including wide charts.
pub fn pixmap_bounded(svg: &str, scale: f32, limit: u32) -> Result<resvg::tiny_skia::Pixmap> {
    let t = tree(svg)?;
    let scale = scale.min(limit as f32 / t.size().width().max(t.size().height()));
    rasterize(&t, scale, None)
}

/// Region in pixels of the scaled SVG, measured from its top left corner.
/// The region is rasterized directly, even for an enormous virtual canvas.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PixelWindow {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}
impl PixelWindow {
    fn transform(self, scale: f32) -> resvg::tiny_skia::Transform {
        resvg::tiny_skia::Transform::from_row(
            scale,
            0.,
            0.,
            scale,
            -(self.left as f32),
            -(self.top as f32),
        )
    }
}
pub fn pixmap_window(
    svg: &str,
    scale: f32,
    window: PixelWindow,
) -> Result<resvg::tiny_skia::Pixmap> {
    rasterize(&tree(svg)?, scale, Some(window))
}
fn rasterize(
    t: &usvg::Tree,
    scale: f32,
    region: Option<PixelWindow>,
) -> Result<resvg::tiny_skia::Pixmap> {
    ensure!(scale.is_finite() && scale > 0., "Некорректный масштаб");
    let width = (t.size().width() * scale).round() as u32;
    let height = (t.size().height() * scale).round() as u32;
    let window = region.unwrap_or(PixelWindow {
        left: 0,
        top: 0,
        width,
        height,
    });
    let (w, h) = (window.width, window.height);
    ensure!(
        window.left.checked_add(w).is_some_and(|x| x <= width)
            && window.top.checked_add(h).is_some_and(|y| y <= height),
        "Область отрисовки выходит за границы листа"
    );
    ensure!(
        w > 0 && h > 0 && u64::from(w) * u64::from(h) <= 50_000_000,
        "Недопустимый размер изображения {w}×{h}"
    );
    let mut map = resvg::tiny_skia::Pixmap::new(w, h).context("Не удалось создать изображение")?;
    resvg::render(t, window.transform(scale), &mut map.as_mut());
    Ok(map)
}

pub fn export(m: &Model, id: Id, ext: &str, scale: f32) -> Result<Vec<u8>> {
    if ext == "pdf" {
        pdf(m, &[id])
    } else {
        export_svg(svg(m, id)?, ext, scale)
    }
}
pub(crate) fn export_svg(s: String, ext: &str, scale: f32) -> Result<Vec<u8>> {
    match ext {
        "svg" => Ok(s.into_bytes()),
        "png" => Ok(pixmap(&s, scale)?.encode_png()?),
        "emf" => {
            ensure!(scale.is_finite() && scale > 0., "Некорректный масштаб");
            let scene = tree(&s)?;
            let w = (scene.size().width() * scale).round() as u32;
            let h = (scene.size().height() * scale).round() as u32;
            ensure!(
                w > 0 && h > 0 && w <= 100_000 && h <= 100_000,
                "Недопустимый размер EMF"
            );
            emf::write(&scene, w, h, scale)
        }
        "jpg" | "jpeg" | "bmp" => {
            let img = pixmap(&s, scale)?;
            let rgb = img
                .data()
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2]])
                .collect::<Vec<_>>();
            let mut data = vec![];
            if ext == "bmp" {
                image::codecs::bmp::BmpEncoder::new(&mut data).encode(
                    &rgb,
                    img.width(),
                    img.height(),
                    image::ExtendedColorType::Rgb8,
                )?;
                return Ok(data);
            }
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, 96).encode(
                &rgb,
                img.width(),
                img.height(),
                image::ExtendedColorType::Rgb8,
            )?;
            Ok(data)
        }
        _ => bail!("Выберите .svg, .png, .jpg, .bmp, .emf или .pdf"),
    }
}

pub fn pdf(model: &Model, ids: &[Id]) -> Result<Vec<u8>> {
    crate::printing::Options::default().pdf(model, ids)
}
