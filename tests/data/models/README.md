# Учебные проекты Ramus

Три исходных RSF из [Ramus 209dd81](https://github.com/Vitaliy-Yakovchuk/ramus/tree/209dd812c4de75e429e65058ff3479a5eef48c1e/dest/doc) скопированы без изменений. Они используются только для проверок. Изменённые примеры записываются в память или во временный каталог. Обычный прогон `cargo test --locked --workspace` не требует соседнего репозитория и не загружает модели из сети.

| Путь в этой папке | Байт | Идентификатор файла Git у автора |
| --- | ---: | --- |
| [ru/Model example.rsf](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/dest/doc/ru/Model%20example.rsf) | 78891 | `3bae0a2949b1007dcf12cd20f20758f94b065620` |
| [ru/Пример модели.rsf](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/dest/doc/ru/%D0%9F%D1%80%D0%B8%D0%BC%D0%B5%D1%80%20%D0%BC%D0%BE%D0%B4%D0%B5%D0%BB%D0%B8.rsf) | 62251 | `9436908ad6eb30cfe46e0966dd8a7ff057e80467` |
| [en/Enterprise activity.rsf](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/dest/doc/en/Enterprise%20activity.rsf) | 69246 | `aa833dd9683b11c465d6a969cddb32d502af3083` |

## Проверка образцов

Выполните из корня Tamus `cargo test --locked --test storage`. Для проверки HTML-экспорта используйте `cargo test --locked --test web`.

При наличии соседнего репозитория `../ramus` команда `python3 -B checks/port_status.py` также проверяет совпадение всех трёх файлов с эталонной версией.

[Как подготовить эталон и Poppler](../../../AGENTS.md#отчёты-из-скриптов) · [Проверка совместимости](../../../STATUS.md)

## Условия использования

Copyright © 2005–2026 Vitaliy Yakovchuk. Применяется [GNU GPL версии 3](../../../LICENSE). [Образцы и условия у автора](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/README.md#license).
