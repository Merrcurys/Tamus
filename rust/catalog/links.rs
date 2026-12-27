//! Projection edits use one checked batch for all cells on both axes.
use super::*;

pub type MatrixCells = BTreeMap<(Id, Id), Option<String>>;

impl Database {
    pub fn link(&mut self, attr: Id, a: Id, b: Id, kind: Option<&str>) -> Result<()> {
        self.link_many(attr, &[(a, b)], kind)
    }

    pub fn link_many(&mut self, attr: Id, pairs: &[(Id, Id)], kind: Option<&str>) -> Result<()> {
        self.set_matrix_cells(
            attr,
            &pairs
                .iter()
                .map(|&pair| (pair, kind.map(str::to_owned)))
                .collect(),
        )
    }

    /// Missing key: leave the cell alone. None: remove it. Some(""): keep an unlabelled link.
    pub fn set_matrix_cells(&mut self, attr: Id, changes: &MatrixCells) -> Result<()> {
        if changes.is_empty() {
            return Ok(());
        }
        let mut configs = self
            .rows("element_list_properties")
            .iter()
            .filter(|r| r.live() && r.attr() == attr);
        let config = configs.next().context("Матрица не найдена")?;
        ensure!(configs.next().is_none(), "Свойства матрицы повторяются");
        let (left, right) = (config.id("QUALIFIER1"), config.id("QUALIFIER2"));
        let mut sources = BTreeSet::new();
        for (&(a, b), tag) in changes {
            ensure!(
                self.element(a).context("Нет строки")?.qualifier() == left
                    && self.element(b).context("Нет столбца")?.qualifier() == right,
                "Несовместимые классификаторы для пары #{a} и #{b}"
            );
            if let Some(text) = tag {
                ensure!(
                    !text
                        .chars()
                        .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r')),
                    "Метка содержит недопустимые символы"
                );
            }
            sources.extend([(a, attr), (b, attr)]);
        }
        let mut seen = BTreeSet::new();
        for row in self
            .rows("element_lists")
            .iter()
            .filter(|row| row.live() && row.attr() == attr)
        {
            let pair = (row.id("ELEMENT1_ID"), row.id("ELEMENT2_ID"));
            if changes.contains_key(&pair) {
                check_branch(row, "element_lists")?;
                ensure!(
                    seen.insert(pair),
                    "Одна пара записей имеет несколько связей"
                );
            }
        }
        // Some historical files predate the optional connection_type column.
        // Upgrade the copy first or the XML writer would silently drop a new label.
        let mut next = self.clone();
        if changes.values().flatten().any(|text| !text.is_empty())
            && !next
                .tables
                .get("element_lists")
                .is_some_and(|t| t.fields.iter().any(|k| k == "CONNECTION_TYPE"))
        {
            next.expand_schema()?;
        }
        next.update_sources(&sources.into_iter().collect::<Vec<_>>(), |db|{
            db.edit("element_lists").retain_mut(|row|{
                if row.attr()!=attr || !row.live(){return true;}
                let key=(row.id("ELEMENT1_ID"),row.id("ELEMENT2_ID"));
                match changes.get(&key){
                    None=>true,
                    Some(None)=>false,
                    Some(Some(text))=>{
                        if text!=row.get("CONNECTION_TYPE"){row.set("CONNECTION_TYPE",text);}
                        true
                    }
                }
            });
            for (&(a,b),value) in changes {
                if !seen.contains(&(a,b)) && let Some(text)=value {
                    db.push("element_lists",row!{"ATTRIBUTE_ID":attr, "ELEMENT1_ID":a, "ELEMENT2_ID":b, "CONNECTION_TYPE":text});
                }
            }
            Ok(())
        })?;
        *self = next;
        Ok(())
    }
}
