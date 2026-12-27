use std::{fs, io::Read, process::Command};
use tamus::{
    Project, printing,
    render::batch::{Batch, Format},
};
use tempfile::tempdir;
use zip::ZipArchive;

fn verify_emf(data: &[u8]) {
    let word = |offset: usize| u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap());
    assert_eq!(word(0), 1);
    assert_eq!(word(4), 108);
    assert_eq!(word(40), 0x464d4520);
    assert_eq!(word(48) as usize, data.len());
    let mut at = 0;
    let mut records = vec![];
    while at < data.len() {
        let n = word(at + 4) as usize;
        assert!(n >= 8 && n.is_multiple_of(4));
        records.push(word(at));
        at += n;
    }
    assert_eq!(at, data.len());
    assert_eq!(records.len(), word(52) as usize);
    assert_eq!(records.last(), Some(&14));
    assert!(records.contains(&5) && records.contains(&62));
    assert!(!records.contains(&81), "Unexpected bitmap");
}

#[test]
fn export_all_five_ramus_image_formats_with_real_sizes_and_original_sheet_numbers() {
    let p = Project::demo();
    let m = &p.models[0];
    let ids = printing::sheets(m).into_iter().map(|n| n.id).collect();
    let dir = tempdir().unwrap();
    for format in Format::ALL {
        let batch = Batch::new(m, &ids, format, 799).unwrap();
        assert_eq!(batch.images().len(), 2);
        let path = dir.path().join(format!("{}.zip", format.extension()));
        let mut steps = vec![];
        batch
            .write(m, &path, |i, total| {
                steps.push((i, total));
                true
            })
            .unwrap();
        assert_eq!(steps, vec![(0, 2), (1, 2), (2, 2)]);
        let mut archive = ZipArchive::new(fs::File::open(&path).unwrap()).unwrap();
        assert_eq!(archive.len(), 2);
        for (i, key) in ["01_A-0", "02_A0"].iter().enumerate() {
            let mut file = archive.by_index(i).unwrap();
            assert_eq!(file.name(), format!("{key}.{}", format.extension()));
            let mut bytes = vec![];
            file.read_to_end(&mut bytes).unwrap();
            let h = batch.images()[i].height;
            match format {
                Format::Emf => verify_emf(&bytes),
                Format::Svg => {
                    let text = String::from_utf8(bytes).unwrap();
                    let xml = roxmltree::Document::parse(&text).unwrap();
                    let svg = xml.root_element();
                    assert_eq!(svg.attribute("width"), Some("799"));
                    assert_eq!(svg.attribute("height").unwrap().parse::<u32>().unwrap(), h);
                    assert!(text.contains("заказ"));
                }
                _ => {
                    let decoded = image::load_from_memory(&bytes).unwrap();
                    assert_eq!((decoded.width(), decoded.height()), (799, h));
                }
            }
        }
        let existing = fs::read(&path).unwrap();
        assert!(batch.write(m, &path, |_, _| true).is_err());
        assert_eq!(fs::read(&path).unwrap(), existing);
    }
}

#[test]
fn cancelling_at_the_last_image_and_racing_another_export_never_replace_files() {
    let p = Project::demo();
    let m = &p.models[0];
    let ids = printing::sheets(m).into_iter().map(|n| n.id).collect();
    let dir = tempdir().unwrap();
    let batch = Batch::new(m, &ids, Format::Svg, 1600).unwrap();
    for name in ["новая папка", "Копия.zip"] {
        let path = dir.path().join(name);
        assert!(batch.write(m, &path, |i, n| i < n).is_err());
        assert!(!path.exists());
        assert!(
            batch
                .write(m, &path, |i, n| {
                    if i == n {
                        fs::write(&path, "Другие данные").unwrap();
                    }
                    true
                })
                .is_err()
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "Другие данные");
    }
    assert_eq!(dir.path().read_dir().unwrap().count(), 2);
    assert!(Batch::new(m, &Default::default(), Format::Svg, 1600).is_err());
    assert!(Batch::new(m, &ids, Format::Png, 0).is_err());
    assert!(Batch::new(m, &[i64::MAX].into(), Format::Png, 900).is_err());
}

#[test]
fn cli_outputs_a_branch_to_a_new_directory_and_preserves_input() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("Вход.rsf");
    let output = dir.path().join("Листы");
    let bytes = Project::demo().rsf().unwrap();
    fs::write(&input, &bytes).unwrap();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_tamus"))
            .arg("images")
            .arg(&input)
            .arg(&output)
            .args(["--branch", "A0", "--format", "bmp", "--width", "904"])
            .output()
            .unwrap()
    };
    let first = run();
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert_eq!(output.read_dir().unwrap().count(), 1);
    let file = output.join("02_A0.bmp");
    assert_eq!(image::open(&file).unwrap().width(), 904);
    assert!(!run().status.success());
    assert_eq!(fs::read(input).unwrap(), bytes);
}

#[test]
fn path_like_model_letters_cannot_escape_the_image_directory() {
    let mut p = Project::demo();
    p.models[0].letter = "../../NUL:/..\\X".into();
    let m = &p.models[0];
    let batch = Batch::new(m, &[m.root].into(), Format::Svg, 799).unwrap();
    assert!(!batch.images()[0].filename.contains(['/', '\\', ':']));
    assert!(batch.images()[0].filename.starts_with("01_"));
}

#[test]
fn legacy_canvases_match_java_painter_rather_than_the_inaccurate_height_labels() {
    use tamus::render::batch::{Size, WIDTHS};
    let p = Project::demo();
    let m = &p.models[0];
    let page = m.pages[&m.root].blocks[0].id;
    let marked = [page].into();
    let dir = tempdir().unwrap();
    // PIDEF0painter.createImage on the same A4 diagram, Java Ramus 209dd81.
    for ((w, h), vector_h) in WIDTHS
        .into_iter()
        .zip([532, 626, 707, 796, 898, 1108])
        .zip([534, 699, 767, 863, 999, 1199])
    {
        let size = Size::ramus(w).unwrap();
        let batch = Batch::with_size(m, &marked, Format::Png, size).unwrap();
        assert_eq!(batch.images()[0].height, h);
        let path = dir.path().join(w.to_string());
        batch.write(m, &path, |_, _| true).unwrap();
        let image = image::open(path.join("02_A0.png")).unwrap();
        assert_eq!((image.width(), image.height()), (w, h));
        assert!(image.into_rgb8().pixels().any(|pixel| pixel.0 == [0, 0, 0]));
        for f in [Format::Emf, Format::Svg] {
            let b = Batch::with_size(m, &marked, f, size).unwrap();
            assert_eq!(b.images()[0].height, vector_h);
        }
    }
    assert!(Size::ramus(1000).is_err());
}
