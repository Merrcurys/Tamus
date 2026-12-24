import test from "node:test";
import assert from "node:assert/strict";
import {
  block,
  arrow,
  attach,
  route,
  childPage,
  balanceIssues,
  directed,
  issues,
  sheet,
  wrap,
} from "../src/model.js";
import { crosses } from "../src/routing.js";
import { example } from "../src/demo.js";

test("Обратные связи обходят блоки и сохраняют прямые углы", () => {
  const left = block(170, 200),
    right = block(630, 200);
  const blocks = [left, block(400, 200), right];
  for (const [from, to] of [
    [left, right],
    [right, left],
    [left, left],
  ]) {
    const pts = route({ blocks }, arrow(attach(from, 0), attach(to, 2)));
    assert.ok(pts.length >= 4);
    for (const b of blocks) assert.equal(crosses(pts, b), false);
    assert.ok(pts[1].x > pts[0].x);
    assert.ok(pts.at(-2).x < pts.at(-1).x);
    pts
      .slice(1)
      .forEach((q, i) => assert.ok(q.x === pts[i].x || q.y === pts[i].y));
  }
});

test("Оба конца обратной связи попадают на дочерний лист", () => {
  const b = block(350, 200);
  const d = {
    blocks: [b],
    arrows: [arrow(attach(b, 0), attach(b, 3), "Контроль")],
  };
  const child = childPage(d, b.id);
  assert.equal(child.arrows.length, 2);
  assert.equal(child.arrows[0].b.s, 0);
  assert.equal(child.arrows[1].a.s, 3);
  assert.deepEqual(balanceIssues(d, b.id, child), []);
  child.arrows[1].name = "Новый регламент";
  assert.equal(balanceIssues(d, b.id, child).length, 1);
});

test("Направление определяется сторонами блока при рисовании в обе стороны", () => {
  const b = block(400, 222);
  for (const s of [0, 1, 2, 3]) {
    const box = attach(b, s),
      edge = attach(sheet, s);
    const expected = s === 0 ? [box, edge] : [edge, box];
    assert.deepEqual(directed(box, edge), expected);
    assert.deepEqual(directed(edge, box), expected);
  }
});

test("Замечания для контекста и пересечения блоков", () => {
  const p = example(),
    d = p.pages.root,
    id = d.blocks[0].id;
  assert.deepEqual(issues(d, true), []);
  assert.deepEqual(issues(p.pages[id]), []);
  assert.deepEqual(balanceIssues(d, id, p.pages[id]), []);
  d.blocks.push(block(400, 222));
  const messages = issues(d, true).map(([m]) => m);
  assert.ok(messages.some((m) => m.includes("A-0")));
  assert.ok(messages.some((m) => m.includes("перекрывает")));
  assert.deepEqual(wrap("АБ", 0), ["А", "Б"]);
});
