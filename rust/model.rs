//! Model coordinates are in Ramus sheet units. The drawing area starts
//! below the title block. IDs survive renames, reordering and decomposition.
use crate::Id;
use anyhow::{Context, Result, ensure};
use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::{Add, Mul, Sub};

pub fn timestamp() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub const TOP: f64 = 66.6;
/// Border endpoints are inset to leave room for Ramus interface marks.
pub const PORT_INSET: f64 = 7.;
pub const BOTTOM: f64 = 44.4;
pub const WHITE: u32 = 0xffffff;
pub const STATUSES: [&str; 5] = [
    "Разрабатывается",
    "Черновик",
    "Рекомендовано",
    "Публикация",
    "Другое",
];
pub const TYPES: [(Id, &str); 8] = [
    (0, "Комплекс процессов"),
    (1, "Процесс"),
    (2, "Часть процесса"),
    (3, "Операция"),
    (4, "Действие"),
    (1001, "Внешняя сущность"),
    (1002, "Хранилище"),
    (1003, "Роль"),
];

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(i32)]
pub enum Notation {
    #[default]
    Idef0 = 0,
    Dfd = 1,
    Dfds = 2,
}
impl Notation {
    /// Auxiliary tools of the current notation. Existing mixed sheets
    /// retain all of their original objects when changing notation.
    pub fn objects(self) -> &'static [(Id, &'static str)] {
        match self {
            Self::Idef0 => &[],
            Self::Dfd => &TYPES[5..7],
            Self::Dfds => &TYPES[7..],
        }
    }
    pub fn from_code(n: Id) -> Self {
        match n {
            1 => Self::Dfd,
            2 => Self::Dfds,
            _ => Self::Idef0,
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Idef0 => "IDEF0",
            Self::Dfd => "DFD",
            Self::Dfds => "DFDS",
        }
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}
impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
    pub fn distance(self, other: Self) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }
    pub fn grid(self, step: f64) -> Self {
        if step <= 0. {
            return self;
        }
        Self::new(
            (self.x / step).round() * step,
            (self.y / step).round() * step,
        )
    }
    pub fn project(self, a: Point, b: Point) -> Point {
        let v = b - a;
        let len = v.x * v.x + v.y * v.y;
        if len == 0. {
            return a;
        }
        a + v * (((self.x - a.x) * v.x + (self.y - a.y) * v.y) / len).clamp(0., 1.)
    }
    pub fn valid(self) -> bool {
        self.x.abs() <= 1e7 && self.y.abs() <= 1e7
    }
}
impl Add for Point {
    type Output = Point;
    fn add(self, p: Self) -> Self {
        Self::new(self.x + p.x, self.y + p.y)
    }
}
impl Sub for Point {
    type Output = Point;
    fn sub(self, p: Self) -> Self {
        Self::new(self.x - p.x, self.y - p.y)
    }
}
impl Mul<f64> for Point {
    type Output = Point;
    fn mul(self, v: f64) -> Self {
        Self::new(self.x * v, self.y * v)
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }
    pub fn at(p: Point, w: f64, h: f64) -> Self {
        Self::new(p.x - w / 2., p.y - h / 2., w, h)
    }
    pub fn min(self) -> Point {
        Point::new(self.x, self.y)
    }
    pub fn max(self) -> Point {
        Point::new(self.x + self.w, self.y + self.h)
    }
    pub fn center(self) -> Point {
        (self.min() + self.max()) * 0.5
    }
    pub fn contains(self, p: Point) -> bool {
        p.x >= self.x && p.x <= self.x + self.w && p.y >= self.y && p.y <= self.y + self.h
    }
    pub fn overlaps(self, r: Self) -> bool {
        self.x < r.x + r.w && r.x < self.x + self.w && self.y < r.y + r.h && r.y < self.y + self.h
    }
    pub fn expand(self, n: f64) -> Self {
        Self::new(self.x - n, self.y - n, self.w + 2. * n, self.h + 2. * n)
    }
    pub fn moved(self, p: Point) -> Self {
        Self::new(self.x + p.x, self.y + p.y, self.w, self.h)
    }
    pub fn inside(self, r: Self) -> Self {
        let w = self.w.min(r.w);
        let h = self.h.min(r.h);
        Self::new(
            self.x.clamp(r.x, (r.x + r.w - w).max(r.x)),
            self.y.clamp(r.y, (r.y + r.h - h).max(r.y)),
            w,
            h,
        )
    }
    pub fn at_side(self, s: Side, t: f64) -> Point {
        let t = t.clamp(0., 1.);
        match s {
            Side::Right => Point::new(self.x + self.w, self.y + self.h * t),
            Side::Left => Point::new(self.x, self.y + self.h * t),
            Side::Top => Point::new(self.x + self.w * t, self.y),
            Side::Bottom => Point::new(self.x + self.w * t, self.y + self.h),
        }
    }
    pub fn nearest(self, p: Point) -> (Side, f64, f64) {
        // Project onto the finite sides. The nearest infinite line can
        // point a distant callout to the opposite corner of its caption.
        Side::ALL
            .into_iter()
            .map(|side| {
                let t = side.fraction(self, p);
                (side, t, self.at_side(side, t).distance(p))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .unwrap()
    }
    pub fn valid(self) -> bool {
        self.min().valid() && self.max().valid() && self.w > 0. && self.h > 0.
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[repr(u8)]
pub enum Side {
    Right,
    Bottom,
    Left,
    Top,
}
impl Side {
    pub const ALL: [Self; 4] = [Self::Right, Self::Bottom, Self::Left, Self::Top];
    pub fn from_code(v: Id) -> Option<Self> {
        Self::ALL.get(v as usize).copied()
    }
    pub fn vertical(self) -> bool {
        matches!(self, Self::Bottom | Self::Top)
    }
    pub fn normal(self) -> Point {
        match self {
            Self::Left => Point::new(-1., 0.),
            Self::Right => Point::new(1., 0.),
            Self::Top => Point::new(0., -1.),
            Self::Bottom => Point::new(0., 1.),
        }
    }
    pub fn fraction(self, r: Rect, p: Point) -> f64 {
        if self.vertical() {
            (p.x - r.x) / r.w.max(0.01)
        } else {
            (p.y - r.y) / r.h.max(0.01)
        }
        .clamp(0., 1.)
    }
    pub fn role(self) -> &'static str {
        ["выход", "механизм", "вход", "управление"][self as usize]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum End {
    Block(Id, Side, f64),
    Border(Side, f64),
    Free(Point),
    Joint(Id, Point),
}
impl End {
    pub fn block(self) -> Option<Id> {
        if let Self::Block(id, ..) = self {
            Some(id)
        } else {
            None
        }
    }
    pub fn side(self) -> Option<Side> {
        match self {
            Self::Block(_, s, _) | Self::Border(s, _) => Some(s),
            _ => None,
        }
    }
    pub fn source(self) -> Option<bool> {
        match self {
            Self::Block(_, s, _) => Some(s == Side::Right),
            Self::Border(s, _) => Some(s != Side::Right),
            _ => None,
        }
    }
    pub fn normal(self) -> Point {
        match self {
            Self::Block(_, s, _) => s.normal(),
            Self::Border(s, _) => s.normal() * -1.,
            _ => Point::default(),
        }
    }
    pub fn directed(a: Self, b: Self, n: Notation) -> (Self, Self) {
        if n == Notation::Idef0
            && matches!(
                (a.source(), b.source()),
                (Some(false), None | Some(true)) | (None, Some(true))
            )
        {
            (b, a)
        } else {
            (a, b)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Font {
    pub name: String,
    pub size: i32,
    pub style: i32,
}
impl Default for Font {
    fn default() -> Self {
        Self {
            name: "Tahoma".into(),
            size: 11,
            style: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub id: Id,
    pub name: String,
    /// Optional second part of Ramus IDEF0.DFDSName. Never flatten
    /// into the title, even when viewing the page in another notation.
    pub long_name: String,
    pub rect: Rect,
    pub kind: Id,
    pub fill: u32,
    pub ink: u32,
    pub font: Font,
    pub owner: Id,
    pub link: Id,
}
impl Block {
    pub fn new(id: Id, name: impl Into<String>, center: Point) -> Self {
        Self {
            id,
            name: name.into(),
            long_name: String::new(),
            rect: Rect::at(center, 144., 80.),
            kind: 3,
            fill: WHITE,
            ink: 0,
            font: Font::default(),
            owner: -1,
            link: -1,
        }
    }
    pub fn process(&self) -> bool {
        self.kind < 1001
    }
    /// Unlike a normal process, a DFDS role points to a process in OWNER
    /// and to a stream of responsible classifier records in F_LINK.
    pub fn dfds_role(&self) -> bool {
        self.kind == 1003
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Arrow {
    pub id: Id,
    pub stream: Id,
    pub name: String,
    pub alternative: bool,
    pub derived: bool,
    pub a: End,
    pub b: End,
    pub cross: [Id; 2],
    pub tunnel: [Id; 2],
    pub points: Vec<Point>,
    pub label: Option<Rect>,
    /// Coordinates materialized for Ramus, still eligible for relayout.
    /// A caller assigning a different rectangle always takes precedence.
    pub(crate) cached_label: Option<Rect>,
    pub hidden: bool,
    pub leader: bool,
    pub leader_at: f64,
    pub transparent: bool,
    pub color: u32,
    pub width: f64,
    pub dash: String,
    pub stroke: crate::line::Stroke,
    pub font: Font,
}

impl Arrow {
    pub fn new(id: Id, stream: Id, a: End, b: End, name: impl Into<String>) -> Self {
        Self {
            id,
            stream,
            name: name.into(),
            alternative: false,
            derived: false,
            a,
            b,
            cross: [-1, -1],
            tunnel: [0, 0],
            points: vec![],
            label: None,
            cached_label: None,
            hidden: false,
            leader: false,
            leader_at: 0.,
            transparent: true,
            color: 0,
            width: 1.,
            dash: String::new(),
            stroke: Default::default(),
            font: Font::default(),
        }
    }
    pub fn ends(&self) -> [End; 2] {
        [self.a, self.b]
    }
    pub fn reversed(&mut self) {
        std::mem::swap(&mut self.a, &mut self.b);
        self.tunnel.reverse();
        self.cross.reverse();
        self.points.reverse();
        if self.leader {
            self.leader_at = 1. - self.leader_at.clamp(0., 1.);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub text: String,
    pub rect: Rect,
    pub color: u32,
    pub font: Font,
}
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Reader {
    pub name: String,
    pub date: String,
}

/// Indices of the last three dated reviews in display order. Later entries
/// win ties, so a click on the frame edits the same row as the renderer.
pub fn frame_readers(readers: &[Reader]) -> Vec<usize> {
    let mut result: Vec<usize> = Vec::with_capacity(4);
    for (i, person) in readers.iter().enumerate() {
        let pos = result.partition_point(|&j| readers[j].date <= person.date);
        result.insert(pos, i);
        if result.len() > 3 {
            result.remove(0);
        }
    }
    result
}

#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub id: Id,
    pub notation: Notation,
    pub size: String,
    pub blocks: Vec<Block>,
    pub arrows: Vec<Arrow>,
    pub notes: Vec<Note>,
    pub status: i32,
    pub other_status: String,
    pub readers: Vec<Reader>,
    pub author: String,
    pub created: String,
    pub revised: String,
    /// Original F_SYSTEM_REV_DATE used by Ramus when a revision is inherited.
    pub system_revised: String,
}
impl Page {
    pub fn new(id: Id, notation: Notation) -> Self {
        Self {
            id,
            notation,
            size: "A4".into(),
            blocks: vec![],
            arrows: vec![],
            notes: vec![],
            status: 0,
            other_status: String::new(),
            readers: vec![],
            author: String::new(),
            created: String::new(),
            revised: String::new(),
            system_revised: String::new(),
        }
    }
    /// Number of horizontal paper panels in Ramus (A4 .. A3x10).
    pub fn panels(&self) -> u32 {
        self.size
            .split_once('x')
            .and_then(|(_, n)| n.parse::<u32>().ok())
            .unwrap_or(1)
            .clamp(1, 10)
    }
    pub fn area(&self) -> Rect {
        let count = self.panels();
        let scale = if self.size.starts_with("A3") { 2. } else { 1. };
        Rect::new(
            0.,
            0.,
            800. * scale * f64::from(count),
            555. * scale - (TOP + BOTTOM),
        )
    }
    pub fn block(&self, id: Id) -> Option<&Block> {
        self.blocks.iter().find(|b| b.id == id)
    }
    pub fn arrow(&self, id: Id) -> Option<&Arrow> {
        self.arrows.iter().find(|a| a.id == id)
    }
    pub fn pos(&self, anchor: End) -> Point {
        match anchor {
            End::Block(id, s, t) => self
                .block(id)
                .map(|b| b.rect.at_side(s, t))
                .unwrap_or_default(),
            End::Border(s, t) => self.area().at_side(s, t) - s.normal() * PORT_INSET,
            End::Free(p) | End::Joint(_, p) => p,
        }
    }
    pub fn snap(&self, p: Point) -> End {
        let block = self
            .blocks
            .iter()
            .rev()
            .find(|b| b.rect.expand(8.).contains(p));
        let area = self.area();
        let (s, t, d) = block.map_or(area, |b| b.rect).nearest(p);
        let t = if (t - 0.5).abs() < 0.05 {
            0.5
        } else {
            t.clamp(0.04, 0.96)
        };
        if let Some(b) = block {
            End::Block(b.id, s, t)
        } else if d < 18. {
            End::Border(s, t)
        } else {
            End::Free(Point::new(p.x.clamp(0., area.w), p.y.clamp(0., area.h)))
        }
    }
    pub fn route(&self, a: &Arrow) -> Vec<Point> {
        if a.points.len() >= 2 {
            return a.points.clone();
        }
        crate::routing::route(self, a.a, a.b)
    }
    pub fn has_content(&self) -> bool {
        !(self.blocks.is_empty() && self.arrows.is_empty() && self.notes.is_empty())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub root: Id,
    pub qualifier: Id,
    pub name: String,
    pub project: String,
    pub author: String,
    pub description: String,
    pub used_at: String,
    pub created: String,
    pub updated: String,
    pub letter: String,
    /// DIAGRAM_SIZE belongs to the model. The context page can have
    /// its own F_PAGE_SIZE just like every other sheet.
    pub default_size: String,
    pub term_attribute: Id,
    pub(crate) display: std::sync::Arc<crate::dfds::Labels>,
    pub pages: BTreeMap<Id, Page>,
}
#[derive(Clone, Debug)]
pub struct TreeNode {
    pub id: Id,
    pub parent: Id,
    pub depth: usize,
    pub code: String,
    pub name: String,
}
/// Ramus encloses multi-digit IDEF0 ordinal numbers in dots so that
/// A.11. (the eleventh child) cannot collide with A11 (one then one).
pub(crate) fn ordinal(n: usize) -> String {
    if n >= 10 {
        format!(".{n}.")
    } else {
        n.to_string()
    }
}

impl TreeNode {
    /// Prefer the full code. A legacy compact spelling is accepted only
    /// when it identifies a single entry in the complete tree.
    pub fn by_code<'a>(nodes: &'a [Self], input: &str) -> Result<Option<&'a Self>> {
        let code = input.trim();
        let other = if let Some(rest) = code.strip_prefix(['А', 'а']) {
            format!("A{rest}")
        } else {
            code.to_owned()
        };
        let mut exact = None;
        let mut compact = None;
        let mut conflict = false;
        for node in nodes {
            if node.code.eq_ignore_ascii_case(code) || node.code.eq_ignore_ascii_case(&other) {
                ensure!(exact.is_none(), "Код «{code}» неоднозначен");
                exact = Some(node);
            } else if node.code.contains('.')
                && !code.contains('.')
                && node.code.replace('.', "").eq_ignore_ascii_case(&other)
            {
                conflict |= compact.replace(node).is_some();
            }
        }
        ensure!(
            exact.is_some() || !conflict,
            "Уточните код «{code}» с точками, как в дереве модели"
        );
        Ok(exact.or(compact))
    }
}

impl Model {
    /// Ramus looks up readers on the root function. A sheet-specific list
    /// already stored by Tamus takes precedence on that sheet only.
    pub fn reader_source<'a>(&'a self, page: &'a Page) -> &'a Page {
        if page.id != self.root && page.readers.is_empty() {
            self.pages.get(&self.root).unwrap_or(page)
        } else {
            page
        }
    }

    pub fn new(root: Id, qualifier: Id, name: impl Into<String>, notation: Notation) -> Self {
        let name = name.into();
        let now = timestamp();
        Self {
            root,
            qualifier,
            project: name.clone(),
            name,
            author: String::new(),
            description: String::new(),
            used_at: String::new(),
            created: now.clone(),
            updated: now,
            letter: "A".into(),
            default_size: "A4".into(),
            term_attribute: -1,
            display: Default::default(),
            pages: BTreeMap::from([(root, Page::new(root, notation))]),
        }
    }
    pub fn new_sheet(&self, id: Id, notation: Notation) -> Page {
        let mut sheet = Page::new(id, notation);
        sheet.size.clone_from(&self.default_size);
        sheet
    }
    pub fn tree(&self) -> Vec<TreeNode> {
        let mut nodes = Vec::new();
        let mut pending = vec![TreeNode {
            id: self.root,
            parent: -1,
            depth: 0,
            code: format!("{}-0", self.letter),
            name: self.name.clone(),
        }];
        let mut seen = BTreeSet::new();
        while let Some(node) = pending.pop() {
            if !seen.insert(node.id) {
                continue;
            }
            if let Some(page) = self.pages.get(&node.id) {
                let mut children = page
                    .blocks
                    .iter()
                    .filter(|b| b.process())
                    .collect::<Vec<_>>();
                let count = children.len();
                while let Some(b) = children.pop() {
                    let prefix = if node.depth == 0 || node.code == format!("{}0", self.letter) {
                        &self.letter
                    } else {
                        &node.code
                    };
                    let number =
                        if node.depth == 0 && count == 1 && page.notation == Notation::Idef0 {
                            0
                        } else {
                            children.len() + 1
                        };
                    let code = if node.depth > 256 {
                        format!("…{}", b.id)
                    } else if page.notation == Notation::Dfds {
                        if prefix == &self.letter {
                            format!("{prefix}{number}")
                        } else {
                            format!("{prefix}.{number}")
                        }
                    } else {
                        format!("{prefix}{}", ordinal(number))
                    };
                    pending.push(TreeNode {
                        id: b.id,
                        parent: node.id,
                        depth: node.depth + 1,
                        code,
                        name: b.name.clone(),
                    });
                }
            }
            nodes.push(node);
        }
        nodes
    }

    pub fn ensure_consistent(&self) -> Result<()> {
        ensure!(
            self.pages.contains_key(&self.root),
            "Отсутствует корневой лист"
        );
        let mut ids = BTreeSet::from([self.root]);
        for (&key, page) in &self.pages {
            ensure!(page.id == key, "Нарушена ссылка на лист {key}");
            for b in &page.blocks {
                ensure!(
                    ids.insert(b.id) && b.rect.valid(),
                    "Некорректный блок {}",
                    b.id
                );
            }
            for e in &page.arrows {
                ensure!(
                    ids.insert(e.id) && e.points.iter().all(|p| p.valid()),
                    "Некорректная стрелка {}",
                    e.id
                );
                for end in e.ends() {
                    if let End::Block(id, ..) = end {
                        page.block(id)
                            .context("Стрелка ссылается на отсутствующий блок")?;
                    }
                    ensure!(page.pos(end).valid(), "Ошибка координат стрелки {}", e.id);
                }
            }
        }
        let reachable: BTreeSet<_> = self.tree().into_iter().map(|n| n.id).collect();
        ensure!(
            self.pages
                .iter()
                .all(|(id, p)| reachable.contains(id) || !p.has_content()),
            "Обнаружен изолированный лист или цикл в модели"
        );
        Ok(())
    }
}

impl Page {
    /// Keep relative positions and sheet interfaces together when the user
    /// changes paper size. A manually routed line follows the same transform.
    pub fn resize_sheet(&mut self, size: &str) {
        self.change_size(size, None);
    }

    /// Enlarge the paper to gain drawing space. When reducing it, compress
    /// only an axis whose contents would otherwise be cut off. Returns true
    /// if preserving the objects' coordinates was impossible.
    pub fn resize_paper(&mut self, size: &str) -> bool {
        self.change_size(size, Some(1.))
    }

    /// The frame margins stay fixed in Ramus, so doubling the A4
    /// drawing is different from stretching it to fill the A3 client area.
    pub(crate) fn resize_model_paper(&mut self, size: &str, factor: f64) -> bool {
        self.change_size(size, Some(factor))
    }

    fn occupied(&self, area: Rect) -> Point {
        let mut used = Point::default();
        let mut include = |p: Point| {
            used.x = used.x.max(p.x);
            used.y = used.y.max(p.y);
        };
        for b in &self.blocks {
            include(b.rect.max() + Point::new(12., 12.));
        }
        for n in &self.notes {
            include(n.rect.max());
        }
        for line in &self.arrows {
            if let Some(r) = line.label
                && line.cached_label != Some(r)
            {
                include(r.max());
            }
            for end in line.ends() {
                match end {
                    End::Border(side, t) => {
                        // Only the coordinate along the edge is fixed.
                        let p = area.at_side(side, t);
                        include(if side.vertical() {
                            Point::new(p.x, 0.)
                        } else {
                            Point::new(0., p.y)
                        });
                    }
                    End::Joint(_, p) | End::Free(p) => include(p),
                    End::Block(..) => {}
                }
            }
            for p in line
                .points
                .iter()
                .skip(1)
                .take(line.points.len().saturating_sub(2))
            {
                include(*p);
            }
        }
        used
    }

    fn change_size(&mut self, size: &str, preferred: Option<f64>) -> bool {
        let old = self.area();
        self.size = size.into();
        let area = self.area();
        let used = self.occupied(old);
        let factor = |from: f64, to: f64, occupied: f64| {
            if let Some(scale) = preferred
                && (to >= from * scale || occupied * scale <= to)
            {
                scale
            } else {
                to / from
            }
        };
        let sx = factor(old.w, area.w, used.x);
        let sy = factor(old.h, area.h, used.y);
        let rescaled = sx != 1. || sy != 1.;
        let map = |q: Point| Point::new(q.x * sx, q.y * sy);
        let rect = |r: Rect| Rect::new(r.x * sx, r.y * sy, r.w * sx, r.h * sy);
        for b in &mut self.blocks {
            b.rect = rect(b.rect);
        }
        for n in &mut self.notes {
            n.rect = rect(n.rect);
        }
        for a in &mut self.arrows {
            let mut changed = rescaled;
            for end in [&mut a.a, &mut a.b] {
                match end {
                    End::Free(p) | End::Joint(_, p) => *p = map(*p),
                    End::Border(side, t) => {
                        let p = old.at_side(*side, *t);
                        if preferred.is_some() {
                            *t = side.fraction(area, map(p));
                        }
                        changed |= p.distance(area.at_side(*side, *t)) > 1e-6;
                    }
                    End::Block(..) => {}
                }
            }
            if !changed {
                continue;
            }
            for pt in &mut a.points {
                *pt = map(*pt);
            }
            a.invalidate_caption();
            a.label = a.label.map(rect);
            if let End::Border(side, t) = a.a
                && let Some(p) = a.points.first_mut()
            {
                *p = area.at_side(side, t) - side.normal() * PORT_INSET;
            }
            if let End::Border(side, t) = a.b
                && let Some(p) = a.points.last_mut()
            {
                *p = area.at_side(side, t) - side.normal() * PORT_INSET;
            }
        }
        preferred.is_some_and(|scale| sx < scale || sy < scale)
    }
}
