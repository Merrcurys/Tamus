# Что перенесено из Ramus

Сравнение с [Ramus 209dd81](https://github.com/Vitaliy-Yakovchuk/ramus/tree/209dd812c4de75e429e65058ff3479a5eef48c1e). Каждая таблица отвечает на отдельный вопрос. Для проверки конкретной функции откройте ссылку на код и связанный тест.

В [сводке команд](ACTIONS.md) учтены регистрации действий в Java. Этот список пересекается с командами главного окна и охватывает дополнительные действия, например, операции с матрицами и вложенными таблицами.

Таблицы создаёт [port_status.py](checks/port_status.py). [Порядок обновления](AGENTS.md#отчёты-из-скриптов).

## Команды главного окна · 85 из 85 · 100,0%

Проверены все 85 строковых идентификаторов команд из [MainFrame.java](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java). Для 85 доступен тот же результат действия. У 0 есть только часть возможностей. Для 0 прямого аналога в редакторе нет. Каждая команда весит одинаково. Одно действие может вызываться по-разному. Например, смена уровня записи в Tamus доступна через выбор родителя.

Отметка «Есть» относится к действию. Она не доказывает тождество интерфейсов, форматов, горячих клавиш и всех пограничных случаев. «Часть» даёт ноль в числителе. В перечне есть и старые команды встроенного браузера, и отдельные варианты типа блока. При добавлении новой функции Tamus знаменатель остаётся прежним.

Для всех зачтённых команд приведены примеры проверок на Rust. Всего разных тестов в этой таблице — 58. Один тест может проверять несколько связанных действий. Часть тестов вызывает операции напрямую, включая запись и чтение RSF. Диалоги ОС и печать на физическом принтере требуют отдельных испытаний.

В коде Ramus для некоторых имён есть пункт меню, но отсутствует обработчик в исходном окне. Для `RUN_JS_SCRIPT` проверяется явное выполнение команды на данных проекта. Поддержано подмножество JavaScript. Полного аналога отладчика Rhino из отдельного плагина нет. Встроенный просмотрщик читает HTML и текст, без активного содержимого сайтов.

| Команда Ramus | Статус | Действие или ограничение | Код Tamus | Пример проверки |
| --- | --- | --- | --- | --- |
| [NEW_PROJECT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L80) | Есть | Создать модель с выбором нотации | [files.rs](rust/desktop/files.rs#L457) | [port_commands.rs](tests/port_commands.rs#L12) |
| [OPEN_PROJECT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L82) | Есть | Открыть файл или каталог | [files.rs](rust/desktop/files.rs#L430) | [port_commands.rs](tests/port_commands.rs#L12) |
| [SAVE_PROJECT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L84) | Есть | Сохранить с проверкой на внешние изменения | [files.rs](rust/desktop/files.rs#L560) | [port_commands.rs](tests/port_commands.rs#L12) |
| [SAVE_PROJECT_AS](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L86) | Есть | Записать проект под новым именем | [files.rs](rust/desktop/files.rs#L800) | [port_commands.rs](tests/port_commands.rs#L12) |
| [PAGE_SETUP](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L88) | Есть | Выбрать бумагу, масштаб, ориентацию и поля | [print.rs](rust/desktop/print.rs#L323) | [print.rs](rust/desktop/print.rs#L819) |
| [PRINT_PREVIEW](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L90) | Есть | Предпросмотр страниц | [print.rs](rust/desktop/print.rs#L441) | [print.rs](rust/desktop/print.rs#L743) |
| [PRINT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L92) | Есть | Отправка задания Windows или CUPS | [print.rs](rust/desktop/print.rs#L205) | [spool.rs](rust/desktop/spool.rs#L142) |
| [EXIT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L94) | Есть | Выход с проверкой несохранённых правок | [panels.rs](rust/desktop/panels.rs#L209) | [window.rs](rust/desktop/window.rs#L522) |
| [OPEN_WEB_SERVER](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L96) | Есть | Запустить временный сервер проекта на этом компьютере, открыть системный браузер и вручную обновить копию без вложений | [preview.rs](rust/desktop/preview.rs#L140) | [local_preview.rs](tests/local_preview.rs#L45) |
| [EXPORT_REPORT_TO_XML](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L98) | Есть | Сохранить XML шаблона | [mod.rs](rust/desktop/reports/mod.rs#L538) | [port_commands.rs](tests/port_commands.rs#L121) |
| [IMPORT_REPORT_FROM_XML](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L100) | Есть | Открыть XML шаблона | [mod.rs](rust/desktop/reports/mod.rs#L324) | [port_commands.rs](tests/port_commands.rs#L121) |
| [USER_TEMPLATES](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L102) | Есть | Личная библиотека, поиск, переименование, удаление и вставка при декомпозиции. Без чтения двоичных настроек Java | [templates.rs](rust/desktop/templates.rs#L271) | [personal_templates.rs](tests/personal_templates.rs#L101) |
| [ADD](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L104) | Есть | Добавить запись | [catalog.rs](rust/desktop/catalog.rs#L389) | [catalog.rs](tests/catalog.rs#L4) |
| [EDIT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L106) | Есть | Изменить значение записи | [catalog.rs](rust/desktop/catalog.rs#L438) | [catalog.rs](tests/catalog.rs#L4) |
| [BRAKE_DFDSROLE_CONNECTION](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L108) | Есть | Снять связь с процессом, сохранить поток и статусы | [hierarchy.rs](rust/desktop/hierarchy.rs#L113) | [dfds.rs](tests/dfds.rs#L265) |
| [INSERT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L110) | Есть | Вставить запись сразу перед или после выбранного соседа на том же уровне | [catalog.rs](rust/desktop/catalog.rs#L902) | [catalog.rs](rust/desktop/catalog.rs#L2169) |
| [ADD_CHILD](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L112) | Есть | Добавить дочернюю запись | [catalog.rs](rust/desktop/catalog.rs#L903) | [catalog.rs](tests/catalog.rs#L4) |
| [LEVEL_UP](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L114) | Есть | Поднять ветвь на уровень выше, поставить после родителя | [catalog.rs](rust/desktop/catalog.rs#L1388) | [position.rs](rust/catalog/position.rs#L89) |
| [LEVEL_DOWN](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L116) | Есть | Подчинить ветвь предыдущей записи на том же уровне | [catalog.rs](rust/desktop/catalog.rs#L1388) | [position.rs](rust/catalog/position.rs#L89) |
| [CREATE_LEVEL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L118) | Есть | Перенести содержимое текущего листа под новый процесс и сохранить связи с другими листами | [hierarchy.rs](rust/desktop/hierarchy.rs#L231) | [hierarchy.rs](tests/hierarchy.rs#L637) |
| [VISUAL_OPTIONS](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L130) | Есть | Панель графических свойств | [properties.rs](rust/desktop/properties.rs#L1048) | [port_commands.rs](tests/port_commands.rs#L53) |
| [REMOVE](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L132) | Есть | Удаление записи | [catalog.rs](rust/desktop/catalog.rs#L1406) | [catalog_usage.rs](tests/catalog_usage.rs#L161) |
| [JOIN_ROWS](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L134) | Есть | Объединить записи с разрешением разногласий | [catalog.rs](rust/desktop/catalog.rs#L1414) | [catalog_combine.rs](tests/catalog_combine.rs#L30) |
| [JOIN_ARROWS](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L136) | Есть | Один маршрут для выбранных стрелок с объединением состава и выбором статусов. Защищены развилки и связи с другими листами | [join.rs](rust/desktop/streams/join.rs#L178) | [join.rs](rust/catalog/join.rs#L278) |
| [CURSOR_TOOL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L138) | Есть | Выбор и перемещение | [canvas.rs](rust/desktop/canvas.rs#L1060) | [canvas.rs](rust/desktop/canvas.rs#L1843) |
| [MOVE_UP](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L140) | Есть | Сдвиг строки вверх | [catalog.rs](rust/desktop/catalog.rs#L1361) | [position.rs](rust/catalog/position.rs#L89) |
| [MOVE_DOWN](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L142) | Есть | Сдвиг строки вниз | [catalog.rs](rust/desktop/catalog.rs#L1361) | [position.rs](rust/catalog/position.rs#L89) |
| [GENARATE](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L146) | Есть | Создание формы по источнику | [mod.rs](rust/desktop/reports/mod.rs#L623) | [port_commands.rs](tests/port_commands.rs#L121) |
| [FUNCTION_TOOL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L148) | Есть | Блок | [canvas.rs](rust/desktop/canvas.rs#L746) | [mod.rs](rust/desktop/mod.rs#L2341) |
| [EXTERNAL_REFERENCE_TOOL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L150) | Есть | Внешняя сущность DFD | [canvas.rs](rust/desktop/canvas.rs#L738) | [port_commands.rs](tests/port_commands.rs#L81) |
| [DFDS_ROLE_TOOL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L152) | Есть | Роль DFDS со связанным процессом и составом исполнителей | [properties.rs](rust/desktop/properties.rs#L384) | [tests.rs](rust/desktop/streams/tests.rs#L164) |
| [DFDS_ROLE_COPY_VISUAL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L154) | Есть | Передать шрифт, цвета и размер ролям с общей записью в составе | [style_copy.rs](rust/desktop/style_copy.rs#L36) | [appearance.rs](tests/appearance.rs#L17) |
| [ARROW_COPY_VISUAL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L156) | Есть | Передать оформление стрелкам, у которых есть общая запись классификатора | [style_copy.rs](rust/desktop/style_copy.rs#L46) | [appearance.rs](tests/appearance.rs#L130) |
| [DATA_STORE_TOOL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L158) | Есть | Хранилище DFD | [canvas.rs](rust/desktop/canvas.rs#L739) | [port_commands.rs](tests/port_commands.rs#L81) |
| [ARROW_TOOL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L160) | Есть | Соединение стрелкой | [canvas.rs](rust/desktop/canvas.rs#L1123) | [canvas.rs](rust/desktop/canvas.rs#L1808) |
| [TILDA_TOOL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L162) | Есть | Создать выноску | [canvas.rs](rust/desktop/canvas.rs#L1117) | [activation.rs](rust/desktop/canvas/activation.rs#L323) |
| [TEXT_TOOL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L164) | Есть | Текстовая заметка на листе | [canvas.rs](rust/desktop/canvas.rs#L760) | [port_commands.rs](tests/port_commands.rs#L81) |
| [GO_TO_PARENT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L166) | Есть | Родительский лист | [mod.rs](rust/desktop/mod.rs#L548) | [activation.rs](rust/desktop/canvas/activation.rs#L292) |
| [GO_TO_CHILD](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L168) | Есть | Дочерний лист | [decompose.rs](rust/desktop/decompose.rs#L21) | [activation.rs](rust/desktop/canvas/activation.rs#L370) |
| [PROJECT_OPTIONS](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L170) | Есть | Реквизиты, статус и читатели проекта. Размер по умолчанию, исключения и раздельное масштабирование рисунков и текста | [project_options.rs](rust/desktop/project_options.rs#L364) | [project_options.rs](rust/desktop/project_options.rs#L466) |
| [RUN_JS_SCRIPT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L172) | Есть | Выполнить команду на данных проекта. Подмножество JavaScript без среды Java, отладчика Rhino и системных вызовов | [console.rs](rust/desktop/console.rs#L441) | [commands.rs](tests/commands.rs#L30) |
| [RELOAD_SAVE](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L174) | Есть | Обновить активный лист из текущей версии проекта с сохранением правок и масштаба | [mod.rs](rust/desktop/mod.rs#L997) | [mod.rs](rust/desktop/mod.rs#L2078) |
| [CONTEXT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L176) | Есть | Справка с поиском | [guide.rs](rust/desktop/guide.rs#L271) | [mod.rs](rust/desktop/mod.rs#L1628) |
| [EXPORT_REPORT_TO_HTML](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L178) | Есть | Экспорт HTML | [mod.rs](rust/desktop/reports/mod.rs#L306) | [port_commands.rs](tests/port_commands.rs#L121) |
| [PROGRAM_OPTIONS](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L180) | Есть | Оформление новых объектов, таблицы и матрицы, параметры сервера, повторное открытие и поведение редактора | [mod.rs](rust/desktop/settings/mod.rs#L379) | [tests.rs](rust/desktop/settings/tests.rs#L5) |
| [SELECT_CLEAN](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L182) | Есть | Выделить все показанные потоки. Отдельно можно выбрать только свободные | [register.rs](rust/desktop/streams/register.rs#L73) | [register.rs](rust/desktop/streams/register.rs#L336) |
| [CUT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L184) | Есть | Вырезать с возможностью отмены | [clipboard.rs](rust/desktop/clipboard.rs#L49) | [relocation.rs](tests/relocation.rs#L99) |
| [COPY](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L186) | Есть | Копирование фрагмента | [clipboard.rs](rust/desktop/clipboard.rs#L30) | [editing.rs](tests/editing.rs#L31) |
| [PASTE](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L188) | Есть | Вставка фрагмента | [clipboard.rs](rust/desktop/clipboard.rs#L67) | [editing.rs](tests/editing.rs#L31) |
| [MOVE_ROWS](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L190) | Есть | Переместить запись с дочерними | [relocate.rs](rust/desktop/catalog/relocate.rs#L496) | [catalog_relocate.rs](tests/catalog_relocate.rs#L32) |
| [IDEF0_UNDO](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L192) | Есть | Отмена | [mod.rs](rust/desktop/mod.rs#L589) | [mod.rs](rust/desktop/mod.rs#L1783) |
| [IDEF0_REDO](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L194) | Есть | Повтор | [mod.rs](rust/desktop/mod.rs#L587) | [mod.rs](rust/desktop/mod.rs#L1783) |
| [IDEF0_NET](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L196) | Есть | Сетка | [panels.rs](rust/desktop/panels.rs#L601) | [mod.rs](rust/desktop/mod.rs#L1588) |
| [RENAME](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L198) | Есть | Переименование выделенного объекта или модели с клавиатуры | [mod.rs](rust/desktop/mod.rs#L899) | [mod.rs](rust/desktop/mod.rs#L2112) |
| [CENTER_ALL_SECTORS](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L202) | Есть | Расставить порты на всём листе | [panels.rs](rust/desktop/panels.rs#L712) | [mod.rs](rust/desktop/mod.rs#L2306) |
| [ADD_MODEL_TO_TEMPLATE](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L204) | Есть | Сохранить рисунок текущего листа с оформлением и по выбору с составом потоков | [templates.rs](rust/desktop/templates.rs#L200) | [personal_templates.rs](tests/personal_templates.rs#L11) |
| [SET_LOOK_FOR_CHILDRENS](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L206) | Есть | Передать потомкам шрифт, фон и цвет текста | [hierarchy.rs](rust/desktop/hierarchy.rs#L165) | [hierarchy.rs](tests/hierarchy.rs#L158) |
| [SET_LOOK_FOR_CHILDRENS_FONT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L208) | Есть | Передать только шрифт дочерним процессам | [hierarchy.rs](rust/desktop/hierarchy.rs#L159) | [hierarchy.rs](tests/hierarchy.rs#L508) |
| [SET_LOOK_FOR_CHILDRENS_BACKGROUND](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L210) | Есть | Передать только фон дочерним процессам | [hierarchy.rs](rust/desktop/hierarchy.rs#L160) | [hierarchy.rs](tests/hierarchy.rs#L508) |
| [SET_LOOK_FOR_CHILDRENS_FOREGROUND](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L212) | Есть | Передать только цвет текста дочерним процессам | [hierarchy.rs](rust/desktop/hierarchy.rs#L161) | [hierarchy.rs](tests/hierarchy.rs#L508) |
| [TUNNEL_ARROW](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L214) | Есть | Управлять туннелем | [hierarchy.rs](rust/desktop/hierarchy.rs#L592) | [hierarchy.rs](tests/hierarchy.rs#L287) |
| [SET_TRANSPARENT_ARROW_TEXT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L216) | Есть | Прозрачность подписи | [properties.rs](rust/desktop/properties.rs#L741) | [port_commands.rs](tests/port_commands.rs#L81) |
| [SET_ARROW_TILDA](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L218) | Есть | Показать или убрать выноску | [arrow_menu.rs](rust/desktop/canvas/arrow_menu.rs#L106) | [activation.rs](rust/desktop/canvas/activation.rs#L323) |
| [FUNCTION_TYPE](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L220) | Есть | Выбор типа блока | [properties.rs](rust/desktop/properties.rs#L495) | [port_commands.rs](tests/port_commands.rs#L53) |
| [FUNCTION_TYPE_KOMPLEX](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L222) | Есть | Комплекс процессов | [model.rs](rust/model.rs#L27) | [port_commands.rs](tests/port_commands.rs#L53) |
| [FUNCTION_TYPE_PROCESS](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L224) | Есть | Процесс | [model.rs](rust/model.rs#L28) | [port_commands.rs](tests/port_commands.rs#L53) |
| [FUNCTION_TYPE_PROCESS_PART](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L226) | Есть | Часть процесса | [model.rs](rust/model.rs#L29) | [port_commands.rs](tests/port_commands.rs#L53) |
| [FUNCTION_TYPE_OPERATION](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L228) | Есть | Операция | [model.rs](rust/model.rs#L30) | [port_commands.rs](tests/port_commands.rs#L53) |
| [FUNCTION_TYPE_ACTION](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L230) | Есть | Действие | [model.rs](rust/model.rs#L31) | [port_commands.rs](tests/port_commands.rs#L53) |
| [CENTER_ADDED_SECTORS](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L232) | Есть | Центрировать порт у блока | [hierarchy.rs](rust/desktop/hierarchy.rs#L95) | [hierarchy.rs](tests/hierarchy.rs#L120) |
| [FUNCTION_MOVE](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L234) | Есть | Перенести процесс на другой лист с сохранением дочерних листов и потоков | [panels.rs](rust/desktop/panels.rs#L361) | [menus.rs](rust/desktop/test_window/menus.rs#L220) |
| [FUNCTION_ADD_LEVEL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L236) | Есть | Вставить уровень | [hierarchy.rs](rust/hierarchy.rs#L446) | [hierarchy.rs](tests/hierarchy.rs#L37) |
| [FUNCTION_REMOVE_LEVEL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L238) | Есть | Убрать промежуточный уровень | [hierarchy.rs](rust/hierarchy.rs#L517) | [hierarchy.rs](tests/hierarchy.rs#L37) |
| [OPEN_TAB](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L240) | Есть | Новая вкладка | [hierarchy.rs](rust/desktop/hierarchy.rs#L131) | [navigation.rs](rust/desktop/navigation.rs#L232) |
| [OPEN_IN_INNER_TAB](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L242) | Есть | Внутренние вкладки группы с независимым масштабом и выбором листа при декомпозиции | [tabs.rs](rust/desktop/tabs.rs#L192) | [tabs.rs](rust/desktop/tabs.rs#L623) |
| [CREATE_PARALEL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L244) | Есть | Копия ветви в RSF | [hierarchy.rs](rust/desktop/hierarchy.rs#L180) | [transfer.rs](tests/transfer.rs#L101) |
| [LOAD_FROM_PARALEL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L246) | Есть | Импорт ветви из RSF | [hierarchy.rs](rust/desktop/hierarchy.rs#L188) | [transfer.rs](tests/transfer.rs#L183) |
| [GO_NEXT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L248) | Есть | Следующая страница из памяти | [mod.rs](rust/desktop/browser/mod.rs#L215) | [tests.rs](rust/desktop/browser/tests.rs#L101) |
| [GO_BACK](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L250) | Есть | К предыдущей странице с прокруткой и фильтром | [mod.rs](rust/desktop/browser/mod.rs#L210) | [tests.rs](rust/desktop/browser/tests.rs#L75) |
| [GO_TO_URL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L252) | Есть | Встроенное чтение HTML и текста по HTTP или HTTPS без скриптов и форм | [mod.rs](rust/desktop/browser/mod.rs#L83) | [tests.rs](rust/desktop/browser/tests.rs#L136) |
| [GO_HOME](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L254) | Есть | Оглавление проекта без подключения к сети | [mod.rs](rust/desktop/browser/mod.rs#L80) | [tests.rs](rust/desktop/browser/tests.rs#L43) |
| [SHOW_STREAMS](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L256) | Есть | Список потоков со связанными объектами, поиском по названию и составу | [register.rs](rust/desktop/streams/register.rs#L221) | [register.rs](rust/catalog/register.rs#L252) |
| [MODEL_PROPETIES](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L258) | Есть | Свойства модели | [properties.rs](rust/desktop/properties.rs#L994) | [project.rs](tests/project.rs#L4) |
| [DIAGRAM_PROPETIES](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L260) | Есть | Свойства листа | [properties.rs](rust/desktop/properties.rs#L861) | [project.rs](tests/project.rs#L4) |
| [EXPORT_TO_IMAGES](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L262) | Есть | Папка или ZIP с выбранными листами в PNG, JPEG, BMP, SVG или векторном EMF. Шесть размеров Ramus и произвольная ширина | [images.rs](rust/desktop/images.rs#L274) | [image_batch.rs](tests/image_batch.rs#L31) |

## Методы JSSP из руководства · проверено сигнатур 34

[Контрольный шаблон](tests/jssp.rs#L481) вызывает методы из оглавления «Технология JSSP.pdf» для пяти классов. Проверяются значения строк, вложенного отчёта, связей, таблиц и списков. Два варианта getRow и два варианта sort считаются отдельно. Совместимость других скриптов и неоднозначных запросов требует отдельных проверок.

[Сверка с Ramus](checks/JsspContract.java) использует JDK 21 и Rhino 1.7.15. При прямом вызове из Java `getRow(int)` выбирает строку по позиции, как и `get(int)`. В исходном шаблоне совпадают **3 из 5 абзацев**. В двух местах Rhino трактует ноль как идентификатор, и вместо значения остаётся пустое место. После двух замен `getRow(0)` на `get(0)` совпадают **5 из 5**. В дополнительном примере с `getId()`, `getElementId()` и `getElement().getId()` совпадают **2 из 2 абзацев**. Эти замеры относятся к тексту контрольных отчётов.

| Класс | Сигнатур | Проверяемые вызовы | Реализация |
| --- | ---: | --- | --- |
| Data | 4 | `getReport(String)`, `getRows(String)`, `getRowsByQuery(String)`, `setModelName(String)` | [jssp.rs](rust/report/jssp.rs#L314) |
| Row | 12 | `getAttribute(String)`, `getAttributeNames()`, `getChildAt(Integer)`, `getChildCount()`, `getCode()`, `getConnection(String)`, `getLevel()`, `getName()`, `getParent()`, `getRowsByQuery(String)`, `isLeaf()`, `toString()` | [jssp.rs](rust/report/jssp.rs#L370) |
| Rows | 8 | `get(Integer)`, `getParent()`, `getRow(Integer)`, `getRow(String)`, `size()`, `getRowCount()`, `getUniqueRows()`, `toTable()` | [jssp.rs](rust/report/jssp.rs#L424) |
| Table | 6 | `getCell(Integer, Integer)`, `getColumnCount()`, `getRowCount()`, `sort(Integer)`, `sort(Integer, String)`, `removeDublicates()` | [table.rs](rust/report/jssp/table.rs#L154) |
| List | 4 | `get(Integer)`, `indexOf(Object)`, `isEmpty()`, `size()` | [methods.rs](rust/script/methods.rs#L140) |

## Формулы · 46 имён в реестре · 60 контрольных выражений

[FunctionFactory](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/core/src/main/java/com/ramussoft/eval/FunctionFactory.java) регистрирует функции из [StandardFunctions](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/core/src/main/java/com/ramussoft/eval/StandardFunctions.java) и подходящие методы Math. При совпадении имени приоритет имеет StandardFunctions. [Стенд на JDK 21](checks/EvalContract.java) повторяет отбор и вычисляет [контрольные выражения](checks/ramus_eval.tsv) через Eval самого Ramus.

[Вычисление в Rust](rust/formula/value.rs#L219) · [Тест вычислений](tests/eval_contract.rs#L7) · [Тест выбора функций](rust/desktop/formulas/library.rs#L360)

Результаты сравниваются до вывода в ячейку. Для части математических операций допустима разница до четырёх единиц последнего двоичного разряда. Для NOW проверяется интервал времени вызова, для RANDOM — диапазон от нуля включительно до единицы без неё. Проверка не охватывает все аргументы, региональные настройки вывода чисел, внешние модули и функции отдельных проектов.

| Источник | Имён | Выражений | Функции |
| --- | ---: | ---: | --- |
| StandardFunctions | 9 | 17 | `LENGTH`, `MAX`, `MIN`, `N`, `NOW`, `NUMBER`, `S`, `STRING`, `SUBSTRING` |
| Math | 37 | 43 | `ABS`, `ACOS`, `ASIN`, `ATAN`, `ATAN2`, `CBRT`, `CEIL`, `CLAMP`, `COPYSIGN`, `COS`, `COSH`, `EXP`, `EXPM1`, `FLOOR`, `FMA`, `GETEXPONENT`, `HYPOT`, `IEEEREMAINDER`, `LOG`, `LOG10`, `LOG1P`, `NEXTAFTER`, `NEXTDOWN`, `NEXTUP`, `POW`, `RANDOM`, `RINT`, `ROUND`, `SIGNUM`, `SIN`, `SINH`, `SQRT`, `TAN`, `TANH`, `TODEGREES`, `TORADIANS`, `ULP` |

## Формулы и даты · 8 региональных настроек Java

[Проверка проекта](tests/decimal_copy.rs#L126) · [Запись дробей в копии](rust/formula/parser.rs#L131) · [Чтение RSF в Java](checks/LocaleContract.java)

В таблице приведены ожидаемые результаты оригинального Ramus на JDK 21 в UTC. При запуске с параметром `--java-locales` проверяются оба исходных способа записи числа, формат даты и группировка разрядов. В копии заказа с явным разделителем Java считает сумму `3.75` и итог `9.375` во всех восьми случаях. Подпись с подстановкой получает разделитель выбранного языка. После сохранения Ramus проверяется повторное открытие и пересчёт в Tamus.

| Язык | Число `1.25` | Число `1,25` | Строка `S(1234567/100)` | Дата 29 февраля 2024 года |
| --- | ---: | ---: | ---: | --- |
| ru | 1 | 1.25 | `12 345,67` | `29.02.2024` |
| ru-RU | 1 | 1.25 | `12 345,67` | `29.02.2024` |
| uk-UA | 1 | 1.25 | `12 345,67` | `29.02.24` |
| en-US | 1.25 | 125 | `12,345.67` | `2/29/24` |
| de-DE | 125 | 1.25 | `12.345,67` | `29.02.24` |
| fr-FR | 1 | 1.25 | `12 345,67` | `29/02/2024` |
| pl-PL | 1 | 1.25 | `12 345,67` | `29.02.2024` |
| en-GB | 1.25 | 125 | `12,345.67` | `29/02/2024` |

Меняется запись числовых констант в выбранной копии. Обычные текстовые строки и скрипты остаются как есть. Формат показа даты в самом Tamus независим от региональных настроек Java. Отдельно проверены даты до и после полуночи в шести часовых поясах. Другие версии JDK и сторонние функции в выборку не входят.

## Поля · 15 пользовательских типов с проверкой

[Признак isSystem()](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/common/src/main/java/com/ramussoft/common/attribute/AttributePlugin.java) взят из реестра пустой базы Ramus. [Список](checks/ramus_fields.tsv) содержит 34 типов. При обычном запуске тест проверяет образец в Rust. При отдельном запуске с Java Ramus читает значения, переносит ссылку на график, меняет общий график и текст. Затем Tamus проверяет новую копию. Сторонние расширения и все комбинации значений в выборку не входят.

[Образец и проверка значений в Rust](tests/field_contract.rs#L170) · [Два заказа и шаблон графика](tests/chart_fields.rs#L62)

| Тип | Проверка Java | Работа с полем в Rust |
| --- | --- | --- |
| `Chart.Link` | [FieldContract](checks/FieldContract.java#L106) | [write_chart_link](rust/chart/fields.rs#L61) |
| `Chart.TableChart` | [FieldContract](checks/FieldContract.java#L110) | [set_table_chart](rust/chart/fields.rs#L84) |
| `Core.Boolean` | [FieldContract](checks/FieldContract.java#L73) | [set_cell_raw](rust/catalog.rs#L310) |
| `Core.Currency` | [FieldContract](checks/FieldContract.java#L70) | [set_cell_raw](rust/catalog.rs#L310) |
| `Core.Date` | [FieldContract](checks/FieldContract.java#L71) | [set_cell_raw](rust/catalog.rs#L310) |
| `Core.Double` | [FieldContract](checks/FieldContract.java#L69) | [set_cell_raw](rust/catalog.rs#L310) |
| `Core.File` | [FieldContract](checks/FieldContract.java#L76) | [attach_file](rust/catalog/attachments.rs#L43) |
| `Core.HTMLText` | [FieldContract](checks/FieldContract.java#L81) | [set_cell_raw](rust/catalog.rs#L310) |
| `Core.Long` | [FieldContract](checks/FieldContract.java#L68) | [set_cell_raw](rust/catalog.rs#L310) |
| `Core.OtherElement` | [FieldContract](checks/FieldContract.java#L74) | [set_cell_raw](rust/catalog.rs#L310) |
| `Core.Price` | [FieldContract](checks/FieldContract.java#L85) | [set_price](rust/catalog/prices.rs#L232) |
| `Core.Table` | [FieldContract](checks/FieldContract.java#L93) | [add_table_row](rust/catalog.rs#L915) |
| `Core.Text` | [FieldContract](checks/FieldContract.java#L67) | [set_cell_raw](rust/catalog.rs#L310) |
| `Core.Variant` | [FieldContract](checks/FieldContract.java#L75) | [set_cell_raw](rust/catalog.rs#L310) |
| `IDEF0.DFDSName` | [FieldContract](checks/FieldContract.java#L101) | [put_long_name](rust/dfds.rs#L43) |

## Системные поля · 19 типов в 21 таблице

Tamus создаёт проект с блоками, стрелками, читателями, формулой, значком и текстовой пометкой. При запуске с Java движок Ramus читает каждое значение через `Engine.getAttribute`. Затем он меняет пометку и сохраняет новую копию. Rust сверяет все записи в обе стороны без зависимости от их порядка. Числа с плавающей точкой сравниваются как `f64`. Учитываются два служебных значения, которые Java добавляет при сохранении, `REMOVED_BRANCH_ID=2147483647` у связей и `VALUE_BRANCH_ID=0` у элементов потока. Проверка охватывает значения образца и одну правку, включая результат повторного чтения. Сложные сочетания данных в рабочих проектах требуют отдельной проверки.

[Образец и обратная сверка](tests/system_contract.rs#L114) · [Первый читатель старой модели](tests/system_contract.rs#L163) · [Общий и отдельный списки](rust/desktop/readers.rs#L379)

| Тип | Чтение в Ramus | Запись в Tamus |
| --- | --- | --- |
| `Core.ElementList` | [SystemContract](checks/SystemContract.java#L69) | [catalog / links](rust/catalog/links.rs#L22) |
| `Core.Hierarchical` | [SystemContract](checks/SystemContract.java#L82) | [storage](rust/storage.rs#L1025) |
| `Core.Icon` | [SystemContract](checks/SystemContract.java#L88) | [catalog / icons](rust/catalog/icons.rs#L145) |
| `Eval.Function` | [SystemContract](checks/SystemContract.java#L93) | [formula / calc](rust/formula/calc.rs#L354) |
| `IDEF0.AnyToAny` | [SystemContract](checks/SystemContract.java#L102) | [catalog / streams](rust/catalog/streams.rs#L65) |
| `IDEF0.Color` | [SystemContract](checks/SystemContract.java#L107) | [persist](rust/persist.rs#L541) |
| `IDEF0.DecompositionType` | [SystemContract](checks/SystemContract.java#L108) | [persist](rust/persist.rs#L425) |
| `IDEF0.FRectangle` | [SystemContract](checks/SystemContract.java#L109) | [persist](rust/persist.rs#L530) |
| `IDEF0.Font` | [SystemContract](checks/SystemContract.java#L116) | [persist](rust/persist.rs#L546) |
| `IDEF0.OunerId` | [SystemContract](checks/SystemContract.java#L122) | [persist](rust/persist.rs#L553) |
| `IDEF0.ProjectPreferences` | [SystemContract](checks/SystemContract.java#L123) | [persist](rust/persist.rs#L269) |
| `IDEF0.Sector` | [SystemContract](checks/SystemContract.java#L144) | [persist](rust/persist.rs#L624) |
| `IDEF0.SectorBorder` | [SystemContract](checks/SystemContract.java#L164) | [persist](rust/persist.rs#L650) |
| `IDEF0.SectorPoint` | [SystemContract](checks/SystemContract.java#L172) | [persist](rust/persist.rs#L683) |
| `IDEF0.SectorProperties` | [SystemContract](checks/SystemContract.java#L182) | [persist](rust/persist.rs#L629) |
| `IDEF0.Status` | [SystemContract](checks/SystemContract.java#L193) | [persist](rust/persist.rs#L417) |
| `IDEF0.TextLabel` | [SystemContract](checks/SystemContract.java#L198) | [persist](rust/persist.rs#L506) |
| `IDEF0.Type` | [SystemContract](checks/SystemContract.java#L212) | [persist](rust/persist.rs#L537) |
| `IDEF0.VisualData` | [SystemContract](checks/SystemContract.java#L213) | [persist](rust/persist.rs#L501) |

## Модули Gradle · в 25 из 27 находится хотя бы один проверяемый сценарий

В [settings.gradle](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/settings.gradle) исключены повторное включение script-framework и тестовый storage-test. Исходники web-service отдельно лежат вне этого перечня. Для каждой области приведён один пример кода и один связанный тест. Это показывает охват областей, не полноту переноса модуля.

| Модуль | Какую задачу решает Tamus | Реализация | Пример проверки |
| --- | --- | --- | --- |
| chart-common | Источники и связи графиков | [source.rs](rust/chart/source.rs) | [charts.rs](tests/charts.rs#L137) |
| chart-core | Хранение настроек и восстановление графиков | [mod.rs](rust/chart/mod.rs) | [charts.rs](tests/charts.rs#L52) |
| chart-gui | Редактор графиков и обновление данных | [charts.rs](rust/desktop/charts.rs) | [charts.rs](rust/desktop/charts.rs#L892) |
| client | Клиент Tamus, прямого подключения к серверу Ramus нет | [team.rs](rust/desktop/team.rs) | [team.rs](rust/desktop/team.rs#L2083) |
| common | Типы и модель проекта, без Java API для подключаемых модулей | [model.rs](rust/model.rs) | [project.rs](tests/project.rs#L4) |
| core | Запись изменений RSF с сохранением посторонних данных | [persist.rs](rust/persist.rs) | [project.rs](tests/project.rs#L96) |
| core-simple-attributes | Типизированные значения и связи | [catalog.rs](rust/catalog.rs) | [catalog.rs](tests/catalog.rs#L4) |
| data-framework-common | Открытие, контроль изменений и сохранение | [working.rs](rust/working.rs) | [working.rs](tests/working.rs#L18) |
| database-storage | Чтение таблиц и продолжение двух счётчиков nextVal из выгрузки H2. Подключения по JDBC нет | [mod.rs](rust/h2/mod.rs) | [tests.rs](rust/h2/tests.rs#L213) |
| excel-import-export | Обмен табличными данными и структурами | [tabular.rs](rust/tabular.rs) | [tabular.rs](tests/tabular.rs#L3) |
| gui-framework-common | Навигация в нативном редакторе | [navigation.rs](rust/desktop/navigation.rs) | [navigation.rs](rust/desktop/navigation.rs#L248) |
| gui-framework-core | Окно и вкладки без Swing и JNLP | [tabs.rs](rust/desktop/tabs.rs) | [tabs.rs](rust/desktop/tabs.rs#L726) |
| gui-qualifier | Редактирование записей классификатора | [catalog.rs](rust/desktop/catalog.rs) | [catalog.rs](rust/desktop/catalog.rs#L2120) |
| idef0-common | Редактор и пересчёт геометрии во время движения | [canvas.rs](rust/desktop/canvas.rs) | [canvas.rs](rust/desktop/canvas.rs#L1904) |
| idef0-core | Листы, декомпозиция, туннели, связь уровней | [hierarchy.rs](rust/hierarchy.rs) | [hierarchy.rs](tests/hierarchy.rs#L79) |
| idef0-report-core | Запросы к потокам, работам и ответственным | [graph.rs](rust/report/graph.rs) | [reports.rs](tests/reports.rs#L74) |
| light-server | Нет службы запуска через JNLP | — | — |
| local-client | Рабочая копия, локальный запуск и восстановление | [files.rs](rust/desktop/files.rs) | [files.rs](rust/desktop/files.rs#L1390) |
| net-common | Собственный HTTP-протокол Tamus без совместимости с вызовами Java | [http.rs](rust/team/http.rs) | [team.rs](tests/team.rs#L77) |
| print-to-pdf | Порядок листов и векторный вывод PDF | [output.rs](rust/printing/output.rs) | [printing.rs](tests/printing.rs#L90) |
| project-navigator | Поиск связей с переходом к объектам | [navigator.rs](rust/navigator.rs) | [navigator.rs](tests/navigator.rs#L106) |
| ramus-core-demo | Обмен с каталогом проекта версии 4 | [read.rs](rust/directory/read.rs) | [directory.rs](tests/directory.rs#L24) |
| report-common | Просмотр и редактирование шаблонов отчётов | [mod.rs](rust/desktop/reports/mod.rs) | [mod.rs](rust/desktop/reports/mod.rs#L706) |
| report-core | Данные отчётов, импорт шаблонов и сортировка | [mod.rs](rust/report/mod.rs) | [reports.rs](tests/reports.rs#L31) |
| script-framework | Ограниченный движок выражений. Нет консоли Ruby и среды Java | [runtime.rs](rust/script/runtime.rs) | [script.rs](tests/script.rs#L16) |
| server | Сервер Tamus, свои права и история. Миграция через RSF | [store.rs](rust/team/store.rs) | [team.rs](tests/team.rs#L25) |
| startup | Нет загрузчика Java Pack200. У Tamus нативные пакеты | — | — |

Данные старого сервера можно перенести через RSF или [выгрузку H2](RUST.md#перенос-проекта-из-h2). Для установки вместо JNLP и Pack200 служат пакеты конкретной операционной системы. Клиент и сервер Tamus используют собственный протокол.

## Как повторить

Расположите эталонный репозиторий в соседнем каталоге `../ramus`. Нужны Python 3 и утилита `pdftotext` из Poppler. Команда `python3 checks/port_status.py` проверяет списки, ссылки и наличие реализаций. Сопоставление действий сделано вручную. После проверки новых возможностей обновите его и выполните `python3 checks/port_status.py --write`.

Чтобы получить значения формул заново, соберите эталон командой `gradle -p checks gui cp` на JDK 21, затем выполните `python3 checks/port_status.py --java-eval`. Обычная проверка читает готовый TSV. Для запуска теста вычислений достаточно `cargo test --locked --test eval_contract`.

Для сверки полей в обеих программах после той же подготовки выполните `python3 checks/port_status.py --java-fields`. Тесты работают во временной папке на двух образцах и копии учебной модели. Для проверки в Rust без Java достаточно `cargo test --locked --test field_contract --test system_contract`.

Чтобы сверить шаблон в Ramus, положите `rhino-1.7.15.jar` и `rhino-engine-1.7.15.jar` в отдельную папку, например `../rhino`. После подготовки эталона запустите `python3 checks/port_status.py --java-jssp ../rhino`. Скрипт проверяет контрольные суммы файлов. Java получает только созданный тестом проект. Приложению эти библиотеки не нужны.

Для сверки дробей и дат на одной версии JDK 21 выполните `python3 checks/port_status.py --java-locales` после подготовки эталона. Для проверки в Rust без Java достаточно `cargo test --locked --test decimal_copy`.

Запустите `cargo test --locked --workspace`. Для проверки всех тестов из семи таблиц укажите `--log` с путём к текстовому журналу успешного запуска. Контрольный шаблон отдельно запускается командой `cargo test --locked --test jssp guide_contract_for_all_34_jssp_signatures`. Сценарии ручной проверки платформ и ограничения описаны в [STATUS.md](STATUS.md).
