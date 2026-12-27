//! Data reader for the text written by H2 1.3 SCRIPT. This is deliberately
//! not a SQL engine. Never execute expressions, load files or grant access
//! based on SQL. Preserve column order and NULLs, skipping all passwords.
use super::*;
use chrono::{NaiveDateTime, SecondsFormat, TimeZone};

pub(super) struct Column {
    pub name: String,
    pub kind: &'static str,
    required: bool,
}
pub(super) struct Table {
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Option<String>>>,
}
pub(super) struct Dump {
    pub tables: BTreeMap<String, Table>,
    pub sequences: BTreeMap<String, String>,
}

fn unescape(s: &str) -> Result<String> {
    // H2 writes non-ASCII characters as UTF-16 code units, including
    // surrogate pairs. The SQL string layer has already doubled apostrophes.
    let mut text = Vec::with_capacity(s.len().min(8192));
    let mut it = s.encode_utf16();
    while let Some(c) = it.next() {
        if c != 92 {
            text.push(c);
            continue;
        }
        let esc = it
            .next()
            .context("Незаконченная последовательность STRINGDECODE")?;
        let digits = |c: u16, base| {
            char::from_u32(u32::from(c))
                .and_then(|c| c.to_digit(base))
                .context("Некорректная цифра STRINGDECODE")
        };
        text.push(match esc {
            92 | 34 | 39 => esc,
            98 => 8,
            116 => 9,
            110 => 10,
            102 => 12,
            114 => 13,
            117 | 48..=55 => {
                let (base, take, mut value) = if esc == 117 {
                    (16, 4, 0)
                } else {
                    (8, 2, digits(esc, 8)?)
                };
                for _ in 0..take {
                    value = value * base
                        + digits(it.next().context("Неполный код STRINGDECODE")?, base)?;
                }
                value as u16
            }
            _ => bail!("Неизвестный код STRINGDECODE"),
        });
    }
    String::from_utf16(&text).context("Неверная пара символов UTF-16")
}

struct Input<'a> {
    s: &'a str,
    offset: FixedOffset,
}
impl<'a> Input<'a> {
    fn skip(&mut self) {
        self.s = self.s.trim_start();
    }
    fn eat(&mut self, token: &str) -> bool {
        self.skip();
        if let Some(after) = self.s.strip_prefix(token) {
            self.s = after;
            true
        } else {
            false
        }
    }
    fn need(&mut self, token: &str) -> Result<()> {
        ensure!(self.eat(token), "Ожидается {token}");
        Ok(())
    }
    fn ident(&mut self) -> Result<&'a str> {
        let quoted = self.eat("\"");
        self.skip();
        let size = self
            .s
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        ensure!((1..=128).contains(&size), "Недопустимое имя в выгрузке H2");
        let (word, rest) = self.s.split_at(size);
        self.s = rest;
        if quoted {
            self.need("\"")?;
        }
        Ok(word)
    }
    fn table_name(&mut self) -> Result<String> {
        let first = self.ident()?;
        let name = if first == "PUBLIC" {
            self.need(".")?;
            self.ident()?
        } else {
            first
        };
        Ok(name.to_ascii_lowercase())
    }
    fn quoted(&mut self) -> Result<String> {
        self.need("'")?;
        let mut out = String::new();
        loop {
            let (before, after) = self.s.split_once('\'').context("Строка не закрыта")?;
            out.push_str(before);
            if let Some(rest) = after.strip_prefix('\'') {
                out.push('\'');
                self.s = rest;
            } else {
                self.s = after;
                return Ok(out);
            }
        }
    }
    // Do not decode, intern or log an application password. Even H2's
    // NOPASSWORDS switch only removes credentials of the DBMS itself.
    fn discard_text(&mut self) -> Result<()> {
        let encoded = self.eat("STRINGDECODE");
        if encoded {
            self.need("(")?;
        }
        self.need("'")?;
        loop {
            let (_, rest) = self.s.split_once('\'').context("Строка не закрыта")?;
            self.s = rest;
            if let Some(after) = self.s.strip_prefix('\'') {
                self.s = after;
            } else {
                break;
            }
        }
        if encoded {
            self.need(")")?;
        }
        Ok(())
    }
    fn scalar(&mut self) -> Result<&'a str> {
        self.skip();
        let n = self
            .s
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
            .count();
        ensure!((1..=64).contains(&n), "Ожидается простое значение");
        let (s, rest) = self.s.split_at(n);
        self.s = rest;
        Ok(s)
    }
    fn value(&mut self, column: &Column) -> Result<Option<String>> {
        if self.eat("NULL") {
            ensure!(
                !column.required,
                "В обязательном поле {} нет значения",
                column.name
            );
            return Ok(None);
        }
        if column.name == "PASSWORD" {
            self.discard_text()?;
            return Ok(None);
        }
        let text = match column.kind {
            "CLOB" | "CHAR" => {
                let s = if self.eat("STRINGDECODE") {
                    self.need("(")?;
                    let s = unescape(&self.quoted()?)?;
                    self.need(")")?;
                    s
                } else {
                    self.quoted()?
                };
                ensure!(
                    s.chars().all(storage::xml_char),
                    "В тексте есть управляющий символ, недопустимый в RSF"
                );
                s
            }
            "TIMESTAMP" => {
                self.need("TIMESTAMP")?;
                let s = self.quoted()?;
                let time = NaiveDateTime::parse_from_str(&s, "%Y-%m-%d %H:%M:%S%.f")
                    .context("Неизвестный формат времени H2")?;
                self.offset
                    .from_local_datetime(&time)
                    .single()
                    .context("Неверное время")?
                    .to_utc()
                    .to_rfc3339_opts(SecondsFormat::Millis, true)
            }
            "VARBINARY" => {
                self.need("X")?;
                let hex = self.quoted()?;
                ensure!(
                    hex.bytes().all(|c| c.is_ascii_hexdigit()) && hex.len().is_multiple_of(2),
                    "Неверные двоичные данные H2"
                );
                // TableToXML shifts the signed byte range by 128.
                let bytes = (0..hex.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
                    .collect::<Result<Vec<_>, _>>()?;
                crate::legacy::encode_hex(&bytes)
            }
            "BOOLEAN" => {
                let value = self.scalar()?;
                ensure!(
                    matches!(value, "TRUE" | "FALSE"),
                    "Некорректный логический признак"
                );
                value.into()
            }
            "INTEGER" => self.scalar()?.parse::<i32>()?.to_string(),
            "BIGINT" => self.scalar()?.parse::<i64>()?.to_string(),
            "DOUBLE" => {
                let value = self.scalar()?;
                ensure!(
                    value.parse::<f64>()?.is_finite(),
                    "Неконечное вещественное число"
                );
                value.into()
            }
            _ => bail!("Тип поля H2 не распознан"),
        };
        Ok(Some(text))
    }

    fn columns(&mut self) -> Result<Vec<Column>> {
        self.need("(")?;
        let mut columns = vec![];
        let mut names = BTreeSet::new();
        loop {
            let name = self.ident()?.to_ascii_uppercase();
            ensure!(
                names.insert(name.clone()) && names.len() <= 256,
                "Повтор или лишнее поле {name}"
            );
            let kind = match self.ident()? {
                "INT" | "INTEGER" => "INTEGER",
                "BOOLEAN" => "BOOLEAN",
                "BIGINT" => "BIGINT",
                "DOUBLE" => {
                    self.eat("PRECISION");
                    "DOUBLE"
                }
                "TIMESTAMP" => "TIMESTAMP",
                "TEXT" | "CLOB" => "CLOB",
                "BYTEA" | "VARBINARY" => "VARBINARY",
                "CHAR" => {
                    self.need("(")?;
                    self.scalar()?.parse::<u32>()?;
                    self.need(")")?;
                    "CHAR"
                }
                _ => bail!("Неизвестный тип столбца {name}"),
            };
            if self.eat("DEFAULT") {
                let default = self.scalar()?;
                ensure!(
                    matches!(default, "TRUE" | "FALSE" | "NULL") || default.parse::<i64>().is_ok(),
                    "Неподдерживаемое значение по умолчанию"
                );
            }
            let required = self.eat("NOT NULL");
            columns.push(Column {
                name,
                kind,
                required,
            });
            if self.eat(")") {
                return Ok(columns);
            }
            self.need(",")?;
        }
    }

    fn insert(&mut self, table: &mut Table, budget: &mut usize) -> Result<()> {
        if self.eat("(") {
            for (i, col) in table.columns.iter().enumerate() {
                if i > 0 {
                    self.need(",")?;
                }
                ensure!(
                    self.ident()?.eq_ignore_ascii_case(&col.name),
                    "Ожидается поле {}",
                    col.name
                );
            }
            self.need(")")?;
        }
        self.need("VALUES")?;
        loop {
            self.need("(")?;
            *budget = budget
                .checked_sub(1 + table.columns.len() * 2)
                .context("Слишком большая выгрузка H2")?;
            let mut cells = Vec::with_capacity(table.columns.len());
            for col in &table.columns {
                if !cells.is_empty() {
                    self.need(",")?;
                }
                let v = self.value(col).with_context(|| {
                    format!("Поле {} в записи {}", col.name, table.rows.len() + 1)
                })?;
                cells.push(v);
            }
            self.need(")")?;
            table.rows.push(cells);
            if !self.eat(",") {
                return Ok(());
            }
        }
    }
    fn empty(&mut self) -> bool {
        loop {
            self.skip();
            if !self.eat("--") {
                return self.s.is_empty();
            }
            self.s = self.s.split_once('\n').map_or("", |(_, rest)| rest);
        }
    }

    // Only skip known metadata without a data payload. Never skip
    // arbitrary SQL: an UPDATE, DELETE or partial INSERT would lose data.
    fn ignore(&mut self) -> Result<()> {
        loop {
            self.skip();
            match self.s.chars().next().context("Нет конца оператора")? {
                '\'' => {
                    self.discard_text()?;
                }
                ';' => return Ok(()),
                _ => {
                    let n = self.s.find([';', '\'']).context("Нет конца оператора")?;
                    self.s = &self.s[n..];
                }
            }
        }
    }
}

fn auxiliary(name: &str) -> bool {
    matches!(
        name,
        "glossary"
            | "news"
            | "ramus_qualifiers_log"
            | "ramus_branch_persistent_classes"
            | "ramus_branch_persistent_fields"
    )
}

pub(super) fn read(source: &str, offset: FixedOffset) -> Result<Dump> {
    ensure!(
        source.len() as u64 <= storage::MAX_BYTES,
        "Выгрузка H2 больше 128 МиБ"
    );
    let mut input = Input {
        s: source.trim_start_matches('\u{feff}'),
        offset,
    };
    let mut budget = storage::MAX_NODES as usize;
    let mut dump = Dump {
        tables: BTreeMap::new(),
        sequences: BTreeMap::new(),
    };
    let mut statements = 0;
    while !input.empty() {
        statements += 1;
        ensure!(statements <= 500_000, "Слишком много операторов H2");
        let position = source.len() - input.s.len();
        let mut step = || -> Result<()> {
            if input.eat("CREATE MEMORY TABLE")
                || input.eat("CREATE CACHED TABLE")
                || input.eat("CREATE TABLE")
            {
                let name = input.table_name()?;
                if auxiliary(&name) {
                    input.ignore()?;
                } else {
                    ensure!(
                        dump.tables.len() < 128 && !dump.tables.contains_key(&name),
                        "Лишняя или повторная таблица {name}"
                    );
                    let columns = input.columns().with_context(|| format!("Таблица {name}"))?;
                    dump.tables.insert(
                        name,
                        Table {
                            columns,
                            rows: vec![],
                        },
                    );
                }
            } else if input.eat("CREATE SEQUENCE") {
                let name = input.table_name()?;
                if let Some(key) = name
                    .strip_prefix("ramus_")
                    .filter(|s| matches!(*s, "crosspoint_sequence" | "ordinates__sequence"))
                {
                    input.need("START WITH")?;
                    let n = input.scalar()?.parse::<i64>()?;
                    ensure!(
                        (1..i64::MAX).contains(&n)
                            && dump.sequences.insert(key.into(), n.to_string()).is_none(),
                        "Неверный счётчик {key}"
                    );
                } else {
                    input.ignore()?;
                }
            } else if input.eat("INSERT INTO") {
                let name = input.table_name()?;
                if auxiliary(&name) {
                    input.ignore()?;
                } else {
                    let table = dump
                        .tables
                        .get_mut(&name)
                        .with_context(|| format!("Нет описания таблицы {name}"))?;
                    input
                        .insert(table, &mut budget)
                        .with_context(|| format!("Таблица {name}"))?;
                }
            } else if input.eat("CREATE INDEX")
                || input.eat("CREATE UNIQUE INDEX")
                || input.eat("CREATE USER IF NOT EXISTS")
            {
                input.ignore()?;
            } else if input.eat("ALTER TABLE") {
                input.table_name()?;
                input.need("ADD CONSTRAINT")?;
                input.ignore()?;
            } else {
                bail!(
                    "Нужна текстовая выгрузка H2 1.3 SCRIPT NOPASSWORDS NOSETTINGS без дополнительных команд"
                )
            }
            input.need(";")
        };
        step().with_context(|| format!("Выгрузка H2, оператор {statements}, байт {position}"))?;
    }
    Ok(dump)
}
