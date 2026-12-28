# Покрытие кода Tamus на Rust

[Исходники №55](https://github.com/Merrcurys/Tamus/tree/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375) · [Журнал Linux x64](https://github.com/Merrcurys/Tamus/actions/runs/52203625710/job/161430924076) · [Счётчики по 329 файлам и список тестов](checks/coverage_55.json) · [Скрипт расчёта](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/checks/rust_coverage.py)

**Тесты выполнили 69 260 из 83 967 исполняемых строк приложения, или 82,48%.** В этом прогоне LLVM не зарегистрировал выполнение 14 707 строк. Из них 11 787 приходятся на интерфейс. Тест может выполнить строку и при этом не заметить ошибку в результате.

| Часть кода | Выполнено | Исполняемых строк | Без попаданий | Покрытие №55 | №54 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Библиотека | 37 912 | 40 371 | 2 459 | 93,91% | 93,84% |
| Интерфейс | 30 505 | 42 292 | 11 787 | 72,13% | 71,81% |
| Командная строка | 843 | 1 304 | 461 | 64,65% | 63,60% |
| **Вся выборка** | 69 260 | 83 967 | 14 707 | 82,48% | 82,26% |

[В №54](https://github.com/Merrcurys/Tamus/tree/c4e627ab65f7295189d2ab62d98bdcd4610d0743) выполнились 68 839 из 83 684 строк. [Счётчики №54](checks/coverage_54.json) и предыдущие замеры [№52](checks/coverage_52.json), [№51](checks/coverage_51.json), [№50](checks/coverage_50.json), [№48](checks/coverage_48.json), [№41](checks/coverage_41.json), [№40](checks/coverage_40.json), [№38](checks/coverage_38.json) и [№37](checks/coverage_37.json) сохранены отдельно. Между прогонами меняются тесты и сам код, поэтому разница в числе выполненных строк включает оба эффекта.

В [таблице команд №55](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/ACTIONS.md) есть проверяемые аналоги для **161 из 162 действий Ramus (99,38%)**. В журнале тестов обнаружено 118 различных проверок, на которые ссылается таблица. Одно действие может затрагивать несколько модулей, один тест может проверять несколько действий. По этим двум долям нельзя вычислить процент готовности к переходу с Ramus. Для решения нужны [совместимость данных, установка, печать и проверка на рабочих проектах](STATUS.md).

## Как получены числа

- Сборка для Linux x86_64 с обычным набором функций, включая `desktop`. Компилятор `rustc 1.101.0 (4fe83d837 2026-12-22)`. Профиль без отладочных символов и инкрементального кэша, 48 единиц генерации кода, `-C instrument-coverage` для кода приложения.
- В обычном прогоне успешно завершились все тесты рабочего пространства (1 091 из 1 091). Два теста относятся к отдельному пакету печати. Для остальных тестов (1 089) сверили имена в обычном прогоне и под LLVM. Учебные проекты Ramus входят в [набор для тестов](tests/data/models/README.md).
- Граница измерения задана исполняемым файлом `tamus` без `cfg(test)`. В выгрузке LLVM подсчитаны уникальные пары «файл в `rust/`, номер строки» с записью `DA`. В интерфейс входят исходники `rust/desktop`. Командная строка включает `rust/main.rs` и модули `*_cli.rs`. В библиотеку входит остальной код из `rust/`.
- Профили интеграционных тестов и запущенных ими процессов, тестов библиотеки и тестов программы обработаны тремя отдельными группами. Условная компиляция `cfg(test)` может менять тело функции. После выгрузки каждую строку учитываем один раз. Тестовые функции, не встречающиеся в обычной сборке, исключены.
- Отдельные запуски Java, Python, X11 и Wayland, проверки пакетов, ручные действия, ветки только для Windows и macOS, сторонние библиотеки и прежний интерфейс в подсчёт не входят.

## Строки, изменённые после сборки №54

В №55 исправлены названия классификаторов в потоках, порядок строк в старых формах и подготовка копии для Java Ramus. Добавлены проверки через интерфейс. **Из 348 изменённых строк со счётчиками выполнено 333 (95,69%).** У 437 из 785 добавленных или заменённых строк нет счётчика. Сюда могут попадать комментарии, скобки и части тестов, отсутствующие в обычном исполняемом файле.

| Файл | Новые или заменённые строки | Со счётчиком | Выполнено | Строки без попаданий |
| --- | ---: | ---: | ---: | --- |
| [`rust/compatibility.rs`](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/compatibility.rs) | 1 | 1 | 1 | — |
| [`rust/desktop/compatibility.rs`](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/desktop/compatibility.rs) | 19 | 17 | 17 | — |
| [`rust/desktop/print.rs`](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/desktop/print.rs) | 31 | 0 | 0 | — |
| [`rust/desktop/reports/compatibility.rs`](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/desktop/reports/compatibility.rs) | 60 | 46 | 44 | [181](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/desktop/reports/compatibility.rs#L181), [183](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/desktop/reports/compatibility.rs#L183) |
| [`rust/desktop/test_window/workflows.rs`](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/desktop/test_window/workflows.rs) | 246 | 0 | 0 | — |
| [`rust/main.rs`](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/main.rs) | 71 | 48 | 43 | [831](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/main.rs#L831), [834–837](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/main.rs#L834-L837) |
| [`rust/report/catalog_links.rs`](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/report/catalog_links.rs) | 139 | 103 | 102 | [80](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/report/catalog_links.rs#L80) |
| [`rust/report/compatibility.rs`](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/report/compatibility.rs) | 14 | 9 | 8 | [80](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/report/compatibility.rs#L80) |
| [`rust/report/graph.rs`](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/report/graph.rs) | 138 | 86 | 80 | [78](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/report/graph.rs#L78), [85](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/report/graph.rs#L85), [318](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/report/graph.rs#L318), [334](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/report/graph.rs#L334), [336](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/report/graph.rs#L336), [358](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/report/graph.rs#L358) |
| [`rust/report/mod.rs`](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/report/mod.rs) | 1 | 0 | 0 | — |
| [`rust/report/query.rs`](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/report/query.rs) | 25 | 22 | 22 | — |
| [`rust/report/route.rs`](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/report/route.rs) | 26 | 16 | 16 | — |
| [`rust/report/template.rs`](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/report/template.rs) | 14 | 0 | 0 | — |

Используется новая сторона `git diff --unified=0` между коммитами двух замеров. Число добавленных строк сверяется с `git diff --numstat` для каждого файла. Удалённые строки и тесты в `tests/` в этот расчёт не входят. Переименованный файл считается новым. Для воспроизведения нужны оба коммита Git и исходники `rust/` от №55.

```sh
python3 -B checks/line_gaps.py checks/lines_55.json --compare checks/coverage_55.json --since c4e627ab65f7295189d2ab62d98bdcd4610d0743
```

Смысл изменения проверяли отдельно. Для [восьми стандартных отчётов](STATUS.md#стандартные-отчёты-xml) сопоставили вывод Tamus с исходным движком Java Ramus. После выбора классификатора ответственных совпало содержимое 1 491 из 1 539 ячеек. Все 48 различий относятся к кодам функций. Для этих ячеек тест сверяет код Tamus с положением блока в дереве исходного RSF.

## Где осталось больше всего непроверенного кода

В интерфейсе объединяем файл первого уровня и одноимённый подкаталог. Например, к классификаторам относятся `desktop/catalog.rs` и `desktop/catalog/`. Эти строки уже учтены в сводке выше.

| Раздел | Файлов | Выполнено | Исполняемых строк | Без попаданий | Покрытие |
| --- | ---: | ---: | ---: | ---: | ---: |
| Классификаторы | 48 | 8 967 | 13 915 | 4 948 | 64,44% |
| Управление доступом | 2 | 250 | 721 | 471 | 34,67% |
| Отчёты | 7 | 1 565 | 2 035 | 470 | 76,90% |
| Иерархия | 2 | 330 | 790 | 460 | 41,77% |
| Редактор диаграммы | 8 | 1 455 | 1 898 | 443 | 76,66% |
| Навигатор | 1 | 478 | 824 | 346 | 58,01% |
| Совместная работа | 5 | 1 408 | 1 724 | 316 | 81,67% |

### Десять файлов с наибольшим числом строк без попаданий

| Файл в `rust/` | Выполнено | Всего | Без попаданий | Покрытие |
| --- | ---: | ---: | ---: | ---: |
| [`desktop/navigator.rs`](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/desktop/navigator.rs) | 478 | 824 | 346 | 58,01% |
| [`desktop/catalog.rs`](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/desktop/catalog.rs) | 1 096 | 1 424 | 328 | 76,97% |
| [`desktop/catalog/grouping/dialog.rs`](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/desktop/catalog/grouping/dialog.rs) | 100 | 392 | 292 | 25,51% |
| [`desktop/canvas.rs`](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/desktop/canvas.rs) | 876 | 1 166 | 290 | 75,13% |
| [`desktop/admin/mod.rs`](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/desktop/admin/mod.rs) | 101 | 384 | 283 | 26,30% |
| [`desktop/catalog/removal.rs`](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/desktop/catalog/removal.rs) | 104 | 368 | 264 | 28,26% |
| [`desktop/catalog/icons/mod.rs`](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/desktop/catalog/icons/mod.rs) | 195 | 447 | 252 | 43,62% |
| [`main.rs`](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/main.rs) | 547 | 792 | 245 | 69,07% |
| [`desktop/start.rs`](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/desktop/start.rs) | 484 | 725 | 241 | 66,76% |
| [`desktop/hierarchy.rs`](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/desktop/hierarchy.rs) | 242 | 482 | 240 | 50,21% |

Во всех 329 файлах с исполняемыми строками есть хотя бы одно попадание.

## Где именно тесты не выполнили код

Файлы [с диапазонами строк](checks/lines_55.json) и [с общими счётчиками](checks/coverage_55.json) получены за один прогон на GitHub. В первом файле `hit` указывает выполненные строки, `miss` — остальные строки со счётчиками. Промежутки включают обе границы.

Локально повторили замер на Linux x64 с тем же компилятором, номером сборки и коммитом. Совпали имена всех 1 089 тестов и результаты для **83 967 из 83 967 строк**. В сводке приведён результат GitHub.

### Пять крупнейших непрерывных участков

В [дополнительном прогоне окна](checks/desktop_access.py) на Linux выбраны действия для пяти самых длинных участков без попаданий. Сначала проверены результаты в приложении из DEB. Затем тот же сценарий выполнен со счётчиками LLVM в отдельной сборке. Шесть сценариев работы с окном используют отдельный сеанс X11, AT-SPI и xdotool. В последнем столбце указаны только попадания внутри соответствующего участка.

| Действие | Исходный код | Что сверили в окне | Выполнено |
| --- | --- | --- | ---: |
| Ссылка на запись | [reference.rs, 202–260](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/desktop/catalog/reference.rs#L202-L260) | Выбрали «Доставка» клавишами. Отменили выбор и добавление поля | 56 из 59 |
| Варианты поля | [variants.rs, 128–182](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/desktop/catalog/variants.rs#L128-L182) | Добавили второй пункт через Enter, отказались от сохранения | 54 из 55 |
| Иерархия по полям | [dialog.rs, 397–450](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/desktop/catalog/grouping/dialog.rs#L397-L450) | Получили четыре группы из четырёх записей, вернулись в черновик | 44 из 54 |
| Табличное поле | [tables.rs, 243–292](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/desktop/catalog/tables.rs#L243-L292) | После возврата к выбору сохранились оба столбца | 48 из 50 |
| Матрица ответственности | [raci.rs, 219–264](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/desktop/catalog/matrix/raci.rs#L219-L264) | В четырёх строках заполненного примера нет замечаний | 44 из 46 |

В этих участках сработали счётчики **246 из 264** строк. За весь [отдельный прогон](checks/desktop_lines_55.json), включая переходы по разделам и работу с отчётом, выполнено 6 753 строки в `rust/desktop/`. Из них **832** не выполнялись основными тестами. Они в показатель 82,48% не входят. Поскольку тесты затрагивают реальное окно, число строк при повторе может меняться с состоянием фокуса и моментом перерисовки.

В этом прогоне сработали обе строки обработчика [«Заменить номера на имена»](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/desktop/reports/compatibility.rs#L181-L183), которые пропустили обычные тесты. После сохранения [проверка через AT-SPI](checks/desktop_access.py) извлекла оба шаблона из архива и сравнила код вызова, подпись и содержимое вложенного отчёта. Тот же сценарий [прошёл на двух масштабах Wayland](STATUS.md#масштаб-окна-в-wayland). В счётчики окна вошёл только прогон X11.

### Найти пропуски в файле

Для чтения сохранённых данных нужен Python 3.10 или новее и эта версия исходников. При различии счётчиков файлов первая команда завершится с ошибкой.

```sh
python3 -B checks/line_gaps.py checks/lines_55.json --compare checks/coverage_55.json --top 10
python3 -B checks/line_gaps.py checks/lines_55.json --compare checks/coverage_55.json --file rust/desktop/catalog/reference.rs
python3 -B checks/desktop_lines.py checks/desktop_lines_55.json --compare checks/lines_55.json
```

Для сравнения с CI откройте чистую копию [исходников №55](https://github.com/Merrcurys/Tamus/tree/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375). Установите инструменты LLVM, как указано ниже. При повторении важно задать номер сборки и коммит. Их читает приложение через `option_env!`.

```sh
GITHUB_RUN_NUMBER=55 GITHUB_SHA=7ac2323ea117f5ae3e99ce9c5d3a900b485e6375 python3 -B checks/line_gaps.py new-lines.json --collect
```

Дополнительная команда `python3 -B checks/desktop_lines.py new-window.json --collect` нужна только для повторения проверки в реальном окне. Запускайте её из версии со [скриптами для X11](README.md#нативная-версия-на-rust). Для сравнения проверяются идентификатор дерева `rust/`, ОС, архитектура и компилятор.

## Пересчитать без сборки

В корне репозитория запустите [скрипт сводки](checks/progress.py). Нужен Python 3.10 или новее. Git, компилятор Rust и сам Ramus здесь не требуются.

```sh
python3 -B checks/progress.py checks/coverage_55.json --profiles checks/ui_profiles_55.json
python3 -B checks/progress.py checks/coverage_55.json --profiles checks/ui_profiles_55.json --missing
python3 -B checks/progress.py checks/coverage_55.json --profiles checks/ui_profiles_55.json --json
```

Первая команда сводит счётчики отдельных файлов, вторая перечисляет действия, ссылки на строки и остаток по файлам. В третьей вывод пригоден для обработки программами. Ссылки относятся к [измеренной версии](https://github.com/Merrcurys/Tamus/tree/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375). Для пересчёта используйте таблицы команд, с которыми опубликован JSON. Скрипт проверяет набор команд и имена тестов. Результат показывает выполненный код и проверенные действия. Единого процента завершения переноса из этих чисел получить нельзя.

Опция `--profiles` добавляет к исходным перечням [отдельные сценарии редактора](UI_SCENARIOS.md). В сводке сохраняются оба результата. Если убрать опцию, получится результат по двум исходным перечням. Для объединения проверяются коммит, версия компилятора, названия всех тестов редактора и адреса строк.

## Что получилось по действиям без повторов

Список из 162 действий и список строк отвечают на разные вопросы. Одной строке могут соответствовать «Вверх» и «Вниз». У одного действия могут быть разные точки входа. Применяем те же 28 пар, что и в [таблице действий](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/ACTIONS.md). Для каждого действия с полным набором ссылок достаточно хотя бы одного попадания по любой из них.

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
python3 -B checks/command_hits.py checks/coverage_55.json --missing
```

## Где нужно усилить проверку команд

В [основных таблицах](ACTIONS.md) у команды есть пример теста результата. У 25 действий есть и закреплённый [сценарий интерфейса](checks/control_paths.py). Мы проверили, выполнили ли полный прогон и хотя бы один из этих отдельных тестов одну и ту же строку Rust по ссылке команды. Сначала совпасть должны ключ Java, файл и номер строки. Только после этого объединяем повторяющиеся имена. Если сработали обе проверки, действие учитывается один раз.

| Какой из закреплённых тестов дошёл до строки | Действий |
| --- | ---: |
| Тест из основной таблицы | 49 |
| Только дополнительный сценарий | 25 |
| **Хотя бы один из этих тестов** | **74 из 156 (47,44%)** |
| Ни один из этих тестов | 82 |

Список из 82 действий печатает `python3 -B checks/progress.py checks/coverage_55.json --missing`. В JSON ему соответствует `matched_actions.missing`. Это список по двум исходным таблицам. В отдельной проверке ниже для этих действий назначены свои сценарии.

В знаменатель входят только команды с измеримыми ссылками. Пять констант типа блока и регистрацию демоверсии рассматриваем отдельно.

### Повторная проверка 82 команд

Для [82 команд без совпадений в №54](UI_SCENARIOS.md) проверили, какие сценарии действительно выполняют указанную строку. По результатам №54 выбрали другие тесты для 75 команд. Ещё для семи добавили новые проверки состояния редактора с действиями через окно. Список из 52 тестов с ожидаемыми результатами [зафиксирован в коммите сборки](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/checks/ui_scenarios.py) до замера №55.

В №55 два исходных списка дают **74 из 156**. Для новых назначений совпадения есть у **82 из 82** действий. Без повторов в трёх списках подтверждено исполнение выбранной строки у **156 из 156** действий. Например, тест новой вкладки открывает дочерний лист и проверяет восстановление выделения при закрытии. Тест окна экспорта изображений проверяет открытие и отмену. Объём этих проверок различается. По числу совпадений нельзя судить о готовности всех возможностей Ramus.

```sh
python3 -B checks/ui_scenarios.py 55
```

## Что проверяет тест, названный рядом с командой

**В отдельном запуске указанный в таблице тест дошёл до строки реализации у 49 из 156 действий с измеримыми ссылками (31,41%).** У остальных 107 таких попаданий нет. Это проверка связи между тестом и выбранным местом в коде. Например, тест может вызвать библиотеку без показа диалога, а выполнение строки с объявлением списка кнопок не доказывает, что пользователь нажал каждую из них.

Каждый из 118 разных тестов запускался отдельно. Перед каждым запуском задаём новый каталог для счётчиков. [Скрипт проверки](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/checks/command_traces.py) требует точного совпадения полного имени и успешного завершения только одного теста. Проверяем каждую пару «ссылка на реализацию и связанный тест». Если действие встречается в двух меню, достаточно одной такой пары с попаданием. Счётчики дополнительных запусков не меняют сводку покрытия строк.

| Где выполнена указанная строка | Действий |
| --- | ---: |
| В общем прогоне и отдельно | 49 |
| В общем прогоне, без попадания в основном примере теста | 107 |
| Только при отдельном запуске | 0 |
| Ни в одном из двух | 0 |
| Всего со счётчиком в рабочей версии | 156 |

Поле `command_tests` в [исходных данных](checks/coverage_55.json) содержит 189 записей. В каждой указаны ключ Ramus, тестовая программа, полное имя теста и попадание. `null` означает отсутствие измеримой строки в исходной сборке или в проверяемой программе. Для 7 ссылок на измеримые строки в отдельной программе не нашлось счётчика. Сравнение учитывает их среди случаев без подтверждённого попадания.

<details>
<summary>Без попадания в основном примере теста · 107, в том числе 25 с отдельным сценарием</summary>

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

[Список примеров и исходного кода](UI_TESTS.md) охватывает 150 действий со ссылками на `rust/desktop/`. Локально выполнили 401 тест редактора, каждый в своём процессе. Во всех 146 местах, на которые ведут ссылки, зафиксировано выполнение кода и в общем прогоне, и хотя бы в одном отдельном тесте. У 79 действий до нужного места дошёл один тест. Всего обнаружено 690 пар «строка и тест». В эти числа входят обращения из других сценариев, например при отрисовке общего меню. Открытие окна само по себе не подтверждает нажатие всех его кнопок.

Сверить файл отдельных тестов с общим отчётом №55 можно без Rust и без подключения к сети.

```sh
python3 -B checks/ui_profiles.py checks/ui_profiles_55.json --compare checks/coverage_55.json
```

## Дошли ли тесты до кода, на который ведут ссылки

В таблицах [главного окна](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/PORTING.md) и [окон и плагинов](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/ACTIONS.md) проверены 189 ссылок на реализацию. Ссылка может указывать на обработчик, строку выбора режима или константу. У нескольких действий бывает общий код. Совпадающие пары «файл, строка» объединены.

| Результат LLVM | Уникальных строк |
| --- | ---: |
| Исполнялась хотя бы раз | 152 |
| Счётчик есть, попаданий нет | 0 |
| Для строки нет счётчика в этой сборке | 5 |
| Всего | 157 |

**Из 152 строк со счётчиками выполнено 152, или 100,00%.** Ссылки без счётчика в этот знаменатель не входят. Первичной единицей здесь служит строка по ссылке. Строки, у которых есть счётчик, уже учтены в общем покрытии. К общему покрытию ничего прибавлять не нужно.

Пример теста в таблице может подтвердить результат через вызов библиотеки. Счётчик отражает весь прогон. По нему нельзя установить, что на эту строку попал именно указанный тест, что пользователь увидел нужное окно или что команда полностью совпадает с Ramus.

В [исходных данных](checks/coverage_55.json) поле `command_lines` содержит путь, номер строки, результат и список пар «имя команды, имя теста». Значение `true` означает попадание, `false` — нулевой счётчик, `null` — отсутствие этой строки в выгрузке. Номер проверяется без замены соседней строкой.

### Строка не вошла в выгрузку LLVM

| Имена команд Ramus | Место в Rust | Пример теста результата |
| --- | --- | --- |
| `FUNCTION_TYPE_KOMPLEX` | [model.rs · 27](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/model.rs#L27) | `process_types_and_custom_colours_roundtrip_in_native_files` |
| `FUNCTION_TYPE_PROCESS` | [model.rs · 28](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/model.rs#L28) | `process_types_and_custom_colours_roundtrip_in_native_files` |
| `FUNCTION_TYPE_PROCESS_PART` | [model.rs · 29](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/model.rs#L29) | `process_types_and_custom_colours_roundtrip_in_native_files` |
| `FUNCTION_TYPE_OPERATION` | [model.rs · 30](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/model.rs#L30) | `process_types_and_custom_colours_roundtrip_in_native_files` |
| `FUNCTION_TYPE_ACTION` | [model.rs · 31](https://github.com/Merrcurys/Tamus/blob/7ac2323ea117f5ae3e99ce9c5d3a900b485e6375/rust/model.rs#L31) | `process_types_and_custom_colours_roundtrip_in_native_files` |

## Повторить замер

Потребуются Linux x64, Rust и [зависимости настольной сборки](README.md). Для этой проверки достаточно копий учебных моделей в `tests/data/models`. Тесты совместной работы открывают порт на локальной машине. Для временных файлов сборки требуется несколько гигабайт свободного места.

```sh
rustup component add llvm-tools-preview
python3 -B checks/rust_coverage.py --trace-actions --json /tmp/tamus-coverage.json --lines /tmp/tamus-lines.json
```

Скрипт проверяет текущую рабочую копию на этой машине. Выберите два новых пути для JSON. Существующие файлы сохраняются. Для сравнения с сохранённой таблицей запустите скрипт из чистой копии ревизии `c4e627a`. Изменения компилятора, исходников или набора функций могут изменить и знаменатель.

Для отправленной ветки с изменениями кода пометка `[coverage]` в сообщении последнего коммита включает дополнительный замер после упаковки на той же машине Linux x64. Это отдельная компиляция со счётчиками и повторный прогон тестов. Результат записывается в `coverage.json` и `lines.json` архива [Review-linux-x86_64 №55](https://github.com/Merrcurys/Tamus/actions/runs/52203625710/artifacts/18015060901). Архив GitHub временный. Оба JSON в репозитории побайтно совпадают с файлами архива. Общие счётчики сверены с журналом. Вторая пометка `[trace-actions]` включает отдельные прогоны связанных тестов. В той же проверке клиент трижды проходит журнал из 105 версий на локальном сервере. Новых заданий в матрице для этого нет.
