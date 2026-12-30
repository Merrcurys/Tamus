//! Native document v2. The payload is a lossless snapshot of the database,
//! without the conversions used for a Java export. A fixed-size envelope
//! lets us reject damaged and future versions before interpreting the ZIP.
use crate::{Project, storage::MAX_BYTES};
use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};

pub(crate) const MAGIC: &[u8; 8] = b"TAMUS\r\n\x1a";
const VERSION: u32 = 2;
const HEADER: usize = MAGIC.len() + 4 + 4 + 32;

pub(crate) fn snapshot(bytes: &[u8]) -> Result<&[u8]> {
    ensure!(
        bytes.len() as u64 <= MAX_BYTES,
        "Проект Tamus больше 128 МиБ"
    );
    ensure!(
        bytes.starts_with(MAGIC) && bytes.len() >= HEADER,
        "Повреждён заголовок проекта Tamus"
    );
    let version = u32::from_le_bytes(bytes[8..12].try_into()?);
    ensure!(
        version == VERSION,
        "Этот файл использует формат Tamus {version}. Проверьте обновления приложения."
    );
    let length = u32::from_le_bytes(bytes[12..16].try_into()?) as usize;
    let data = &bytes[HEADER..];
    ensure!(
        length == data.len() && Sha256::digest(data)[..] == bytes[16..HEADER],
        "Файл Tamus повреждён или записан не полностью. Откройте резервную копию."
    );
    Ok(data)
}

impl Project {
    /// All models, catalogues, files and extension tables in one .tamus file.
    pub fn native_bytes(&self) -> Result<Vec<u8>> {
        let data = self.rsf()?;
        ensure!(
            (data.len() + HEADER) as u64 <= MAX_BYTES,
            "Проект Tamus больше 128 МиБ"
        );
        let mut out = Vec::with_capacity(data.len() + HEADER);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&Sha256::digest(&data));
        out.extend_from_slice(&data);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Notation, working::WorkingCopy};

    #[test]
    fn native_retains_all_models_and_local_history_uses_the_inner_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Два проекта.TAMUS");
        let mut p = Project::demo();
        let other = p.add_model("Регистрация", Notation::Dfd).unwrap();
        let q = p.add_catalog("Метки").unwrap();
        p.add_item(q, -1, "Утверждено").unwrap();
        let original = p.rsf().unwrap();
        WorkingCopy::save_as_tamus(&path, &p).unwrap();
        let (mut reopened, binding) = WorkingCopy::open(&path).unwrap();
        assert_eq!(reopened.models.len(), 2);
        assert!(reopened.model(other).is_some());
        assert_eq!(reopened.rsf().unwrap(), original);
        let mut binding = binding.unwrap();
        reopened.models[0].author = "Новый автор".to_string();
        let saved = binding.save(&reopened).unwrap();
        assert_eq!(saved.previous.as_deref(), Some(original.as_slice()));
        assert_eq!(
            Project::open(&path).unwrap().models[0].author,
            "Новый автор"
        );
        std::fs::write(&path, p.native_bytes().unwrap()).unwrap();
        assert!(binding.save(&reopened).is_err());
        assert_eq!(Project::open(&path).unwrap().rsf().unwrap(), original);
    }

    #[test]
    fn native_requires_a_complete_supported_snapshot_but_json_v1_stays_importable() {
        let p = Project::demo();
        let bytes = p.native_bytes().unwrap();
        for n in [0, 7, 8, 16, HEADER, bytes.len() - 1] {
            assert!(Project::from_tamus(&bytes[..n]).is_err());
        }
        for i in [8, 12, 16, HEADER + 1, bytes.len() - 1] {
            let mut corrupted = bytes.clone();
            corrupted[i] ^= 1;
            assert!(Project::from_tamus(&corrupted).is_err());
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Ранняя модель.tamus");
        std::fs::write(&path, p.tamus(0).unwrap()).unwrap();
        let (imported, binding) = WorkingCopy::open(&path).unwrap();
        assert!(binding.is_none());
        assert_eq!(imported.models.len(), 1);
    }
}
