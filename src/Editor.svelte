<script>
  import { target, split, moveJoint } from "./junctions.js";
  import Frame from "./Frame.svelte";
  import {
    MousePointer2,
    Square,
    MoveRight,
    Undo2,
    Redo2,
    Download,
    Save,
    Home,
    Settings2,
    Trash2,
    Network,
    Minus,
    Plus,
    Maximize,
    ChevronUp,
    ChevronDown,
    TriangleAlert,
    CheckCircle2,
    PanelLeft,
    ArrowUp,
    Layers,
    Check,
    HelpCircle,
  } from "lucide-svelte";
  import {
    clamp,
    directed,
    childPage,
    balanceIssues,
    tree,
    block,
    snap,
    attach,
    arrow,
    route,
    path,
    label,
    wrap,
    issues,
    pos,
  } from "./model.js";
  import { output } from "./files.js";
  let { p = $bindable(), home, settings, notify, help, modal } = $props();
  let svg = $state(),
    tool = $state(0),
    selected = $state(""),
    drag,
    start = $state(),
    cursor = $state(),
    menu = $state(false),
    problems = $state(false),
    side = $state(true),
    zoom = $state(1),
    width = $state(900),
    height = $state(620),
    input = $state();
  let undo = $state([]),
    redo = $state([]);
  const modes = [
    [MousePointer2, "Выбор", "V"],
    [Square, "Блок", "B"],
    [MoveRight, "Стрелка", "A"],
  ];
  let current = $derived(p.current || "root");
  let d = $derived(p.pages[current]);
  let nodes = $derived([
    { id: "root", name: p.meta[2], code: "A-0", depth: 0 },
    ...tree(p),
  ]);
  let node = $derived(nodes.find((b) => b.id === current));
  let codes = $derived(new Map(nodes.map((n) => [n.id, n.code])));
  let item = $derived(
    [...d.blocks, ...d.arrows].find((b) => b.id === selected),
  );
  let problemsList = $derived([
    ...issues(d, current === "root"),
    ...(node.parent ? balanceIssues(p.pages[node.parent], current, d) : []),
  ]);
  let fit = $derived(Math.min((width - 48) / 800, (height - 44) / 555));
  function record() {
    undo = [...undo.slice(-59), JSON.stringify(p)];
    redo = [];
  }
  function history(back) {
    let list = back ? undo : redo;
    if (!list.length) return;
    const old = JSON.stringify(p);
    p = JSON.parse(list.at(-1));
    if (back) {
      undo = undo.slice(0, -1);
      redo = [...redo, old];
    } else {
      redo = redo.slice(0, -1);
      undo = [...undo, old];
    }
    mode(0);
  }
  function mode(i) {
    tool = i;
    start = null;
    selected = "";
    drag = null;
    menu = false;
  }
  function go(id) {
    mode(0);
    p.current = id;
    zoom = 1;
  }
  function decompose(b) {
    if (!p.pages[b.id]) {
      record();
      const parent = nodes.find((n) => n.id === b.id).parent;
      p.pages[b.id] = childPage(p.pages[parent], b.id);
    }
    go(b.id);
  }
  function remove() {
    if (!item) return;
    if (
      p.pages[item.id] &&
      !confirm("Удалить блок со всеми вложенными диаграммами?")
    )
      return;
    record();
    function clear(id) {
      p.pages[id]?.blocks.forEach((b) => clear(b.id));
      delete p.pages[id];
    }
    clear(selected);
    d.blocks = d.blocks.filter((b) => b !== item);
    d.arrows = d.arrows.filter(
      (e) => e !== item && e.a.id !== selected && e.b.id !== selected,
    );
    selected = "";
  }
  function local(e) {
    const q = new DOMPoint(e.clientX, e.clientY).matrixTransform(
      svg.getScreenCTM().inverse(),
    );
    return { x: q.x, y: q.y - 66.6 };
  }
  function focus() {
    setTimeout(() => {
      input?.focus();
      input?.select();
    }, 0);
  }
  function down(e) {
    if (e.button !== 0) return;
    menu = false;
    const q = local(e);
    if (q.y < -4 || q.y > 448) return;
    const { id, part } = e.target.dataset;
    if (tool === 1) {
      record();
      const b = block(q.x, q.y);
      d.blocks.push(b);
      mode(0);
      selected = b.id;
      focus();
      return;
    }
    if (tool === 2) {
      cursor = target(d, q);
      if (!start) {
        start = cursor;
        drag = { part: "draw", q };
        return;
      }
      finish(cursor);
      return;
    }
    selected = id || "";
    const obj = [...d.blocks, ...d.arrows].find((o) => o.id === id);
    if (!obj) return;
    const old = JSON.parse(JSON.stringify(obj));
    drag = {
      q,
      obj,
      old,
      part: part || "block",
      pts: obj.a ? route(d, obj) : null,
    };
  }
  function finish(end) {
    const a = pos(d, start),
      b = pos(d, end);
    if (Math.hypot(a.x - b.x, a.y - b.y) < 6) return;
    if (start.split && start.split === end.split) return;
    record();
    const [from, to] = directed(start, end);
    const origin = d.arrows.find((e) => e.id === from.split);
    const e = arrow(split(d, from), split(d, to), origin?.name || "");
    if (origin) e.color = origin.color;
    d.arrows.push(e);
    mode(0);
    selected = e.id;
    focus();
  }
  function move(e) {
    if (!svg || (!drag && tool !== 2)) return;
    const q = local(e);
    if (tool === 2) {
      cursor = target(d, q);
      return;
    }
    if (!drag) return;
    const { obj: o, old, part, pts } = drag;
    const dx = q.x - drag.q.x,
      dy = q.y - drag.q.y;
    if (!drag.changed) {
      if (Math.hypot(dx, dy) < 2) return;
      record();
      drag.changed = true;
    }
    if (part === "block" || part === "resize") {
      if (part === "block") {
        o.x = clamp(Math.round(old.x + dx), 2, 798 - o.w);
        o.y = clamp(Math.round(old.y + dy), 2, 442 - o.h);
      } else {
        o.w = clamp(Math.round(old.w + dx), 60, 798 - o.x);
        o.h = clamp(Math.round(old.h + dy), 36, 442 - o.y);
      }
      for (const a of d.arrows)
        if (a.a.id === o.id || a.b.id === o.id) delete a.points;
    } else if (part === "label") {
      const l = label(old, pts);
      o.label = { x: clamp(l.x + dx, 4, 796), y: clamp(l.y + dy, 12, 442) };
    } else if (part === "a" || part === "b") {
      if (old[part].junction) moveJoint(d, old[part], q);
      else {
        o[part] = snap(d, q);
        delete o.points;
      }
    } else {
      const i = +part,
        v = pts[i].x === pts[i + 1].x;
      const axis = v ? "x" : "y",
        delta = v ? dx : dy;
      const arr = pts.map((pt) => ({ x: pt.x, y: pt.y }));
      arr[i][axis] = arr[i + 1][axis] = clamp(
        pts[i][axis] + delta,
        2,
        v ? 798 : 442,
      );
      for (const [key, j] of [
        ["a", 0],
        ["b", arr.length - 1],
      ]) {
        if (j !== i && j !== i + 1) continue;
        const a = old[key],
          b = d.blocks.find((n) => n.id === a.id) || {
            x: 0,
            y: 0,
            w: 800,
            h: 444,
          };
        if (a.junction) {
          moveJoint(d, a, arr[j]);
          return;
        }
        if (a.s == null) o[key] = { ...arr[j] };
        else if (!!(a.s % 2) === v) {
          o[key] = {
            ...a,
            t: clamp((arr[j][axis] - b[axis]) / (v ? b.w : b.h), 0.03, 0.97),
          };
          arr[i][axis] = arr[i + 1][axis] = pos(d, o[key])[axis];
        }
      }
      if (pts.length === 2) delete o.points;
      else o.points = arr;
    }
  }
  function up(e) {
    if (drag?.part === "draw" && svg) {
      const q = local(e);
      if (Math.hypot(q.x - drag.q.x, q.y - drag.q.y) > 6) finish(target(d, q));
    }
    drag = null;
  }
  function change(key, val) {
    if (item) {
      item[key] = val;
      if (key === "name") item.hidden = false;
    }
  }
  function keydown(e) {
    if (modal) return;
    if (e.ctrlKey && e.code === "KeyS") {
      e.preventDefault();
      save("tamus");
      return;
    }
    if (["TEXTAREA", "INPUT"].includes(e.target.tagName)) {
      if (e.key === "Escape" || e.key === "Enter") e.target.blur();
      return;
    }
    if (e.ctrlKey && ["KeyZ", "KeyY"].includes(e.code)) {
      e.preventDefault();
      history(e.code === "KeyZ" && !e.shiftKey);
      return;
    }
    if (e.key === "Delete") remove();
    if (e.key === "Escape") mode(0);
    if (e.key === "F2" && item) focus();
    if (!e.ctrlKey && ["KeyV", "KeyB", "KeyA"].includes(e.code))
      mode(["KeyV", "KeyB", "KeyA"].indexOf(e.code));
  }
  async function save(ext) {
    menu = false;
    try {
      if (await output(p, svg, ext))
        notify("Файл " + ext.toUpperCase() + " сохранён");
    } catch (e) {
      notify("Не удалось сохранить файл. " + e);
    }
  }
</script>

<svelte:window onpointermove={move} onpointerup={up} onkeydown={keydown} />
<div class="editor">
  <header>
    <button onclick={home} title="На главную"><Home /></button><i></i><strong>
      {p.meta[1]}
    </strong><small>IDEF0</small>
    <span class="space"></span>
    <button title="Справка" onclick={help}><HelpCircle /></button>
    <button title="Свойства проекта" onclick={settings}><Settings2 /></button>
    <button onclick={() => save("tamus")}><Save />Сохранить</button>
    <button class="primary" onclick={() => (menu = !menu)}>
      <Download />Экспорт<ChevronDown size={14} />
    </button>
    {#if menu}<section class="popup">
        {#each [["rsf", "Ramus"], ["tamus", "Tamus"], ["png", "Изображение"], ["jpeg", "Изображение"]] as [ext, name]}<button
            onclick={() => save(ext)}
          >
            {name}<span class="space"></span><small>.{ext}</small>
          </button>{/each}
      </section>{/if}
  </header>
  <div class="tools">
    <button
      class={{active: side}}
      title="Дерево модели"
      onclick={() => (side = !side)}
    >
      <PanelLeft />
    </button>
    <button
      disabled={!undo.length}
      title="Отменить"
      onclick={() => history(true)}
    >
      <Undo2 />
    </button>
    <button
      disabled={!redo.length}
      title="Повторить"
      onclick={() => history(false)}
    >
      <Redo2 />
    </button><i></i>
    {#each modes as [Icon, title, key], i}<button
        class={{active: tool === i}}
        title={title + " (" + key + ")"}
        onclick={() => mode(i)}
      >
        <Icon />{title}
      </button>{/each}
    <i></i>
    {#if item}
      <input
        bind:this={input}
        placeholder="Название"
        value={item.name}
        onfocus={record}
        oninput={(e) => change("name", e.target.value)}
      />
      <input
        type="color"
        title={item.a ? "Цвет стрелки" : "Заливка блока"}
        value={item.color}
        onclick={record}
        oninput={(e) => change("color", e.target.value)}
      />
      {#if !item.a}<button title="Декомпозиция" onclick={() => decompose(item)}>
          <Network /><span class="wide">Декомпозиция</span>
        </button>{/if}
      <button title="Удалить" onclick={remove}><Trash2 /></button>
    {:else}<span class="muted hint">
        {tool === 2
          ? start
            ? "Укажите конец стрелки"
            : "Начните с края рамки или блока"
          : tool === 1
            ? "Нажмите в месте установки блока"
            : "Двойной щелчок по блоку открывает декомпозицию"}
      </span>{/if}
  </div>
  <div class="work">
    {#if side}<aside>
        <h4><Layers />Модель</h4>
        {#each nodes as n}
          <button
            class={{active: current === n.id}}
            style:padding-left={10 + Math.min(n.depth, 5) * 11 + "px"}
            onclick={() => (p.pages[n.id] ? go(n.id) : decompose(n))}
            title={n.name || "Без названия"}
          >
            {#if p.pages[n.id]}<ChevronDown size={14} />{:else}<Plus
                size={14}
              />{/if}<b>{n.code}</b><span>{n.name || "Без названия"}</span>
          </button>
        {/each}
      </aside>{/if}
    <div class="board" bind:clientWidth={width} bind:clientHeight={height}>
      <div
        class="paper"
        style:width={fit * zoom * 800 + "px"}
        style:height={fit * zoom * 555 + "px"}
      >
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <svg
          bind:this={svg}
          class={{drawing: tool !== 0}}
          viewBox="0 0 800 555"
          width="100%"
          height="100%"
          font-family="Tahoma, Arial"
          font-size="11"
          onpointerdown={down}
          ondblclick={(e) => {
            if (item && !item.a) decompose(item);
            else if (item) focus();
          }}
        >
          <Frame
            {p}
            code={node.code}
            title={node.name}
            number={nodes.filter((n) => p.pages[n.id]).indexOf(node) + 1}
            context={p.pages[node.parent]}
          />
          <g transform="translate(0 66.6)">
            {#each d.blocks as b}
              {@const lines = wrap(b.name, Math.floor((b.w - 10) / 6.6))}
              <g transform={"translate(" + b.x + " " + b.y + ")"}>
                <rect
                  data-id={b.id}
                  width={b.w}
                  height={b.h}
                  fill={b.color}
                  stroke="black"
                  cursor="move"
                />
                <g pointer-events="none">
                  {#each lines as line, j}<text
                      x={b.w / 2}
                      y={b.h / 2 + 2 + (j - (lines.length - 1) / 2) * 13}
                      text-anchor="middle"
                    >
                      {line}
                    </text>{/each}
                  <text class="block-code" x={b.w - 4} y={b.h - 4} text-anchor="end">{codes.get(b.id)}</text>
                  {#if !p.pages[b.id]?.blocks.length}
                    <line class="leaf-mark" x1="4" y1="0" x2="0" y2="4" stroke="black" />
                  {/if}
                </g>
                {#if selected === b.id}
                  <rect
                    data-ui
                    x="-3"
                    y="-3"
                    width={b.w + 6}
                    height={b.h + 6}
                    fill="none"
                    stroke="#009681"
                    pointer-events="none"
                  />
                  <rect
                    data-ui
                    data-id={b.id}
                    data-part="resize"
                    x={b.w - 3}
                    y={b.h - 3}
                    width="8"
                    height="8"
                    cursor="nwse-resize"
                    fill="#009681"
                  />
                {/if}
                {#if tool === 2}{#each [0, 1, 2, 3] as s}
                    {@const q = pos(d, attach(b, s))}
                    <circle
                      data-ui
                      cx={q.x - b.x}
                      cy={q.y - b.y}
                      r="3"
                      fill="#009681"
                    />
                  {/each}{/if}
              </g>
            {/each}
            {#each d.arrows as e, i}
              {@const pts = route(d, e)}
              {@const l = label(e, pts)}
              <defs>
                <marker
                  id={"end" + i}
                  markerUnits="userSpaceOnUse"
                  markerWidth="8"
                  markerHeight="6"
                  refX="8"
                  refY="3"
                  orient="auto"
                >
                  <path d="M0 0L8 3L0 6Z" fill={e.color} />
                </marker>
              </defs>
              {#if selected === e.id}<path
                  data-ui
                  d={path(pts)}
                  stroke="#18baa4"
                  opacity=".32"
                  stroke-width="6"
                  fill="none"
                />{/if}
              <path
                d={path(pts)}
                fill="none"
                stroke={e.color}
                stroke-width="1"
                marker-end={e.b.junction ? undefined : "url(#end" + i + ")"}
              />
              {#each pts.slice(1) as pt, j}
                <line
                  data-ui
                  data-id={e.id}
                  data-part={j}
                  x1={pts[j].x}
                  x2={pt.x}
                  y1={pts[j].y}
                  y2={pt.y}
                  stroke="transparent"
                  stroke-width="9"
                  cursor={pt.x === pts[j].x ? "ew-resize" : "ns-resize"}
                />
              {/each}
              {#if e.name && !e.hidden}<text
                  data-id={e.id}
                  data-part="label"
                  x={l.x}
                  y={l.y}
                  text-anchor="middle"
                  fill={e.color}
                  cursor="move"
                >
                  {e.name}
                </text>{/if}
              {#each ["a", "b"] as k}
                {@const q = pos(d, e[k])}
                {#if selected === e.id || (!e[k].junction && e[k].s == null)}<circle
                    data-ui
                    data-id={e.id}
                    data-part={k}
                    cx={q.x}
                    cy={q.y}
                    r="4"
                    fill="white"
                    stroke="#009681"
                    stroke-width="1.5"
                    cursor="crosshair"
                  />{/if}
              {/each}
            {/each}
            {#if tool === 2 && cursor}
              {#if start}<path
                  data-ui
                  d={path(route(d, { a: start, b: cursor }))}
                  fill="none"
                  stroke="#008679"
                  stroke-dasharray="5 3"
                  pointer-events="none"
                />{/if}
              <circle
                data-ui
                cx={pos(d, cursor).x}
                cy={pos(d, cursor).y}
                r="4"
                fill="#009681"
                pointer-events="none"
              />
            {/if}
          </g>
        </svg>
      </div>
    </div>
  </div>
  {#if problems}<div class="errors">
      {#each problemsList as [msg, obj]}<button
          onclick={() => {
            mode(0);
            selected = obj?.id;
          }}
        >
          <TriangleAlert />{msg}
        </button>{:else}<button onclick={() => (problems = false)}>
          <Check />Ошибок не найдено
        </button>{/each}
    </div>{/if}
  <footer>
    <button onclick={() => (problems = !problems)}>
      {#if problemsList.length}<TriangleAlert color="#c58421" />Замечания · {problemsList.length}{:else}<CheckCircle2
          color="#008678"
        />Ошибок нет{/if}<ChevronUp size={14} />
    </button><i></i>
    {#if node.parent}<button onclick={() => go(node.parent)}>
        <ArrowUp />На уровень выше
      </button>{/if}<b>{node.code}</b>
    <span>Блоки · {d.blocks.length}</span>
    <span>Стрелки · {d.arrows.length}</span>
    <span class="space"></span><button
      title="Уменьшить"
      onclick={() => (zoom = clamp(zoom - 0.15, 0.55, 4))}
    >
      <Minus />
    </button>{Math.round(zoom * 100)}%<button
      title="Увеличить"
      onclick={() => (zoom = clamp(zoom + 0.15, 0.55, 4))}
    >
      <Plus />
    </button><button title="Вписать в окно" onclick={() => (zoom = 1)}>
      <Maximize />
    </button>
  </footer>
</div>
