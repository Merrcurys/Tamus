//! Conversions used by Ramus EObject, basic numeric and UTF-16 operations.
use super::runtime::{Val, numeric};
use crate::formula::Value;
use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, Datelike, Timelike, Utc};
fn one(args: &[Val]) -> Result<&Val> {
    ensure!(args.len() == 1, "Нужен один параметр");
    Ok(&args[0])
}
pub(super) fn builtin(name: &str, args: &[Val]) -> Result<Val> {
    if name == "parseInt" {
        ensure!(
            (1..=2).contains(&args.len()),
            "parseInt принимает один или два параметра"
        );
        let base = if args.len() == 2 {
            args[1].number()? as u32
        } else {
            10
        };
        ensure!((2..=36).contains(&base), "Неверное основание счисления");
        let s = args[0].string()?;
        let s = s.trim_start();
        let digits = s.strip_prefix(['+', '-']).unwrap_or(s);
        let digits = if base == 16 {
            digits
                .strip_prefix("0x")
                .or_else(|| digits.strip_prefix("0X"))
                .unwrap_or(digits)
        } else {
            digits
        };
        let end = digits
            .find(|c: char| !c.is_digit(base))
            .unwrap_or(digits.len());
        let n = u64::from_str_radix(&digits[..end], base)? as f64;
        return numeric(if s.starts_with('-') { -n } else { n });
    }
    let v = one(args)?;
    match name {
        "Boolean" => Ok(Val::Bool(v.truth())),
        "Number" | "parseFloat" => numeric(v.number()?),
        "String" => Val::text(v.string()?),
        "isFinite" => Ok(Val::Bool(v.number().is_ok())),
        "isNaN" => Ok(Val::Bool(v.number().is_err())),
        _ => bail!("Недоступная функция {name}"),
    }
}
fn math(name: &str, args: &[Val]) -> Result<Val> {
    use std::f64::consts;
    match name {
        "PI" | "E" | "LN2" | "LN10" | "SQRT2" => {
            ensure!(args.is_empty(), "Лишний параметр");
            numeric(match name {
                "PI" => consts::PI,
                "E" => consts::E,
                "LN2" => consts::LN_2,
                "LN10" => consts::LN_10,
                _ => consts::SQRT_2,
            })
        }
        "min" | "max" | "hypot" => {
            let mut numbers = args.iter().map(Val::number);
            let mut result = numbers.next().context("Укажите хотя бы одно число")??;
            if name == "hypot" {
                result = result.abs();
            }
            for v in numbers {
                result = match name {
                    "min" => result.min(v?),
                    "max" => result.max(v?),
                    _ => result.hypot(v?),
                };
            }
            numeric(result)
        }
        "pow" | "atan2" => {
            ensure!(args.len() == 2, "Нужны два параметра");
            let (x, y) = (args[0].number()?, args[1].number()?);
            numeric(if name == "pow" { x.powf(y) } else { x.atan2(y) })
        }
        _ => {
            let x = one(args)?.number()?;
            numeric(match name {
                "abs" => x.abs(),
                "round" => {
                    if x - x.floor() >= 0.5 {
                        x.ceil()
                    } else {
                        x.floor()
                    }
                }
                "floor" => x.floor(),
                "ceil" => x.ceil(),
                "sqrt" => x.sqrt(),
                "cbrt" => x.cbrt(),
                "trunc" => x.trunc(),
                "exp" => x.exp(),
                "log" => x.ln(),
                "log10" => x.log10(),
                "log2" => x.log2(),
                "sin" => x.sin(),
                "cos" => x.cos(),
                "tan" => x.tan(),
                "asin" => x.asin(),
                "acos" => x.acos(),
                "atan" => x.atan(),
                "sign" => {
                    if x == 0. {
                        0.
                    } else {
                        x.signum()
                    }
                }
                _ => bail!("Не поддерживается Math.{name}"),
            })
        }
    }
}
fn date(v: &Val) -> Result<DateTime<Utc>> {
    match v {
        Val::Date(d) => Ok(*d),
        Val::Number(_) | Val::ElementId(_) => DateTime::from_timestamp_millis(v.number()? as i64)
            .context("Дата за допустимыми пределами"),
        Val::Text(s) => {
            let Value::Date(d) = Value::date(s)? else {
                unreachable!()
            };
            Ok(d)
        }
        _ => bail!("Ожидается дата"),
    }
}
pub(super) fn at(s: &str, i: usize) -> Result<Val> {
    let Some(c) = s.encode_utf16().nth(i) else {
        return Ok(Val::Null);
    };
    Val::text(String::from_utf16(&[c]).context("Индекс внутри составного символа")?)
}
pub(super) fn member(v: &Val, name: &str, args: &[Val]) -> Result<Val> {
    if let Val::Math = v {
        return math(name, args);
    }
    if args.is_empty() {
        match name {
            "doubleValue" | "numberValue" => return numeric(v.number()?),
            "intValue" => return numeric(v.number()? as i32 as f64),
            "longValue" => return numeric(v.number()? as i64 as f64),
            "booleanValue" => return Ok(Val::Bool(v.truth())),
            "isString" => return Ok(Val::Bool(matches!(v, Val::Text(_)))),
            "stringValue" => {
                return Val::text(match v {
                    Val::Number(n) => Value::Number(*n).as_text(),
                    _ => v.string()?,
                });
            }
            "toString" => return Val::text(v.string()?),
            "dateValue" => return Ok(Val::Date(date(v)?)),
            "valueOf" | "getValue" => {
                return if let Val::Date(d) = v {
                    numeric(d.timestamp_millis() as f64)
                } else {
                    Ok(v.clone())
                };
            }
            _ => {}
        }
        if let Val::Date(d) = v {
            return numeric(match name {
                "getTime" => d.timestamp_millis() as f64,
                "getYear" => (d.year() - 1900) as f64,
                "getFullYear" | "getUTCFullYear" => d.year() as f64,
                "getMonth" | "getUTCMonth" => d.month0() as f64,
                "getDate" | "getUTCDate" => d.day() as f64,
                "getDay" | "getUTCDay" => d.weekday().num_days_from_sunday() as f64,
                "getHours" | "getUTCHours" => d.hour() as f64,
                "getMinutes" | "getUTCMinutes" => d.minute() as f64,
                "getSeconds" | "getUTCSeconds" => d.second() as f64,
                "getMilliseconds" | "getUTCMilliseconds" => d.timestamp_subsec_millis() as f64,
                // Both local and UTC components are evaluated in the same fixed zone.
                "getTimezoneOffset" => 0.,
                "toUTCString" => {
                    return Val::text(d.format("%a, %d %b %Y %H:%M:%S GMT").to_string());
                }
                "toJSON" | "toISOString" => {
                    return Val::text(d.to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
                }
                _ => bail!("Не поддерживается свойство даты {name}"),
            });
        }
    }
    if matches!(v, Val::Number(_) | Val::ElementId(_)) && matches!(name, "toFixed" | "toPrecision")
    {
        let n = v.number()?;
        ensure!(args.len() <= 1, "Лишний параметр");
        let p = args.first().map(Val::number).transpose()?.unwrap_or(0.);
        ensure!(
            (0.0..=100.0).contains(&p),
            "Точность должна быть от 0 до 100"
        );
        let p = p as usize;
        if name == "toFixed" {
            return Val::text(format!("{n:.p$}"));
        }
        if args.is_empty() {
            return Val::text(v.string()?);
        }
        ensure!(p > 0, "Точность должна быть положительной");
        let exponent = if n == 0. {
            0
        } else {
            n.abs().log10().floor() as i32
        };
        return if exponent < -6 || exponent >= p as i32 {
            let formatted = format!("{n:.digits$e}", digits = p - 1);
            let (base, e) = formatted.split_once('e').context("Неверное число")?;
            Val::text(format!("{base}e{:+}", e.parse::<i32>()?))
        } else {
            Val::text(format!(
                "{n:.digits$}",
                digits = (p as i32 - exponent - 1) as usize
            ))
        };
    }
    if let Val::List(list) = v {
        match name {
            "length" | "size" if args.is_empty() => return numeric(list.len() as f64),
            "isEmpty" if args.is_empty() => return Ok(Val::Bool(list.is_empty())),
            "get" => {
                let x = one(args)?.number()?;
                ensure!(x >= 0. && x.fract() == 0., "Недопустимый индекс");
                return Ok(list.get(x as usize).cloned().unwrap_or(Val::Null));
            }
            "indexOf" | "lastIndexOf" => {
                let key = one(args)?;
                let matches = |v: &Val| v.same(key, true);
                let found = if name == "indexOf" {
                    list.iter().position(matches)
                } else {
                    list.iter().rposition(matches)
                };
                return numeric(found.map_or(-1., |i| i as f64));
            }
            "join" if args.len() <= 1 => {
                let sep = args
                    .first()
                    .map(Val::string)
                    .transpose()?
                    .unwrap_or_else(|| ",".into());
                let mut s = String::new();
                for (i, item) in list.iter().enumerate() {
                    if i > 0 {
                        Value::append(&mut s, &sep)?;
                    }
                    Value::append(&mut s, &item.string()?)?;
                }
                return Val::text(s);
            }
            _ => bail!("Не поддерживается свойство массива {name}"),
        }
    }
    ensure!(
        matches!(v, Val::Text(_)),
        "Не поддерживается свойство {name}"
    );
    strings(&v.string()?, name, args)
}
fn strings(s: &str, name: &str, args: &[Val]) -> Result<Val> {
    let len = || s.encode_utf16().count();
    match (name, args) {
        ("length", []) => numeric(len() as f64),
        ("toUpperCase", []) => Val::text(s.to_uppercase()),
        ("toLowerCase", []) => Val::text(s.to_lowercase()),
        ("trim", []) => Val::text(s.trim()),
        ("trimStart", []) => Val::text(s.trim_start()),
        ("trimEnd", []) => Val::text(s.trim_end()),
        ("startsWith", [v]) => Ok(Val::Bool(s.starts_with(&v.string()?))),
        ("endsWith", [v]) => Ok(Val::Bool(s.ends_with(&v.string()?))),
        ("includes", [v]) => Ok(Val::Bool(s.contains(&v.string()?))),
        ("indexOf" | "lastIndexOf", [v]) => {
            let x = v.string()?;
            let pos = if name == "indexOf" {
                s.find(&x)
            } else {
                s.rfind(&x)
            };
            numeric(pos.map_or(-1., |i| s[..i].encode_utf16().count() as f64))
        }
        ("concat", more) => {
            let mut out = s.to_string();
            for v in more {
                Value::append(&mut out, &v.string()?)?;
            }
            Val::text(out)
        }
        ("replace", [a, b]) => {
            let b = b.string()?;
            ensure!(!b.contains('$'), "Шаблоны замены строк не поддерживаются");
            Val::text(s.replacen(&a.string()?, &b, 1))
        }
        ("split", [sep]) => {
            let sep = sep.string()?;
            let list = if sep.is_empty() {
                ensure!(len() <= 4096, "Слишком много частей");
                s.chars()
                    .map(|c| Val::text(c.to_string()))
                    .collect::<Result<Vec<_>>>()?
            } else {
                let v = s
                    .split(&sep)
                    .take(4097)
                    .map(Val::text)
                    .collect::<Result<Vec<_>>>()?;
                ensure!(v.len() <= 4096, "Слишком много частей");
                v
            };
            Ok(Val::List(list.into()))
        }
        ("charAt" | "charCodeAt", [n]) => {
            let i = n.number()?.trunc();
            if name == "charAt" {
                return match if i < 0. {
                    Val::Null
                } else {
                    at(s, i as usize)?
                } {
                    Val::Null => Val::text(""),
                    other => Ok(other),
                };
            }
            ensure!(i >= 0., "Отрицательный индекс");
            numeric(
                s.encode_utf16()
                    .nth(i as usize)
                    .context("Индекс за пределами строки")? as f64,
            )
        }
        ("substring" | "substr" | "slice", v) if v.len() <= 2 => {
            let utf = s.encode_utf16().collect::<Vec<_>>();
            let n = utf.len() as i64;
            let position = |p: i64| {
                if p < 0 && name != "substring" {
                    n.saturating_add(p).max(0)
                } else {
                    p.clamp(0, n)
                }
            };
            let mut start = position(v.first().map(Val::number).transpose()?.unwrap_or(0.) as i64);
            let mut end = if let Some(value) = v.get(1) {
                let j = value.number()? as i64;
                if name == "substr" {
                    start.saturating_add(j.max(0)).min(n)
                } else {
                    position(j)
                }
            } else {
                n
            };
            if end < start {
                if name == "substring" {
                    std::mem::swap(&mut start, &mut end);
                } else {
                    end = start;
                }
            }
            Val::text(
                String::from_utf16(&utf[start as usize..end as usize])
                    .context("Граница фрагмента внутри составного символа")?,
            )
        }
        _ => bail!("Недопустимый вызов {name}"),
    }
}
