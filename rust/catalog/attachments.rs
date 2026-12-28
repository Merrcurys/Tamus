//! Ramus stores the file name and bytes separately. An attachment edit
//! must update both together and refresh anything that reads the name.
use super::*;

const FILES: &str = "attached_files";
fn key(item: Id, attr: Id) -> String {
    format!("elements/{item}/{attr}/Core/file")
}

fn valid_name(name: &str) -> Result<()> {
    ensure!(
        !matches!(name.trim(), "" | "." | "..")
            && !name.contains(['/', '\\'])
            && !name.chars().any(char::is_control),
        "Укажите имя файла без пути и управляющих символов"
    );
    Ok(())
}
impl Database {
    pub fn attachment(&self, item: Id, attr: Id) -> Option<&[u8]> {
        self.file(&key(item, attr))
    }
    pub(super) fn check_file_cell(&self, item: Id, attr: Id) -> Result<()> {
        let q = self.element(item).context("Элемент не найден")?.qualifier();
        ensure!(
            self.kind(attr) == "File" && self.columns(q).iter().any(|r| r.attr() == attr),
            "Атрибут файла не входит в этот классификатор"
        );
        let mut existing = self
            .rows(FILES)
            .iter()
            .filter(|r| r.element() == item && r.attr() == attr);
        if let Some(first) = existing.next() {
            check_branch(first, FILES)?;
            ensure!(
                existing.next().is_none(),
                "У вложения несколько версий. Проверьте проект в исходном редакторе."
            );
        }
        Ok(())
    }

    pub fn attach_file(&mut self, id: Id, attr: Id, name: &str, bytes: Vec<u8>) -> Result<()> {
        self.check_file_cell(id, attr)?;
        valid_name(name)?;
        self.update_sources(&[(id, attr)], move |db| {
            db.put_file(&key(id, attr), bytes)?;
            let time = timestamp();
            db.put_value(
                FILES,
                id,
                attr,
                row! {"UPLOAD_TIME":&time,"LAST_MODIFIED_TIME":&time,"NAME":name,"PATH":""},
            );
            Ok(())
        })
    }

    pub fn rename_attachment(&mut self, id: Id, attr: Id, name: &str) -> Result<()> {
        self.check_file_cell(id, attr)?;
        valid_name(name)?;
        let current = self
            .value(FILES, id, attr)
            .context("У записи нет вложения")?;
        if current.get("NAME") == name {
            return Ok(());
        }
        ensure!(
            self.attachment(id, attr).is_some(),
            "Содержимое вложения отсутствует"
        );
        self.update_sources(&[(id, attr)], |db| {
            let row = db
                .edit(FILES)
                .iter_mut()
                .find(|r| r.element() == id && r.attr() == attr)
                .context("У записи нет вложения")?;
            row.set("NAME", name);
            Ok(())
        })
    }
}
