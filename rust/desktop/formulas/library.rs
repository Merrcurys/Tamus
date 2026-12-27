//! Insert a function around a selection, retaining character offsets even
//! for non-Latin text. Built-in examples are also covered by parser tests.
use super::*;

struct Choice {
    group: &'static str,
    template: &'static str,
    label: &'static str,
    example: &'static str,
}
impl Choice {
    const fn new(
        group: &'static str,
        template: &'static str,
        label: &'static str,
        example: &'static str,
    ) -> Self {
        Self {
            group,
            template,
            label,
            example,
        }
    }
    fn matches(&self, query: &str) -> bool {
        query.is_empty()
            || self.template.to_lowercase().contains(query)
            || self.label.to_lowercase().contains(query)
            || self.group.to_lowercase().contains(query)
    }
}
const BUILTIN: &[Choice] = &[
    Choice::new("Частые", "ROUND()", "Округлить до целого", "ROUND(4.5)"),
    Choice::new("Частые", "ABS()", "Модуль числа", "ABS(-12)"),
    Choice::new("Частые", "MIN(;)", "Минимум", "MIN(10;4;18)"),
    Choice::new("Частые", "MAX(;)", "Максимум", "MAX(10;4;18)"),
    Choice::new("Частые", "SQRT()", "Квадратный корень", "SQRT(81)"),
    Choice::new("Частые", "FLOOR()", "Округлить вниз", "FLOOR(-1.2)"),
    Choice::new("Частые", "CEIL()", "Округлить вверх", "CEIL(-1.2)"),
    Choice::new("Частые", "()?0:1", "Условие", "5>2?'Да':'Нет'"),
    Choice::new("Частые", "NOW()", "Текущая дата и время", "NOW()"),
    Choice::new(
        "Частые",
        "RANDOM()",
        "Случайное число от 0 до 1",
        "RANDOM()",
    ),
    Choice::new(
        "Работа с текстом",
        "NUMBER()",
        "Преобразовать в число",
        "NUMBER('12,50 руб.';',')",
    ),
    Choice::new(
        "Работа с текстом",
        "STRING()",
        "Число или дата в текст",
        "STRING(3.75;',')",
    ),
    Choice::new(
        "Работа с текстом",
        "LENGTH()",
        "Длина строки в единицах UTF-16",
        "LENGTH('Заказ')",
    ),
    Choice::new(
        "Работа с текстом",
        "SUBSTRING(;;)",
        "Фрагмент строки с позиции 0",
        "SUBSTRING('Заказ';0;3)",
    ),
    Choice::new("Работа с текстом", "N()", "Краткая форма NUMBER", "N('42')"),
    Choice::new("Работа с текстом", "S()", "Краткая форма STRING", "S(42)"),
    Choice::new("Расчёты", "POW(;)", "Степень числа", "POW(2;3)"),
    Choice::new("Расчёты", "CBRT()", "Кубический корень", "CBRT(27)"),
    Choice::new("Расчёты", "HYPOT(;)", "Длина гипотенузы", "HYPOT(3;4)"),
    Choice::new(
        "Расчёты",
        "RINT()",
        "Ближайшее целое, при равенстве чётное",
        "RINT(2.5)",
    ),
    Choice::new("Расчёты", "SIGNUM()", "Знак числа", "SIGNUM(-7)"),
    Choice::new(
        "Расчёты",
        "COPYSIGN(;)",
        "Модуль первого, знак второго",
        "COPYSIGN(10;-1)",
    ),
    Choice::new(
        "Расчёты",
        "CLAMP(;;)",
        "Ограничить интервалом",
        "CLAMP(115;0;100)",
    ),
    Choice::new(
        "Расчёты",
        "FMA(;;)",
        "Умножить и прибавить за один шаг",
        "FMA(2;3;5)",
    ),
    Choice::new(
        "Расчёты",
        "IEEEREMAINDER(;)",
        "Остаток по правилу IEEE 754",
        "IEEEREMAINDER(11;2)",
    ),
    Choice::new(
        "Логарифмы и экспоненты",
        "LOG()",
        "Натуральный логарифм",
        "LOG(2)",
    ),
    Choice::new(
        "Логарифмы и экспоненты",
        "LOG10()",
        "Десятичный логарифм",
        "LOG10(100)",
    ),
    Choice::new(
        "Логарифмы и экспоненты",
        "LOG1P()",
        "Натуральный логарифм от 1 + x",
        "LOG1P(0.1)",
    ),
    Choice::new("Логарифмы и экспоненты", "EXP()", "Экспонента", "EXP(1)"),
    Choice::new(
        "Логарифмы и экспоненты",
        "EXPM1()",
        "Экспонента минус 1",
        "EXPM1(0.1)",
    ),
    Choice::new(
        "Тригонометрия",
        "TORADIANS()",
        "Градусы в радианы",
        "TORADIANS(90)",
    ),
    Choice::new(
        "Тригонометрия",
        "TODEGREES()",
        "Радианы в градусы",
        "TODEGREES(1)",
    ),
    Choice::new(
        "Тригонометрия",
        "SIN()",
        "Синус угла в радианах",
        "SIN(0.5)",
    ),
    Choice::new(
        "Тригонометрия",
        "COS()",
        "Косинус угла в радианах",
        "COS(0.5)",
    ),
    Choice::new(
        "Тригонометрия",
        "TAN()",
        "Тангенс угла в радианах",
        "TAN(0.5)",
    ),
    Choice::new("Тригонометрия", "ASIN()", "Арксинус", "ASIN(0.5)"),
    Choice::new("Тригонометрия", "ACOS()", "Арккосинус", "ACOS(0.5)"),
    Choice::new("Тригонометрия", "ATAN()", "Арктангенс", "ATAN(0.5)"),
    Choice::new(
        "Тригонометрия",
        "ATAN2(;)",
        "Угол по координатам Y и X",
        "ATAN2(1;1)",
    ),
    Choice::new(
        "Тригонометрия",
        "SINH()",
        "Гиперболический синус",
        "SINH(1)",
    ),
    Choice::new(
        "Тригонометрия",
        "COSH()",
        "Гиперболический косинус",
        "COSH(1)",
    ),
    Choice::new(
        "Тригонометрия",
        "TANH()",
        "Гиперболический тангенс",
        "TANH(1)",
    ),
    Choice::new(
        "Точность",
        "GETEXPONENT()",
        "Двоичный порядок числа",
        "GETEXPONENT(8)",
    ),
    Choice::new("Точность", "ULP()", "Шаг представления числа", "ULP(1)"),
    Choice::new(
        "Точность",
        "NEXTUP()",
        "Ближайшее большее число",
        "NEXTUP(1)",
    ),
    Choice::new(
        "Точность",
        "NEXTDOWN()",
        "Ближайшее меньшее число",
        "NEXTDOWN(1)",
    ),
    Choice::new(
        "Точность",
        "NEXTAFTER(;)",
        "Шаг к другому числу",
        "NEXTAFTER(1;2)",
    ),
];
pub(super) fn pick(
    ui: &mut Ui,
    db: &tamus::Database,
    filter: &mut Option<String>,
) -> Option<(String, bool)> {
    let first = filter.is_none();
    let query = filter.get_or_insert_with(String::new);
    ui.set_width((ui.ctx().screen_rect().width() - 110.).clamp(230., 382.));
    let search = ui.add(
        egui::TextEdit::singleline(query)
            .desired_width(f32::INFINITY)
            .hint_text("Функция или назначение, например округлить"),
    );
    if first {
        search.request_focus();
    }
    let enter = (search.has_focus() || search.lost_focus())
        && ui.input(|i| !i.modifiers.command && i.key_pressed(Key::Enter));
    let needle = query.trim().to_lowercase();
    let mut selected = None;
    let mut shown = 0;
    let mut area = egui::ScrollArea::vertical()
        .id_salt("formula-list")
        .max_height((ui.ctx().screen_rect().height() * 0.43).clamp(110., 308.));
    if search.changed() {
        area = area.vertical_scroll_offset(0.);
    }
    area.show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        let mut group = "";
        for row in BUILTIN.iter().filter(|row| row.matches(&needle)) {
            if group != row.group {
                group = row.group;
                ui.label(subtle(group));
            }
            let button = egui::Button::new(format!("{}    {}", row.template, row.label))
                .frame(false)
                .truncate()
                .selected(shown == 0 && !needle.is_empty());
            if ui
                .add_sized([ui.available_width(), 25.], button)
                .on_hover_text(format!("{}\n{}", row.label, row.example))
                .clicked()
                || (enter && shown == 0)
            {
                selected = Some((
                    row.template.to_owned(),
                    !matches!(row.template, "NOW()" | "RANDOM()"),
                ));
            }
            shown += 1;
        }
        for module in db.modules() {
            if let Some(issue) = module.issue {
                if needle.is_empty() || module.name.to_lowercase().contains(&needle) {
                    ui.label(subtle(&module.name));
                    ui.colored_label(palette().amber, issue);
                }
                continue;
            }
            let mut titled = false;
            for f in module.functions {
                let label = f.label();
                if !needle.is_empty()
                    && !label.to_lowercase().contains(&needle)
                    && !module.name.to_lowercase().contains(&needle)
                {
                    continue;
                }
                if !titled {
                    ui.separator();
                    ui.label(subtle(&module.name));
                    titled = true;
                }
                if ui
                    .add(egui::Button::new(&label).frame(false).truncate())
                    .on_hover_text(&label)
                    .clicked()
                    || (enter && shown == 0)
                {
                    selected = Some((
                        format!(
                            "{}({})",
                            f.name,
                            ";".repeat(f.arguments.len().saturating_sub(1))
                        ),
                        !f.arguments.is_empty(),
                    ));
                }
                shown += 1;
            }
        }
        if shown == 0 {
            ui.label(subtle("Совпадений нет"));
        }
    });
    if selected.is_some() {
        ui.close();
    }
    selected
}

pub(super) fn apply(
    source: &mut String,
    range: Option<[usize; 2]>,
    template: &str,
    takes_value: bool,
) -> usize {
    // Character indices from TextEdit can refer to an older or longer value.
    let byte = |n: usize| {
        source
            .char_indices()
            .nth(n)
            .map_or(source.len(), |(i, _)| i)
    };
    let start = range.map_or(source.len(), |r| byte(r[0].min(r[1])));
    let end = range.map_or(start, |r| byte(r[0].max(r[1])));
    let prefix = source[..start].chars().count();
    let mut replacement = template.to_owned();
    let mut offset = template.len();
    if takes_value && let Some(open) = template.find('(') {
        let first = open + 1;
        let argument = &source[start..end];
        if argument.is_empty() {
            offset = first;
        } else {
            replacement.insert_str(first, argument);
            let suffix = &template[first..];
            offset = if suffix.starts_with(';') {
                first + argument.len() + 1
            } else {
                replacement.len()
            };
        }
    }
    let caret = prefix + replacement[..offset].chars().count();
    source.replace_range(start..end, &replacement);
    caret
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_examples_and_names_cover_the_java_formula_registry() {
        let mut expected = include_str!("../../../checks/ramus_eval.tsv")
            .lines()
            .map(|line| line.split('\t').next().unwrap())
            .collect::<std::collections::BTreeSet<_>>();
        for row in BUILTIN {
            let example = formula::evaluate(row.example);
            assert!(example.is_ok(), "{} {example:?}", row.example);
            let name = row.template.split_once('(').unwrap().0;
            if name.is_empty() {
                continue;
            }
            assert!(expected.remove(name), "{name}");
            assert!(row.example.starts_with(name));
            let placeholder = row.template.replace('(', "(1").replace(';', ";1");
            if !matches!(name, "NOW" | "RANDOM") {
                assert!(
                    formula::Expression::parse(&placeholder).is_ok(),
                    "{placeholder}"
                );
            }
        }
        assert!(expected.is_empty(), "{expected:?}");
        assert!(
            BUILTIN
                .iter()
                .any(|row| row.matches("остаток") && row.template == "IEEEREMAINDER(;)")
        );
    }
    #[test]
    fn insertion_wraps_only_the_selection_and_moves_to_the_next_argument() {
        let mut source = "'🦉'+[Цена]+7".to_owned();
        let cursor = apply(&mut source, Some([10, 4]), "MAX(;)", true);
        assert_eq!(source, "'🦉'+MAX([Цена];)+7");
        assert_eq!(source.chars().nth(cursor), Some(')'));
        let cursor = apply(&mut source, Some([cursor, cursor]), "NOW()", false);
        assert_eq!(source, "'🦉'+MAX([Цена];NOW())+7");
        assert_eq!(source.chars().nth(cursor), Some(')'));
        let mut label = String::new();
        let cursor = apply(&mut label, None, "[Вес (кг)]", false);
        assert_eq!(label.chars().count(), cursor);
        assert_eq!(
            apply(&mut label, Some([0, cursor]), "Локальная()", true),
            "Локальная([Вес (кг)])".chars().count()
        );
        assert_eq!(label, "Локальная([Вес (кг)])");
        let p = apply(&mut label, Some([99, 99]), "ABS()", true);
        assert_eq!(p + 1, label.chars().count());
    }
}
