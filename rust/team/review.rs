//! Write three independent, readable projects for manual conflict review.
//! This is an export only. Never publish or choose a side on the user's behalf.
use super::{Client, Revision, hash};
use crate::{Project, storage};
use anyhow::{Context, Result, ensure};
use std::io::Write;
use std::path::Path;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

impl Client {
    /// Download the two exact versions indicated in the review, even if a
    /// third version arrives during export. Each download verifies its digest.
    pub fn write_review(
        &self,
        base: &Revision,
        local: &[u8],
        remote: &Revision,
        output: &Path,
    ) -> Result<()> {
        ensure!(
            base.number < remote.number,
            "Для сверки выберите две разные версии в порядке возрастания"
        );
        ensure!(
            output
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("zip")),
            "Для сверки укажите новый файл с расширением .zip"
        );
        ensure!(
            !output.try_exists()?,
            "Файл уже существует. Выберите новое имя архива."
        );
        Project::from_rsf(local).context("Не удалось прочитать ваш черновик")?;
        let mut staged = storage::stage_file(output, &[])?;
        let mut zip = ZipWriter::new(staged.as_file_mut());
        // RSF files are already compressed. Include no key, address, path,
        // participant name or revision comment in the surrounding archive.
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let mut sums = String::new();
        let mut write = |name: &str, data: &[u8]| -> Result<()> {
            zip.start_file(name, opts)?;
            zip.write_all(data)?;
            sums.push_str(&format!("{}  {name}\n", hash(data)));
            Ok(())
        };
        write("base.rsf", &self.download(base).context("Исходная версия")?)?;
        write("local.rsf", local)?;
        write(
            "remote.rsf",
            &self.download(remote).context("Версия сервера")?,
        )?;
        zip.start_file("SHA256SUMS", opts)?;
        zip.write_all(sums.as_bytes())?;
        zip.start_file("README.txt", opts)?;
        let branch = if self.branch_id() == 0 {
            "Главная ветка".into()
        } else {
            format!("Ветка №{}", self.branch_id())
        };
        let guide = format!(
            "Tamus · {branch}\r\n\r\n\
             base.rsf — исходная версия №{}\r\n\
             local.rsf — локальная копия с вашими правками\r\n\
             remote.rsf — версия сервера №{}\r\n\r\n\
             Распакуйте архив в личную папку. Все три файла содержат проекты целиком, включая вложения.\r\n\
             Сравните local.rsf и remote.rsf с base.rsf по отдельности. Сверьте данные внешнего модуля в программе, которая его поддерживает.\r\n\
             Работайте с новой копией remote.rsf. Сохраните исходники до проверки результата.\r\n\
             Перед публикацией проверьте, не появилась ли на сервере более новая версия.\r\n",
            base.number, remote.number
        );
        zip.write_all(guide.as_bytes())?;
        zip.finish()?.sync_all()?;
        staged
            .persist_noclobber(output)
            .context("Не удалось создать архив. Выберите новое имя.")?;
        Ok(())
    }
}
