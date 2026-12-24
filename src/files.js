import { isTauri } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { readFile, writeFile } from "@tauri-apps/plugin-fs";
import { readRsf, writeRsf } from "./rsf.js";
import { uid, DEFAULT_BLOCK_COLOR } from "./model.js";
import template from "./base.rsf?url";
export async function load(ext) {
  let bytes;
  if (isTauri()) {
    const path = await open({
      filters: [{ name: ext.toUpperCase(), extensions: [ext] }],
    });
    if (!path) return;
    bytes = await readFile(path);
  } else {
    const file = await new Promise((resolve) => {
      const input = document.createElement("input");
      input.type = "file";
      input.accept = "." + ext;
      input.onchange = () => resolve(input.files[0]);
      input.oncancel = () => resolve();
      input.click();
    });
    if (!file) return;
    bytes = new Uint8Array(await file.arrayBuffer());
  }
  const p =
    ext === "rsf"
      ? readRsf(bytes)
      : JSON.parse(new TextDecoder().decode(bytes));
  if (
    p.version !== 1 ||
    !p.pages?.root ||
    p.meta?.length !== 10 ||
    !p.meta.every((v) => typeof v === "string")
  )
    throw Error("Неверный формат проекта");
  const seen = new Set([
    "root",
    ...Object.getOwnPropertyNames(Object.prototype),
  ]);
  for (const d of Object.values(p.pages)) {
    if (!Array.isArray(d?.blocks) || !Array.isArray(d.arrows))
      throw Error("Повреждён лист");
    const ids = new Set(d.blocks.map((b) => b.id));
    const point = (q) => Number.isFinite(q?.x) && Number.isFinite(q?.y);
    const attached = (q) =>
      Number.isInteger(q?.s) &&
      q.s >= 0 &&
      q.s <= 3 &&
      Number.isFinite(q.t) &&
      (q.id == null || ids.has(q.id));
    for (const b of d.blocks) {
      if (
        seen.has(b.id) ||
        typeof b.id !== "string" ||
        !b.id ||
        typeof b.name !== "string" ||
        ![b.x, b.y, b.w, b.h].every(Number.isFinite) ||
        b.w <= 0 ||
        b.h <= 0
      )
        throw Error("Повреждён блок");
      b.color ??= DEFAULT_BLOCK_COLOR;
      seen.add(b.id);
    }
    for (const e of d.arrows) {
      if (
        typeof e.id !== "string" ||
        !e.id ||
        seen.has(e.id) ||
        !(attached(e.a) || point(e.a)) ||
        !(attached(e.b) || point(e.b)) ||
        typeof e.name !== "string" ||
        (e.points &&
          (!Array.isArray(e.points) ||
            e.points.length < 2 ||
            !e.points.every(point)))
      )
        throw Error("Повреждена стрелка");
      seen.add(e.id);
    }
  }
  const reachable = new Set(["root"]);
  for (const id of reachable) {
    for (const b of p.pages[id].blocks)
      if (Object.hasOwn(p.pages, b.id)) reachable.add(b.id);
  }
  if (reachable.size !== Object.keys(p.pages).length)
    throw Error("Нарушена иерархия листов");
  p.current = "root";
  p.id = uid();
  return p;
}
async function raster(svg, ext) {
  const clone = svg.cloneNode(true);
  clone.querySelectorAll("[data-ui]").forEach((n) => n.remove());
  clone.setAttribute("width", 2400);
  clone.setAttribute("height", 1665);
  clone.removeAttribute("style");
  const url = URL.createObjectURL(
    new Blob([new XMLSerializer().serializeToString(clone)], {
      type: "image/svg+xml",
    }),
  );
  try {
    const img = new Image();
    img.src = url;
    await img.decode();
    const c = document.createElement("canvas");
    c.width = 2400;
    c.height = 1665;
    c.getContext("2d").drawImage(img, 0, 0);
    const blob = await new Promise((resolve) =>
      c.toBlob(resolve, "image/" + ext, 0.97),
    );
    return new Uint8Array(await blob.arrayBuffer());
  } finally {
    URL.revokeObjectURL(url);
  }
}
export async function output(p, svg, ext) {
  const name = p.meta[1].replace(/[<>:"/\\|?*]/g, "_") + "." + ext;
  const bytes =
    ext === "tamus"
      ? new TextEncoder().encode(JSON.stringify(p))
      : ext === "rsf"
        ? writeRsf(
            p,
            new Uint8Array(await (await fetch(template)).arrayBuffer()),
          )
        : await raster(svg, ext);
  if (isTauri()) {
    const path = await save({
      defaultPath: name,
      filters: [{ name: ext.toUpperCase(), extensions: [ext] }],
    });
    if (!path) return false;
    await writeFile(path, bytes);
  } else {
    const a = document.createElement("a");
    a.download = name;
    a.href = URL.createObjectURL(new Blob([bytes]));
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 3000);
  }
  return true;
}
