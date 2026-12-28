//! Ordered sheet export, streamed to a new ZIP or staged next to a fresh
//! directory. The same renderer, paper colours and fonts as single-sheet export.
use super::{Id, Model, export_svg, svg};
use crate::{
    model::{BOTTOM, TOP},
    printing, storage,
};
use anyhow::{Context, Result, bail, ensure};
use std::{collections::BTreeSet, io::Write, path::Path, str::FromStr};
use zip::{ZipWriter, write::SimpleFileOptions};

pub const WIDTHS: [u32; 6] = [799, 904, 1023, 1151, 1299, 1600];

#[derive(Default, Debug, Copy, Clone, PartialEq, Eq)]
pub enum Format {
    #[default]
    Png,
    Jpeg,
    Bmp,
    Svg,
    Emf,
}
impl Format {
    pub const ALL: [Self; 5] = [Self::Png, Self::Jpeg, Self::Bmp, Self::Svg, Self::Emf];
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Bmp => "bmp",
            Self::Svg => "svg",
            Self::Emf => "emf",
        }
    }
}
impl FromStr for Format {
    type Err = String;
    fn from_str(s: &str) -> std::result::Result<Self, String> {
        let ext = s.trim_start_matches('.');
        if ext.eq_ignore_ascii_case("jpeg") {
            return Ok(Self::Jpeg);
        }
        Self::ALL
            .into_iter()
            .find(|f| f.extension().eq_ignore_ascii_case(ext))
            .ok_or_else(|| "Выберите png, jpg, bmp, svg или emf".into())
    }
}

// PIDEF0painter receives the real canvas dimensions from
// ExportToImagesDialog, not the height shown in the legacy combo box.
const LEGACY_HEIGHTS: [u32; 6] = [535, 700, 768, 864, 1000, 1200];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    width: u32,
    canvas: Option<u32>,
}
impl Size {
    pub fn width(width: u32) -> Result<Self> {
        ensure!(
            (128..=8192).contains(&width),
            "Укажите ширину от 128 до 8192 пикселей"
        );
        Ok(Self {
            width,
            canvas: None,
        })
    }
    pub fn ramus(width: u32) -> Result<Self> {
        let i = WIDTHS
            .iter()
            .position(|&n| n == width)
            .context("Для режима Ramus укажите ширину 799, 904, 1023, 1151, 1299 или 1600")?;
        Ok(Self {
            width,
            canvas: Some(LEGACY_HEIGHTS[i]),
        })
    }

    fn dimensions(self, page: &crate::Page, format: Format) -> Result<(u32, f64)> {
        let area = page.area();
        let paper = area.h + (TOP + BOTTOM);
        let width = self.width;
        let (height, scale) = if let Some(h) = self.canvas {
            // The Swing renderer rounds each of the three bands separately.
            // Reproduce that canvas but fit all the content without clipping.
            let k = (f64::from(width - 2) / area.w).min(f64::from(h - 2) / paper);
            let pixels = if matches!(format, Format::Svg | Format::Emf) {
                h - 1
            } else {
                (k * TOP) as u32 + (k * area.h) as u32 + (k * BOTTOM) as u32 + 1
            };
            (pixels, k.min(f64::from(pixels - 1) / paper))
        } else {
            let k = f64::from(width) / area.w;
            ((paper * k).round() as u32, k)
        };
        ensure!(
            height > 0 && u64::from(height) * u64::from(width) <= 50_000_000,
            "Уменьшите ширину изображения"
        );
        Ok((height, scale))
    }

    pub fn scene(self, m: &Model, id: Id, format: Format) -> Result<String> {
        let page = m.pages.get(&id).context("Нет листа для вывода")?;
        let w = self.width;
        let (h, scale) = self.dimensions(page, format)?;
        if self.canvas.is_some() {
            let (sheet, _) = super::display_sheet(m, page, super::SheetStyle::Paper)?;
            let (_, rest) = sheet
                .split_once(" font-family=")
                .context("Не удалось прочитать оформление SVG")?;
            let body = rest
                .strip_suffix("</svg>")
                .context("Неполный рисунок SVG")?;
            Ok(format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}"><rect width="{w}" height="{h}" fill="white"/><g transform="translate(1 1) scale({scale})" font-family={body}</g></svg>"#
            ))
        } else {
            let scene = svg(m, id)?;
            let (header, rest) = scene
                .split_once(" viewBox=")
                .context("Не удалось прочитать размеры SVG")?;
            let (opening, _) = header.split_once(" width=").context("Нет ширины SVG")?;
            Ok(format!(
                "{opening} width=\"{w}\" height=\"{h}\" viewBox={rest}"
            ))
        }
    }
}

#[derive(Clone, Debug)]
pub struct Image {
    pub id: Id,
    pub filename: String,
    pub height: u32,
}
#[derive(Clone, Debug)]
pub struct Batch {
    model: Id,
    size: Size,
    format: Format,
    images: Vec<Image>,
}
fn code(text: &str) -> String {
    text.chars()
        .take(60)
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '.' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim_end_matches('.')
        .to_owned()
}

impl Batch {
    pub fn new(model: &Model, selected: &BTreeSet<Id>, format: Format, width: u32) -> Result<Self> {
        Self::with_size(model, selected, format, Size::width(width)?)
    }
    pub fn with_size(
        model: &Model,
        selected: &BTreeSet<Id>,
        format: Format,
        size: Size,
    ) -> Result<Self> {
        ensure!(!selected.is_empty(), "Отметьте хотя бы один лист");
        let mut images = vec![];
        let pages = printing::sheets(model);
        let digits = pages.len().to_string().len().max(2);
        for (i, node) in pages
            .iter()
            .enumerate()
            .filter(|(_, n)| selected.contains(&n.id))
        {
            let index = i + 1;
            let name = code(&node.code);
            let (height, _) = size
                .dimensions(&model.pages[&node.id], format)
                .with_context(|| format!("Проверьте размер листа {}", node.code))?;
            images.push(Image {
                id: node.id,
                filename: format!("{index:0digits$}_{name}.{}", format.extension()),
                height,
            });
        }
        ensure!(
            images.len() == selected.len(),
            "В списке есть недоступный или пустой лист"
        );
        Ok(Self {
            model: model.root,
            size,
            format,
            images,
        })
    }
    pub fn images(&self) -> &[Image] {
        &self.images
    }

    fn render(&self, m: &Model, image: &Image) -> Result<Vec<u8>> {
        let scene = self.size.scene(m, image.id, self.format)?;
        export_svg(scene, self.format.extension(), 1.)
    }

    /// The callback may decline before the first image or after any sheet,
    /// including the last. Nothing is published until all sheets are ready.
    pub fn write(
        &self,
        model: &Model,
        path: &Path,
        mut progress: impl FnMut(usize, usize) -> bool,
    ) -> Result<()> {
        ensure!(model.root == self.model, "Выберите исходную модель");
        ensure!(!path.try_exists()?, "Выберите новое имя. Путь уже занят");
        let total = self.images.len();
        let mut run = |send: &mut dyn FnMut(&str, &[u8]) -> Result<()>| -> Result<()> {
            if !progress(0, total) {
                bail!("Экспорт отменён");
            }
            for (i, file) in self.images.iter().enumerate() {
                let content = self
                    .render(model, file)
                    .with_context(|| format!("Не удалось вывести {}", file.filename))?;
                send(&file.filename, &content)?;
                if !progress(i + 1, total) {
                    bail!("Экспорт отменён");
                }
            }
            Ok(())
        };
        if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("zip"))
        {
            let mut temp = storage::stage_file(path, &[])?;
            let mut archive = ZipWriter::new(temp.as_file_mut());
            let method = match self.format {
                Format::Png | Format::Jpeg => zip::CompressionMethod::Stored,
                _ => zip::CompressionMethod::Deflated,
            };
            run(&mut |name, bytes| {
                archive.start_file(
                    name,
                    SimpleFileOptions::default().compression_method(method),
                )?;
                archive.write_all(bytes)?;
                Ok(())
            })?;
            archive.finish()?.sync_all()?;
            temp.persist_noclobber(path)
                .context("Не удалось опубликовать ZIP")?;
        } else {
            // Close each staged handle immediately. Large diagrams can
            // have more sheets than the OS limit for simultaneously open files.
            let mut files = vec![];
            run(&mut |name, bytes| {
                let tmp = storage::stage_file(path, bytes)?.into_temp_path();
                files.push((tmp, path.join(name)));
                Ok(())
            })?;
            storage::private_directory_builder()
                .create(path)
                .with_context(|| format!("Не удалось создать новую папку {}", path.display()))?;
            for (i, (tmp, dst)) in files.into_iter().enumerate() {
                tmp.persist_noclobber(&dst).with_context(|| {
                    format!("Записано {i} из {total}. Проверьте {}", dst.display())
                })?;
            }
        }
        Ok(())
    }
}
