//! The currency belongs to the field, not the individual amount.
//! Store numeric values unchanged, including amounts with additional precision.
use super::*;

const SETTINGS: &str = "currency_properties";

/// ISO 4217 codes recognized by java.util.Currency in the reference runtime,
/// including historic codes retained by old Ramus projects.
pub const CODES: &[&str] = &[
    "ADP", "AED", "AFA", "AFN", "ALL", "AMD", "ANG", "AOA", "ARS", "ATS", "AUD", "AWG", "AYM",
    "AZM", "AZN", "BAM", "BBD", "BDT", "BEF", "BGL", "BGN", "BHD", "BIF", "BMD", "BND", "BOB",
    "BOV", "BRL", "BSD", "BTN", "BWP", "BYB", "BYN", "BYR", "BZD", "CAD", "CDF", "CHE", "CHF",
    "CHW", "CLF", "CLP", "CNY", "COP", "COU", "CRC", "CSD", "CUC", "CUP", "CVE", "CYP", "CZK",
    "DEM", "DJF", "DKK", "DOP", "DZD", "EEK", "EGP", "ERN", "ESP", "ETB", "EUR", "FIM", "FJD",
    "FKP", "FRF", "GBP", "GEL", "GHC", "GHS", "GIP", "GMD", "GNF", "GRD", "GTQ", "GWP", "GYD",
    "HKD", "HNL", "HRK", "HTG", "HUF", "IDR", "IEP", "ILS", "INR", "IQD", "IRR", "ISK", "ITL",
    "JMD", "JOD", "JPY", "KES", "KGS", "KHR", "KMF", "KPW", "KRW", "KWD", "KYD", "KZT", "LAK",
    "LBP", "LKR", "LRD", "LSL", "LTL", "LUF", "LVL", "LYD", "MAD", "MDL", "MGA", "MGF", "MKD",
    "MMK", "MNT", "MOP", "MRO", "MRU", "MTL", "MUR", "MVR", "MWK", "MXN", "MXV", "MYR", "MZM",
    "MZN", "NAD", "NGN", "NIO", "NLG", "NOK", "NPR", "NZD", "OMR", "PAB", "PEN", "PGK", "PHP",
    "PKR", "PLN", "PTE", "PYG", "QAR", "ROL", "RON", "RSD", "RUB", "RUR", "RWF", "SAR", "SBD",
    "SCR", "SDD", "SDG", "SEK", "SGD", "SHP", "SIT", "SKK", "SLE", "SLL", "SOS", "SRD", "SRG",
    "SSP", "STD", "STN", "SVC", "SYP", "SZL", "THB", "TJS", "TMM", "TMT", "TND", "TOP", "TPE",
    "TRL", "TRY", "TTD", "TWD", "TZS", "UAH", "UGX", "USD", "USN", "USS", "UYI", "UYU", "UZS",
    "VEB", "VED", "VEF", "VES", "VND", "VUV", "WST", "XAD", "XAF", "XAG", "XAU", "XBA", "XBB",
    "XBC", "XBD", "XCD", "XCG", "XDR", "XFO", "XFU", "XOF", "XPD", "XPF", "XPT", "XSU", "XTS",
    "XUA", "XXX", "YER", "YUM", "ZAR", "ZMK", "ZMW", "ZWD", "ZWG", "ZWL", "ZWN", "ZWR",
];

pub fn digits(code: &str) -> usize {
    match code {
        "ADP" | "BEF" | "BIF" | "BYB" | "BYR" | "CLP" | "DJF" | "ESP" | "GNF" | "GRD" | "ISK"
        | "ITL" | "JPY" | "KMF" | "KRW" | "LUF" | "MGF" | "PTE" | "PYG" | "ROL" | "RWF" | "TPE"
        | "TRL" | "UGX" | "UYI" | "VND" | "VUV" | "XAF" | "XOF" | "XPF" | "XAG" | "XAU" | "XBA"
        | "XBB" | "XBC" | "XBD" | "XDR" | "XFO" | "XFU" | "XPD" | "XPT" | "XSU" | "XTS" | "XUA"
        | "XXX" => 0,
        "BHD" | "IQD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => 3,
        "CLF" => 4,
        _ => 2,
    }
}
pub fn available(code: &str) -> bool {
    CODES.binary_search(&code).is_ok()
}

/// Group thousands while retaining any precision beyond a currency's
/// usual minimum. This is display text only, never a stored amount.
pub fn amount(text: &str, minimum: usize) -> String {
    let source = text;
    let (sign, raw) = source.strip_prefix('-').map_or(("", source), |v| ("−", v));
    let (whole, frac) = raw.split_once('.').unwrap_or((raw, ""));
    if whole.is_empty()
        || !whole.bytes().all(|d| d.is_ascii_digit())
        || !frac.bytes().all(|d| d.is_ascii_digit())
    {
        return source.to_owned();
    }
    let mut result = sign.to_owned();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            result.push('\u{a0}');
        }
        result.push(c);
    }
    if !frac.is_empty() || minimum > 0 {
        result.push(',');
        result.push_str(frac);
        for _ in frac.len()..minimum.min(4) {
            result.push('0');
        }
    }
    result
}
pub fn display(text: &str, code: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let number = amount(&numeric::comparable(text), digits(code));
    if code.len() == 3 && code.bytes().all(|c| c.is_ascii_uppercase()) {
        format!("{number}\u{a0}{code}")
    } else {
        number
    }
}
impl Database {
    pub fn currency_code(&self, attr: Id) -> Option<&str> {
        if self.kind(attr) != "Currency" {
            return None;
        }
        self.rows(SETTINGS)
            .iter()
            .find(|r| r.live() && r.id("ATTRIBUTE") == attr)
            .map(|r| r.get("CODE"))
            .filter(|v| !v.is_empty())
    }
    pub fn set_currency_code(&mut self, attr: Id, code: &str) -> Result<()> {
        ensure!(self.kind(attr) == "Currency", "Выберите поле «Деньги»");
        let code = code.trim().to_ascii_uppercase();
        ensure!(
            available(&code),
            "Неизвестный код валюты. Укажите трёхбуквенный код из списка."
        );
        let mut rows = self
            .rows(SETTINGS)
            .iter()
            .filter(|r| r.id("ATTRIBUTE") == attr);
        if let Some(first) = rows.next() {
            check_branch(first, SETTINGS)?;
            ensure!(
                rows.next().is_none(),
                "У поля несколько валют. Проверьте проект в исходном редакторе."
            );
            if first.get("CODE") == code {
                return Ok(());
            }
        } else {
            self.expand_schema()?;
        }
        self.upsert(
            SETTINGS,
            &["ATTRIBUTE"],
            row! {"ATTRIBUTE":attr,"CODE":code},
        );
        Ok(())
    }
}
