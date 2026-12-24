<script>
  import { tick, untrack } from "svelte";
  import { statuses, calendarDate, reviewError } from "./review.js";

  import {
    Plus,
    FolderOpen,
    Clock3,
    ArrowUpRight,
    ArrowRight,
    FileBox,
    X,
    BookOpen,
    Network,
    HardDrive,
    Search,
    LayoutGrid,
    List,
    Trash2,
    ChevronRight,
    GraduationCap,
    FileArchive,
  } from "lucide-svelte";
  import Editor from "./Editor.svelte";
  import { fields, project } from "./model.js";
  import { example } from "./demo.js";
  import { load } from "./files.js";
  let p = $state(null),
    modal = $state(""),
    draft = $state([]),
    status = $state(0),
    otherStatus = $state(""),
    readers = $state([]),
    readerList,
    message = $state(""),
    timer,
    search = $state(""),
    grid = $state(false),
    recents = $state(JSON.parse(localStorage.getItem("recent") || "[]"));
  function notify(s) {
    message = s;
    clearTimeout(timer);
    timer = setTimeout(() => (message = ""), 4800);
  }
  function remember(v) {
    try {
      const data = JSON.stringify(v);
      const entries = [
        {
          id: v.id,
          name: v.meta[1],
          model: v.meta[2],
          date: Date.now(),
          count: Object.keys(v.pages).length,
        },
        ...untrack(() => recents.filter((r) => r.id !== v.id)),
      ];
      localStorage.setItem(v.id, data);
      localStorage.setItem("recent", JSON.stringify(entries));
      recents = entries;
    } catch {
      notify("Локальное хранилище заполнено. Сохраните проект в файл.");
    }
  }
  $effect(() => {
    if (p) remember(p);
  });
  let filtered = $derived(
    recents.filter((r) =>
      (r.name + " " + r.model).toLowerCase().includes(search.toLowerCase()),
    ),
  );
  function launch(v) {
    clearTimeout(timer);
    message = "";
    modal = "";
    p = v;
    search = "";
    if (v.warning) notify(v.warning);
  }
  function settings() {
    draft = p ? [...p.meta] : fields.map(() => "");
    status = p?.status ?? 0;
    otherStatus = p?.otherStatus ?? "";
    readers = (p?.readers ?? []).map((r) => ({ ...r }));
    modal = "form";
  }
  async function addReader() {
    readers.push({ name: "", date: calendarDate() });
    await tick();
    readerList?.lastElementChild?.querySelector("input")?.focus();
  }
  function create() {
    if (!draft[1].trim() || !draft[2].trim()) {
      notify("Заполните названия проекта и модели");
      return;
    }
    const error = reviewError(readers);
    if (error) return notify(error);
    if (!p) p = project();
    const custom = status === 4 ? otherStatus.trim() : "";
    if ((p.status ?? 0) !== status || (p.otherStatus ?? "") !== custom) {
      // Changing project status replaces any imported per-sheet overrides.
      for (const sheet of Object.values(p.pages)) {
        delete sheet.status;
        delete sheet.otherStatus;
      }
    }
    p.status = status;
    p.otherStatus = custom;
    p.readers = readers.map((r) => ({ name: r.name.trim(), date: r.date }));
    p.meta = draft.map((v) => v.trim());
    p.updated = Date.now();
    modal = "";
  }
  async function pick(ext) {
    try {
      const data = await load(ext);
      if (data) launch(data);
    } catch (e) {
      notify("Не удалось открыть проект. " + e);
    }
  }
  function forget(id) {
    if (
      !confirm("Удалить локальную копию из недавних? Файлы на диске останутся.")
    )
      return;
    recents = recents.filter((r) => r.id !== id);
    localStorage.setItem("recent", JSON.stringify(recents));
    localStorage.removeItem(id);
  }
  function help() {
    modal = "help";
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === "Escape") modal = "";
  }}
/>
{#if p}<Editor
    bind:p
    {modal}
    home={() => (p = null)}
    {settings}
    {notify}
    {help}
  />
{:else}
  <div class="landing">
    <nav>
      <div class="brand"><img src="/mark.svg" width="36" alt="" />Tamus</div>
      <button class="active" onclick={() => (search = "")}>
        <Clock3 />Недавнее
      </button>
      <button onclick={settings}><Plus />Создать проект</button>
      <button onclick={() => (modal = "import")}>
        <FolderOpen />Импортировать
      </button>
      <div class="rule"></div>
      <button onclick={() => launch(example())}>
        <GraduationCap />Учебный пример
      </button>
      <button onclick={help}><BookOpen />Руководство</button>
      <div class="space"></div>
      <div class="device"><HardDrive />На этом устройстве</div>
    </nav>
    <main>
      <div class="content">
        <div class="hero">
          <img src="/scheme.svg" alt="" />
          <div class="eyebrow"><span></span> IDEF0</div>
          <h1>Мои проекты</h1>
          <p>Создайте модель или откройте файл Ramus или Tamus.</p>
          <div class="row">
            <button onclick={settings}><Plus />Создать проект</button><button
              onclick={() => (modal = "import")}
            >
              <FolderOpen />Импортировать
            </button>
          </div>
        </div>
        <div class="recent">
          <h2>Недавнее</h2>
          <small>{recents.length}</small>
          <div class="space"></div>
          {#if recents.length}<div class="search">
              <Search /><input
                placeholder="Поиск проектов"
                bind:value={search}
              />
            </div>
            <button
              class={{active: !grid}}
              title="Список"
              onclick={() => (grid = false)}
            >
              <List />
            </button><button
              class={{active: grid}}
              title="Плитка"
              onclick={() => (grid = true)}
            >
              <LayoutGrid />
            </button>{/if}
        </div>
        {#if !recents.length}
          <section class="empty">
            <div class="emptyIcon"><FolderOpen size={31} /></div>
            <h3>Здесь появятся ваши проекты</h3>
            <p>Работа сохраняется автоматически на этом устройстве.</p>
            <button onclick={() => launch(example())}>
              Открыть учебный пример <ArrowUpRight size={16} />
            </button>
          </section>
        {:else}
          <div class={["cards",{grid}]}>
            {#each filtered as r}
              <section class="card">
                <button
                  class="open"
                  onclick={() => launch(JSON.parse(localStorage.getItem(r.id)))}
                >
                  <div class="thumb"><Network size={24} /></div>
                  <div class="details">
                    <strong>{r.name}</strong>
                    <p>{r.model}</p>
                  </div>
                  <small>IDEF0</small><span class="space"></span>
                  <time>
                    {new Date(r.date).toLocaleString("ru-RU", {
                      dateStyle: "short",
                      timeStyle: "short",
                    })}
                  </time>
                </button>
                <button
                  class="forget"
                  title="Удалить локальную копию"
                  onclick={() => forget(r.id)}
                >
                  <Trash2 size={16} />
                </button>
              </section>
            {:else}<p>Проектов с таким названием нет.</p>{/each}
          </div>{/if}
      </div>
    </main>
  </div>
{/if}
{#if modal}
  <div class="shade">
    <section
      class={["dialog",{form:modal==="form"}]}
      role="dialog"
      aria-modal="true"
    >
      <button class="close" title="Закрыть" onclick={() => (modal = "")}>
        <X />
      </button>
      {#if modal === "form"}
        <small>IDEF0</small>
        <h2>{p ? "Свойства проекта" : "Новый проект"}</h2>
        <form
          onsubmit={(e) => {
            e.preventDefault();
            create();
          }}
        >
          <div class="inputs">
            {#each [1, 2, 0, 3, 4] as i}
              <label class={{full: i === 4}}>
                {fields[i]}{[1, 2].includes(i) ? " *" : ""}
                {#if i === 4}<textarea rows="2" bind:value={draft[i]}
                  ></textarea>
                {:else}<input
                    required={i === 1 || i === 2}
                    bind:value={draft[i]}
                  />{/if}
              </label>
            {/each}
            <label class={{full: status !== 4}}>Статус
              <select bind:value={status}>
                {#each statuses as name, i}<option value={i}>{name}</option>{/each}
              </select>
            </label>
            {#if status === 4}
              <label>Свой статус<input bind:value={otherStatus} placeholder="Например, на согласовании" /></label>
            {/if}
          </div>
          <div class="readers-heading">
            <h4>Читатели <small>{readers.length}</small></h4>
            <button type="button" onclick={addReader}><Plus />Добавить читателя</button>
          </div>
          {#if readers.length > 3}<p>В рамке видны три последние записи по дате.</p>{/if}
          <div class="readers" bind:this={readerList}>
            {#each readers as reader, i (reader)}
              <div class="reader-row">
                <label>Читатель<input required bind:value={reader.name} placeholder="Фамилия и инициалы" /></label>
                <label>Дата<input type="date" required bind:value={reader.date} /></label>
                <button type="button" title="Удалить читателя" aria-label={"Удалить читателя " + (i + 1)} onclick={() => readers.splice(i, 1)}><Trash2 /></button>
              </div>
            {/each}
          </div>
          <details class="classifiers">
            <summary>Классификаторы</summary>
            <div class="inputs">
              {#each [5, 6, 7, 8, 9] as i}
                <label>{fields[i]}<input bind:value={draft[i]} /></label>
              {/each}
            </div>
          </details>
          <div class="actions">
            <button type="button" onclick={() => (modal = "")}>
              Отмена
            </button><button class="primary">
              {p ? "Применить" : "Создать проект"}<ArrowRight />
            </button>
          </div>
        </form>
      {:else if modal === "import"}
        <h2>Импорт проекта</h2>
        <p>Выберите формат файла</p>
        {#each [["rsf", "Ramus", FileArchive], ["tamus", "Tamus", FileBox]] as [ext, name, Icon]}
          <button class="format" onclick={() => pick(ext)}>
            <Icon />{name}<small>.{ext}</small>
            <div class="space"></div>
            <ChevronRight />
          </button>
        {/each}
        <p>
          Из RSF импортируется одна модель IDEF0. Отчёты и данные других модулей
          не переносятся. Сохраните оригинал.
        </p>
      {:else}
        <h2>Работа с IDEF0</h2>
        {#each [["B · Блок", "Выберите инструмент и нажмите на лист. Введите название сверху. Тяните за угол, чтобы изменить размер."], ["A · Стрелка", "Соедините две точки щелчками или протяните линию. Чтобы создать ответвление, начните на линии другой стрелки. Вход слева, управление сверху, выход справа, механизм снизу."], ["V · Выбор", "Тяните блоки, подписи и участки линий. Выберите стрелку для изменения цвета и привязки концов. F2 меняет название, Delete удаляет объект."], ["Декомпозиция", "Дважды нажмите на блок. Присоедините свободные концы к дочерним блокам. Перемещайтесь по дереву слева."], ["Сохранение", "Ctrl + Z и Ctrl + Y отменяют и возвращают изменения. Ctrl + S сохраняет .tamus. Экспорт изображений сохраняет текущий лист, RSF — модель IDEF0."]] as [t, s]}
          <h4>{t}</h4>
          <p>{s}</p>{/each}
        {#if !p}<button class="primary" onclick={() => launch(example())}>
            Открыть пример<ArrowUpRight />
          </button>{/if}
      {/if}
    </section>
  </div>
{/if}
{#if message}<div class="toast">{message}</div>{/if}
