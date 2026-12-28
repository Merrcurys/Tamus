//! DocBook needs the evaluated XML, before the lossy conversion into
//! paragraphs, page styles and office tables. No DTD or plugin is loaded.
use super::*;
use roxmltree::ParsingOptions;

impl include::Target for String {
    fn assemble(
        _: &str,
        output: &str,
        inserts: &[(usize, Id)],
        reports: &BTreeMap<Id, Self>,
    ) -> Result<Self> {
        let mut data = String::with_capacity(output.len());
        let mut offset = 0;
        for &(at, id) in inserts {
            data.push_str(&output[offset..at]);
            data.push_str(&reports[&id]);
            offset = at;
        }
        data.push_str(&output[offset..]);
        ensure!(
            data.len() <= PAGE_LIMIT,
            "Результат DocBook превышает 8 МиБ"
        );
        Ok(data)
    }

    fn standard(_: &Project, db: &Database, id: Id) -> Result<Self> {
        bail!(
            "Вложенный отчёт «{}» формирует таблицы Ramus. Для вставки в XML нужен фрагмент DocBook",
            db.label(id)
        )
    }

    fn weight(&self) -> usize {
        self.len()
    }
}

fn checked(data: &str) -> Result<Vec<u8>> {
    let source = data.strip_prefix('\u{feff}').unwrap_or(data);
    let doc=roxmltree::Document::parse_with_options(source,ParsingOptions{
        allow_dtd:false,
        nodes_limit:300_000,
        ..Default::default()
    }).context("После выполнения шаблона получен некорректный XML. Проверьте разметку и внешние объявления")?;
    let root = doc.root_element().tag_name();
    ensure!(
        matches!(
            root.name(),
            "book"
                | "article"
                | "section"
                | "chapter"
                | "set"
                | "part"
                | "reference"
                | "refentry"
                | "appendix"
                | "preface"
                | "glossary"
                | "bibliography"
                | "index"
                | "dedication"
                | "colophon"
                | "acknowledgements"
                | "topic"
                | "para"
                | "table"
                | "informaltable"
                | "simplesect"
                | "sect1"
                | "sect2"
                | "sect3"
                | "sect4"
                | "sect5"
        ),
        "Проверьте корневой элемент DocBook «{}»",
        root.name()
    );
    for node in doc.descendants() {
        ensure!(
            !node.is_pi(),
            "Инструкции внешней обработки XML не поддерживаются"
        );
        if !node.is_element() {
            continue;
        }
        let tag = node.tag_name();
        ensure!(
            matches!(
                tag.namespace(),
                None | Some("http://docbook.org/ns/docbook")
            ),
            "Постороннее пространство имён в элементе «{}»",
            tag.name()
        );
        ensure!(
            !["script", "iframe", "embed", "style", "object"]
                .iter()
                .any(|name| tag.name().eq_ignore_ascii_case(name)),
            "Встроенные сценарии и объекты не поддерживаются"
        );
        for attr in node.attributes() {
            let name = attr.name().to_ascii_lowercase();
            // The value of an attribute in a template may come from an RSF.
            ensure!(
                !name.starts_with("on") && !matches!(name.as_str(), "srcdoc" | "style"),
                "Недопустимый атрибут XML «{}»",
                attr.name()
            );
            if matches!(name.as_str(), "href" | "url" | "fileref" | "src" | "base") {
                let uri = attr
                    .value()
                    .chars()
                    .filter(|c| !c.is_ascii_whitespace() && !c.is_control())
                    .collect::<String>()
                    .to_ascii_lowercase();
                ensure!(
                    !uri.starts_with(['/', '\\'])
                        && (!uri.contains(':')
                            || uri.starts_with("https://")
                            || uri.starts_with("http://")
                            || uri.starts_with("mailto:")),
                    "Недопустимая ссылка в элементе «{}»",
                    tag.name()
                );
            }
        }
    }
    // Always declare the byte encoding we actually write. A child fragment
    // carrying its own declaration would already have failed XML parsing.
    let body = if source.starts_with("<?xml") {
        source
            .split_once("?>")
            .context("Не закрыта декларация XML")?
            .1
            .trim_start()
    } else {
        source
    };
    Ok(format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{body}").into_bytes())
}

impl Project {
    /// XML reports retain their original template export. A DocBook report
    /// exports its *result*, with the same base selection as print preview.
    pub fn report_xml_output(&self, id: Id, selection: &[Id]) -> Result<Vec<u8>> {
        if self.db.report_type(id) != "DOC_BOOK" {
            return Ok(self.db.report_xml(id)?.to_vec());
        }
        let source = self.db.jssp(id)?;
        let db = self.to_database()?;
        let result = include::render::<String>(
            self,
            &db,
            db.label(id),
            source,
            db.report_base(id),
            selection,
        )?;
        checked(&result)
    }
}
