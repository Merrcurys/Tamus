//! Pre-2.0 Ramus stored each diagram in an offset-hex byte stream.
//! Decode it in memory only. Do not execute data from report/script streams.
use crate::{
    Id, Point, Rect,
    model::{Font, Note},
};
use anyhow::{Context, Result, bail, ensure};
use std::collections::BTreeMap;

pub(crate) fn decode_hex(s: &str) -> Result<Vec<u8>> {
    ensure!(
        s.len().is_multiple_of(2) && s.is_ascii(),
        "Неверная длина двоичных данных"
    );
    (0..s.len())
        .step_by(2)
        .map(|i| Ok(u8::from_str_radix(&s[i..i + 2], 16)? ^ 0x80))
        .collect()
}

#[derive(Default)]
pub(crate) struct Route {
    pub points: Vec<Point>,
    pub label: Option<Rect>,
    pub leader: bool,
    pub leader_at: f64,
    pub transparent: bool,
}

#[derive(Default)]
struct Stream {
    bytes: Vec<u8>,
    at: usize,
    ordinates: Vec<f64>,
    fonts: Vec<Font>,
    colors: Vec<u32>,
}
impl Stream {
    fn new(raw: &str) -> Result<Self> {
        Ok(Self {
            bytes: decode_hex(raw)?,
            ..Self::default()
        })
    }
    fn take(&mut self, len: usize) -> Result<&[u8]> {
        let start = self.at;
        self.at = self.at.checked_add(len).context("Переполнение размера")?;
        self.bytes
            .get(start..self.at)
            .context("Оборванный поток Ramus")
    }
    fn flag(&mut self) -> Result<bool> {
        Ok(self.take(1)?[0] != 0)
    }
    fn int(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into()?))
    }
    fn count(&mut self) -> Result<usize> {
        let v = self.int()?;
        ensure!(
            (0..=1_000_000).contains(&v),
            "Недопустимый размер списка {v}"
        );
        Ok(v as usize)
    }
    fn float(&mut self) -> Result<f64> {
        let f = f64::from_le_bytes(self.take(8)?.try_into()?);
        ensure!(f.is_finite() && f.abs() < 1e7, "Недопустимая координата");
        Ok(f)
    }
    fn text(&mut self) -> Result<String> {
        let n = self.int()?;
        if n == -1 {
            return Ok(String::new());
        }
        Ok(std::str::from_utf8(self.take(n.try_into()?)?)?.to_owned())
    }
    fn id(&mut self) -> Result<Id> {
        Ok(match self.int()? {
            0 => Id::from(self.int()?),
            1 => Id::from_le_bytes(self.take(8)?.try_into()?),
            n if n < 0 => -1,
            v => bail!("Неизвестный тип ссылки: {v}"),
        })
    }
    fn coord(&mut self) -> Result<f64> {
        if self.flag()? {
            self.int()?;
            let value = self.float()?;
            self.ordinates.push(value);
            Ok(value)
        } else {
            let i = self.count()?;
            self.ordinates.get(i).copied().context("Нет общей ординаты")
        }
    }
    fn rect(&mut self) -> Result<Rect> {
        Ok(Rect::new(
            self.float()?,
            self.float()?,
            self.float()?,
            self.float()?,
        ))
    }
    fn font(&mut self) -> Result<Font> {
        if self.flag()? {
            return Ok(Font::default());
        }
        if self.flag()? {
            let font = Font {
                name: self.text()?,
                size: self.int()?.clamp(1, 300),
                style: self.int()?,
            };
            self.fonts.push(font.clone());
            Ok(font)
        } else {
            let i = self.count()?;
            self.fonts.get(i).cloned().context("Отсутствует шрифт")
        }
    }
    fn color(&mut self) -> Result<u32> {
        if self.flag()? {
            let mut color = 0;
            for _ in 0..3 {
                color = (color << 8) | (self.int()? as u32 & 255)
            }
            self.colors.push(color);
            Ok(color)
        } else {
            let i = self.count()?;
            self.colors.get(i).copied().context("Отсутствует цвет")
        }
    }
    fn route(&mut self) -> Result<(Id, Route)> {
        self.text()?;
        self.text()?;
        let mut r = Route {
            leader: self.flag()?,
            ..Default::default()
        };
        for _ in 0..self.count()? {
            r.points.push(Point::new(self.coord()?, self.coord()?));
            self.int()?;
            self.int()?;
            if self.id()? >= 0 {
                self.int()?;
            }
        }
        let id = self.id()?;
        if !self.flag()? {
            r.label = Some(self.rect()?);
            r.transparent = self.flag()?;
            if r.leader {
                r.leader_at = self.float()?;
            }
        }
        Ok((id, r))
    }
}

pub(crate) fn page(raw: &str, routes: &mut BTreeMap<Id, Route>) -> Result<Vec<Note>> {
    if raw.is_empty() || raw == "83808080" {
        return Ok(vec![]);
    }
    let mut s = Stream::new(raw)?;
    let v = s.int()?;
    if v >= 3 {
        return Ok(vec![]);
    }
    if v == 1 {
        for _ in 0..s.count()? {
            let (id, r) = s.route()?;
            routes.insert(id, r);
        }
    }
    let mut notes = Vec::new();
    if s.at < s.bytes.len() {
        for _ in 0..s.count()? {
            notes.push(Note {
                font: s.font()?,
                color: s.color()?,
                rect: s.rect()?,
                text: s.text()?,
            });
        }
    }
    Ok(notes)
}

pub(crate) fn style(raw: &str) -> Result<(f64, String, Font, u32)> {
    let mut s = Stream::new(raw)?;
    let mut width = 1.;
    let mut dash = Vec::new();
    if s.flag()? {
        width = s.float()?;
        s.int()?;
        s.int()?;
        s.float()?;
        s.float()?;
        for _ in 0..s.int()? {
            dash.push(s.float()?.to_string());
        }
    } else {
        s.int()?;
    }
    Ok((width, dash.join(","), s.font()?, s.color()?))
}

#[cfg(test)]
mod tests {
    #[test]
    fn rejects_partial_records() {
        for raw in ["FF", "81808080", "81808080818080807F7F7F7F", "λ", "000"] {
            assert!(super::page(raw, &mut Default::default()).is_err())
        }
    }
}
