// Test the open interior so a connector may start or end on a block edge.
export function crosses(pts, b) {
  return pts.some((q, i) => {
    if (!i) return false;
    const p = pts[i - 1];
    return (
      Math.max(p.x, q.x) > b.x &&
      Math.min(p.x, q.x) < b.x + b.w &&
      Math.max(p.y, q.y) > b.y &&
      Math.min(p.y, q.y) < b.y + b.h
    );
  });
}

function stub(p, end) {
  if (!end.id) return p;
  const [dx, dy] = [
    [1, 0],
    [0, 1],
    [-1, 0],
    [0, -1],
  ][end.s];
  return {
    x: Math.max(1, Math.min(799, p.x + 14 * dx)),
    y: Math.max(1, Math.min(443, p.y + 14 * dy)),
  };
}

function simplify(points) {
  const result = [];
  for (const q of points) {
    const p = result.at(-1),
      prev = result.at(-2);
    if (p && p.x === q.x && p.y === q.y) continue;
    if (
      prev &&
      ((prev.x === p.x && p.x === q.x) || (prev.y === p.y && p.y === q.y))
    )
      result.pop();
    result.push(q);
  }
  return result;
}

// Keep a normal route when possible. For feedback or a blocked path, try
// horizontal and vertical lanes just outside the blocks, shortest first.
export function detour(blocks, e, pts) {
  const first = pts[0],
    last = pts.at(-1);
  const invalid = pts.some((p) => p.x < 0 || p.y < 0 || p.x > 800 || p.y > 444);
  if (!invalid && !blocks.some((b) => crosses(pts, b))) return pts;
  const a = stub(first, e.a),
    b = stub(last, e.b);
  let best = pts,
    length = Infinity;
  function tryLane(p, q) {
    const candidate = simplify([first, a, p, q, b, last]);
    if (candidate.length < 2) return;
    let distance = 0;
    for (let i = 1; i < candidate.length; i++) {
      distance +=
        Math.abs(candidate[i].x - candidate[i - 1].x) +
        Math.abs(candidate[i].y - candidate[i - 1].y);
    }
    if (distance >= length || blocks.some((box) => crosses(candidate, box)))
      return;
    best = candidate;
    length = distance;
  }
  for (const box of blocks) {
    for (const y of [
      Math.max(1, box.y - 14),
      Math.min(443, box.y + box.h + 14),
    ])
      tryLane({ x: a.x, y }, { x: b.x, y });
    for (const x of [
      Math.max(1, box.x - 14),
      Math.min(799, box.x + box.w + 14),
    ])
      tryLane({ x, y: a.y }, { x, y: b.y });
  }
  return best;
}
