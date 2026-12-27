# Покрытие кода Tamus на Rust

[Исходники №48](https://github.com/Merrcurys/Tamus/tree/6103f89da82f223c4f3e5160e84b2dcb4874f542) · [Журнал Linux x64](https://github.com/Merrcurys/Tamus/actions/runs/52174393939/job/161336815848) · [Счётчики по 326 файлам и список тестов](checks/coverage_48.json) · [Скрипт расчёта](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/checks/rust_coverage.py)

**Тесты выполнили 65 811 из 82 959 исполняемых строк приложения, или 79,33%.** В этом прогоне LLVM не зарегистрировал выполнение 17 148 строк. Из них 14 192 приходятся на интерфейс. Тест может выполнить строку и при этом не заметить ошибку в результате.

| Часть кода | Выполнено | Исполняемых строк | Без попаданий | Покрытие №48 | №41 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Библиотека | 37 339 | 39 820 | 2 481 | 93,77% | 93,79% |
| Интерфейс | 27 706 | 41 898 | 14 192 | 66,13% | 60,27% |
| Командная строка | 766 | 1 241 | 475 | 61,72% | 61,63% |
| **Вся выборка** | 65 811 | 82 959 | 17 148 | 79,33% | 76,34% |

[В №41](https://github.com/Merrcurys/Tamus/tree/6ca698d44b65f56e257379c95295e7d94c363311) выполнились 62 564 из 81 953 строк. [Счётчики №41](checks/coverage_41.json) и более ранние замеры [№40](checks/coverage_40.json), [№38](checks/coverage_38.json) и [№37](checks/coverage_37.json) сохранены отдельно. Между прогонами меняются тесты и сам код, поэтому разница в числе выполненных строк включает оба эффекта.

В [таблице команд №48](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/ACTIONS.md) есть проверяемые аналоги для **161 из 162 действий Ramus (99,38%)**. В журнале тестов обнаружено 118 различных проверок, на которые ссылается таблица. Одно действие может затрагивать несколько модулей, один тест может проверять несколько действий. По этим двум долям нельзя вычислить процент готовности к переходу с Ramus. Для решения нужны [совместимость данных, установка, печать и проверка на рабочих проектах](STATUS.md).

## Как получены числа

- Сборка для Linux x86_64 с обычным набором функций, включая `desktop`. Компилятор `rustc 1.101.0 (4fe83d837 2026-12-22)`. Профиль без отладочных символов и инкрементального кэша, 48 единиц генерации кода, `-C instrument-coverage` для кода приложения.
- В обычном прогоне прошли все 1 024 теста рабочего пространства. Два теста относятся к отдельному пакету печати. Для остальных 1 022 сверили имена в обычном прогоне и под LLVM. Учебные проекты Ramus входят в [набор для тестов](tests/data/models/README.md).
- Граница измерения задана исполняемым файлом `tamus` без `cfg(test)`. В выгрузке LLVM подсчитаны уникальные пары «файл в `rust/`, номер строки» с записью `DA`. В интерфейс входят исходники `rust/desktop`. Командная строка включает `rust/main.rs` и модули `*_cli.rs`. В библиотеку входит остальной код из `rust/`.
- Профили интеграционных тестов и запущенных ими процессов, тестов библиотеки и тестов программы обработаны тремя отдельными группами. Условная компиляция `cfg(test)` может менять тело функции. После выгрузки каждую строку учитываем один раз. Тестовые функции, не встречающиеся в обычной сборке, исключены.
- Отдельные запуски Java, Python, X11 и Wayland, проверки пакетов, ручные действия, ветки только для Windows и macOS, сторонние библиотеки и прежний интерфейс в подсчёт не входят.

## Где осталось больше всего непроверенного кода

В интерфейсе объединяем файл первого уровня и одноимённый подкаталог. Например, к классификаторам относятся `desktop/catalog.rs` и `desktop/catalog/`. Эти строки уже учтены в сводке выше.

| Раздел | Файлов | Выполнено | Исполняемых строк | Без попаданий | Покрытие |
| --- | ---: | ---: | ---: | ---: | ---: |
| Классификаторы | 48 | 7 709 | 13 820 | 6 111 | 55,78% |
| Отчёты | 7 | 1 436 | 2 005 | 569 | 71,62% |
| Консоль | 2 | 177 | 723 | 546 | 24,48% |
| Редактор диаграммы | 8 | 1 364 | 1 895 | 531 | 71,98% |
| Иерархия | 2 | 289 | 790 | 501 | 36,58% |
| Управление доступом | 2 | 250 | 721 | 471 | 34,67% |
| Навигатор | 1 | 368 | 824 | 456 | 44,66% |

### Десять файлов с наибольшим числом строк без попаданий

| Файл в `rust/` | Выполнено | Всего | Без попаданий | Покрытие |
| --- | ---: | ---: | ---: | ---: |
| [`desktop/catalog.rs`](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/catalog.rs) | 829 | 1 376 | 547 | 60,25% |
| [`desktop/navigator.rs`](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/navigator.rs) | 368 | 824 | 456 | 44,66% |
| [`desktop/canvas.rs`](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/canvas.rs) | 824 | 1 163 | 339 | 70,85% |
| [`desktop/catalog/grouping/dialog.rs`](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/catalog/grouping/dialog.rs) | 100 | 392 | 292 | 25,51% |
| [`desktop/admin/mod.rs`](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/admin/mod.rs) | 101 | 384 | 283 | 26,30% |
| [`desktop/hierarchy.rs`](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/hierarchy.rs) | 201 | 482 | 281 | 41,70% |
| [`desktop/console/debugger.rs`](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/console/debugger.rs) | 75 | 355 | 280 | 21,13% |
| [`desktop/properties.rs`](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/properties.rs) | 560 | 831 | 271 | 67,39% |
| [`desktop/console.rs`](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/console.rs) | 102 | 368 | 266 | 27,72% |
| [`desktop/catalog/removal.rs`](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/catalog/removal.rs) | 104 | 368 | 264 | 28,26% |

Во всех 326 файлах с исполняемыми строками есть хотя бы одно попадание.

## Пересчитать без сборки

В корне репозитория запустите [скрипт сводки](checks/progress.py). Нужен Python 3.10 или новее. Git, компилятор Rust и сам Ramus здесь не требуются.

```sh
python3 -B checks/progress.py checks/coverage_48.json
python3 -B checks/progress.py checks/coverage_48.json --missing
python3 -B checks/progress.py checks/coverage_48.json --json
```

Первая команда сводит счётчики отдельных файлов, вторая перечисляет действия, ссылки на строки и остаток по файлам. В третьей вывод пригоден для обработки программами. Ссылки относятся к [измеренной версии](https://github.com/Merrcurys/Tamus/tree/6103f89da82f223c4f3e5160e84b2dcb4874f542). Для пересчёта используйте таблицы команд, с которыми опубликован JSON. Проверка отклонит несовпадающий набор команд или имён тестов. Результат показывает выполненный код и проверенные действия. Единого процента завершения переноса из этих чисел получить нельзя.

При проверке старых замеров сохранены исходные сопоставления. В №41 и №48 тест `FUNCTION_MOVE` проверял перетаскивание на одном листе, хотя [метод Ramus](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/idef/visual/MovingArea.java#L1913-L1924) меняет родителя. Отдельная [проверка переноса между листами](tests/relocation.rs) уже проходила. В новых прогонах для команды указывается тест через меню переноса. Результаты старых прогонов не изменялись.

## Что получилось по действиям без повторов

Список из 162 действий и список строк отвечают на разные вопросы. Одной строке могут соответствовать «Вверх» и «Вниз». У одного действия могут быть разные точки входа. Применяем те же 28 пар, что и в [таблице действий](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/ACTIONS.md). Для каждого действия с полным набором ссылок достаточно хотя бы одного попадания по любой из них.

| Что видно в этом прогоне | Действий |
| --- | ---: |
| Выполнена хотя бы одна строка по ссылке | 131 |
| Есть измеримые строки, ни одна не выполнялась | 25 |
| Нет измеримых строк по ссылкам | 5 |
| Нет полного набора ссылок, регистрация демоверсии | 1 |
| Всего | 162 |

**У 131 из 156 действий с измеримыми ссылками (83,97%) есть попадание.** Имена тестов для 161 действия найдены в журнале. По попаданию нельзя доказать проверку обеих кнопок, всех вариантов диалога или конкретного пути исполнения.

Разные результаты по паре ссылок у следующих действий — `REMOVE`. Каждое учтено один раз.

Воспроизвести подсчёт можно без компиляции. Скрипт [command_hits.py](checks/command_hits.py) использует сохранённый JSON и соответствия из таблиц этой версии.

```sh
python3 -B checks/command_hits.py checks/coverage_48.json --missing
```

### Что изменилось по сравнению с №41

В двух версиях одинаковый перечень из 162 действий и одинаковые названия связанных тестов. В №41 по ссылкам были попадания у 89 из 156 действий, в №48 — у 131 из 156. Добавилось 42 попадания по действиям. Все 89 прежних остались. У 25 действий измеримые строки в общем прогоне не выполнялись.

| Действие Ramus без попаданий | Что нужно проверить |
| --- | --- |
| `FUNCTION_TYPE` | Выбор типа блока |
| `JOIN_ARROWS` | Один маршрут для выбранных стрелок с объединением состава и выбором статусов. Защищены развилки и связи с другими листами |
| `ARROW_COPY_VISUAL` | Передать оформление стрелкам, у которых есть общая запись классификатора |
| `SET_ARROW_TILDA` | Показать или убрать выноску |
| `CENTER_ALL_SECTORS` | Расставить порты на всём листе |
| `TUNNEL_ARROW` | Управлять туннелем |
| `CENTER_ADDED_SECTORS` | Центрировать порт у блока |
| `MODEL_PROPETIES` | Свойства модели |
| `Action.ChangePassword` | Самостоятельная смена секрета для входа. У Tamus это персональный ключ, смены пароля старого сервера Java нет |
| `Action.AddTableColumn` | Добавить столбец отчёта |
| `Action.RemoveReportSelectedComponents` | Удалить выбранный раздел или столбец |
| `JavaScriptConsole` | Отладчик команды JavaScript в Tamus, пошаговое выполнение, точки остановки, стек вызовов, значения и вывод. Ограничен поддерживаемым языком Tamus без Rhino, Java и внешних вызовов |
| `CreateFunction` | Модель в текущем проекте |
| `DeleteModel` | Удалить с проверкой и отменой |
| `refresh_current_page` | Обновить открытую страницу |
| `Action.EListProperties` | Название и метки связи |
| `Action.DeleteElementList` | Удаление матрицы с подтверждением |
| `TableViewPreferencies` | Колонки и иерархии представления |
| `Action.QualifiersQualifierAttributes` | Настройка столбцов списка классификаторов и отдельных значений его записей |
| `Action.ConvertQualifierToElements` | Собрать группу в таблицу |
| `Action.ElementsToQualifier` | Разделить записи первого уровня на классификаторы |
| `Action.CopyTableElementToOtherElement` | Копирование строк к другому владельцу с отдельными файлами |
| `Action.Recalculate` | Пересчёт формул |
| `MoveAttributeUp` | Порядок столбцов в классификаторе |
| `MoveAttributeDown` | Порядок столбцов в классификаторе |

## Что проверяет тест, названный рядом с командой

**В отдельном запуске указанный в таблице тест дошёл до строки реализации у 48 из 156 действий с измеримыми ссылками (30,77%).** У остальных 108 таких попаданий нет. Это проверка связи между тестом и выбранным местом в коде. Например, тест может вызвать библиотеку без показа диалога, а выполнение строки с объявлением списка кнопок не доказывает, что пользователь нажал каждую из них.

Каждый из 118 связанных тестов запущен отдельно. Перед каждым запуском задаём новый каталог для счётчиков. [Скрипт проверки](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/checks/command_traces.py) требует точного совпадения полного имени и успешного завершения только одного теста. Проверяем каждую пару «ссылка на реализацию и связанный тест». Если действие встречается в двух меню, достаточно одной такой пары с попаданием. Счётчики дополнительных запусков не меняют сводку покрытия строк.

| Где выполнена указанная строка | Действий |
| --- | ---: |
| В общем прогоне и отдельно | 48 |
| Только в общем прогоне | 83 |
| Только при отдельном запуске | 0 |
| Ни в одном из двух | 25 |
| Всего со счётчиком в рабочей версии | 156 |

Поле `command_tests` в [исходных данных](checks/coverage_48.json) содержит 189 записей. В каждой указаны ключ Ramus, тестовая программа, полное имя теста и попадание. `null` означает отсутствие измеримой строки в исходной сборке или в проверяемой программе. Для 7 ссылок на измеримые строки в отдельной программе не нашлось счётчика. Сравнение учитывает их среди случаев без подтверждённого попадания.

<details>
<summary>Действия с попаданием только в общем прогоне · 83</summary>

- `NEW_PROJECT`
- `OPEN_PROJECT`
- `SAVE_PROJECT`
- `SAVE_PROJECT_AS`
- `ADD_MODEL_TO_TEMPLATE`
- `USER_TEMPLATES`
- `EXPORT_TO_IMAGES`
- `PAGE_SETUP`
- `PRINT`
- `EXIT`
- `EXPORT_REPORT_TO_XML`
- `IMPORT_REPORT_FROM_XML`
- `GENARATE`
- `EXPORT_REPORT_TO_HTML`
- `ADD`
- `EDIT`
- `ADD_CHILD`
- `BRAKE_DFDSROLE_CONNECTION`
- `LEVEL_UP`
- `LEVEL_DOWN`
- `MOVE_UP`
- `MOVE_DOWN`
- `CREATE_LEVEL`
- `VISUAL_OPTIONS`
- `REMOVE`
- `JOIN_ROWS`
- `EXTERNAL_REFERENCE_TOOL`
- `DATA_STORE_TOOL`
- `TEXT_TOOL`
- `SET_TRANSPARENT_ARROW_TEXT`
- `DFDS_ROLE_TOOL`
- `DFDS_ROLE_COPY_VISUAL`
- `ARROW_TOOL`
- `CONTEXT`
- `CUT`
- `COPY`
- `PASTE`
- `MOVE_ROWS`
- `IDEF0_NET`
- `SET_LOOK_FOR_CHILDRENS`
- `SET_LOOK_FOR_CHILDRENS_FONT`
- `SET_LOOK_FOR_CHILDRENS_BACKGROUND`
- `SET_LOOK_FOR_CHILDRENS_FOREGROUND`
- `FUNCTION_MOVE`
- `RUN_JS_SCRIPT`
- `PROGRAM_OPTIONS`
- `PROJECT_OPTIONS`
- `OPEN_WEB_SERVER`
- `OPEN_TAB`
- `CREATE_PARALEL`
- `LOAD_FROM_PARALEL`
- `SHOW_STREAMS`
- `DIAGRAM_PROPETIES`
- `About`
- `WindowsControl.simple`
- `WindowsControl.classic`
- `Action.ShowHistory`
- `Action.CreateChart`
- `Action.CreateChartSet`
- `Action.ChartPreferences`
- `Action.OpenChart`
- `Action.OpenChartSet`
- `Action.DeleteChart`
- `Action.DeleteChartSet`
- `Action.AddModule`
- `Action.OpenModule`
- `Action.RemoveModule`
- `Action.AddLabel`
- `Action.AddTable`
- `Action.ExportReportToJSSP`
- `Action.ImportReportFromJSSP`
- `HTMLEditor.OpenInEditor`
- `OpenFunction`
- `Action.CreateFromText`
- `ExportToIDL`
- `Action.ExportToExcel`
- `Action.ImportFromExcel`
- `Action.ImportQualifiers`
- `Action.PreviewGridLayout`
- `Action.CreateElementList`
- `Action.SetFormula`
- `CreateAttribute`
- `DeleteAttribute`

</details>

## Дошли ли тесты до кода, на который ведут ссылки

В таблицах [главного окна](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/PORTING.md) и [окон и плагинов](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/ACTIONS.md) проверены 189 ссылок на реализацию. Ссылка может указывать на обработчик, строку выбора режима или константу. У нескольких действий бывает общий код. Совпадающие пары «файл, строка» объединены.

| Результат LLVM | Уникальных строк |
| --- | ---: |
| Исполнялась хотя бы раз | 128 |
| Счётчик есть, попаданий нет | 24 |
| Для строки нет счётчика в этой сборке | 5 |
| Всего | 157 |

**Из 152 строк со счётчиками выполнено 128, или 84,21%.** Ссылки без счётчика в этот знаменатель не входят. Первичной единицей здесь служит строка по ссылке. Эти строки уже учтены в общих счётчиках, за исключением строк без счётчика. К общему покрытию ничего прибавлять не нужно.

Пример теста в таблице может подтвердить результат через вызов библиотеки. Счётчик отражает весь прогон. По нему нельзя установить, что на эту строку попал именно указанный тест, что пользователь увидел нужное окно или что команда полностью совпадает с Ramus.

В [исходных данных](checks/coverage_48.json) поле `command_lines` содержит путь, номер строки, результат и список пар «имя команды, имя теста». Значение `true` означает попадание, `false` — нулевой счётчик, `null` — отсутствие этой строки в выгрузке. Номер проверяется без замены соседней строкой.

### Счётчик есть, но строка не выполнялась

| Имена команд Ramus | Место в Rust | Пример теста результата |
| --- | --- | --- |
| `refresh_current_page` | [desktop/browser/controls.rs · 100](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/browser/controls.rs#L100) | `browser_refresh_replaces_the_page_without_extending_navigation_history` |
| `SET_ARROW_TILDA` | [desktop/canvas/arrow_menu.rs · 106](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/canvas/arrow_menu.rs#L106) | `leader_click_sets_a_point_keeps_text_fixed_and_shift_removes_it` |
| `MoveAttributeUp`, `MoveAttributeDown` | [desktop/catalog.rs · 926](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/catalog.rs#L926) | `reordering_fields_changes_only_the_chosen_classifier_and_survives_reload` |
| `Action.Recalculate` | [desktop/catalog.rs · 1042](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/catalog.rs#L1042) | `formulas_persist_and_follow_ids` |
| `REMOVE` | [desktop/catalog.rs · 1363](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/catalog.rs#L1363) | `deleting_a_record_may_remove_its_own_formula_but_never_a_foreign_reference_to_its_table` |
| `Action.EListProperties` | [desktop/catalog/matrix/labels.rs · 125](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/catalog/matrix/labels.rs#L125) | `titles_and_available_roles_survive_a_round_trip_and_do_not_change_cell_values` |
| `Action.DeleteElementList` | [desktop/catalog/matrix/manage.rs · 86](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/catalog/matrix/manage.rs#L86) | `deletion_is_one_undo_step_and_requires_review` |
| `Action.QualifiersQualifierAttributes` | [desktop/catalog/options/list.rs · 95](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/catalog/options/list.rs#L95) | `the_catalog_list_owns_distinct_fields_on_its_nodes_with_undo_and_roundtrip` |
| `Action.CopyTableElementToOtherElement` | [desktop/catalog/table_rows.rs · 242](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/catalog/table_rows.rs#L242) | `copying_selected_table_rows_preserves_attachments_and_uses_the_new_rate` |
| `Action.ConvertQualifierToElements`, `Action.ElementsToQualifier` | [desktop/catalog/transform.rs · 239](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/catalog/transform.rs#L239) | `nested_tables_become_a_single_hierarchy_with_the_union_of_fields`, `promotion_reuses_shortcuts_keeps_stream_status_and_combines_back_to_the_same_content` |
| `TableViewPreferencies` | [desktop/catalog/tree.rs · 245](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/catalog/tree.rs#L245) | `saved_view_undo_redo_and_reordering_after_an_edit` |
| `JavaScriptConsole` | [desktop/console/debugger.rs · 434](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/console/debugger.rs#L434) | `debugger_stops_at_a_function_shows_data_and_preserves_the_unsaved_draft` |
| `CreateFunction` | [desktop/files.rs · 844](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/files.rs#L844) | `nested_model_tree_survives_rsf_and_directory` |
| `CENTER_ADDED_SECTORS` | [desktop/hierarchy.rs · 95](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/hierarchy.rs#L95) | `reconnect_and_center_without_scrambling_order` |
| `TUNNEL_ARROW` | [desktop/hierarchy.rs · 592](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/hierarchy.rs#L592) | `explicit_and_missing_tunnels_and_linked_ports_with_different_names` |
| `DeleteModel` | [desktop/organize.rs · 268](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/organize.rs#L268) | `transient_model_removal_and_undo` |
| `CENTER_ALL_SECTORS` | [desktop/panels.rs · 409](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/panels.rs#L409) | `center_all_is_one_undo_retains_selection_and_skips_a_repeat` |
| `FUNCTION_TYPE` | [desktop/properties.rs · 470](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/properties.rs#L470) | `process_types_and_custom_colours_roundtrip_in_native_files` |
| `MODEL_PROPETIES`, `ModelProperties` | [desktop/properties.rs · 830](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/properties.rs#L830) | `round_trip_and_decompose` |
| `Action.RemoveReportSelectedComponents` | [desktop/reports/form.rs · 245](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/reports/form.rs#L245) | `report_component_editing_survives_save_undo_and_template_exchange` |
| `Action.AddTableColumn` | [desktop/reports/form.rs · 340](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/reports/form.rs#L340) | `report_component_editing_survives_save_undo_and_template_exchange` |
| `JOIN_ARROWS` | [desktop/streams/join.rs · 178](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/streams/join.rs#L178) | `union_by_id_keeps_primary_route_order_distinct_namesakes_and_original_keyed_status` |
| `ARROW_COPY_VISUAL` | [desktop/style_copy.rs · 46](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/style_copy.rs#L46) | `copy_arrow_appearance_preserves_alternative_text_positions_and_stream_rows` |
| `Action.ChangePassword` | [desktop/team/personal.rs · 53](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/desktop/team/personal.rs#L53) | `changing_my_key_reconnects_without_losing_local_changes_or_authority` |

### Строка не вошла в выгрузку LLVM

| Имена команд Ramus | Место в Rust | Пример теста результата |
| --- | --- | --- |
| `FUNCTION_TYPE_KOMPLEX` | [model.rs · 27](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/model.rs#L27) | `process_types_and_custom_colours_roundtrip_in_native_files` |
| `FUNCTION_TYPE_PROCESS` | [model.rs · 28](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/model.rs#L28) | `process_types_and_custom_colours_roundtrip_in_native_files` |
| `FUNCTION_TYPE_PROCESS_PART` | [model.rs · 29](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/model.rs#L29) | `process_types_and_custom_colours_roundtrip_in_native_files` |
| `FUNCTION_TYPE_OPERATION` | [model.rs · 30](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/model.rs#L30) | `process_types_and_custom_colours_roundtrip_in_native_files` |
| `FUNCTION_TYPE_ACTION` | [model.rs · 31](https://github.com/Merrcurys/Tamus/blob/6103f89da82f223c4f3e5160e84b2dcb4874f542/rust/model.rs#L31) | `process_types_and_custom_colours_roundtrip_in_native_files` |

## Повторить замер

Потребуются Linux x64, Rust и [зависимости настольной сборки](README.md). Для этой проверки достаточно копий учебных моделей в `tests/data/models`. Тесты совместной работы открывают порт на локальной машине. Для временных файлов сборки требуется несколько гигабайт свободного места.

```sh
rustup component add llvm-tools-preview
python3 -B checks/rust_coverage.py --trace-actions --json /tmp/tamus-lines.json
```

Скрипт проверяет текущую рабочую копию на этой машине. Выберите новое имя JSON. Существующий файл не заменяется. Для сравнения с сохранённой таблицей запустите скрипт из чистой копии ревизии `6103f89`. Изменения компилятора, исходников или набора функций могут изменить и знаменатель.

Для отправленной ветки с изменениями кода пометка `[coverage]` в сообщении последнего коммита включает дополнительный замер после упаковки на той же машине Linux x64. Это отдельная компиляция со счётчиками и повторный прогон тестов. Результат записывается в `coverage.json` архива [Review-linux-x86_64 №48](https://github.com/Merrcurys/Tamus/actions/runs/52174393939/artifacts/18003475458). Архив GitHub временный. В репозитории есть отдельная копия данных из журнала. Вторая пометка `[trace-actions]` включает отдельные прогоны связанных тестов. В той же проверке клиент трижды проходит журнал из 105 версий на локальном сервере. Новых заданий в матрице для этого нет.
