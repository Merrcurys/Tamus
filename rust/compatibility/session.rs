//! Ramus Runner restores open tabs from a Java ObjectOutputStream.
//! Fixed descriptors from Ramus 2.0.2 for ArrayList<ActionEvent> containing
//! OpenIDEF0Diagram(OpenDiagram(qualifier, -1)). Like Ramus' IDL importer,
//! use -1 to select the base page irrespective of the project's element IDs.
//! Never deserialize arbitrary Java objects from an input file.
use super::{Database, Project};
use anyhow::Result;

const PATH: &str = "user/gui/session.binary";
const HEADER: &[u8] = b"\xac\xed\x00\x05sr\x00\x13java.util.ArrayListx\x81\xd2\x1d\x99\xc7a\x9d\x03\x00\x01I\x00\x04sizexp\x00\x00\x00\x01w\x04\x00\x00\x00\x01s\
    r\x00*com.ramussoft.gui.common.event.ActionEvent&\xb6]\xd5!\xcc\x1fG\x02\
    \x00\x02L\x00\x03keyt\x00\x12Ljava/lang/String;L\x00\x05valuet\x00\x12Ljava/lang/Object;xpt\x00\x10OpenIDE\
    F0Diagramsr\x00\x1fcom.ramussoft.idef0.OpenDiagram8\xb6\xeb\xeeg\x09\x00L\x02\x00\x02J\x00\x0afu\
    nctionIdL\x00\x09qualifiert\x00 Lcom/ramussoft/common/Qualifier;xp\xff\
    \xff\xff\xff\xff\xff\xff\xffsr\x00\x1ecom.ramussoft.common.Qualifier\xb0e\xd9\x95\xe9\xca\x83[\x02\x00\x05J\x00\x10attributeF\
    orNameZ\x00\x06systemL\x00\x0aattributest\x00\x10Ljava/util/List;L\x00\x04nameq\x00~\x00\x03L\x00\x10systemAttribute\
    sq\x00~\x00\x0bxr\x00\x1bcom.ramussoft.common.Unique\xfc*/\x10\xa5\x0d\xf7O\x02\x00\x01J\x00\x02idxp";
const FIELDS: &[u8] =
    b"\xff\xff\xff\xff\xff\xff\xff\xff\x00sq\x00~\x00\x00\x00\x00\x00\x00w\x04\x00\x00\x00\x00x";
const END: &[u8] = b"sq\x00~\x00\x00\x00\x00\x00\x00w\x04\x00\x00\x00\x00xx";

impl Project {
    pub(super) fn initial_tab(&self, db: &mut Database) -> Result<()> {
        let Some(model) = self.models.first() else {
            return Ok(());
        };
        if let Some(old) = db.file(PATH) {
            // Only refresh our own single-tab layout on rename or model deletion.
            if !generated(old) {
                return Ok(());
            }
        }
        let mut data = HEADER.to_vec();
        data.extend(model.qualifier.to_be_bytes());
        data.extend(FIELDS);
        // Java modified UTF-8 encodes each UTF-16 surrogate separately.
        let mut name = Vec::new();
        for c in model.name.encode_utf16() {
            match c {
                1..=127 => name.push(c as u8),
                0..=2047 => name.extend([0xc0 | (c >> 6) as u8, 0x80 | (c & 63) as u8]),
                _ => name.extend([
                    0xe0 | (c >> 12) as u8,
                    0x80 | ((c >> 6) & 63) as u8,
                    0x80 | (c & 63) as u8,
                ]),
            }
        }
        if let Ok(len) = u16::try_from(name.len()) {
            data.push(0x74); // TC_STRING
            data.extend(len.to_be_bytes());
        } else {
            data.push(0x7c); // TC_LONGSTRING
            data.extend((name.len() as u64).to_be_bytes());
        }
        data.extend(name);
        data.extend(END);
        if db.file(PATH) != Some(&data) {
            db.put_file(PATH, data)?;
        }
        Ok(())
    }
}

fn generated(bytes: &[u8]) -> bool {
    bytes.starts_with(HEADER)
        && bytes
            .get(HEADER.len() + 8..)
            .is_some_and(|tail| tail.starts_with(FIELDS) && tail.ends_with(END))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Notation;
    #[test]
    fn opens_base_page_and_preserves_existing_java_tabs() {
        let p = Project::new("Заказ 📄", Notation::Idef0);
        let mut db = p.to_database().unwrap();
        p.initial_tab(&mut db).unwrap();
        let data = db.file(PATH).unwrap();
        assert_eq!(
            &data[HEADER.len()..HEADER.len() + 8],
            &p.models[0].qualifier.to_be_bytes()
        );
        assert!(data.strip_suffix(END).unwrap().ends_with(
            b"\x74\x00\x11\xd0\x97\xd0\xb0\xd0\xba\xd0\xb0\xd0\xb7 \xed\xa0\xbd\xed\xb3\x84"
        ));
        db.put_file(PATH, b"existing tabs".to_vec()).unwrap();
        p.initial_tab(&mut db).unwrap();
        assert_eq!(db.file(PATH).unwrap(), b"existing tabs");
    }
}
