# Покрытие кода Tamus на Rust

[Исходники №50](https://github.com/Merrcurys/Tamus/tree/68ce07a42f6c4bd98bdf99ae63eb07215828e746) · [Журнал Linux x64](https://github.com/Merrcurys/Tamus/actions/runs/52181211798/job/161358893457) · [Счётчики по 328 файлам и список тестов](checks/coverage_50.json) · [Скрипт расчёта](https://github.com/Merrcurys/Tamus/blob/68ce07a42f6c4bd98bdf99ae63eb07215828e746/checks/rust_coverage.py)

**Тесты выполнили 68 186 из 83 269 исполняемых строк приложения, или 81,89%.** В этом прогоне LLVM не зарегистрировал выполнение 15 083 строк. Из них 12 136 приходятся на интерфейс. Тест может выполнить строку и при этом не заметить ошибку в результате.

| Часть кода | Выполнено | Исполняемых строк | Без попаданий | Покрытие №50 | №48 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Библиотека | 37 463 | 39 943 | 2 480 | 93,79% | 93,77% |
| Интерфейс | 29 929 | 42 065 | 12 136 | 71,15% | 66,13% |
| Командная строка | 794 | 1 261 | 467 | 62,97% | 61,72% |
| **Вся выборка** | 68 186 | 83 269 | 15 083 | 81,89% | 79,33% |

[В №48](https://github.com/Merrcurys/Tamus/tree/6103f89da82f223c4f3e5160e84b2dcb4874f542) выполнились 65 811 из 82 959 строк. [Счётчики №48](checks/coverage_48.json) и более ранние замеры [№40](checks/coverage_40.json), [№38](checks/coverage_38.json) и [№37](checks/coverage_37.json) сохранены отдельно. Между прогонами меняются тесты и сам код, поэтому разница в числе выполненных строк включает оба эффекта.

В [таблице команд №50](https://github.com/Merrcurys/Tamus/blob/68ce07a42f6c4bd98bdf99ae63eb07215828e746/ACTIONS.md) есть проверяемые аналоги для **161 из 162 действий Ramus (99,38%)**. В журнале тестов обнаружено 118 различных проверок, на которые ссылается таблица. Одно действие может затрагивать несколько модулей, один тест может проверять несколько действий. По этим двум долям нельзя вычислить процент готовности к переходу с Ramus. Для решения нужны [совместимость данных, установка, печать и проверка на рабочих проектах](STATUS.md).

## Как получены числа

- Сборка для Linux x86_64 с обычным набором функций, включая `desktop`. Компилятор `rustc 1.101.0 (4fe83d837 2026-12-22)`. Профиль без отладочных символов и инкрементального кэша, 48 единиц генерации кода, `-C instrument-coverage` для кода приложения.
- В обычном прогоне успешно завершились все тесты рабочего пространства (1 051 из 1 051). Два теста относятся к отдельному пакету печати. Для остальных тестов (1 049) сверили имена в обычном прогоне и под LLVM. Учебные проекты Ramus входят в [набор для тестов](tests/data/models/README.md).
- Граница измерения задана исполняемым файлом `tamus` без `cfg(test)`. В выгрузке LLVM подсчитаны уникальные пары «файл в `rust/`, номер строки» с записью `DA`. В интерфейс входят исходники `rust/desktop`. Командная строка включает `rust/main.rs` и модули `*_cli.rs`. В библиотеку входит остальной код из `rust/`.
- Профили интеграционных тестов и запущенных ими процессов, тестов библиотеки и тестов программы обработаны тремя отдельными группами. Условная компиляция `cfg(test)` может менять тело функции. После выгрузки каждую строку учитываем один раз. Тестовые функции, не встречающиеся в обычной сборке, исключены.
- Отдельные запуски Java, Python, X11 и Wayland, проверки пакетов, ручные действия, ветки только для Windows и macOS, сторонние библиотеки и прежний интерфейс в подсчёт не входят.

## Где осталось больше всего непроверенного кода

В интерфейсе объединяем файл первого уровня и одноимённый подкаталог. Например, к классификаторам относятся `desktop/catalog.rs` и `desktop/catalog/`. Эти строки уже учтены в сводке выше.

| Раздел | Файлов | Выполнено | Исполняемых строк | Без попаданий | Покрытие |
| --- | ---: | ---: | ---: | ---: | ---: |
| Классификаторы | 48 | 8 799 | 13 856 | 5 057 | 63,50% |
| Отчёты | 7 | 1 500 | 2 005 | 505 | 74,81% |
| Управление доступом | 2 | 250 | 721 | 471 | 34,67% |
| Иерархия | 2 | 328 | 790 | 462 | 41,52% |
| Навигатор | 1 | 368 | 824 | 456 | 44,66% |
| Редактор диаграммы | 8 | 1 454 | 1 895 | 441 | 76,73% |
| Совместная работа | 5 | 1 408 | 1 724 | 316 | 81,67% |

### Десять файлов с наибольшим числом строк без попаданий

| Файл в `rust/` | Выполнено | Всего | Без попаданий | Покрытие |
| --- | ---: | ---: | ---: | ---: |
| [`desktop/navigator.rs`](https://github.com/Merrcurys/Tamus/blob/68ce07a42f6c4bd98bdf99ae63eb07215828e746/rust/desktop/navigator.rs) | 368 | 824 | 456 | 44,66% |
| [`desktop/catalog.rs`](https://github.com/Merrcurys/Tamus/blob/68ce07a42f6c4bd98bdf99ae63eb07215828e746/rust/desktop/catalog.rs) | 1 004 | 1 392 | 388 | 72,13% |
| [`desktop/catalog/grouping/dialog.rs`](https://github.com/Merrcurys/Tamus/blob/68ce07a42f6c4bd98bdf99ae63eb07215828e746/rust/desktop/catalog/grouping/dialog.rs) | 100 | 392 | 292 | 25,51% |
| [`desktop/canvas.rs`](https://github.com/Merrcurys/Tamus/blob/68ce07a42f6c4bd98bdf99ae63eb07215828e746/rust/desktop/canvas.rs) | 875 | 1 163 | 288 | 75,24% |
| [`desktop/admin/mod.rs`](https://github.com/Merrcurys/Tamus/blob/68ce07a42f6c4bd98bdf99ae63eb07215828e746/rust/desktop/admin/mod.rs) | 101 | 384 | 283 | 26,30% |
| [`desktop/catalog/removal.rs`](https://github.com/Merrcurys/Tamus/blob/68ce07a42f6c4bd98bdf99ae63eb07215828e746/rust/desktop/catalog/removal.rs) | 104 | 368 | 264 | 28,26% |
| [`desktop/catalog/icons/mod.rs`](https://github.com/Merrcurys/Tamus/blob/68ce07a42f6c4bd98bdf99ae63eb07215828e746/rust/desktop/catalog/icons/mod.rs) | 195 | 447 | 252 | 43,62% |
| [`main.rs`](https://github.com/Merrcurys/Tamus/blob/68ce07a42f6c4bd98bdf99ae63eb07215828e746/rust/main.rs) | 498 | 749 | 251 | 66,49% |
| [`desktop/panels.rs`](https://github.com/Merrcurys/Tamus/blob/68ce07a42f6c4bd98bdf99ae63eb07215828e746/rust/desktop/panels.rs) | 792 | 1 040 | 248 | 76,15% |
| [`desktop/hierarchy.rs`](https://github.com/Merrcurys/Tamus/blob/68ce07a42f6c4bd98bdf99ae63eb07215828e746/rust/desktop/hierarchy.rs) | 240 | 482 | 242 | 49,79% |

Во всех 328 файлах с исполняемыми строками есть хотя бы одно попадание.

## Пересчитать без сборки

В корне репозитория запустите [скрипт сводки](checks/progress.py). Нужен Python 3.10 или новее. Git, компилятор Rust и сам Ramus здесь не требуются.

```sh
python3 -B checks/progress.py checks/coverage_50.json
python3 -B checks/progress.py checks/coverage_50.json --missing
python3 -B checks/progress.py checks/coverage_50.json --json
```

Первая команда сводит счётчики отдельных файлов, вторая перечисляет действия, ссылки на строки и остаток по файлам. В третьей вывод пригоден для обработки программами. Ссылки относятся к [измеренной версии](https://github.com/Merrcurys/Tamus/tree/68ce07a42f6c4bd98bdf99ae63eb07215828e746). Для пересчёта используйте таблицы команд, с которыми опубликован JSON. Скрипт проверяет набор команд и имена тестов. Результат показывает выполненный код и проверенные действия. Единого процента завершения переноса из этих чисел получить нельзя.

## Что получилось по действиям без повторов

Список из 162 действий и список строк отвечают на разные вопросы. Одной строке могут соответствовать «Вверх» и «Вниз». У одного действия могут быть разные точки входа. Применяем те же 28 пар, что и в [таблице действий](https://github.com/Merrcurys/Tamus/blob/68ce07a42f6c4bd98bdf99ae63eb07215828e746/ACTIONS.md). Для каждого действия с полным набором ссылок достаточно хотя бы одного попадания по любой из них.

| Что видно в этом прогоне | Действий |
| --- | ---: |
| Выполнена хотя бы одна строка по ссылке | 156 |
| Есть измеримые строки, ни одна не выполнялась | 0 |
| Нет измеримых строк по ссылкам | 5 |
| Нет полного набора ссылок, регистрация демоверсии | 1 |
| Всего | 162 |

**У 156 из 156 действий с измеримыми ссылками (100,00%) есть попадание.** По именам тестов подтверждена связь с журналом у 161 действия. Совпадение имени теста проверяет связь с таблицей. По попаданию нельзя доказать проверку обеих кнопок, всех вариантов диалога или конкретного пути исполнения.

У команд с двумя измеримыми ссылками результаты обеих строк совпали.

Воспроизвести подсчёт можно без компиляции. Скрипт [command_hits.py](checks/command_hits.py) использует сохранённый JSON и соответствия из таблиц этой версии.

```sh
python3 -B checks/command_hits.py checks/coverage_50.json --missing
```

## Что проверяет тест, названный рядом с командой

**В отдельном запуске указанный в таблице тест дошёл до строки реализации у 49 из 156 действий с измеримыми ссылками (31,41%).** У остальных 107 таких попаданий нет. Это проверка связи между тестом и выбранным местом в коде. Например, тест может вызвать библиотеку без показа диалога, а выполнение строки с объявлением списка кнопок не доказывает, что пользователь нажал каждую из них.

Каждый из 118 разных тестов запускался отдельно. Перед каждым запуском задаём новый каталог для счётчиков. [Скрипт проверки](https://github.com/Merrcurys/Tamus/blob/68ce07a42f6c4bd98bdf99ae63eb07215828e746/checks/command_traces.py) требует точного совпадения полного имени и успешного завершения только одного теста. Проверяем каждую пару «ссылка на реализацию и связанный тест». Если действие встречается в двух меню, достаточно одной такой пары с попаданием. Счётчики дополнительных запусков не меняют сводку покрытия строк.

| Где выполнена указанная строка | Действий |
| --- | ---: |
| В общем прогоне и отдельно | 49 |
| Только в общем прогоне | 107 |
| Только при отдельном запуске | 0 |
| Ни в одном из двух | 0 |
| Всего со счётчиком в рабочей версии | 156 |

Поле `command_tests` в [исходных данных](checks/coverage_50.json) содержит 189 записей. В каждой указаны ключ Ramus, тестовая программа, полное имя теста и попадание. `null` означает отсутствие измеримой строки в исходной сборке или в проверяемой программе. Для 7 ссылок на измеримые строки в отдельной программе не нашлось счётчика. Сравнение учитывает их среди случаев без подтверждённого попадания.

<details>
<summary>Действия с попаданием только в общем прогоне · 107</summary>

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
- `FUNCTION_TYPE`
- `REMOVE`
- `JOIN_ROWS`
- `JOIN_ARROWS`
- `EXTERNAL_REFERENCE_TOOL`
- `DATA_STORE_TOOL`
- `TEXT_TOOL`
- `SET_TRANSPARENT_ARROW_TEXT`
- `DFDS_ROLE_TOOL`
- `DFDS_ROLE_COPY_VISUAL`
- `ARROW_COPY_VISUAL`
- `ARROW_TOOL`
- `SET_ARROW_TILDA`
- `CONTEXT`
- `CUT`
- `COPY`
- `PASTE`
- `MOVE_ROWS`
- `IDEF0_NET`
- `CENTER_ALL_SECTORS`
- `SET_LOOK_FOR_CHILDRENS`
- `SET_LOOK_FOR_CHILDRENS_FONT`
- `SET_LOOK_FOR_CHILDRENS_BACKGROUND`
- `SET_LOOK_FOR_CHILDRENS_FOREGROUND`
- `TUNNEL_ARROW`
- `CENTER_ADDED_SECTORS`
- `RUN_JS_SCRIPT`
- `PROGRAM_OPTIONS`
- `PROJECT_OPTIONS`
- `OPEN_WEB_SERVER`
- `OPEN_TAB`
- `CREATE_PARALEL`
- `LOAD_FROM_PARALEL`
- `SHOW_STREAMS`
- `MODEL_PROPETIES`
- `DIAGRAM_PROPETIES`
- `About`
- `WindowsControl.simple`
- `WindowsControl.classic`
- `Action.ChangePassword`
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
- `Action.AddTableColumn`
- `Action.RemoveReportSelectedComponents`
- `Action.ExportReportToJSSP`
- `Action.ImportReportFromJSSP`
- `JavaScriptConsole`
- `HTMLEditor.OpenInEditor`
- `CreateFunction`
- `OpenFunction`
- `DeleteModel`
- `Action.CreateFromText`
- `ExportToIDL`
- `Action.ExportToExcel`
- `Action.ImportFromExcel`
- `Action.ImportQualifiers`
- `Action.PreviewGridLayout`
- `refresh_current_page`
- `Action.CreateElementList`
- `Action.EListProperties`
- `Action.DeleteElementList`
- `TableViewPreferencies`
- `Action.QualifiersQualifierAttributes`
- `Action.ConvertQualifierToElements`
- `Action.ElementsToQualifier`
- `Action.CopyTableElementToOtherElement`
- `Action.Recalculate`
- `Action.SetFormula`
- `CreateAttribute`
- `DeleteAttribute`
- `MoveAttributeUp`
- `MoveAttributeDown`

</details>

## Дополнительные проверки через интерфейс

В №48 тесты не выполнили код по ссылкам 25 команд. Для тех же действий запустили [отдельно 16 сценариев редактора](checks/control_paths.py). Совпали результаты 25 из 25 действий. В каждом случае нужен счётчик на одной и той же строке в общем прогоне и при отдельном запуске предусмотренного сценария. В JSON эти дополнительные проверки записаны в поле `control_tests`. Основная связь действия и теста в `command_tests` сохранена.

[Список примеров и исходного кода](UI_TESTS.md) охватывает 150 действий со ссылками на `rust/desktop/`. Локально выполнены 383 тестов редактора, каждый в своём процессе. По ссылкам в интерфейс совпали 146 из 146 разных строк с теми же строками в общем прогоне. У 83 действий до нужного места дошёл один тест. Всего обнаружено 623 пар «строка и тест». В эти числа входят обращения из других сценариев, например при отрисовке общего меню. Открытие окна само по себе не подтверждает нажатие всех его кнопок.

Сверить файл отдельных тестов с общим отчётом №50 можно без Rust и без подключения к сети.

```sh
python3 -B checks/ui_profiles.py checks/ui_profiles_50.json --compare checks/coverage_50.json
```

## Дошли ли тесты до кода, на который ведут ссылки

В таблицах [главного окна](https://github.com/Merrcurys/Tamus/blob/68ce07a42f6c4bd98bdf99ae63eb07215828e746/PORTING.md) и [окон и плагинов](https://github.com/Merrcurys/Tamus/blob/68ce07a42f6c4bd98bdf99ae63eb07215828e746/ACTIONS.md) проверены 189 ссылок на реализацию. Ссылка может указывать на обработчик, строку выбора режима или константу. У нескольких действий бывает общий код. Совпадающие пары «файл, строка» объединены.

| Результат LLVM | Уникальных строк |
| --- | ---: |
| Исполнялась хотя бы раз | 152 |
| Счётчик есть, попаданий нет | 0 |
| Для строки нет счётчика в этой сборке | 5 |
| Всего | 157 |

**Из 152 строк со счётчиками выполнено 152, или 100,00%.** Ссылки без счётчика в этот знаменатель не входят. Первичной единицей здесь служит строка по ссылке. Строки, у которых есть счётчик, уже учтены в общем покрытии. К общему покрытию ничего прибавлять не нужно.

Пример теста в таблице может подтвердить результат через вызов библиотеки. Счётчик отражает весь прогон. По нему нельзя установить, что на эту строку попал именно указанный тест, что пользователь увидел нужное окно или что команда полностью совпадает с Ramus.

В [исходных данных](checks/coverage_50.json) поле `command_lines` содержит путь, номер строки, результат и список пар «имя команды, имя теста». Значение `true` означает попадание, `false` — нулевой счётчик, `null` — отсутствие этой строки в выгрузке. Номер проверяется без замены соседней строкой.

### Строка не вошла в выгрузку LLVM

| Имена команд Ramus | Место в Rust | Пример теста результата |
| --- | --- | --- |
| `FUNCTION_TYPE_KOMPLEX` | [model.rs · 27](https://github.com/Merrcurys/Tamus/blob/68ce07a42f6c4bd98bdf99ae63eb07215828e746/rust/model.rs#L27) | `process_types_and_custom_colours_roundtrip_in_native_files` |
| `FUNCTION_TYPE_PROCESS` | [model.rs · 28](https://github.com/Merrcurys/Tamus/blob/68ce07a42f6c4bd98bdf99ae63eb07215828e746/rust/model.rs#L28) | `process_types_and_custom_colours_roundtrip_in_native_files` |
| `FUNCTION_TYPE_PROCESS_PART` | [model.rs · 29](https://github.com/Merrcurys/Tamus/blob/68ce07a42f6c4bd98bdf99ae63eb07215828e746/rust/model.rs#L29) | `process_types_and_custom_colours_roundtrip_in_native_files` |
| `FUNCTION_TYPE_OPERATION` | [model.rs · 30](https://github.com/Merrcurys/Tamus/blob/68ce07a42f6c4bd98bdf99ae63eb07215828e746/rust/model.rs#L30) | `process_types_and_custom_colours_roundtrip_in_native_files` |
| `FUNCTION_TYPE_ACTION` | [model.rs · 31](https://github.com/Merrcurys/Tamus/blob/68ce07a42f6c4bd98bdf99ae63eb07215828e746/rust/model.rs#L31) | `process_types_and_custom_colours_roundtrip_in_native_files` |

## Повторить замер

Потребуются Linux x64, Rust и [зависимости настольной сборки](README.md). Для этой проверки достаточно копий учебных моделей в `tests/data/models`. Тесты совместной работы открывают порт на локальной машине. Для временных файлов сборки требуется несколько гигабайт свободного места.

```sh
rustup component add llvm-tools-preview
python3 -B checks/rust_coverage.py --trace-actions --json /tmp/tamus-lines.json
```

Скрипт проверяет текущую рабочую копию на этой машине. Выберите новое имя JSON. Существующий файл не заменяется. Для сравнения с сохранённой таблицей запустите скрипт из чистой копии ревизии `68ce07a`. Изменения компилятора, исходников или набора функций могут изменить и знаменатель.

Для отправленной ветки с изменениями кода пометка `[coverage]` в сообщении последнего коммита включает дополнительный замер после упаковки на той же машине Linux x64. Это отдельная компиляция со счётчиками и повторный прогон тестов. Результат записывается в `coverage.json` архива [Review-linux-x86_64 №50](https://github.com/Merrcurys/Tamus/actions/runs/52181211798/artifacts/18005771136). Архив GitHub временный. Сохранённый в репозитории JSON сверен со счётчиками журнала и побайтно совпадает с файлом из архива. Вторая пометка `[trace-actions]` включает отдельные прогоны связанных тестов. В той же проверке клиент трижды проходит журнал из 105 версий на локальном сервере. Новых заданий в матрице для этого нет.
