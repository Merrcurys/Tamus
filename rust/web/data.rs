use super::*;
use crate::Row;

fn file_name(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or_default();
    let name = base
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        .map(|c| if "<>:\"|?*".contains(c) { '_' } else { c })
        .take(160)
        .collect::<String>();
    let safe = name.trim_matches([' ', '.']);
    if safe.is_empty() {
        "Вложение".to_owned()
    } else {
        safe.to_owned()
    }
}

impl Viewer<'_> {
    fn related(&mut self, from: Id, role: &str, to: Id) {
        if from != to && self.items.contains_key(&from) && self.items.contains_key(&to) {
            self.links.entry(from).or_default().insert((
                role.to_owned(),
                format!("item-{to}"),
                self.db.label(to).to_string(),
            ));
        }
    }
    pub(super) fn connect(&mut self) -> Result<()> {
        for r in self.db.rows("element_list_properties") {
            let fields = [r.id("QUALIFIER1"), r.id("QUALIFIER2")];
            if self.db.attribute(r.attr()).is_some()
                && fields.iter().all(|q| {
                    self.db
                        .qualifier(*q)
                        .is_some_and(|row| !row.flag("QUALIFIER_SYSTEM"))
                })
            {
                self.matrices.insert(r.attr());
            }
        }
        let mut count = 0usize;
        for r in self.db.rows("other_elements") {
            let id = r.element();
            if !self.items.contains_key(&id) || self.db.kind(r.attr()) != "OtherElement" {
                continue;
            }
            if let Some(a) = self
                .db
                .attribute(r.attr())
                .filter(|a| !a.flag("ATTRIBUTE_SYSTEM"))
            {
                self.related(r.id("OTHER_ELEMENT"), a.get("ATTRIBUTE_NAME"), id);
            }
        }
        for (&id, &q) in &self.items {
            let parent = self.db.parent(id);
            if parent >= 0 && self.items.get(&parent) == Some(&q) {
                self.links.entry(parent).or_default().insert((
                    "Дочерний элемент".into(),
                    format!("item-{id}"),
                    self.db.label(id).to_string(),
                ));
            }
        }
        for m in &self.p.models {
            for d in m.pages.values().filter(|d| self.sheets.contains_key(&d.id)) {
                for block in &d.blocks {
                    for (to, kind) in self
                        .owners
                        .get(block)
                        .iter()
                        .map(|&id| (id, "Отвечает за блок"))
                        .chain([(block.link, "Связанный блок")])
                    {
                        if self.items.contains_key(&to) {
                            self.links.entry(to).or_default().insert((
                                kind.to_string(),
                                format!("item-{}", block.id),
                                block.name.clone(),
                            ));
                        }
                    }
                }
                for a in &d.arrows {
                    for end in a.ends() {
                        if let End::Block(id, side, _) = end {
                            self.links.entry(id).or_default().insert((
                                side.role().into(),
                                flow(a),
                                flow_name(a),
                            ));
                        }
                    }
                }
            }
        }
        for (target, parts) in &self.flows {
            let a = parts[0].1;
            if a.stream < 0 {
                continue;
            }
            for (id, status) in self.db.stream_items(a.stream) {
                count += 1;
                ensure!(
                    count <= 500_000,
                    "Слишком много связей потоков для одного файла"
                );
                let shown = crate::catalog::stream_status(&status);
                let label = if shown.trim().is_empty() {
                    "Входит в поток".to_owned()
                } else {
                    format!("Поток · {shown}")
                };
                self.links
                    .entry(id)
                    .or_default()
                    .insert((label, target.clone(), flow_name(a)));
            }
        }
        Ok(())
    }

    fn columns(&self, q: Id) -> Vec<&Row> {
        let name = self
            .db
            .qualifier(q)
            .map_or(-1, |r| r.id("ATTRIBUTE_FOR_NAME"));
        let mut columns = self.db.columns(q);
        columns.sort_by_key(|a| a.attr() != name);
        columns
    }

    fn field(&self, id: Id, attr: Id, download: bool) -> Result<String> {
        let value = match self.db.kind(attr) {
            "ElementList" if self.matrices.contains(&attr) => {
                let mut value = self
                    .db
                    .connected(attr, id)
                    .into_iter()
                    .map(|n| self.item(n))
                    .collect::<Vec<_>>()
                    .join(", ");
                if download {
                    if !value.is_empty() {
                        value.push_str(" · ");
                    }
                    value.push_str(&link(&format!("matrix-{attr}"), "Все связи"));
                }
                value
            }
            "OtherElement" => self
                .db
                .reference_id(id, attr)
                .map_or_else(String::new, |to| {
                    let label = self.db.reference_caption(attr, to);
                    if self.items.contains_key(&to) && !label.trim().is_empty() {
                        link(&format!("item-{to}"), &label)
                    } else {
                        self.item(to)
                    }
                }),
            "File" => {
                let name = self.db.cell(id, attr);
                if download
                    && self.options.attachments
                    && !name.is_empty()
                    && let Some(data) = self.db.file(&format!("elements/{id}/{attr}/Core/file"))
                {
                    budget(data.len().saturating_mul(4) / 3 + 1024)?;
                    let title = escape(&file_name(&name));
                    let mut value = format!(
                        "<a download=\"{title}\" href=\"data:application/octet-stream;base64,"
                    );
                    STANDARD.encode_string(data, &mut value);
                    write!(value, "\">Скачать · {title}</a>")?;
                    value
                } else {
                    escape(&name)
                }
            }
            "HTMLText" => {
                // Rich text may have been produced by a plugin. Do not copy
                // its markup, event handlers or resource links into the page.
                let rich = self.db.cell(id, attr);
                match crate::description::Description::parse(&rich) {
                    Ok(d) if download => d.fragment(),
                    Ok(d) if d.text().chars().nth(170).is_some() => format!(
                        "{}…",
                        escape(&d.text().chars().take(170).collect::<String>())
                    ),
                    Ok(d) => escape(d.text()),
                    Err(_) => "Описание слишком велико для предпросмотра".into(),
                }
            }
            _ => escape(&self.db.display_cell(id, attr)),
        };
        Ok(value)
    }

    fn item_page(&self, b: &mut Book, q: Id, id: Id, columns: &[&Row]) -> Result<()> {
        let parent = self.db.parent(id);
        let mut trail = self.group(q);
        if self.items.get(&parent) == Some(&q) && parent != id {
            write!(trail, " / {}", self.item(parent))?;
        }
        let sheet = self.blocks.get(&id);
        let title = self.db.label(id);
        b.begin(
            &format!("item-{id}"),
            if sheet.is_some() {
                "Блок"
            } else {
                "Элемент классификатора"
            },
            title,
            &trail,
        )?;
        let out = &mut b.html;
        if let Some(&page) = sheet {
            out.push_str("<div class=\"line-links\">");
            out.push_str(&link(&format!("page-{page}"), "На диаграмму"));
            if self.sheets.contains_key(&id) {
                out.push_str(&link(&format!("page-{id}"), "Открыть декомпозицию"));
            }
            out.push_str("</div>");
        }
        out.push_str("<dl class=\"summary\">");
        if let Some(&page) = sheet
            && let Some(block) = self.p.page(page).and_then(|d| d.block(id))
        {
            row(out, "Лист", &self.sheet(page));
            if let Some((_, name)) = TYPES.iter().find(|t| t.0 == block.kind) {
                row(out, "Тип", name);
            }
            if !self.owners.get(block).is_empty() {
                row(out, "Ответственный", &self.owner_names(block));
            }
            if block.dfds_role() {
                if block.owner >= 0 {
                    row(out, "Связанный процесс", &self.item(block.owner));
                }
                let members = self
                    .db
                    .stream_items(block.link)
                    .into_iter()
                    .map(|(item, _)| self.item(item))
                    .collect::<Vec<_>>();
                if !members.is_empty() {
                    row(out, "Состав роли", &members.join(", "));
                }
            } else if block.link >= 0 {
                row(out, "Связанный элемент", &self.item(block.link));
            }
        }
        let mut tables = Vec::new();
        for a in columns {
            if self.db.kind(a.attr()) == "Table" {
                tables.push(a);
            } else {
                let value = self.field(id, a.attr(), true)?;
                row(out, a.get("ATTRIBUTE_NAME"), &value);
                budget(out.len())?;
            }
        }
        out.push_str("</dl>");
        for a in tables {
            let ids = self.db.table_rows(id, a.attr());
            let columns = self.columns(self.db.table_group(a.attr()));
            write!(out, "<h2>{}</h2>", text(a.get("ATTRIBUTE_NAME")))?;
            if ids.is_empty() {
                out.push_str("<p class=\"muted\">Таблица пуста</p>");
                continue;
            }
            out.push_str("<div class=\"scroll\"><table><thead><tr>");
            for c in &columns {
                write!(out, "<th>{}</th>", text(c.get("ATTRIBUTE_NAME")))?;
            }
            out.push_str("</tr></thead><tbody>");
            for row in ids {
                out.push_str("<tr>");
                for c in &columns {
                    write!(
                        out,
                        "<td class=\"field\">{}</td>",
                        self.field(row, c.attr(), true)?
                    )?;
                    budget(out.len())?;
                }
                out.push_str("</tr>");
            }
            out.push_str("</tbody></table></div>");
        }
        self.related_links(out, id);
        b.end()
    }

    fn related_links(&self, out: &mut String, id: Id) {
        if let Some(related) = self.links.get(&id) {
            out.push_str("<h2>Связи</h2><dl class=\"summary\">");
            for (role, target, name) in related {
                row(out, role, &link(target, name));
            }
            out.push_str("</dl>");
        }
    }

    fn catalog(&self, b: &mut Book, r: &Row, model: bool) -> Result<()> {
        let q = r.qualifier();
        let name = r.get("QUALIFIER_NAME");
        let target = format!("catalog-{q}");
        let rows = self.db.item_tree(q);
        let columns = self.columns(q);
        ensure!(
            rows.len().saturating_mul(columns.len()) <= 1_000_000,
            "В таблице «{name}» больше миллиона ячеек"
        );
        b.entry(&target, name, 0, &format!("Строк {}", rows.len()));
        b.begin(
            &target,
            if model {
                "Таблица блоков"
            } else {
                "Классификатор"
            },
            name,
            "",
        )?;
        let out = &mut b.html;
        if let Some(m) = self.p.models.iter().find(|m| m.qualifier == q) {
            write!(
                out,
                "<div class=\"line-links\">{}</div>",
                self.sheet(m.root)
            )?;
        }
        if let Some(node) = self.db.qualifier_node("QualifiersQualifier", q) {
            self.related_links(out, node);
        }
        if !rows.is_empty() {
            let name_attr = r.id("ATTRIBUTE_FOR_NAME");
            let other = columns
                .iter()
                .filter(|c| c.attr() != name_attr)
                .collect::<Vec<_>>();
            out.push_str("<div class=\"scroll\"><table><thead><tr><th>Название</th>");
            for c in &other {
                write!(out, "<th>{}</th>", text(c.get("ATTRIBUTE_NAME")))?;
            }
            out.push_str("</tr></thead><tbody>");
            for &(id, depth) in &rows {
                write!(
                    out,
                    "<tr><td><span class=\"depth\" style=\"--depth:{}\">{}</span></td>",
                    depth.min(12),
                    self.item(id)
                )?;
                for c in &other {
                    write!(
                        out,
                        "<td class=\"field\">{}</td>",
                        self.field(id, c.attr(), false)?
                    )?;
                    budget(out.len())?;
                }
                out.push_str("</tr>");
            }
            out.push_str("</tbody></table></div>");
        } else {
            out.push_str("<p class=\"muted\">Здесь пока нет элементов.</p>");
        }
        b.end()?;
        for (id, _) in rows {
            self.item_page(b, q, id, &columns)?;
        }
        Ok(())
    }
    pub(super) fn catalogs(&self, b: &mut Book) -> Result<()> {
        if !self.p.models.is_empty() {
            b.section("Таблицы блоков");
            for m in &self.p.models {
                self.catalog(
                    b,
                    self.db
                        .qualifier(m.qualifier)
                        .context("Нет классификатора модели")?,
                    true,
                )?;
            }
        }
        let catalogs = self.p.catalogs();
        if !catalogs.is_empty() {
            b.section("Классификаторы");
        }
        for c in catalogs {
            self.catalog(b, c, false)?;
        }
        if !self.matrices.is_empty() {
            b.section("Матрицы");
        }
        for &a in &self.matrices {
            let config = self
                .db
                .rows("element_list_properties")
                .iter()
                .find(|r| r.attr() == a)
                .context("Нет матрицы")?;
            let name = self
                .db
                .attribute(a)
                .context("Нет атрибута")?
                .get("ATTRIBUTE_NAME");
            let target = format!("matrix-{a}");
            let items = self
                .db
                .rows("element_lists")
                .iter()
                .filter(|r| r.attr() == a)
                .collect::<Vec<_>>();
            b.entry(&target, name, 0, &format!("Связей {}", items.len()));
            b.begin(&target, "Матричная проекция", name, "")?;
            let out = &mut b.html;
            write!(
                out,
                "<div class=\"scroll\"><table><thead><tr><th>{}</th><th>{}</th><th>Тип связи</th></tr></thead><tbody>",
                self.group(config.id("QUALIFIER1")),
                self.group(config.id("QUALIFIER2"))
            )?;
            for item in items {
                write!(
                    out,
                    "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
                    self.item(item.id("ELEMENT1_ID")),
                    self.item(item.id("ELEMENT2_ID")),
                    escape(item.get("CONNECTION_TYPE"))
                )?;
                budget(out.len())?;
            }
            out.push_str("</tbody></table></div>");
            b.end()?;
        }
        Ok(())
    }
}
