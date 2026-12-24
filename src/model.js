import { crosses, detour } from "./routing.js";
export const uid = () => crypto.randomUUID();
export const clamp = (n, l, h) => Math.max(l, Math.min(h, n));
export const page = () => ({ blocks: [], arrows: [] });
export const DEFAULT_BLOCK_COLOR = "#ffffff";
export const block = (x, y, name = "") => ({
  id: uid(),
  name,
  x: clamp(x - 72, 8, 648),
  y: clamp(y - 40, 8, 356),
  w: 144,
  h: 80,
  color: DEFAULT_BLOCK_COLOR,
});
export const fields = [
  "Автор",
  "Название проекта",
  "Название модели",
  "Используется в",
  "Описание",
  ...Array.from({ length: 5 }, (_, i) => "Классификатор " + (i + 1)),
];
export const project = () => ({
  version: 1,
  id: uid(),
  meta: fields.map(() => ""),
  status: 0,
  otherStatus: "",
  readers: [],
  date: Date.now(),
  pages: { root: page() },
});
export function tree(p, id = "root", code = "A-0", depth = 0) {
  const d = p.pages[id];
  return d.blocks.flatMap((b, i) => {
    // The single context function is A0. Its children start at A1.
    const n =
      !depth && d.blocks.length === 1
        ? "A0"
        : (depth && code !== "A0" ? code : "A") + (i + 1);
    return [
      { id: b.id, code: n, name: b.name, depth: depth + 1, parent: id },
      ...(p.pages[b.id] ? tree(p, b.id, n, depth + 1) : []),
    ];
  });
}
// Ramus side order is right, bottom, left, top. All points use client coordinates.
export const sheet = { x: 0, y: 0, w: 800, h: 444 };
export function attach(b, s, t = 0.5) {
  return { id: b.id, s, t };
}
export function pos(d, a) {
  if (a.x != null) return a;
  const b = d.blocks.find((b) => b.id === a.id) || sheet;
  const { x, y, w, h } = b,
    { s, t } = a;
  if (b === sheet)
    return {
      x: s % 2 ? w * t : s === 0 ? 793 : 7,
      y: s % 2 ? (s === 1 ? 437 : 7) : h * t,
    };
  return {
    x: x + w * (s % 2 ? t : s === 0 ? 1 : 0),
    y: y + h * (s % 2 ? (s === 1 ? 1 : 0) : t),
  };
}
export function snap(d, p) {
  const b =
    d.blocks.findLast(
      (b) =>
        p.x >= b.x - 8 &&
        p.x <= b.x + b.w + 8 &&
        p.y >= b.y - 8 &&
        p.y <= b.y + b.h + 8,
    ) || sheet;
  const ds = [b.x + b.w - p.x, b.y + b.h - p.y, p.x - b.x, p.y - b.y].map(
    Math.abs,
  );
  if (b === sheet && Math.min(...ds) > 18)
    return { x: clamp(p.x, 0, 800), y: clamp(p.y, 0, 444) };
  const s = ds.indexOf(Math.min(...ds));
  let t = clamp(s % 2 ? (p.x - b.x) / b.w : (p.y - b.y) / b.h, 0.04, 0.96);
  return attach(b, s, Math.abs(t - 0.5) < 0.055 ? 0.5 : t);
}
export const arrow = (a, b, name = "") => ({
  id: uid(),
  a,
  b,
  name,
  color: "#000000",
});
export function directed(a, b) {
  const source = (p) => (p.s == null ? null : p.id ? p.s === 0 : p.s !== 0);
  const from = source(a),
    to = source(b);
  return (from === false && to !== false) || (to === true && from !== true)
    ? [b, a]
    : [a, b];
}

// A feedback arrow is both an output and an input of the decomposed function.
function interfaces(parent, id) {
  const sides = [[], [], [], []];
  for (const e of parent.arrows) {
    if (e.a.id === id && e.a.s === 0) sides[0].push(e);
    if (e.b.id === id && e.b.s > 0) sides[e.b.s].push(e);
  }
  return sides;
}

export function childPage(parent, id) {
  const child = page();
  interfaces(parent, id).forEach((group, s) => {
    group.forEach((e, i) => {
      const t = (i + 1) / (group.length + 1);
      const edge = { s, t };
      const loose =
        s % 2
          ? { x: 800 * t, y: s === 1 ? 355 : 89 }
          : { x: s === 0 ? 695 : 105, y: 444 * t };
      const link =
        s === 0 ? arrow(loose, edge, e.name) : arrow(edge, loose, e.name);
      link.color = e.color;
      child.arrows.push(link);
    });
  });
  return child;
}

export function balanceIssues(parent, id, child) {
  const out = [];
  interfaces(parent, id).forEach((group, s) => {
    const external = child.arrows.filter((e) => {
      const edge = s === 0 ? e.b : e.a;
      return !edge.id && edge.s === s;
    });
    // One parent flow can feed multiple child functions.
    const names = (items) =>
      JSON.stringify([...new Set(items.map((e) => e.name.trim()))].sort());
    if (names(group) !== names(external)) {
      const side = ["справа", "снизу", "слева", "сверху"][s];
      out.push([
        "Проверьте соответствие стрелок " + side + " родительскому блоку",
        external[0],
      ]);
    }
  });
  return out;
}
export function route(d, e) {
  const a = pos(d, e.a),
    b = pos(d, e.b);
  if (e.points) return e.points;
  const x = (a.x + b.x) / 2,
    y = (a.y + b.y) / 2;
  const v = (e.a.s ?? e.b.s ?? 0) % 2,
    w = (e.b.s ?? e.a.s ?? 0) % 2;
  const mx = e.mx ?? x,
    my = e.my ?? y;
  let mid;
  if (!v && !w && b.x < a.x + 24)
    mid = [
      { x: a.x + 16, y: a.y },
      { x: a.x + 16, y: my },
      { x: b.x - 16, y: my },
      { x: b.x - 16, y: b.y },
    ];
  else if (v === w)
    mid = v
      ? [
          { x: a.x, y: my },
          { x: b.x, y: my },
        ]
      : [
          { x: mx, y: a.y },
          { x: mx, y: b.y },
        ];
  else if (!v) {
    const sign = e.b.s === 3 ? -1 : 1;
    mid =
      b.x > a.x + 12 && (a.y - b.y) * sign > 10
        ? [{ x: b.x, y: a.y }]
        : [
            { x: a.x + 16, y: a.y },
            { x: a.x + 16, y: b.y + sign * 16 },
            { x: b.x, y: b.y + sign * 16 },
          ];
  } else mid = [{ x: a.x, y: b.y }];
  const pts = [a, ...mid, b];
  return detour(
    d.blocks,
    e,
    pts.filter(
      (p, i) =>
        !i ||
        i === pts.length - 1 ||
        !(
          (p.x === pts[i - 1].x && p.x === pts[i + 1].x) ||
          (p.y === pts[i - 1].y && p.y === pts[i + 1].y)
        ),
    ),
  );
}
export function path(pts) {
  let str = "M" + pts[0].x + " " + pts[0].y;
  for (let i = 1; i < pts.length; i++) {
    const a = pts[i - 1],
      p = pts[i],
      b = pts[i + 1];
    if (!b) return str + " L" + p.x + " " + p.y;
    const r = Math.min(
      5,
      Math.hypot(a.x - p.x, a.y - p.y) / 2,
      Math.hypot(b.x - p.x, b.y - p.y) / 2,
    );
    const near = (q) =>
      p.x + Math.sign(q.x - p.x) * r + " " + (p.y + Math.sign(q.y - p.y) * r);
    str += " L" + near(a) + " Q" + p.x + " " + p.y + " " + near(b);
  }
  return str;
}
export function label(e, pts) {
  if (e.label) return e.label;
  const [a, b] = pts;
  return {
    x: clamp((a.x + b.x) / 2 + (a.x === b.x ? 34 : 0), 40, 760),
    y: clamp((a.y + b.y) / 2 - 6, 13, 440),
  };
}
export function issues(d, root = false) {
  const out = [];
  if (!d.blocks.length) out.push(["Добавьте функциональный блок"]);
  if (root && d.blocks.length > 1)
    out.push(["На контекстной диаграмме A-0 должен быть один блок A0"]);
  if (!root && d.blocks.length && (d.blocks.length < 3 || d.blocks.length > 6))
    out.push(["Для декомпозиции рекомендуется от 3 до 6 блоков"]);
  const joints = new Map();
  for (const e of d.arrows)
    for (const pt of [e.a, e.b])
      if (pt.junction)
        joints.set(pt.junction, (joints.get(pt.junction) || 0) + 1);
  for (const b of d.blocks) {
    if (
      d.blocks.some(
        (o) =>
          o !== b &&
          o.x < b.x + b.w &&
          b.x < o.x + o.w &&
          o.y < b.y + b.h &&
          b.y < o.y + o.h,
      )
    )
      out.push(["Блок «" + (b.name || "…") + "» перекрывает другой блок", b]);
    if (!b.name.trim()) out.push(["У блока нет названия", b]);
    if (!d.arrows.some((e) => e.a.id === b.id && e.a.s === 0))
      out.push(["Нет выхода у блока «" + (b.name || "…") + "»", b]);
    if (!d.arrows.some((e) => e.b.id === b.id && e.b.s === 3))
      out.push(["Нет управления у блока «" + (b.name || "…") + "»", b]);
  }
  for (const e of d.arrows) {
    const pts = route(d, e);
    if (d.blocks.some((b) => crosses(pts, b)))
      out.push(["Стрелка проходит через блок", e]);
    if ([e.a, e.b].some((pt) => pt.junction && joints.get(pt.junction) === 1))
      out.push(["Обрыв в точке ветвления", e]);
    if (!e.name.trim()) out.push(["У стрелки нет названия", e]);
    if ((e.a.s == null && !e.a.junction) || (e.b.s == null && !e.b.junction))
      out.push(["Свободный конец стрелки", e]);
    if (
      (e.a.id ? e.a.s !== 0 : e.a.s === 0) ||
      (e.b.id ? e.b.s === 0 : e.b.s != null && e.b.s !== 0)
    )
      out.push(["Проверьте направление стрелки", e]);
  }
  return out;
}
export function wrap(str, w) {
  w = Math.max(1, w);
  let lines = [""];
  for (let word of str.split(/\s+/)) {
    if ((lines.at(-1) + " " + word).length > w && lines.at(-1)) lines.push("");
    while (word.length > w) {
      lines.push(word.slice(0, w));
      word = word.slice(w);
      lines.push("");
    }
    lines[lines.length - 1] = (lines.at(-1) + " " + word).trim();
  }
  return lines.filter(Boolean);
}
