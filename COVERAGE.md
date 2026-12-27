# Покрытие кода Tamus на Rust

[Исходники №41](https://github.com/Merrcurys/Tamus/tree/6ca698d44b65f56e257379c95295e7d94c363311) · [Журнал Linux x64](https://github.com/Merrcurys/Tamus/actions/runs/52162774850/job/161299354075) · [Счётчики по 318 файлам и список тестов](checks/coverage_41.json) · [Скрипт расчёта](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/checks/rust_coverage.py)

**Тесты выполнили 62 564 из 81 953 исполняемых строк приложения, или 76,34%.** В этом прогоне LLVM не зарегистрировал выполнение 19 389 строк. Из них 16 483 приходятся на интерфейс. Тест может выполнить строку и при этом не заметить ошибку в результате.

| Часть кода | Выполнено | Исполняемых строк | Без попаданий | Покрытие №41 | №40 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Библиотека | 36 810 | 39 249 | 2 439 | 93,79% | 93,79% |
| Интерфейс | 25 004 | 41 487 | 16 483 | 60,27% | 60,22% |
| Командная строка | 750 | 1 217 | 467 | 61,63% | 61,63% |
| **Вся выборка** | 62 564 | 81 953 | 19 389 | 76,34% | 76,33% |

[В №40](https://github.com/Merrcurys/Tamus/tree/93987ec78d12cb94ed4900c8dba351eaa81ade5f) выполнились 62 508 из 81 895 строк. [Счётчики №40](checks/coverage_40.json) и более ранние замеры [№38](checks/coverage_38.json) и [№37](checks/coverage_37.json) сохранены отдельно. Между прогонами меняются тесты и сам код, поэтому разница в числе выполненных строк включает оба эффекта.

В [таблице команд №41](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/ACTIONS.md) есть проверяемые аналоги для **161 из 162 действий Ramus (99,38%)**. В журнале тестов обнаружено 118 различных проверок, на которые ссылается таблица. Одно действие может затрагивать несколько модулей, один тест может проверять несколько действий. По этим двум долям нельзя вычислить процент готовности к переходу с Ramus. Для решения нужны [совместимость данных, установка, печать и проверка на рабочих проектах](STATUS.md).

## Как получены числа

- Сборка для Linux x86_64 с обычным набором функций, включая `desktop`. Компилятор `rustc 1.101.0 (4fe83d837 2026-12-22)`. Профиль без отладочных символов и инкрементального кэша, 48 единиц генерации кода, `-C instrument-coverage` для кода приложения.
- В обычном прогоне прошли 979 тестов рабочего пространства, пропусков и падений нет. Два теста относятся к отдельному пакету печати. Для остальных 977 сверили имена в обычном прогоне и под LLVM. Учебные проекты Ramus входят в [набор для тестов](tests/data/models/README.md).
- Граница измерения задана исполняемым файлом `tamus` без `cfg(test)`. В выгрузке LLVM подсчитаны уникальные пары «файл в `rust/`, номер строки» с записью `DA`. В интерфейс входят исходники `rust/desktop`. Командная строка включает `rust/main.rs` и модули `*_cli.rs`. В библиотеку входит остальной код из `rust/`.
- Профили интеграционных тестов и запущенных ими процессов, тестов библиотеки и тестов программы обработаны тремя отдельными группами. Условная компиляция `cfg(test)` может менять тело функции. После выгрузки каждую строку учитываем один раз. Тестовые функции, не встречающиеся в обычной сборке, исключены.
- Отдельные запуски Java, Python, X11 и Wayland, проверки пакетов, ручные действия, ветки только для Windows и macOS, сторонние библиотеки и прежний интерфейс в подсчёт не входят.

## Где осталось больше всего непроверенного кода

В интерфейсе объединяем файл первого уровня и одноимённый подкаталог. Например, к классификаторам относятся `desktop/catalog.rs` и `desktop/catalog/`. Эти строки уже учтены в сводке выше.

| Раздел | Файлов | Выполнено | Исполняемых строк | Без попаданий | Покрытие |
| --- | ---: | ---: | ---: | ---: | ---: |
| Классификаторы | 48 | 7 286 | 13 820 | 6 534 | 52,72% |
| Панели | 2 | 666 | 1 323 | 657 | 50,34% |
| Отчёты | 7 | 1 355 | 2 001 | 646 | 67,72% |
| Иерархия | 2 | 189 | 790 | 601 | 23,92% |
| Консоль | 2 | 177 | 723 | 546 | 24,48% |
| Редактор диаграммы | 8 | 1 362 | 1 895 | 533 | 71,87% |
| Управление доступом | 2 | 250 | 721 | 471 | 34,67% |

### Десять файлов с наибольшим числом строк без попаданий

| Файл в `rust/` | Выполнено | Всего | Без попаданий | Покрытие |
| --- | ---: | ---: | ---: | ---: |
| [`desktop/catalog.rs`](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/catalog.rs) | 746 | 1 376 | 630 | 54,22% |
| [`desktop/panels.rs`](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/panels.rs) | 472 | 1 037 | 565 | 45,52% |
| [`desktop/navigator.rs`](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/navigator.rs) | 368 | 824 | 456 | 44,66% |
| [`desktop/hierarchy.rs`](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/hierarchy.rs) | 101 | 482 | 381 | 20,95% |
| [`desktop/catalog/relocate.rs`](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/catalog/relocate.rs) | 120 | 470 | 350 | 25,53% |
| [`desktop/canvas.rs`](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/canvas.rs) | 822 | 1 163 | 341 | 70,68% |
| [`desktop/catalog/combine.rs`](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/catalog/combine.rs) | 134 | 452 | 318 | 29,65% |
| [`desktop/team.rs`](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/team.rs) | 840 | 1 150 | 310 | 73,04% |
| [`desktop/charts.rs`](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/charts.rs) | 399 | 707 | 308 | 56,44% |
| [`desktop/properties.rs`](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/properties.rs) | 527 | 831 | 304 | 63,42% |

Во всех 318 файлах с исполняемыми строками есть хотя бы одно попадание.

## Что получилось по действиям без повторов

Список из 162 действий и список строк отвечают на разные вопросы. Одной строке могут соответствовать «Вверх» и «Вниз». У одного действия могут быть разные точки входа. Применяем те же 28 пар, что и в [таблице действий](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/ACTIONS.md). Для каждого действия с полным набором ссылок достаточно хотя бы одного попадания по любой из них.

| Что видно в этом прогоне | Действий |
| --- | ---: |
| Выполнена хотя бы одна строка по ссылке | 89 |
| Есть измеримые строки, ни одна не выполнялась | 67 |
| Нет измеримых строк по ссылкам | 5 |
| Нет полного набора ссылок, регистрация демоверсии | 1 |
| Всего | 162 |

**У 89 из 156 действий с измеримыми ссылками (57,05%) есть попадание.** По именам тестов подтверждена связь с журналом у 161 действия. Совпадение имени теста проверяет связь с таблицей. По попаданию нельзя доказать проверку обеих кнопок, всех вариантов диалога или конкретного пути исполнения.

Разные результаты по паре ссылок у следующих действий — `EXPORT_REPORT_TO_XML`, `REMOVE`, `JOIN_ROWS`, `CONTEXT`, `LOAD_FROM_PARALEL`. Каждое учтено один раз.

Воспроизвести подсчёт можно без компиляции. Скрипт [command_hits.py](checks/command_hits.py) использует сохранённый JSON и соответствия из таблиц этой версии.

```sh
python3 -B checks/command_hits.py checks/coverage_41.json --missing
```

## Дошли ли тесты до кода, на который ведут ссылки

В таблицах [главного окна](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/PORTING.md) и [окон и плагинов](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/ACTIONS.md) проверены 189 ссылок на реализацию. Ссылка может указывать на обработчик, строку выбора режима или константу. У нескольких действий бывает общий код. Совпадающие пары «файл, строка» объединены.

| Результат LLVM | Уникальных строк |
| --- | ---: |
| Исполнялась хотя бы раз | 85 |
| Счётчик есть, попаданий нет | 67 |
| Для строки нет счётчика в этой сборке | 5 |
| Всего | 157 |

**Из 152 строк со счётчиками выполнено 85, или 55,92%.** Ссылки без счётчика в этот знаменатель не входят. Первичной единицей здесь служит строка по ссылке. Эти строки уже учтены в общих счётчиках, за исключением строк без счётчика. К общему покрытию ничего прибавлять не нужно.

Пример теста в таблице может подтвердить результат через вызов библиотеки. Счётчик отражает весь прогон. По нему нельзя установить, что на эту строку попал именно указанный тест, что пользователь увидел нужное окно или что команда полностью совпадает с Ramus.

В [исходных данных](checks/coverage_41.json) поле `command_lines` содержит путь, номер строки, результат и список пар «имя команды, имя теста». Значение `true` означает попадание, `false` — нулевой счётчик, `null` — отсутствие этой строки в выгрузке. Номер проверяется без замены соседней строкой.

### Счётчик есть, но строка не выполнялась

| Имена команд Ramus | Место в Rust | Пример теста результата |
| --- | --- | --- |
| `About` | [desktop/about.rs · 60](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/about.rs#L60) | `only_a_build_number_and_abbreviated_revision_are_shown` |
| `refresh_current_page` | [desktop/browser/controls.rs · 100](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/browser/controls.rs#L100) | `browser_refresh_replaces_the_page_without_extending_navigation_history` |
| `EXTERNAL_REFERENCE_TOOL` | [desktop/canvas.rs · 548](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/canvas.rs#L548) | `toggling_the_label_background_never_removes_the_note_or_the_callout` |
| `DATA_STORE_TOOL` | [desktop/canvas.rs · 549](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/canvas.rs#L549) | `toggling_the_label_background_never_removes_the_note_or_the_callout` |
| `SET_ARROW_TILDA` | [desktop/canvas/arrow_menu.rs · 106](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/canvas/arrow_menu.rs#L106) | `leader_click_sets_a_point_keeps_text_fixed_and_shift_removes_it` |
| `ADD`, `CreateChildElement`, `CreateElement` | [desktop/catalog.rs · 340](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/catalog.rs#L340) | `catalog_tree_attributes_and_projections` |
| `Action.ExportToExcel` | [desktop/catalog.rs · 370](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/catalog.rs#L370) | `workbook_preserves_tree_codes_typed_dates_and_literal_formulas` |
| `ADD_CHILD` | [desktop/catalog.rs · 860](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/catalog.rs#L860) | `catalog_tree_attributes_and_projections` |
| `MoveAttributeUp`, `MoveAttributeDown` | [desktop/catalog.rs · 926](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/catalog.rs#L926) | `reordering_fields_changes_only_the_chosen_classifier_and_survives_reload` |
| `Action.Recalculate` | [desktop/catalog.rs · 1042](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/catalog.rs#L1042) | `formulas_persist_and_follow_ids` |
| `MOVE_UP`, `MOVE_DOWN` | [desktop/catalog.rs · 1318](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/catalog.rs#L1318) | `insert_on_either_side_then_change_depth_without_splitting_a_branch` |
| `LEVEL_UP`, `LEVEL_DOWN` | [desktop/catalog.rs · 1345](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/catalog.rs#L1345) | `insert_on_either_side_then_change_depth_without_splitting_a_branch` |
| `REMOVE` | [desktop/catalog.rs · 1363](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/catalog.rs#L1363) | `deleting_a_record_may_remove_its_own_formula_but_never_a_foreign_reference_to_its_table` |
| `JOIN_ROWS` | [desktop/catalog.rs · 1371](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/catalog.rs#L1371) | `consolidate_descendants_and_distinct_typed_values_without_reinterpreting_integer_ids` |
| `Action.ShowHistory` | [desktop/catalog/history.rs · 257](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/catalog/history.rs#L257) | `history_picker_finds_earlier_values_and_restores_as_a_new_undoable_change` |
| `Action.EListProperties` | [desktop/catalog/matrix/labels.rs · 125](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/catalog/matrix/labels.rs#L125) | `titles_and_available_roles_survive_a_round_trip_and_do_not_change_cell_values` |
| `Action.DeleteElementList` | [desktop/catalog/matrix/manage.rs · 86](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/catalog/matrix/manage.rs#L86) | `deletion_is_one_undo_step_and_requires_review` |
| `Action.QualifiersQualifierAttributes` | [desktop/catalog/options/list.rs · 95](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/catalog/options/list.rs#L95) | `the_catalog_list_owns_distinct_fields_on_its_nodes_with_undo_and_roundtrip` |
| `Action.CopyTableElementToOtherElement` | [desktop/catalog/table_rows.rs · 242](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/catalog/table_rows.rs#L242) | `copying_selected_table_rows_preserves_attachments_and_uses_the_new_rate` |
| `Action.ConvertQualifierToElements`, `Action.ElementsToQualifier` | [desktop/catalog/transform.rs · 239](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/catalog/transform.rs#L239) | `nested_tables_become_a_single_hierarchy_with_the_union_of_fields`, `promotion_reuses_shortcuts_keeps_stream_status_and_combines_back_to_the_same_content` |
| `TableViewPreferencies` | [desktop/catalog/tree.rs · 245](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/catalog/tree.rs#L245) | `saved_view_undo_redo_and_reordering_after_an_edit` |
| `Action.CreateChart` | [desktop/charts.rs · 377](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/charts.rs#L377) | `chart_set_and_files_roundtrip` |
| `Action.DeleteChart`, `Action.DeleteChartSet` | [desktop/charts.rs · 440](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/charts.rs#L440) | `chart_set_and_files_roundtrip` |
| `Action.CreateChartSet` | [desktop/charts.rs · 524](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/charts.rs#L524) | `chart_set_and_files_roundtrip` |
| `JavaScriptConsole` | [desktop/console/debugger.rs · 434](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/console/debugger.rs#L434) | `debugger_stops_at_a_function_shows_data_and_preserves_the_unsaved_draft` |
| `ExportToIDL` | [desktop/files.rs · 748](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/files.rs#L748) | `editable_idef0_across_encodings_and_archives` |
| `CreateFunction` | [desktop/files.rs · 823](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/files.rs#L823) | `nested_model_tree_survives_rsf_and_directory` |
| `CENTER_ADDED_SECTORS` | [desktop/hierarchy.rs · 95](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/hierarchy.rs#L95) | `reconnect_and_center_without_scrambling_order` |
| `BRAKE_DFDSROLE_CONNECTION` | [desktop/hierarchy.rs · 113](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/hierarchy.rs#L113) | `dfds_role_detach_is_independent_of_stream_data_and_explicit_owner` |
| `OPEN_TAB` | [desktop/hierarchy.rs · 131](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/hierarchy.rs#L131) | `opening_a_match_in_a_tab_records_exactly_one_location` |
| `SET_LOOK_FOR_CHILDRENS_FONT` | [desktop/hierarchy.rs · 159](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/hierarchy.rs#L159) | `selective_process_style_skips_special_nodes_and_keeps_saved_undo_history` |
| `SET_LOOK_FOR_CHILDRENS_BACKGROUND` | [desktop/hierarchy.rs · 160](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/hierarchy.rs#L160) | `selective_process_style_skips_special_nodes_and_keeps_saved_undo_history` |
| `SET_LOOK_FOR_CHILDRENS_FOREGROUND` | [desktop/hierarchy.rs · 161](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/hierarchy.rs#L161) | `selective_process_style_skips_special_nodes_and_keeps_saved_undo_history` |
| `SET_LOOK_FOR_CHILDRENS` | [desktop/hierarchy.rs · 165](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/hierarchy.rs#L165) | `style_propagation_and_invalid_removals_do_not_lose_content` |
| `CREATE_PARALEL` | [desktop/hierarchy.rs · 180](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/hierarchy.rs#L180) | `branch_is_self_contained_and_keeps_only_reachable_data` |
| `LOAD_FROM_PARALEL` | [desktop/hierarchy.rs · 188](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/hierarchy.rs#L188) | `imported_hierarchy_and_joint_ids_survive_undo` |
| `TUNNEL_ARROW` | [desktop/hierarchy.rs · 592](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/hierarchy.rs#L592) | `explicit_and_missing_tunnels_and_linked_ports_with_different_names` |
| `EXPORT_TO_IMAGES` | [desktop/images.rs · 274](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/images.rs#L274) | `export_all_five_ramus_image_formats_with_real_sizes_and_original_sheet_numbers` |
| `DeleteModel` | [desktop/organize.rs · 268](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/organize.rs#L268) | `transient_model_removal_and_undo` |
| `EXIT`, `Action.Exit` | [desktop/panels.rs · 134](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/panels.rs#L134) | `native_caption_commands_are_independent_from_save_and_undo` |
| `Action.ExportToHTML` | [desktop/panels.rs · 150](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/panels.rs#L150) | `offline_project_links_are_complete_and_downloads_are_optional` |
| `FUNCTION_MOVE` | [desktop/panels.rs · 222](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/panels.rs#L222) | `pointer_motion_reroutes_all_four_sides_before_release_with_one_undo` |
| `IDEF0_NET` | [desktop/panels.rs · 307](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/panels.rs#L307) | `ramus_keys_round_trip_without_replacing_shortcuts_or_touching_the_project` |
| `CENTER_ALL_SECTORS` | [desktop/panels.rs · 406](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/panels.rs#L406) | `center_all_is_one_undo_retains_selection_and_skips_a_repeat` |
| `CONTEXT` | [desktop/panels.rs · 461](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/panels.rs#L461) | `f1_guide_can_be_filtered_and_closed_without_touching_the_project` |
| `WindowsControl.simple`, `WindowsControl.classic` | [desktop/panels/docking.rs · 135](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/panels/docking.rs#L135) | `simple_and_classic_modes_preserve_the_chosen_layout_without_changing_the_project` |
| `OPEN_WEB_SERVER`, `open_web_server` | [desktop/preview.rs · 137](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/preview.rs#L137) | `local_preview_reloads_the_explicit_snapshot_without_exposing_attachments_or_writing_files` |
| `PRINT`, `Action.Print` | [desktop/print.rs · 205](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/print.rs#L205) | `sends_pdf_and_exact_options_to_a_local_test_double_without_submitting_real_jobs` |
| `Action.PreviewGridLayout` | [desktop/print/overview.rs · 80](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/print/overview.rs#L80) | `printed_pages_keep_physical_selection_and_cannot_reuse_a_wrong_preview` |
| `PROJECT_OPTIONS`, `ProjectPreferences` | [desktop/project_options.rs · 364](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/project_options.rs#L364) | `project_options_target_the_base_function_from_a_child_and_undo_every_field_together` |
| `DFDS_ROLE_TOOL` | [desktop/properties.rs · 359](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/properties.rs#L359) | `role_picker_cancel_and_undo_preserve_link_and_stream_allocation` |
| `FUNCTION_TYPE` | [desktop/properties.rs · 470](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/properties.rs#L470) | `process_types_and_custom_colours_roundtrip_in_native_files` |
| `MODEL_PROPETIES`, `ModelProperties` | [desktop/properties.rs · 830](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/properties.rs#L830) | `round_trip_and_decompose` |
| `Action.RemoveReportSelectedComponents` | [desktop/reports/form.rs · 245](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/reports/form.rs#L245) | `report_component_editing_survives_save_undo_and_template_exchange` |
| `Action.AddTableColumn` | [desktop/reports/form.rs · 340](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/reports/form.rs#L340) | `report_component_editing_survives_save_undo_and_template_exchange` |
| `EXPORT_REPORT_TO_HTML` | [desktop/reports/mod.rs · 307](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/reports/mod.rs#L307) | `exchange_a_report_template_as_xml_then_generate_html_on_the_target` |
| `Action.ExportReportToJSSP` | [desktop/reports/mod.rs · 312](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/reports/mod.rs#L312) | `report_source_exchange_preserves_unicode_and_escaped_values` |
| `Action.ExportReportToXML` | [desktop/reports/mod.rs · 315](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/reports/mod.rs#L315) | `exchange_a_report_template_as_xml_then_generate_html_on_the_target` |
| `IMPORT_REPORT_FROM_XML`, `Action.ImportReportFromXML` | [desktop/reports/mod.rs · 325](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/reports/mod.rs#L325) | `exchange_a_report_template_as_xml_then_generate_html_on_the_target` |
| `Action.ImportReportFromJSSP` | [desktop/scripts.rs · 180](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/scripts.rs#L180) | `report_source_exchange_preserves_unicode_and_escaped_values` |
| `Action.RemoveModule` | [desktop/scripts.rs · 734](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/scripts.rs#L734) | `unsupported_modules_have_no_effect_and_round_trip_unchanged` |
| `JOIN_ARROWS` | [desktop/streams/join.rs · 178](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/streams/join.rs#L178) | `union_by_id_keeps_primary_route_order_distinct_namesakes_and_original_keyed_status` |
| `SHOW_STREAMS`, `streams` | [desktop/streams/register.rs · 221](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/streams/register.rs#L221) | `register_tracks_unsaved_names_links_and_roles_and_removes_only_unreferenced_rows` |
| `DFDS_ROLE_COPY_VISUAL` | [desktop/style_copy.rs · 36](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/style_copy.rs#L36) | `shared_role_records_style_across_models_and_validate_size_before_editing` |
| `ARROW_COPY_VISUAL` | [desktop/style_copy.rs · 46](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/style_copy.rs#L46) | `copy_arrow_appearance_preserves_alternative_text_positions_and_stream_rows` |
| `Action.ChangePassword` | [desktop/team/personal.rs · 53](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/team/personal.rs#L53) | `changing_my_key_reconnects_without_losing_local_changes_or_authority` |
| `USER_TEMPLATES` | [desktop/templates.rs · 271](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/desktop/templates.rs#L271) | `personal_library_persists_renames_and_deletion_without_overwriting_other_windows` |

### Строка не вошла в выгрузку LLVM

| Имена команд Ramus | Место в Rust | Пример теста результата |
| --- | --- | --- |
| `FUNCTION_TYPE_KOMPLEX` | [model.rs · 27](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/model.rs#L27) | `process_types_and_custom_colours_roundtrip_in_native_files` |
| `FUNCTION_TYPE_PROCESS` | [model.rs · 28](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/model.rs#L28) | `process_types_and_custom_colours_roundtrip_in_native_files` |
| `FUNCTION_TYPE_PROCESS_PART` | [model.rs · 29](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/model.rs#L29) | `process_types_and_custom_colours_roundtrip_in_native_files` |
| `FUNCTION_TYPE_OPERATION` | [model.rs · 30](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/model.rs#L30) | `process_types_and_custom_colours_roundtrip_in_native_files` |
| `FUNCTION_TYPE_ACTION` | [model.rs · 31](https://github.com/Merrcurys/Tamus/blob/6ca698d44b65f56e257379c95295e7d94c363311/rust/model.rs#L31) | `process_types_and_custom_colours_roundtrip_in_native_files` |

## Повторить замер

Потребуются Linux x64, Rust и [зависимости настольной сборки](README.md). Для этой проверки достаточно копий учебных моделей в `tests/data/models`. Тесты совместной работы открывают порт на локальной машине. Для временных файлов сборки требуется несколько гигабайт свободного места.

```sh
rustup component add llvm-tools-preview
python3 -B checks/rust_coverage.py --json /tmp/tamus-lines.json
```

Скрипт проверяет текущую рабочую копию на этой машине. Выберите новое имя JSON. Существующий файл не заменяется. Для сравнения с сохранённой таблицей запустите скрипт из чистой копии ревизии `6ca698d`. Изменения компилятора, исходников или набора функций могут изменить и знаменатель.

Для отправленной ветки с изменениями кода пометка `[coverage]` в сообщении последнего коммита включает дополнительный замер после упаковки на той же машине Linux x64. Это отдельная компиляция со счётчиками и повторный прогон тестов. Результат записывается в `coverage.json` архива [Review-linux-x86_64 №41](https://github.com/Merrcurys/Tamus/actions/runs/52162774850/artifacts/17997697375). Архив GitHub временный. В репозитории есть отдельная копия данных из журнала. В той же проверке клиент трижды проходит журнал из 105 версий на локальном сервере. Новых заданий в матрице для этого нет.
