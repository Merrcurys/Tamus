//! Small, self-contained symbols shared by the picker and the RSF writer.
//! Only the constants below are used to construct the SVG.
use super::*;

pub(super) const PRESETS: &[(&str, &str, &str)] = &[
    ("Готово", "#14946F", "M4 8.3 6.7 11 12 5.5"),
    ("В работе", "#3473D3", "M8 3.8 V8 L11 9.8 M8 1.9 V2.4"),
    ("Важно", "#D45145", "M8 4 V8.6 M8 11.6 V11.7"),
    ("Пауза", "#9674CD", "M6 4.7 V11.3 M10 4.7 V11.3"),
    (
        "Сотрудник",
        "#2D80B7",
        "M6 6a2 2 0 1 1 4 0a2 2 0 1 1 -4 0 M4.3 12c.5-3.6 6.9-3.6 7.4 0",
    ),
    (
        "Команда",
        "#6F65B9",
        "M5.7 5.1v1 M10.3 5.1v1 M3.1 11c0-3.4 5.2-3.4 5.2 0 M9.6 8.7q3.2-.5 3.3 2.3",
    ),
    (
        "Филиал",
        "#258B8D",
        "M3 6 8 3 13 6 H3 M5 8v2 M8 8v2 M11 8v2 M3 12h10",
    ),
    (
        "Регион",
        "#CA5A77",
        "M8 12.5c-1-1-3.4-3.6-3.4-6a3.4 3.4 0 1 1 6.8 0c0 2.4-2.4 5-3.4 6 M8 6.4v.1",
    ),
    ("Папка", "#C68520", "M3.3 11.5v-7h3.5L8.3 6h4.4v5.5z"),
    (
        "Открыта",
        "#BD7427",
        "M3 11V4.5h3.7L8.2 6H12 M3 11.5l1.5-3.6h8.8L12 11.5z",
    ),
    (
        "Документ",
        "#327AB9",
        "M5 3.4h4l2.2 2.2v7H5z M7.3 7h1.6 M7.3 9.5h1.6",
    ),
    (
        "Письмо",
        "#28877E",
        "M3.1 4.6h9.8v6.8H3.1z M3.4 5.3 8 8.7l4.6-3.4",
    ),
    ("Отчёт", "#248E90", "M4 11V8 M8 11V4 M12 11V6"),
    (
        "Процесс",
        "#4B77C9",
        "M3.5 6H11 M9 3.8 11.4 6 9 8.2 M12.5 10H5 M7 7.8 4.6 10 7 12.2",
    ),
    (
        "Ресурс",
        "#9466B7",
        "M8 3l4.4 2.5v5L8 13l-4.4-2.5v-5z M3.6 5.5 8 8l4.4-2.5 M8 8v5",
    ),
    (
        "Срок",
        "#C35941",
        "M3.5 5h9v7.5h-9z M6 3.5v2 M10 3.5v2 M3.5 7.8h9 M6.2 10.1h1.2",
    ),
];
pub(super) fn png(index: usize) -> Result<Vec<u8>> {
    let (_, color, path) = PRESETS[index];
    let radius = if index < 4 { 7.5 } else { 3.8 };
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16">
    <rect x=".5" y=".5" width="15" height="15" rx="{radius}" fill="{color}" stroke="#7798bd" stroke-opacity=".38" stroke-width=".6"/>
    <path d="{path}" fill="none" stroke="white" stroke-width="1.45" stroke-linecap="round" stroke-linejoin="round"/>
    </svg>"##
    );
    let source = render::pixmap(&svg, 3.)?.encode_png()?;
    Ok(source)
}
