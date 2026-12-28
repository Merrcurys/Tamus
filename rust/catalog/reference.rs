//! OtherElement stores an element number. Its column may display an
//! entirely different field of that element, such as a job title or code.
use super::*;

const SETTINGS: &str = "other_element_properties";

impl Database {
    /// Target classifier and field selected for presentation. The latter
    /// may be absent from an old schema in which case the name is used.
    pub fn reference_setting(&self, attr: Id) -> Option<(Id, Id)> {
        if self.kind(attr) != "OtherElement" {
            return None;
        }
        self.rows(SETTINGS)
            .iter()
            .find(|r| r.id("ATTRIBUTE") == attr && r.live())
            .map(|r| (r.id("QUALIFIER"), r.id("QUALIFIER_ATTRIBUTE")))
    }

    pub fn reference_id(&self, item: Id, attr: Id) -> Option<Id> {
        self.value("other_elements", item, attr)
            .map(|r| r.id("OTHER_ELEMENT"))
            .filter(|id| *id >= 0)
    }

    /// Keep a link's stable identity separate from its display. Traversal
    /// is bounded even when imported classifiers point back at each other.
    pub fn reference_caption(&self, attr: Id, target: Id) -> String {
        let mut current = target;
        let mut field = attr;
        let mut seen = Vec::new();
        for _ in 0..64 {
            let Some((q, show)) = self.reference_setting(field) else {
                break;
            };
            if !self.element(current).is_some_and(|r| r.qualifier() == q) {
                break;
            }
            if show < 0
                || self
                    .qualifier(q)
                    .is_some_and(|r| r.id("ATTRIBUTE_FOR_NAME") == show)
            {
                return self.label(current).to_owned();
            }
            if !self.rows("qualifiers_attributes").iter().any(|r| {
                r.live() && r.qualifier() == q && r.attr() == show && !r.flag("ATTRIBUTE_SYSTEM")
            }) {
                break;
            }
            if self.kind(show) != "OtherElement" {
                return self.display_cell(current, show);
            }
            if seen.contains(&(current, field)) {
                break;
            }
            seen.push((current, field));
            let Some(link) = self.reference_id(current, show) else {
                return String::new();
            };
            current = link;
            field = show;
        }
        self.label(target).to_owned()
    }

    /// Shared attributes have one display setting. Never change which
    /// classifier or which records are linked when adjusting the caption.
    pub fn set_reference_caption(&mut self, attr: Id, show: Id) -> Result<()> {
        let (q, previous) = self
            .reference_setting(attr)
            .context("Нет параметров ссылки")?;
        if show == previous {
            return Ok(());
        }
        ensure!(
            self.columns(q).iter().any(|r| r.attr() == show),
            "Поле отсутствует в связанном классификаторе"
        );
        let mut matches = self
            .rows(SETTINGS)
            .iter()
            .enumerate()
            .filter(|(_, r)| r.id("ATTRIBUTE") == attr);
        let (index, r) = matches.next().context("Нет параметров ссылки")?;
        ensure!(
            matches.next().is_none(),
            "Ссылка имеет несколько версий. Проверьте проект в исходном редакторе."
        );
        check_branch(r, SETTINGS)?;
        self.edit(SETTINGS)[index].set("QUALIFIER_ATTRIBUTE", show);
        Ok(())
    }
}
