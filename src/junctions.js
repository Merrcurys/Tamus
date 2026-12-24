import { route, snap, uid, clamp, arrow } from "./model.js";

// Delay splitting until both ends have been picked so Esc leaves the diagram untouched.
export function target(d, q) {
  const candidate = snap(d, q);
  if (candidate.s != null) return candidate;
  for (const e of d.arrows) {
    const pts = route(d, e);
    for (let i = 1; i < pts.length; i++) {
      const a = pts[i - 1],
        b = pts[i];
      const x = clamp(q.x, Math.min(a.x, b.x), Math.max(a.x, b.x));
      const y = clamp(q.y, Math.min(a.y, b.y), Math.max(a.y, b.y));
      if (Math.hypot(x - q.x, y - q.y) > 5) continue;
      if (Math.hypot(x - pts[0].x, y - pts[0].y) < 6 && e.a.junction)
        return { ...e.a };
      if (Math.hypot(x - pts.at(-1).x, y - pts.at(-1).y) < 6 && e.b.junction)
        return { ...e.b };
      if (
        Math.min(Math.hypot(x - a.x, y - a.y), Math.hypot(x - b.x, y - b.y)) < 5
      )
        continue;
      return { x, y, split: e.id, index: i };
    }
  }
  return candidate;
}
export function split(d, point) {
  if (!point.split) return point;
  const e = d.arrows.find((e) => e.id === point.split);
  const pts = route(d, e);
  const { x, y, index } = point;
  const end = { x, y, junction: uid() };
  const tail = arrow({ ...end }, e.b, e.name);
  tail.color = e.color;
  tail.hidden = true;
  tail.points = [{ x, y }, ...pts.slice(index)];
  e.b = { ...end };
  e.points = [...pts.slice(0, index), { x, y }];
  d.arrows.push(tail);
  return end;
}
export function moveJoint(d, a, q) {
  for (const e of d.arrows)
    for (const k of ["a", "b"]) {
      if (e[k].junction !== a.junction) continue;
      e[k] = {
        junction: a.junction,
        x: clamp(q.x, 7, 793),
        y: clamp(q.y, 7, 437),
      };
      delete e.points;
    }
}
