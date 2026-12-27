use std::io::{Cursor, Write};
use tamus::Project;
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

pub const NAME: &str = "data/Control/attribute_review_log.xml";

pub fn plugin(p: &Project, kind: &str, value: &str) -> Project {
    let xml = format!(
        r#"<table name="review_log"><fields>
        <field id="0" name="STAGE" type="{kind}"/>
        </fields><data><row><f id="0">{value}</f></row></data></table>"#
    );
    with_xml(p, &xml)
}

pub fn with_xml(p: &Project, xml: &str) -> Project {
    let mut out = ZipWriter::new(Cursor::new(Vec::new()));
    let mut src = ZipArchive::new(Cursor::new(p.rsf().unwrap())).unwrap();
    for i in 0..src.len() {
        let f = src.by_index(i).unwrap();
        if f.name() != NAME {
            out.raw_copy_file(f).unwrap();
        }
    }
    out.start_file(NAME, SimpleFileOptions::default()).unwrap();
    out.write_all(xml.as_bytes()).unwrap();
    Project::from_rsf(&out.finish().unwrap().into_inner()).unwrap()
}
