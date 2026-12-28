use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, NaiveDate, Utc};
use std::cmp::Ordering;

// Do not let a few concatenations of large cells expand without limit.
const MAX_TEXT: usize = 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Number(f64),
    Text(String),
    Date(DateTime<Utc>),
}

impl Value {
    pub fn as_text(&self) -> String {
        match self {
            Self::Number(v) if *v == 0. => "0".into(),
            Self::Number(v) => {
                // Relational values stay at full precision. Only the text
                // representation follows Eval's decimal formatting, keeping
                // leading zeroes for tiny magnitudes.
                let places = if v.abs() < 0.1 {
                    (2. - v.abs().log10().floor()).clamp(3., 326.) as usize
                } else {
                    3
                };
                let formatted = format!("{v:.places$}");
                formatted.trim_end_matches('0').trim_end_matches('.').into()
            }
            Self::Text(s) => s.clone(),
            Self::Null => String::new(),
            Self::Date(d) => d.format("%d.%m.%Y").to_string(),
        }
    }
    pub(crate) fn text(s: String) -> Result<Self> {
        ensure!(s.len() <= MAX_TEXT, "Результат формулы длиннее одного МиБ");
        Ok(Self::Text(s))
    }
    pub(crate) fn append(s: &mut String, item: &str) -> Result<()> {
        ensure!(
            s.len().saturating_add(item.len()) <= MAX_TEXT,
            "Результат формулы длиннее одного МиБ"
        );
        s.push_str(item);
        Ok(())
    }
    pub(crate) fn date(text: &str) -> Result<Self> {
        if let Ok(date) = NaiveDate::parse_from_str(text, "%Y-%m-%d")
            .or_else(|_| NaiveDate::parse_from_str(text, "%d.%m.%Y"))
        {
            return Ok(Self::Date(date.and_hms_opt(0, 0, 0).unwrap().and_utc()));
        }
        ensure!(
            crate::dates::exact_millis(text),
            "Формула даты требует точности до миллисекунд"
        );
        let stamp = crate::dates::instant(text).context("Не удалось прочитать дату в формуле")?;
        Ok(Self::Date(stamp.to_utc()))
    }
    pub(crate) fn number(n: f64) -> Result<Self> {
        ensure!(
            n.is_finite(),
            "Результат вычисления за допустимыми пределами"
        );
        Ok(Self::Number(n))
    }
    pub(super) fn flag(v: bool) -> Self {
        Self::Number(if v { 1. } else { 0. })
    }
    pub(super) fn truth(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Text(t) => !t.is_empty(),
            Self::Date(_) => true,
            Self::Number(n) => *n != 0.,
        }
    }
    pub fn as_number(&self) -> Result<f64> {
        let v = match self {
            Self::Null => 0.,
            Self::Number(n) => *n,
            Self::Date(date) => date.timestamp_millis() as f64,
            Self::Text(t) => t
                .trim()
                .replace(',', ".")
                .parse::<f64>()
                .context("Не удалось преобразовать строку в число")?,
        };
        ensure!(v.is_finite(), "Ожидалось конечное число");
        Ok(v)
    }
    pub(super) fn cell(&self, kind: &str) -> Result<String> {
        if matches!(self, Self::Null) {
            return Ok(String::new());
        }
        match kind {
            "Text" | "HTMLText" => Ok(self.as_text()),
            "Boolean" => Ok(if self.truth() { "1" } else { "0" }.into()),
            "Long" => {
                let x = self.as_number()?;
                ensure!(
                    x >= i64::MIN as f64 && x < i64::MAX as f64,
                    "Число не помещается в целое поле"
                );
                Ok((x as i64).to_string())
            }
            "Double" | "Price" | "Currency" => Ok(self.as_number()?.to_string()),
            "Date" => {
                let date = match self {
                    Self::Date(d) => *d,
                    Self::Text(t) => return Ok(t.clone()),
                    _ => DateTime::from_timestamp_millis(self.as_number()? as i64)
                        .context("Дата вне диапазона")?,
                };
                Ok(date.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
            }
            _ => bail!("Тип «{kind}» не поддерживает вычисления"),
        }
    }
    fn compare(&self, other: &Self) -> Result<Ordering> {
        Ok(match (self, other) {
            (Self::Text(a), Self::Text(b)) => a.encode_utf16().cmp(b.encode_utf16()),
            (Self::Date(a), Self::Date(b)) => a.cmp(b),
            _ => self
                .as_number()?
                .partial_cmp(&other.as_number()?)
                .context("Несравнимые значения")?,
        })
    }
    pub(super) fn binary(self, op: &str, b: Self) -> Result<Self> {
        match op {
            "+" if matches!(self, Self::Text(_)) || matches!(b, Self::Text(_)) => {
                let mut out = self.as_text();
                Self::append(&mut out, &b.as_text())?;
                Self::text(out)
            }
            "=" => Ok(Self::flag(self == b)),
            "!=" | "<>" => Ok(Self::flag(self != b)),
            "<" => Ok(Self::flag(self.compare(&b)?.is_lt())),
            "<=" | "=<" => Ok(Self::flag(self.compare(&b)?.is_le())),
            ">" => Ok(Self::flag(self.compare(&b)?.is_gt())),
            ">=" | "=>" => Ok(Self::flag(self.compare(&b)?.is_ge())),
            "&" => Ok(Self::flag(self.truth() && b.truth())),
            "|" => Ok(Self::flag(self.truth() || b.truth())),
            _ => {
                let (x, y) = (self.as_number()?, b.as_number()?);
                Self::number(match op {
                    "+" => x + y,
                    "-" => x - y,
                    "*" => x * y,
                    "/" => {
                        ensure!(y != 0., "Деление на ноль");
                        x / y
                    }
                    "^" => x.powf(y),
                    _ => bail!("Неизвестный оператор {op}"),
                })
            }
        }
    }
}
pub(super) fn accepts(name: &str, n: usize) -> Option<bool> {
    Some(match name {
        "NOW" | "RANDOM" => n == 0,
        "ABS" | "ROUND" | "CEIL" | "FLOOR" | "LENGTH" | "SQRT" | "SIN" | "COS" | "TAN" | "ASIN"
        | "ACOS" | "ATAN" | "SINH" | "COSH" | "TANH" | "LOG" | "LOG10" | "LOG1P" | "EXP"
        | "EXPM1" | "RINT" | "SIGNUM" | "TODEGREES" | "TORADIANS" | "CBRT" | "NEXTUP"
        | "NEXTDOWN" | "ULP" | "GETEXPONENT" => n == 1,
        "NUMBER" | "N" | "STRING" | "S" => (1..=2).contains(&n),
        "POW" | "HYPOT" | "ATAN2" | "COPYSIGN" | "NEXTAFTER" | "IEEEREMAINDER" => n == 2,
        "SUBSTRING" | "FMA" | "CLAMP" => n == 3,
        "MAX" | "MIN" => true,
        _ => return None,
    })
}
pub(super) fn validate_function(name: &str, n: usize) -> Result<()> {
    let count =
        accepts(name, n).ok_or_else(|| anyhow::anyhow!("Функция {name} не поддерживается"))?;
    ensure!(count, "Неверное число параметров {name} ({n})");
    Ok(())
}
// StandardFunctions.STRING(number, separator) uses Double.toString,
// independently of the shorter display format used by STRING(number).
fn java_double(n: f64) -> String {
    if n == 0. || (1e-3..1e7).contains(&n.abs()) {
        return format!("{n:?}");
    }
    let short = format!("{n:E}");
    if short.contains('.') {
        short
    } else {
        format!("{n:.1E}")
    }
}

// IEEE remainder uses the nearest integer quotient with ties to even.
// Forming x/y directly can overflow or lose all of the low bits. Reduce
// with fmod first. Compare complementary distances without halving a
// subnormal divisor. At a tie modulo 2*y identifies odd quotients.
fn ieee_remainder(x: f64, y: f64) -> Result<f64> {
    let d = y.abs();
    ensure!(d != 0., "Деление на ноль в IEEEREMAINDER");
    let r = x.abs() % d;
    let other = d - r;
    let result = if r > other || r == other && x.abs() % (d + d) >= d {
        -other
    } else {
        r
    };
    Ok(if x.is_sign_negative() {
        -result
    } else {
        result
    })
}

pub(super) fn call(name: &str, args: &[Value]) -> Result<Value> {
    validate_function(name, args.len())?;
    let x = || args[0].as_number();
    let y = || args[1].as_number();
    Ok(match name {
        "NOW" => Value::Date(Utc::now()),
        "RANDOM" => Value::Number(fastrand::f64()),
        "NUMBER" | "N" if args.len() == 2 => {
            let Value::Text(sep) = &args[1] else {
                bail!("Разделитель NUMBER должен быть строкой")
            };
            ensure!(sep.encode_utf16().count() == 1, "Нужен один разделитель");
            let separator = sep.chars().next().unwrap();
            let digits = args[0]
                .as_text()
                .chars()
                .filter_map(|c| {
                    if c.is_ascii_digit() {
                        Some(c)
                    } else if c == separator {
                        Some('.')
                    } else {
                        None
                    }
                })
                .collect::<String>();
            Value::number(digits.parse().context("Неверное число")?)?
        }
        "STRING" | "S" if args.len() == 2 => {
            let s = args[1].as_text();
            let n = x()?;
            Value::text(java_double(n).replace('.', &s))?
        }
        "STRING" | "S" => Value::text(args[0].as_text())?,
        "LENGTH" => Value::Number(args[0].as_text().encode_utf16().count() as f64),
        "SUBSTRING" => {
            let utf16: Vec<_> = args[0].as_text().encode_utf16().collect();
            let start = y()?;
            let end = args[2].as_number()?;
            ensure!(
                start >= 0. && end >= start && end <= utf16.len() as f64,
                "Диапазон SUBSTRING выходит за границы строки"
            );
            Value::text(
                String::from_utf16(&utf16[start as usize..end as usize])
                    .context("Граница внутри символа")?,
            )?
        }
        "MAX" | "MIN" => {
            let mut numbers = args.iter().map(Value::as_number);
            let mut result = numbers.next().transpose()?.unwrap_or(0.);
            for n in numbers {
                result = if name == "MAX" {
                    result.max(n?)
                } else {
                    result.min(n?)
                };
            }
            Value::number(result)?
        }
        _ => {
            let v = x()?;
            Value::number(match name {
                "NUMBER" | "N" => v,
                "ABS" => v.abs(),
                "CEIL" => v.ceil(),
                "FLOOR" => v.floor(),
                "SQRT" => v.sqrt(),
                "ROUND" => {
                    let value = if v.fract() == -0.5 {
                        v.ceil()
                    } else {
                        v.round()
                    };
                    // java.lang.Math.round returns a long, including saturation.
                    (value as i64) as f64
                }
                "RINT" => v.round_ties_even(),
                "SIN" => v.sin(),
                "COS" => v.cos(),
                "TAN" => v.tan(),
                "ASIN" => v.asin(),
                "ACOS" => v.acos(),
                "ATAN" => v.atan(),
                "SINH" => v.sinh(),
                "COSH" => v.cosh(),
                "TANH" => v.tanh(),
                "ATAN2" => v.atan2(y()?),
                "POW" => v.powf(y()?),
                "HYPOT" => v.hypot(y()?),
                "TODEGREES" => v.to_degrees(),
                "TORADIANS" => v.to_radians(),
                "EXP" => v.exp(),
                "EXPM1" => v.exp_m1(),
                "LOG" => v.ln(),
                "LOG10" => v.log10(),
                "LOG1P" => v.ln_1p(),
                "SIGNUM" => {
                    if v == 0. {
                        0.
                    } else {
                        v.signum()
                    }
                }
                "CBRT" => v.cbrt(),
                "COPYSIGN" => v.copysign(y()?),
                "FMA" => v.mul_add(y()?, args[2].as_number()?),
                "CLAMP" => {
                    let low = y()?;
                    let high = args[2].as_number()?;
                    ensure!(low <= high, "Обратный интервал CLAMP");
                    v.clamp(low, high)
                }
                "NEXTUP" => v.next_up(),
                "NEXTDOWN" => v.next_down(),
                "NEXTAFTER" => {
                    let b = y()?;
                    if b > v {
                        v.next_up()
                    } else if b < v {
                        v.next_down()
                    } else {
                        b
                    }
                }
                "ULP" => {
                    if v.abs() == f64::MAX {
                        v.abs() - v.abs().next_down()
                    } else {
                        v.abs().next_up() - v.abs()
                    }
                }
                "GETEXPONENT" => f64::from(((v.to_bits() >> 52) & 0x7ff) as i32 - 1023),
                "IEEEREMAINDER" => ieee_remainder(v, y()?)?,
                _ => bail!("Неизвестная функция {name}"),
            })?
        }
    })
}
