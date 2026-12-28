use super::*;
use crate::{
    hierarchy::{Interface, Interfaces, Port},
    layout::ArrowGeometry,
};

// A second transparent layer makes the thinnest lines and small labels
// usable as links. The original drawing and its print geometry stay intact.
fn hotspots(svg: &mut String, d: &Page, paths: &[ArrowGeometry]) -> Result<()> {
    let end = svg
        .strip_suffix("</g></svg>")
        .context("У диаграммы нет рабочей области")?
        .len();
    svg.truncate(end);
    svg.push_str("<g class=\"targets\" stroke=\"none\" fill=\"none\">");
    for (a, path) in d.arrows.iter().zip(paths) {
        let title = escape(&flow_name(a));
        write!(
            svg,
            "<a aria-label=\"Поток · {title}\" href=\"#{}\"><title>{title}</title><polyline class=\"route\" points=\"",
            flow(a)
        )?;
        for p in &path.points {
            write!(svg, "{},{} ", p.x, p.y)?;
        }
        svg.push_str("\"/>");
        let Rect { x, y, w, h } = path.label;
        if !a.hidden && !a.name.is_empty() && path.label.valid() {
            write!(
                svg,
                "<rect class=\"hit\" x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\"/>"
            )?;
        }
        svg.push_str("</a>");
    }
    for b in &d.blocks {
        let Rect { x, y, w, h } = b.rect;
        let name = text(&b.name);
        write!(
            svg,
            "<a href=\"#item-{}\" aria-label=\"Блок · {name}\"><title>{name}</title><rect class=\"hit\" x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\"/></a>",
            b.id
        )?;
    }
    svg.push_str("</g></g></svg>");
    Ok(())
}

pub(super) fn zoom(out: &mut String, id: &str, svg: &str) -> Result<()> {
    out.push_str("<div class=\"zoom\">");
    for (key, label) in [
        ("fit", "Целиком"),
        ("larger", "150 %"),
        ("full", "220 %"),
        ("detail", "400 %"),
    ] {
        write!(
            out,
            "<input type=\"radio\" class=\"{key}\" id=\"{id}-{key}\" name=\"scale-{id}\"{}><label for=\"{id}-{key}\">{label}</label>",
            if key == "fit" { " checked" } else { "" }
        )?;
    }
    write!(out, "<div class=\"scene\">{svg}</div></div>")?;
    Ok(())
}

impl Viewer<'_> {
    fn diagram(
        &self,
        b: &mut Book,
        m: &Model,
        d: &Page,
        n: &TreeNode,
        nodes: &[&TreeNode],
        i: usize,
    ) -> Result<()> {
        let title = format!("{}  {}", n.code, n.name);
        let id = n.id;
        let mut trail = self.group(m.qualifier);
        if n.parent >= 0 {
            write!(trail, " / {}", self.sheet(n.parent))?;
        }
        b.begin(&format!("page-{id}"), "Диаграмма", &title, &trail)?;
        let out = &mut b.html;
        out.push_str("<div class=\"line-links\">");
        if n.parent >= 0 {
            out.push_str(&link(&format!("page-{}", n.parent), "↑ На уровень выше"));
            out.push_str(&link(&format!("item-{id}"), "Карточка блока"));
        }
        for (next_node, icon) in [(i.checked_sub(1), "←"), (Some(i + 1), "→")] {
            if let Some(node) = next_node.and_then(|k| nodes.get(k)) {
                out.push_str(&link(
                    &format!("page-{}", node.id),
                    &format!("{icon} {}", node.code),
                ));
            }
        }
        out.push_str("</div>");
        let (mut svg, paths) = render::svg_geometry(m, id)?;
        hotspots(&mut svg, d, &paths)?;
        zoom(out, &format!("sheet-{id}"), &svg)?;
        let status = if d.status == 4 && !d.other_status.is_empty() {
            d.other_status.as_str()
        } else {
            STATUSES.get(d.status as usize).copied().unwrap_or_default()
        };
        write!(
            out,
            "<p class=\"muted\">{} · {} · {} · Блоков {} · Стрелок {}</p>",
            d.notation.title(),
            escape(&d.size),
            escape(status),
            d.blocks.len(),
            d.arrows.len()
        )?;
        if !d.blocks.is_empty() {
            out.push_str("<h2>Блоки</h2><div class=\"scroll\"><table class=\"compact\"><thead><tr><th>Название</th><th>Дочерний лист</th><th>Ответственный</th></tr></thead><tbody>");
            for block in &d.blocks {
                write!(
                    out,
                    "<tr><td data-key=\"Блок\">{}</td><td data-key=\"Лист\">{}</td><td data-key=\"Ответственный\">{}</td></tr>",
                    self.item(block.id),
                    self.sheet(block.id),
                    self.owner_names(block)
                )?;
            }
            out.push_str("</tbody></table></div>");
        }
        if !d.arrows.is_empty() {
            out.push_str("<h2>Потоки</h2><div class=\"scroll\"><table class=\"compact\"><thead><tr><th>Название</th><th>Откуда</th><th>Куда</th></tr></thead><tbody>");
            for a in &d.arrows {
                write!(
                    out,
                    "<tr><td data-key=\"Поток\">{}</td><td data-key=\"Откуда\">{}</td><td data-key=\"Куда\">{}</td></tr>",
                    link(&flow(a), &flow_name(a)),
                    self.endpoint(a.a),
                    self.endpoint(a.b)
                )?;
            }
            out.push_str("</tbody></table></div>");
        }
        out.push_str("<dl class=\"summary\">");
        if id == m.root {
            for (key, value) in [
                ("Проект", &m.project),
                ("Автор модели", &m.author),
                ("Описание", &m.description),
                ("Используется в", &m.used_at),
            ] {
                row(out, key, &escape(value));
            }
        }
        row(out, "Автор листа", &escape(&d.author));
        for reader in &d.readers {
            row(
                out,
                "Читатель",
                &format!("{}  {}", escape(&reader.name), escape(&reader.date)),
            );
        }
        for note in &d.notes {
            row(out, "Примечание", &escape(&note.text));
        }
        out.push_str("</dl>");
        b.end()
    }
    fn endpoint(&self, end: End) -> String {
        match end {
            End::Block(id, _, _) => self.item(id),
            End::Border(side, _) => format!("Граница · {}", side.role()),
            End::Joint(_, _) => "Разветвление".into(),
            End::Free(_) => "Свободный конец".into(),
        }
    }
    pub(super) fn diagrams(&self, b: &mut Book) -> Result<()> {
        if !self.p.models.is_empty() {
            b.section("Диаграммы");
        }
        let mut pairs = BTreeMap::new();
        let mut joints = BTreeMap::<(Id, Id), Vec<&Arrow>>::new();
        for entry in self.p.model_tree() {
            if entry.qualifier.is_none() {
                let folder = format!("<div class=\"folder\">{}</div>", text(&entry.name));
                b.nav.push_str(&folder);
                b.home.push_str(&folder);
                continue;
            }
            let m = self.p.model(entry.key).context("Не найдена модель")?;
            let tree = m.tree();
            let nodes = tree
                .iter()
                .filter(|n| self.sheets.contains_key(&n.id))
                .collect::<Vec<_>>();
            let ports = Interfaces::new(m);
            for (i, &n) in nodes.iter().enumerate() {
                let d = &m.pages[&n.id];
                let title = format!("{}  {}", n.code, n.name);
                b.entry(
                    &format!("page-{}", n.id),
                    &title,
                    entry.depth + n.depth,
                    d.notation.title(),
                );
                self.diagram(b, m, d, n, &nodes, i)?;
                for a in &d.arrows {
                    for (end, point) in a.ends().into_iter().enumerate() {
                        let p = Port::new(d.id, a.id, end);
                        pairs.insert(p, ports.state(p));
                        if let End::Joint(key, _) = point {
                            joints.entry((d.id, key)).or_default().push(a);
                        }
                    }
                }
            }
        }
        for (key, parts) in &self.flows {
            let (page, first) = parts[0];
            let title = parts
                .iter()
                .find(|(_, a)| !a.name.is_empty())
                .map_or_else(|| flow_name(first), |(_, a)| a.name.clone());
            b.begin(key, "Поток", &title, &self.sheet(page))?;
            let out = &mut b.html;
            if first.stream >= 0 {
                let items = self.db.stream_items(first.stream);
                if !items.is_empty() {
                    out.push_str("<h2>Состав потока</h2><dl class=\"summary\">");
                    for (id, status) in items {
                        let status = crate::catalog::stream_status(&status);
                        if let Some(q) = self.db.stream_catalog(id) {
                            let name = self.db.qualifier(q).unwrap().get("QUALIFIER_NAME");
                            let catalog = link(&format!("catalog-{q}"), name);
                            row(
                                out,
                                "Классификатор",
                                &format!("{catalog}  {}", escape(status)),
                            );
                            continue;
                        }
                        let q = self
                            .items
                            .get(&id)
                            .and_then(|q| self.db.qualifier(*q))
                            .map_or("Элемент", |r| r.get("QUALIFIER_NAME"));
                        row(out, q, &format!("{}  {}", self.item(id), escape(status)));
                    }
                    out.push_str("</dl>");
                }
            }
            out.push_str("<h2>Связи на диаграммах</h2>");
            for &(page, a) in parts {
                write!(
                    out,
                    "<dl class=\"summary\"><dt>Лист</dt><dd>{}</dd>",
                    self.sheet(page)
                )?;
                if !a.name.is_empty() && a.name != title {
                    row(out, "Подпись", &escape(&a.name));
                }
                for (i, end) in a.ends().into_iter().enumerate() {
                    let state = pairs.get(&Port::new(page, a.id, i));
                    let mut value = self.endpoint(end);
                    if let Some(&state) = state {
                        match state {
                            Interface::Linked(other) | Interface::Through(other) => {
                                write!(value, " · {}", self.sheet(other.page))?;
                                if let Some(arrow) =
                                    self.p.page(other.page).and_then(|p| p.arrow(other.arrow))
                                    && flow(arrow) != *key
                                {
                                    write!(value, " · {}", link(&flow(arrow), "Продолжение"))?;
                                }
                            }
                            Interface::Inherited => value.push_str(" · Туннель с учётом в отчётах"),
                            Interface::Hidden => value.push_str(" · Локальный туннель"),
                            Interface::Missing => value.push_str(" · Нет связи с соседним листом"),
                            Interface::Local => {}
                        }
                    }
                    if let End::Joint(j, _) = end {
                        for other in joints
                            .get(&(page, j))
                            .into_iter()
                            .flatten()
                            .filter(|v| flow(v) != *key)
                        {
                            write!(value, " · {}", link(&flow(other), &flow_name(other)))?;
                        }
                    }
                    row(out, if i == 0 { "Начало" } else { "Конец" }, &value);
                }
                out.push_str("</dl>");
                budget(out.len())?;
            }
            b.end()?;
        }
        Ok(())
    }
}
