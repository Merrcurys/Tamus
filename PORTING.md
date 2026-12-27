# Что перенесено из Ramus

Основание — [Ramus 209dd81](https://github.com/Vitaliy-Yakovchuk/ramus/tree/209dd812c4de75e429e65058ff3479a5eef48c1e). В таблицах три независимых показателя. Их нельзя складывать или усреднять. Объём Java и Rust в строках, доля успешных тестов и готовность установщиков измеряют разные вещи.

## Команды главного окна · 60 из 85 · 70,6%

Проверены все 85 строковых идентификаторов команд из [MainFrame.java](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java). Для 60 доступен тот же результат действия. У 17 есть только часть возможностей. Для 8 прямого аналога в редакторе нет. Каждая команда весит одинаково. Одно действие может вызываться по-разному. Например, смена уровня записи в Tamus доступна через выбор родителя.

Отметка «Есть» относится к действию. Она не доказывает тождество интерфейсов, форматов, горячих клавиш и всех пограничных случаев. «Часть» даёт ноль в числителе. В перечне есть и старые команды встроенного браузера, и отдельные варианты типа блока. При добавлении новой функции Tamus знаменатель остаётся прежним.

| Команда Ramus | Статус | Действие или ограничение | Код Tamus |
| --- | --- | --- | --- |
| [NEW_PROJECT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L80) | Есть | Создать модель с выбором нотации | [files.rs](rust/desktop/files.rs#L375) |
| [OPEN_PROJECT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L82) | Есть | Открыть файл или каталог | [files.rs](rust/desktop/files.rs#L349) |
| [SAVE_PROJECT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L84) | Есть | Сохранить с проверкой на внешние изменения | [files.rs](rust/desktop/files.rs#L465) |
| [SAVE_PROJECT_AS](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L86) | Есть | Записать проект под новым именем | [files.rs](rust/desktop/files.rs#L671) |
| [PAGE_SETUP](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L88) | Есть | Выбрать бумагу, масштаб, ориентацию и поля | [print.rs](rust/desktop/print.rs#L288) |
| [PRINT_PREVIEW](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L90) | Есть | Предпросмотр страниц | [print.rs](rust/desktop/print.rs#L477) |
| [PRINT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L92) | Есть | Отправка задания Windows или CUPS | [print.rs](rust/desktop/print.rs#L174) |
| [EXIT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L94) | Есть | Выход с проверкой несохранённых правок | [panels.rs](rust/desktop/panels.rs#L108) |
| [OPEN_WEB_SERVER](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L96) | Часть | Есть автономный HTML. Нет встроенной публикации через Java-сервер | [panels.rs](rust/desktop/panels.rs#L116) |
| [EXPORT_REPORT_TO_XML](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L98) | Есть | Сохранить XML шаблона | [mod.rs](rust/desktop/reports/mod.rs#L313) |
| [IMPORT_REPORT_FROM_XML](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L100) | Есть | Открыть XML шаблона | [mod.rs](rust/desktop/reports/mod.rs#L323) |
| [USER_TEMPLATES](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L102) | Часть | Встроенные примеры без библиотеки своих шаблонов диаграмм | [panels.rs](rust/desktop/panels.rs#L42) |
| [ADD](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L104) | Есть | Добавить запись | [catalog.rs](rust/desktop/catalog.rs#L304) |
| [EDIT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L106) | Есть | Изменить значение записи | [catalog.rs](rust/desktop/catalog.rs#L346) |
| [BRAKE_DFDSROLE_CONNECTION](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L108) | Нет | Отвязать роль DFDS от функции отдельной командой. Общее поле ответственного показывается только при наличии классификаторов | — |
| [INSERT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L110) | Часть | Запись можно добавить и переместить. Нет вставки строк в произвольное место одной командой | [catalog.rs](rust/desktop/catalog.rs#L304) |
| [ADD_CHILD](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L112) | Есть | Добавить дочернюю запись | [catalog.rs](rust/desktop/catalog.rs#L1112) |
| [LEVEL_UP](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L114) | Есть | Поднять запись с выбором нового родителя | [catalog.rs](rust/desktop/catalog.rs#L1150) |
| [LEVEL_DOWN](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L116) | Есть | Подчинить запись выбранному родителю | [catalog.rs](rust/desktop/catalog.rs#L1150) |
| [CREATE_LEVEL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L118) | Часть | Есть уровень под выбранным блоком. Нет обёртывания всего активного листа с его содержимым | [hierarchy.rs](rust/desktop/hierarchy.rs#L145) |
| [VISUAL_OPTIONS](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L130) | Есть | Панель графических свойств | [properties.rs](rust/desktop/properties.rs#L786) |
| [REMOVE](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L132) | Есть | Удаление записи | [catalog.rs](rust/desktop/catalog.rs#L1157) |
| [JOIN_ROWS](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L134) | Есть | Объединить записи с разрешением разногласий | [catalog.rs](rust/desktop/catalog.rs#L1163) |
| [JOIN_ARROWS](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L136) | Нет | Объединить выбранные стрелки в один поток | — |
| [CURSOR_TOOL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L138) | Есть | Выбор и перемещение | [canvas.rs](rust/desktop/canvas.rs#L238) |
| [MOVE_UP](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L140) | Есть | Сдвиг строки вверх | [catalog.rs](rust/desktop/catalog.rs#L1141) |
| [MOVE_DOWN](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L142) | Есть | Сдвиг строки вниз | [catalog.rs](rust/desktop/catalog.rs#L1141) |
| [GENARATE](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L146) | Есть | Создание формы по источнику | [mod.rs](rust/desktop/reports/mod.rs#L173) |
| [FUNCTION_TOOL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L148) | Есть | Блок | [canvas.rs](rust/desktop/canvas.rs#L470) |
| [EXTERNAL_REFERENCE_TOOL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L150) | Есть | Внешняя сущность DFD | [canvas.rs](rust/desktop/canvas.rs#L525) |
| [DFDS_ROLE_TOOL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L152) | Часть | Роль DFDS без отдельной команды разрыва связи | [canvas.rs](rust/desktop/canvas.rs#L527) |
| [DFDS_ROLE_COPY_VISUAL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L154) | Нет | Скопировать графические свойства роли | — |
| [ARROW_COPY_VISUAL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L156) | Нет | Скопировать графические свойства стрелки | — |
| [DATA_STORE_TOOL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L158) | Есть | Хранилище DFD | [canvas.rs](rust/desktop/canvas.rs#L526) |
| [ARROW_TOOL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L160) | Есть | Соединение стрелкой | [canvas.rs](rust/desktop/canvas.rs#L267) |
| [TILDA_TOOL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L162) | Есть | Создать выноску | [canvas.rs](rust/desktop/canvas.rs#L472) |
| [TEXT_TOOL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L164) | Есть | Текстовая заметка на листе | [canvas.rs](rust/desktop/canvas.rs#L471) |
| [GO_TO_PARENT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L166) | Есть | Родительский лист | [mod.rs](rust/desktop/mod.rs#L414) |
| [GO_TO_CHILD](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L168) | Есть | Дочерний лист | [decompose.rs](rust/desktop/decompose.rs#L20) |
| [PROJECT_OPTIONS](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L170) | Часть | Есть свойства моделей, полного набора параметров проекта нет | [properties.rs](rust/desktop/properties.rs#L622) |
| [RUN_JS_SCRIPT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L172) | Часть | Ограниченные функции формул и JSSP. Нет произвольного выполнения системного кода | [scripts.rs](rust/desktop/scripts.rs#L496) |
| [RELOAD_SAVE](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L174) | Часть | Есть сравнение и восстановление версий. Нет объединённой команды сохранения с перезагрузкой | [versions.rs](rust/desktop/versions.rs#L97) |
| [CONTEXT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L176) | Есть | Справка с поиском | [panels.rs](rust/desktop/panels.rs#L383) |
| [EXPORT_REPORT_TO_HTML](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L178) | Есть | Экспорт HTML | [mod.rs](rust/desktop/reports/mod.rs#L307) |
| [PROGRAM_OPTIONS](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L180) | Часть | Есть настройки интерфейса и файлов, часть настроек Java не перенесена | [files.rs](rust/desktop/files.rs#L161) |
| [SELECT_CLEAN](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L182) | Нет | Выделить записи в общем списке потоков. В Java фильтр удаления проверяется отдельно | — |
| [CUT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L184) | Есть | Вырезать с возможностью отмены | [clipboard.rs](rust/desktop/clipboard.rs#L49) |
| [COPY](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L186) | Есть | Копирование фрагмента | [clipboard.rs](rust/desktop/clipboard.rs#L30) |
| [PASTE](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L188) | Есть | Вставка фрагмента | [clipboard.rs](rust/desktop/clipboard.rs#L67) |
| [MOVE_ROWS](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L190) | Есть | Переместить запись с дочерними | [catalog.rs](rust/desktop/catalog.rs#L417) |
| [IDEF0_UNDO](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L192) | Есть | Отмена | [panels.rs](rust/desktop/panels.rs#L149) |
| [IDEF0_REDO](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L194) | Есть | Повтор | [panels.rs](rust/desktop/panels.rs#L150) |
| [IDEF0_NET](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L196) | Есть | Сетка | [panels.rs](rust/desktop/panels.rs#L252) |
| [RENAME](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L198) | Есть | Переименовать модель или папку | [organize.rs](rust/desktop/organize.rs#L75) |
| [CENTER_ALL_SECTORS](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L202) | Есть | Расставить порты на всём листе | [panels.rs](rust/desktop/panels.rs#L323) |
| [ADD_MODEL_TO_TEMPLATE](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L204) | Нет | Сохранить модель в личную библиотеку шаблонов | — |
| [SET_LOOK_FOR_CHILDRENS](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L206) | Есть | Передать потомкам шрифт, фон и цвет текста | [hierarchy.rs](rust/desktop/hierarchy.rs#L121) |
| [SET_LOOK_FOR_CHILDRENS_FONT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L208) | Часть | Нет применения только шрифта | [hierarchy.rs](rust/desktop/hierarchy.rs#L121) |
| [SET_LOOK_FOR_CHILDRENS_BACKGROUND](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L210) | Часть | Нет применения только фона | [hierarchy.rs](rust/desktop/hierarchy.rs#L121) |
| [SET_LOOK_FOR_CHILDRENS_FOREGROUND](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L212) | Часть | Нет применения только цвета текста | [hierarchy.rs](rust/desktop/hierarchy.rs#L121) |
| [TUNNEL_ARROW](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L214) | Есть | Управлять туннелем | [hierarchy.rs](rust/desktop/hierarchy.rs#L408) |
| [SET_TRANSPARENT_ARROW_TEXT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L216) | Есть | Прозрачность подписи | [properties.rs](rust/desktop/properties.rs#L490) |
| [SET_ARROW_TILDA](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L218) | Есть | Показать или убрать выноску | [arrow_menu.rs](rust/desktop/canvas/arrow_menu.rs#L106) |
| [FUNCTION_TYPE](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L220) | Есть | Выбор типа блока | [properties.rs](rust/desktop/properties.rs#L357) |
| [FUNCTION_TYPE_KOMPLEX](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L222) | Есть | Комплекс процессов | [model.rs](rust/model.rs#L27) |
| [FUNCTION_TYPE_PROCESS](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L224) | Есть | Процесс | [model.rs](rust/model.rs#L28) |
| [FUNCTION_TYPE_PROCESS_PART](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L226) | Есть | Часть процесса | [model.rs](rust/model.rs#L29) |
| [FUNCTION_TYPE_OPERATION](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L228) | Есть | Операция | [model.rs](rust/model.rs#L30) |
| [FUNCTION_TYPE_ACTION](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L230) | Есть | Действие | [model.rs](rust/model.rs#L31) |
| [CENTER_ADDED_SECTORS](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L232) | Есть | Центрировать порт у блока | [hierarchy.rs](rust/desktop/hierarchy.rs#L84) |
| [FUNCTION_MOVE](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L234) | Есть | Переместить блок | [panels.rs](rust/desktop/panels.rs#L184) |
| [FUNCTION_ADD_LEVEL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L236) | Есть | Вставить уровень | [hierarchy.rs](rust/hierarchy.rs#L373) |
| [FUNCTION_REMOVE_LEVEL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L238) | Есть | Убрать промежуточный уровень | [hierarchy.rs](rust/hierarchy.rs#L444) |
| [OPEN_TAB](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L240) | Есть | Новая вкладка | [hierarchy.rs](rust/desktop/hierarchy.rs#L95) |
| [OPEN_IN_INNER_TAB](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L242) | Часть | Вкладки одной области без второго ряда вложенных вкладок | [tabs.rs](rust/desktop/tabs.rs#L87) |
| [CREATE_PARALEL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L244) | Есть | Копия ветви в RSF | [hierarchy.rs](rust/desktop/hierarchy.rs#L133) |
| [LOAD_FROM_PARALEL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L246) | Есть | Импорт ветви из RSF | [hierarchy.rs](rust/desktop/hierarchy.rs#L138) |
| [GO_NEXT](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L248) | Часть | История переходов внутри редактора. Нет встроенного браузера | [navigation.rs](rust/desktop/navigation.rs#L163) |
| [GO_BACK](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L250) | Часть | История переходов внутри редактора. Нет встроенного браузера | [navigation.rs](rust/desktop/navigation.rs#L163) |
| [GO_TO_URL](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L252) | Нет | Открыть URL во встроенном браузере | — |
| [GO_HOME](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L254) | Нет | Стартовая страница встроенного браузера | — |
| [SHOW_STREAMS](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L256) | Часть | Есть состав отдельного потока и навигация, нет сводной таблицы потоков | [mod.rs](rust/desktop/streams/mod.rs#L407) |
| [MODEL_PROPETIES](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L258) | Есть | Свойства модели | [properties.rs](rust/desktop/properties.rs#L622) |
| [DIAGRAM_PROPETIES](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L260) | Есть | Свойства листа | [properties.rs](rust/desktop/properties.rs#L605) |
| [EXPORT_TO_IMAGES](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java#L262) | Часть | Экспорт текущего листа. Пакетный экспорт всех листов в изображения не представлен в меню | [panels.rs](rust/desktop/panels.rs#L135) |

## Методы JSSP из руководства · проверено сигнатур 34

[Контрольный шаблон](tests/jssp.rs#L482) вызывает методы из оглавления «Технология JSSP.pdf» для пяти классов. Проверяются значения строк, вложенного отчёта, связей, таблиц и списков. Два варианта getRow и два варианта sort считаются отдельно. Совместимость других скриптов и неоднозначных запросов требует отдельных проверок.

| Класс | Сигнатур | Проверяемые вызовы | Реализация |
| --- | ---: | --- | --- |
| Data | 4 | `getReport(String)`, `getRows(String)`, `getRowsByQuery(String)`, `setModelName(String)` | [jssp.rs](rust/report/jssp.rs#L260) |
| Row | 12 | `getAttribute(String)`, `getAttributeNames()`, `getChildAt(Integer)`, `getChildCount()`, `getCode()`, `getConnection(String)`, `getLevel()`, `getName()`, `getParent()`, `getRowsByQuery(String)`, `isLeaf()`, `toString()` | [jssp.rs](rust/report/jssp.rs#L316) |
| Rows | 8 | `get(Integer)`, `getParent()`, `getRow(Integer)`, `getRow(String)`, `size()`, `getRowCount()`, `getUniqueRows()`, `toTable()` | [jssp.rs](rust/report/jssp.rs#L369) |
| Table | 6 | `getCell(Integer, Integer)`, `getColumnCount()`, `getRowCount()`, `sort(Integer)`, `sort(Integer, String)`, `removeDublicates()` | [table.rs](rust/report/jssp/table.rs#L154) |
| List | 4 | `get(Integer)`, `indexOf(Object)`, `isEmpty()`, `size()` | [methods.rs](rust/script/methods.rs#L141) |

## Модули Gradle · в 24 из 27 находится хотя бы один проверяемый сценарий

В [settings.gradle](https://github.com/Vitaliy-Yakovchuk/ramus/blob/209dd812c4de75e429e65058ff3479a5eef48c1e/settings.gradle) исключены повторное включение script-framework и тестовый storage-test. Исходники web-service отдельно лежат вне этого перечня. Для каждой области приведён один пример кода и один связанный тест. Это показывает охват областей, не полноту переноса модуля.

| Модуль | Какую задачу решает Tamus | Реализация | Пример проверки |
| --- | --- | --- | --- |
| chart-common | Источники и связи графиков | [source.rs](rust/chart/source.rs) | [charts.rs](tests/charts.rs#L137) |
| chart-core | Хранение настроек и восстановление графиков | [mod.rs](rust/chart/mod.rs) | [charts.rs](tests/charts.rs#L52) |
| chart-gui | Редактор графиков и обновление данных | [charts.rs](rust/desktop/charts.rs) | [charts.rs](rust/desktop/charts.rs#L890) |
| client | Клиент Tamus, прямого подключения к серверу Ramus нет | [team.rs](rust/desktop/team.rs) | [team.rs](rust/desktop/team.rs#L1588) |
| common | Типы и модель проекта, без Java API для подключаемых модулей | [model.rs](rust/model.rs) | [project.rs](tests/project.rs#L4) |
| core | Запись изменений RSF с сохранением посторонних данных | [persist.rs](rust/persist.rs) | [project.rs](tests/project.rs#L97) |
| core-simple-attributes | Типизированные значения и связи | [catalog.rs](rust/catalog.rs) | [catalog.rs](tests/catalog.rs#L4) |
| data-framework-common | Открытие, контроль изменений и сохранение | [working.rs](rust/working.rs) | [working.rs](tests/working.rs#L18) |
| database-storage | Адаптер JDBC и H2 отсутствует. Импорт через экспортированный RSF | — | — |
| excel-import-export | Обмен табличными данными и структурами | [tabular.rs](rust/tabular.rs) | [tabular.rs](tests/tabular.rs#L3) |
| gui-framework-common | Навигация в нативном редакторе | [navigation.rs](rust/desktop/navigation.rs) | [navigation.rs](rust/desktop/navigation.rs#L233) |
| gui-framework-core | Окно и вкладки без Swing и JNLP | [tabs.rs](rust/desktop/tabs.rs) | [tabs.rs](rust/desktop/tabs.rs#L263) |
| gui-qualifier | Редактирование записей классификатора | [catalog.rs](rust/desktop/catalog.rs) | [catalog.rs](rust/desktop/catalog.rs#L1600) |
| idef0-common | Редактор и пересчёт геометрии во время движения | [canvas.rs](rust/desktop/canvas.rs) | [canvas.rs](rust/desktop/canvas.rs#L1475) |
| idef0-core | Листы, декомпозиция, туннели, связь уровней | [hierarchy.rs](rust/hierarchy.rs) | [hierarchy.rs](tests/hierarchy.rs#L79) |
| idef0-report-core | Запросы к потокам, работам и ответственным | [graph.rs](rust/report/graph.rs) | [reports.rs](tests/reports.rs#L74) |
| light-server | Нет службы запуска через JNLP | — | — |
| local-client | Рабочая копия, локальный запуск и восстановление | [files.rs](rust/desktop/files.rs) | [files.rs](rust/desktop/files.rs#L1167) |
| net-common | Собственный HTTP-протокол Tamus без совместимости с вызовами Java | [http.rs](rust/team/http.rs) | [team.rs](tests/team.rs#L77) |
| print-to-pdf | Порядок листов и векторный вывод PDF | [output.rs](rust/printing/output.rs) | [printing.rs](tests/printing.rs#L90) |
| project-navigator | Поиск связей с переходом к объектам | [navigator.rs](rust/navigator.rs) | [navigator.rs](tests/navigator.rs#L107) |
| ramus-core-demo | Обмен с каталогом проекта версии 4 | [read.rs](rust/directory/read.rs) | [directory.rs](tests/directory.rs#L24) |
| report-common | Просмотр и редактирование шаблонов отчётов | [mod.rs](rust/desktop/reports/mod.rs) | [mod.rs](rust/desktop/reports/mod.rs#L686) |
| report-core | Данные отчётов, импорт шаблонов и сортировка | [mod.rs](rust/report/mod.rs) | [reports.rs](tests/reports.rs#L31) |
| script-framework | Ограниченный движок выражений. Нет консоли Ruby и среды Java | [runtime.rs](rust/script/runtime.rs) | [script.rs](tests/script.rs#L16) |
| server | Сервер Tamus, свои права и история. Миграция через RSF | [store.rs](rust/team/store.rs) | [team.rs](tests/team.rs#L25) |
| startup | Нет загрузчика Java Pack200. У Tamus нативные пакеты | — | — |

Для данных старого сервера нужен экспорт в RSF. Для установки вместо JNLP и Pack200 служат пакеты конкретной операционной системы. Клиент и сервер Tamus используют собственный протокол.

## Как повторить

Расположите эталонный репозиторий в соседнем каталоге `../ramus`. Нужны Python 3 и утилита `pdftotext` из Poppler. Команда `python3 checks/port_status.py` проверяет списки, ссылки и наличие реализаций. Сопоставление действий сделано вручную. После проверки новых возможностей обновите его и выполните `python3 checks/port_status.py --write`.

Запустите `cargo test --locked --workspace -- --include-ignored`. Для проверки примеров из таблицы модулей укажите `--log` с путём к текстовому журналу успешного запуска. Контрольный шаблон отдельно запускается командой `cargo test --locked --test jssp guide_contract_for_all_34_jssp_signatures`. Сценарии ручной проверки платформ и ограничения описаны в [STATUS.md](STATUS.md).
