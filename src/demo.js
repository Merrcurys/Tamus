import { project, block, attach, arrow, sheet, page } from "./model.js";
export function example() {
  const p = project();
  p.meta.splice(
    0,
    5,
    "Tamus",
    "Обработка заказа",
    "Выполнить заказ",
    "Интернет-магазин",
    "Учебный пример с декомпозицией",
  );
  const b = block(400, 222, p.meta[2]);
  const connect = (s, t, u, v, name) => arrow(attach(s, t), attach(u, v), name);
  p.pages.root.blocks = [b];
  p.pages.root.arrows = [
    connect(sheet, 2, b, 2, "Заказ"),
    connect(sheet, 3, b, 3, "Регламент"),
    connect(b, 0, sheet, 0, "Готовый заказ"),
    connect(sheet, 1, b, 1, "Сотрудник"),
  ];
  const d = (p.pages[b.id] = page());
  const [a, c, f] = (d.blocks = [
    block(140, 106, "Принять заказ"),
    block(400, 222, "Собрать заказ"),
    block(625, 338, "Выдать заказ"),
  ]);
  d.arrows = [
    arrow(attach(sheet, 2, 106 / 444), attach(a, 2), "Заказ"),
    connect(a, 0, c, 2, "Заявка"),
    connect(c, 0, f, 2, "Посылка"),
    arrow(attach(f, 0), attach(sheet, 0, 338 / 444), "Готовый заказ"),
    ...[a, c, f].map((n) =>
      arrow(attach(sheet, 3, (n.x + 72) / 800), attach(n, 3), "Регламент"),
    ),
    connect(sheet, 1, c, 1, "Сотрудник"),
  ];
  return p;
}
