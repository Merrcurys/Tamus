//! Conservative hints for Russian labels. Test the head of the phrase,
//! not every word in an arrow caption («Запрос на право читать данные»).
//! Never inflect an arbitrary tail or modify a user's text.
use super::lexicon::tag;

// Genitive after a verbal noun, accusative after a transitive verb,
// nominative for the object itself. Only match the *whole* complement.
const OBJECTS: &[(&str, &str, &str)] = &[
    ("заказа", "заказ", "Заказ"),
    ("заказов", "заказы", "Заказы"),
    ("заказа клиента", "заказ клиента", "Заказ клиента"),
    ("заявки", "заявку", "Заявка"),
    ("заявок", "заявки", "Заявки"),
    ("заявки клиента", "заявку клиента", "Заявка клиента"),
    ("запроса", "запрос", "Запрос"),
    ("обращения", "обращение", "Обращение"),
    ("данных", "данные", "Данные"),
    ("плана", "план", "План"),
    ("резюме", "резюме", "Резюме"),
    ("производства", "производство", "Производство"),
    ("продукции", "продукцию", "Продукция"),
    (
        "готовой продукции",
        "готовую продукцию",
        "Готовая продукция",
    ),
    ("заявки на ремонт", "заявку на ремонт", "Заявка на ремонт"),
    ("выполнения плана", "выполнение плана", "Выполнение плана"),
    (
        "персональных данных",
        "персональные данные",
        "Персональные данные",
    ),
    ("информации", "информацию", "Информация"),
    ("документа", "документ", "Документ"),
    ("документов", "документы", "Документы"),
    ("файла", "файл", "Файл"),
    ("письма", "письмо", "Письмо"),
    ("сообщения", "сообщение", "Сообщение"),
    ("договора", "договор", "Договор"),
    ("отчёта", "отчёт", "Отчёт"),
    ("счёта", "счёт", "Счёт"),
    ("платежа", "платёж", "Платёж"),
    ("оплаты", "оплату", "Оплата"),
    ("товара", "товар", "Товар"),
    ("товаров", "товары", "Товары"),
    ("ответа", "ответ", "Ответ"),
    ("результата", "результат", "Результат"),
    ("уведомления", "уведомление", "Уведомление"),
    ("клиента", "клиента", "Клиент"),
    ("сотрудника", "сотрудника", "Сотрудник"),
    ("регламента", "регламент", "Регламент"),
];

fn folded(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| if c == 'ё' { 'е' } else { c })
}

fn head(name: &str) -> Option<(String, std::str::SplitWhitespace<'_>)> {
    let mut words = name
        .trim_matches(|c: char| c.is_whitespace() || "«»„“\".".contains(c))
        .split_whitespace();
    let first = words.next()?;
    if !first.chars().all(|c| matches!(c, 'А'..='я' | 'ё' | 'Ё'))
        || (first.chars().count() <= 4 && first.chars().all(char::is_uppercase))
    {
        return None;
    }
    Some((folded(first).collect(), words))
}

fn infinitive(word: &str) -> bool {
    match tag(word) {
        "i" => return true,
        "" => {}
        _ => return false,
    }
    let word = word.strip_suffix("ся").unwrap_or(word);
    match word {
        // A bare -ть is not enough: путь, сеть, ведомость, мощность.
        "печать" | "кровать" | "память" | "благодать" | "стать" | "ртуть" | "нить" => {
            false
        }
        "дать" | "взять" | "быть" | "идти" | "найти" | "учесть" | "сберечь" => {
            true
        }
        _ => {
            word.chars().count() >= 5
                && ["ать", "ять", "ить", "уть", "вести", "нести", "езти", "реть"]
                    .iter()
                    .any(|s| word.ends_with(s))
        }
    }
}

// Avoid allocations per dictionary entry and allow line breaks within labels.
fn matches_phrase(form: &str, mut words: std::str::SplitWhitespace<'_>) -> bool {
    let mut keys = form.split_whitespace();
    words.all(|word| keys.next().is_some_and(|key| folded(key).eq(folded(word))))
        && keys.next().is_none()
}

fn verb_for_noun(first: &str) -> Option<&'static str> {
    Some(match first {
        "прием" | "приемка" | "принятие" => "Принять",
        "получение" => "Получить",
        "обработка" => "Обработать",
        "сборка" => "Собрать",
        "сортировка" => "Отсортировать",
        "добавление" => "Добавить",
        "изменение" => "Изменить",
        "редактирование" => "Отредактировать",
        "копирование" => "Скопировать",
        "заполнение" => "Заполнить",
        "подбор" | "выбор" => "Выбрать",
        "проверка" => "Проверить",
        "оформление" => "Оформить",
        "анализ" => "Проанализировать",
        "регистрация" => "Зарегистрировать",
        "подготовка" => "Подготовить",
        "создание" => "Создать",
        "формирование" => "Сформировать",
        "согласование" => "Согласовать",
        "утверждение" => "Утвердить",
        "оплата" => "Оплатить",
        "выдача" => "Выдать",
        "отправка" => "Отправить",
        "передача" => "Передать",
        "хранение" => "Хранить",
        "сохранение" => "Сохранить",
        "учет" => "Учесть",
        "расчет" => "Рассчитать",
        "печать" => "Напечатать",
        "загрузка" => "Загрузить",
        "выгрузка" => "Выгрузить",
        "ввод" => "Ввести",
        "вывод" => "Вывести",
        "сбор" => "Собрать",
        "обновление" => "Обновить",
        "удаление" => "Удалить",
        "продажа" => "Продать",
        "доставка" => "Доставить",
        "поиск" => "Найти",
        "выполнение" => "Выполнить",
        "управление" => "Управлять",
        "рассмотрение" => "Рассмотреть",
        "подписание" => "Подписать",
        "поставка" => "Поставить",
        "отгрузка" => "Отгрузить",
        "контроль" => "Контролировать",
        "планирование" => "Планировать",
        "организация" => "Организовать",
        "обслуживание" => "Обслужить",
        "проектирование" => "Спроектировать",
        "рассылка" => "Разослать",
        "оценка" => "Оценить",
        "проведение" => "Провести",
        "производство" => "Произвести",
        "разработка" => "Разработать",
        _ => return None,
    })
}

/// A block or a DFD process. Keep a verb even when the object comes first.
pub(super) fn action(name: &str) -> Option<String> {
    if !name.trim().is_empty() && name.trim().chars().all(|c| c.is_ascii_digit()) {
        return Some("Номер не описывает действие. Что сделать? Например, «Принять заказ»".into());
    }
    let (first, rest) = head(name)?;
    if infinitive(&first)
        || rest
            .clone()
            .any(|w| infinitive(&folded(w).collect::<String>()))
    {
        return None;
    }
    let form = tag(&first);
    if let Some(verb) = form.strip_prefix('v') {
        let mut chars = verb.chars();
        let capital = chars.next()?.to_uppercase();
        let example = format!(
            "{capital}{} {}",
            chars.as_str(),
            rest.collect::<Vec<_>>().join(" ")
        );
        return Some(format!(
            "Используйте инфинитив, например «{}»",
            example.trim()
        ));
    }
    let Some(verb) = verb_for_noun(&first) else {
        let sample = if let Some((_, acc, _)) =
            OBJECTS.iter().find(|(_, _, n)| folded(n).eq(first.chars()))
        {
            *acc
        } else if form == "n"
            || (form == "m"
                && rest
                    .clone()
                    .any(|w| tag(&folded(w).collect::<String>()) == "n"))
            || matches!(
                first.as_str(),
                "склад" | "менеджер" | "оператор" | "база" | "система"
            )
            || ["ание", "ение", "ация", "ость"]
                .iter()
                .any(|s| first.ends_with(s))
        {
            return Some(
                "Что сделать или что делать? Используйте инфинитив, например «Проверить заявку»"
                    .into(),
            );
        } else {
            return None;
        };
        return Some(format!(
            "Назовите действие глаголом, например «Проверить {sample}»"
        ));
    };
    // «Управлять» takes the instrumental, not the accusative.
    if verb != "Управлять"
        && let Some((_, acc, _)) = OBJECTS
            .iter()
            .find(|(genitive, _, _)| matches_phrase(genitive, rest.clone()))
    {
        return Some(format!(
            "Назовите действие глаголом, например «{verb} {acc}»"
        ));
    }
    Some(format!("Начните название с глагола «{verb}»"))
}

/// An arrow caption, data store or external entity.
pub(super) fn object(name: &str) -> Option<String> {
    let (first, rest) = head(name)?;
    if !infinitive(&first)
        && !tag(&first).starts_with('v')
        && !matches!(
            first.as_str(),
            "отправляет"
                | "получает"
                | "передает"
                | "принимает"
                | "обрабатывает"
                | "проверяет"
        )
    {
        return None;
    }
    let example = OBJECTS
        .iter()
        .find(|(_, acc, _)| matches_phrase(acc, rest.clone()));
    Some(if let Some((_, _, noun)) = example {
        format!("Назовите объект существительным, например «{noun}»")
    } else {
        "Назовите объект существительным".into()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_an_infinitive_and_changes_case_only_for_known_phrases() {
        for (name, example) in [
            ("Обработка заказа", "Обработать заказ"),
            ("Проверка данных", "Проверить данные"),
            (
                "Организация выполнения плана",
                "Организовать выполнение плана",
            ),
            ("Производство продукции", "Произвести продукцию"),
            ("  ПРИЁМ\nзаявки  ", "Принять заявку"),
            ("«Прием заявки клиента»", "Принять заявку клиента"),
            ("Формирование отчета", "Сформировать отчёт"),
            ("Загрузка документов", "Загрузить документы"),
            ("Заявка", "Проверить заявку"),
            ("Заказ", "Проверить заказ"),
            ("Счет", "Проверить счёт"),
            ("Управление складом", "Управлять"),
            ("Проверка достоверности новых данных", "Проверить"),
        ] {
            assert!(
                action(name).unwrap().contains(&format!("«{example}»")),
                "{name}"
            );
        }
    }

    #[test]
    fn suggests_nominative_objects() {
        for (name, example) in [
            ("Передать данные", "Данные"),
            ("Обработать заявку", "Заявка"),
            ("Провести платёж", "Платёж"),
            ("Зарегистрировать клиента", "Клиент"),
            ("Проверить счёт", "Счёт"),
            ("Отправить уведомление", "Уведомление"),
            ("Передаёт персональные\nданные", "Персональные данные"),
        ] {
            assert!(
                object(name).unwrap().contains(&format!("«{example}»")),
                "{name}"
            );
        }
    }

    #[test]
    fn suggestions_do_not_trigger_the_same_hint() {
        for (genitive, acc, noun) in OBJECTS {
            let verb = format!("Проверить {acc}");
            assert!(
                action(&format!("Проверка {genitive}"))
                    .unwrap()
                    .contains(&verb)
            );
            assert_eq!(action(&verb), None);
            assert!(object(&verb).unwrap().contains(noun));
            assert_eq!(object(noun), None);
        }
    }

    #[test]
    fn avoids_suffix_traps_and_embedded_verbs() {
        for name in [
            "Счёт",
            "Ведомость",
            "Путь",
            "Сеть",
            "Данные",
            "Готовый заказ",
            "Печать",
            "Память",
            "Ртуть",
            "Мощность сети",
            "Запрос на право читать данные",
            "Клиент",
            "Журнал заявок",
        ] {
            assert_eq!(object(name), None, "{name}");
        }
        for name in [
            "Провести проверку",
            "Получить данные",
            "Заявку проверить",
            "Быстро обработать запрос",
            "Проанализировать и передать данные",
        ] {
            assert_eq!(action(name), None, "{name}");
        }
        for name in [
            "",
            " ",
            "API",
            "ПДФ",
            "1.1",
            "Process order",
            "A17",
            "АБВГ",
            "CSV-файл",
        ] {
            assert_eq!(action(name), None, "{name}");
            assert_eq!(object(name), None, "{name}");
        }
    }
}
