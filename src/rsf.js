import { legacyPage } from "./legacy.js";
import {
  zipSync,
  unzipSync,
  strFromU8 as decode,
  strToU8 as encode,
} from "fflate";
import {
  project,
  attach,
  arrow,
  page,
  route,
  label,
  clamp,
  DEFAULT_BLOCK_COLOR,
} from "./model.js";
const key = (f) =>
  f
    .split("/")
    .pop()
    .replace(/^attribute_/, "")
    .replace(/\.xml$/, "");
const rgb = (c) => parseInt(c.slice(1), 16) - 16777216;
const hex = (c) => "#" + (+c & 0xffffff).toString(16).padStart(6, "0");
const escape = (s) =>
  String(s)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;");
export function writeRsf(p, template) {
  const zip = unzipSync(template);
  const rows = {};
  function add(table, ...values) {
    const xml = values
      .map((v, i) =>
        v == null
          ? '<f id="' + i + '"/>'
          : '<f id="' + i + '">' + escape(v) + "</f>",
      )
      .join("");
    rows[table] = (rows[table] || "") + "<row>" + xml + "</row>";
  }
  const [author, projectName, model, used, desc, ...groups] = p.meta;
  const timestamp = (t) => new Date(t).toISOString();
  add(
    "model_preferences",
    52,
    timestamp(p.updated || p.date),
    timestamp(p.date),
    desc,
    "A4",
    2,
    "A",
    author,
    projectName,
    -1,
    used,
    0,
  );
  add(
    "attributes",
    56,
    "Название",
    "Core",
    "Text",
    "TRUE",
    "FALSE",
    0,
    2147483647,
  );
  add("qualifiers_attributes", 14, 56, "FALSE", 0, 0);
  element(3, model, 12);
  add("texts", 8, 3, model, 0);
  add("longs", 6, 3, 14, 0);
  let prevGroup = -1;
  groups.forEach((g, i) => {
    if (!g.trim()) return;
    add("qualifiers", 15 + i, g, "FALSE", 56, 0, 2147483647);
    add("qualifiers_attributes", 15 + i, 56, "FALSE", 0, 0);
    element(4 + i, g, 2, -1, prevGroup);
    add("texts", 8, 4 + i, g, 0);
    add("longs", 6, 4 + i, 15 + i, 0);
    prevGroup = 4 + i;
  });
  let next = 9,
    seq = 1;
  const ids = { root: 2 };
  const junctions = new Map();
  function cross(a) {
    if (!a.junction) return seq++;
    if (!junctions.has(a.junction)) junctions.set(a.junction, seq++);
    return junctions.get(a.junction);
  }
  function element(id, name, q, parent = -1, prev = -1) {
    add("elements", id, name, q, 0, 2147483647);
    add("hierarchicals", 1, id, -1, parent, prev, 0);
  }
  for (const d of Object.values(p.pages))
    for (const b of d.blocks) ids[b.id] = next++;
  for (const [parent, d] of Object.entries(p.pages)) {
    add("visual_datas", 26, "83808080", ids[parent], 0);
    let previous = -1;
    for (const b of d.blocks) {
      const id = ids[b.id];
      element(id, b.name, 14, parent === "root" ? -1 : ids[parent], previous);
      previous = id;
      add("texts", 56, id, b.name, 0);
      add("rectangles", 31, id, b.h, b.w, b.x, b.y, 0);
      add("function_types", 34, id, 3, 0);
      add("colors", 29, rgb(b.color), id, 0);
    }
    for (const e of d.arrows) {
      const id = next++,
        stream = next++;
      element(id, "", 9);
      element(stream, e.name, 10);
      add("texts", 46, stream, e.name, 0);
      add("other_elements", 42, id, ids[parent], 0);
      add("other_elements", 43, id, stream, 0);
      const pts = route(d, e),
        l = label(e, pts),
        width = Math.max(40, e.name.length * 7 + 6);
      add(
        "sectors",
        null,
        47,
        rgb(e.color),
        0,
        -1,
        id,
        "Tahoma",
        11,
        0,
        +!!(e.name && !e.hidden),
        null,
        0,
        2,
        "basic",
        0,
        10,
        0,
        1,
        0,
        "",
        0,
      );
      add(
        "sector_properties",
        45,
        id,
        +!!(e.name && !e.hidden),
        0,
        16,
        width,
        l.x - width / 2,
        l.y - 12,
        0,
        1,
        0,
      );
      for (const [i, a] of [e.a, e.b].entries())
        add(
          "sector_borders",
          48 + i,
          a.id ? -1 : (a.s ?? -1),
          cross(a),
          id,
          ids[a.id] ?? -1,
          a.id ? a.s : -1,
          0,
          0,
        );
      let xi = seq++,
        yi = seq++;
      pts.forEach(({ x, y }, i) => {
        if (i && x !== pts[i - 1].x) xi = seq++;
        if (i && y !== pts[i - 1].y) yi = seq++;
        const n = pts[i + 1] || pts[i - 1];
        add("sector_points", 44, id, +(n.x === x), i, xi, x, yi, y, 0);
      });
    }
  }
  for (const f in zip) {
    const k = key(f);
    if (k === "sequences")
      zip[f] = encode(
        decode(zip[f]).replaceAll(">1</entry>", ">" + seq + "</entry>"),
      );
    if (rows[k] || k === "qualifiers") {
      let xml = decode(zip[f]).replace("<data/>", "<data></data>");
      if (k === "qualifiers")
        xml = xml.replace(
          'TamusModel</f><f id="2">FALSE</f><f id="3">-1',
          () => escape(model) + '</f><f id="2">FALSE</f><f id="3">56',
        );
      zip[f] = encode(
        xml.replace("</data>", () => (rows[k] || "") + "</data>"),
      );
    }
  }
  return zipSync(zip);
}
export function readRsf(bytes) {
  let size = 0;
  const zip = unzipSync(bytes, {
    filter: (f) => {
      if (!/^data\/.*\.xml$/i.test(f.name)) return false;
      if ((size += f.originalSize) > 100000000)
        throw Error("Слишком большой RSF");
      return true;
    },
  });
  const tables = {};
  for (const f in zip) {
    const xml = new DOMParser().parseFromString(
      decode(zip[f]),
      "application/xml",
    );
    if (xml.querySelector("parsererror")) throw Error("Ошибка XML в " + f);
    const cols = Array.from(xml.querySelectorAll("fields field"), (v) =>
      v.getAttribute("name").toUpperCase(),
    );
    tables[key(f)] = Array.from(xml.querySelectorAll("data row"), (row) =>
      Object.fromEntries(
        Array.from(row.children, (v) => [
          cols[+v.getAttribute("id")],
          v.textContent,
        ]),
      ),
    );
  }
  const table = (name) => tables[name] || [];
  const attr = Object.fromEntries(
    table("attributes").map((r) => [r.ATTRIBUTE_NAME, r.ATTRIBUTE_ID]),
  );
  const by = (t, k = "ELEMENT_ID") => new Map(table(t).map((r) => [r[k], r]));
  const rect = by("rectangles"),
    el = by("elements"),
    hier = by("hierarchicals"),
    qual = by("qualifiers", "QUALIFIER_ID");
  const roots = table("longs").filter(
    (r) =>
      r.ATTRIBUTE_ID === attr.F_BASE_FUNCTION_QUALIFIER_ID &&
      !["TRUE", "true"].includes(qual.get(r.VALUE)?.QUALIFIER_SYSTEM),
  );
  const root =
    roots.find((r) =>
      [...rect.keys()].some((id) => el.get(id)?.QUALIFIER_ID === r.VALUE),
    ) || roots[0];
  if (!root) throw Error("В файле нет модели IDEF0");
  const p = project(),
    prefs = by("model_preferences").get(root.ELEMENT_ID) || {};
  const model = qual.get(root.VALUE).QUALIFIER_NAME;
  p.meta.splice(
    0,
    5,
    prefs.PROJECT_AUTOR || "",
    prefs.PROJECT_NAME || model,
    model,
    prefs.USED_AT || "",
    prefs.DEFINITION || "",
  );
  table("qualifiers")
    .filter(
      (q) =>
        q.QUALIFIER_SYSTEM.toLowerCase() === "false" &&
        !roots.some((r) => r.VALUE === q.QUALIFIER_ID),
    )
    .slice(0, 5)
    .forEach((q, i) => (p.meta[i + 5] = q.QUALIFIER_NAME));
  p.date = Date.parse(prefs.CREATE_DATE) || Date.now();
  const colors = new Map(
    table("colors")
      .filter((r) => r.ATTRIBUTE_ID === attr.F_BACKGROUND)
      .map((r) => [r.ELEMENT_ID, hex(r.COLOR)]),
  );
  const nodes = new Set(
    [...rect.keys()].filter((id) => el.get(id)?.QUALIFIER_ID === root.VALUE),
  );
  for (const id of nodes) {
    const r = rect.get(id),
      parent = hier.get(id)?.PARENT_ELEMENT_ID;
    const d = (p.pages[nodes.has(parent) ? parent : "root"] ??= page());
    d.blocks.push({
      id,
      name: el.get(id).ELEMENT_NAME || "",
      x: +r.X,
      y: +r.Y,
      w: +r.WIDTH,
      h: +r.HEIGHT,
      color: colors.get(id) || DEFAULT_BLOCK_COLOR,
    });
  }
  for (const d of Object.values(p.pages)) {
    const prev = new Map(
      d.blocks.map((b) => [hier.get(b.id)?.PREVIOUS_ELEMENT_ID, b]),
    );
    let b = prev.get("-1"),
      order = [];
    while (b && order.length < d.blocks.length) {
      order.push(b);
      b = prev.get(b.id);
    }
    if (
      order.length === d.blocks.length &&
      new Set(order).size === order.length
    )
      d.blocks = order;
  }
  const links = new Map(
    table("other_elements").map((r) => [
      r.ATTRIBUTE_ID + ":" + r.ELEMENT_ID,
      r.OTHER_ELEMENT,
    ]),
  );
  const borders = new Map(
    table("sector_borders").map((r) => [
      r.ATTRIBUTE_ID + ":" + r.ELEMENT_ID,
      r,
    ]),
  );
  const props = by("sector_properties"),
    points = new Map();
  for (const r of table("sector_points")) {
    if (!points.has(r.ELEMENT_ID)) points.set(r.ELEMENT_ID, []);
    points.get(r.ELEMENT_ID).push(r);
  }
  for (const v of table("visual_datas")) {
    if (v.DATA?.startsWith("81808080")) {
      try {
        legacyPage(v.DATA, points, props);
      } catch {
        p.warning = "Часть маршрутов старого RSF восстановлена приблизительно.";
      }
    }
  }
  const spots = new Map(),
    uses = new Map();
  for (const b of borders.values())
    if (+b.FUNCTION < 0 && +b.BORDER_TYPE < 0)
      uses.set(b.CROSSPOINT, (uses.get(b.CROSSPOINT) || 0) + 1);
  for (const r of table("sectors")) {
    const id = r.ELEMENT_ID,
      owner = links.get(attr.F_FUNCTION_SECTOR + ":" + id);
    if (owner !== root.ELEMENT_ID && !nodes.has(owner)) continue;
    const d = (p.pages[owner === root.ELEMENT_ID ? "root" : owner] ??= page());
    const pts = (points.get(id) || [])
      .sort((a, b) => a.POSITION - b.POSITION)
      .map((r) => ({ x: +r.X_POSITION, y: +r.Y_POSITION }));
    function end(n, pt) {
      const border = borders.get(n + ":" + id);
      if (!border) return pt || { x: 400, y: 222 };
      const b = d.blocks.find((b) => b.id === border.FUNCTION);
      const s = +(b ? border.FUNCTION_TYPE : border.BORDER_TYPE);
      if (s < 0) {
        if (!spots.has(border.CROSSPOINT))
          spots.set(
            border.CROSSPOINT,
            pt || {
              x: 200 + ((spots.size * 53) % 400),
              y: 90 + ((spots.size * 37) % 260),
            },
          );
        return {
          ...spots.get(border.CROSSPOINT),
          junction:
            uses.get(border.CROSSPOINT) > 1 ? border.CROSSPOINT : undefined,
        };
      }
      const box = b || { x: 0, y: 0, w: 800, h: 444 };
      return attach(
        box,
        s,
        pt
          ? clamp(s % 2 ? (pt.x - box.x) / box.w : (pt.y - box.y) / box.h, 0, 1)
          : 0.5,
      );
    }
    const e = arrow(
      end(attr.F_SECTOR_BORDER_START, pts[0]),
      end(attr.F_SECTOR_BORDER_END, pts.at(-1)),
      r.ALTERNATIVE_TEXT ||
        el.get(links.get(attr.F_SECTOR_STREAM + ":" + id))?.ELEMENT_NAME ||
        "",
    );
    if (pts.length > 1) e.points = pts;
    if (r.COLOR) e.color = hex(r.COLOR);
    const l = props.get(id);
    if (l && !+l.SHOW_TEXT) e.hidden = true;
    if (l && +l.SHOW_TEXT)
      e.label = { x: +l.TEXT_X + l.TEXT_WIDTH / 2, y: +l.TEXT_Y + 12 };
    d.arrows.push(e);
  }
  if (points.size < table("sectors").length)
    p.warning = "Старый RSF. Маршруты стрелок восстановлены приблизительно.";
  if (roots.length > 1)
    p.warning = "Открыта первая модель из " + roots.length + ".";
  return p;
}
