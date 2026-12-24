import { chromium } from "playwright";
import assert from "node:assert/strict";
import { createServer } from "vite";
import fs from "node:fs";
const server = await createServer({ server: { port: 5198 } });
await server.listen();
const browser = await chromium.launch({ channel: "chrome" });
try {
  const page = await browser.newPage({
    viewport: { width: 1270, height: 800 },
  });
  page.setDefaultTimeout(7500);
  const errors = [];
  page.on("pageerror", (e) => {
    errors.push(e);
    console.log(e.message);
  });
  await page.goto(server.resolvedUrls.local[0], { timeout: 45000 });
  const btn = (text) =>
    page.getByRole("button", { name: text, exact: true }).last();
  const click = async (text) => btn(text).click();
  const shot = (name) => page.screenshot({ path: "test-" + name + ".png" });
  await btn("Создать проект").waitFor();
  await shot("home");
  await click("Открыть учебный пример");
  await page.locator(".paper").waitFor();
  await shot("editor");
  const svg = page.locator(".paper svg");
  const block = svg.locator("rect[data-id]").first();
  assert.equal(await block.getAttribute("fill"), "#ffffff");
  assert.equal(
    await svg.locator("rect").first().getAttribute("fill"),
    "#ffffeb",
  );
  const codes = () => svg.locator(".block-code").allTextContents();
  const marks = svg.locator(".leaf-mark");
  assert.equal(await marks.count(), 0);
  assert.deepEqual(await codes(), ["A0"]);
  await block.dblclick();
  await page.waitForSelector('footer b:text("A0")');
  assert.deepEqual(await codes(), ["A1", "A2", "A3"]);
  assert.equal(await marks.count(), 3);
  await shot("child");
  await click("На уровень выше");
  for (const ext of ["rsf", "tamus", "png", "jpeg"]) {
    await click("Экспорт");
    const download = page.waitForEvent("download");
    await page
      .locator(".popup button")
      .filter({ hasText: "." + ext })
      .click();
    const file = await download;
    await file.saveAs("test." + ext);
    assert.ok(fs.statSync("test." + ext).size > 500);
  }
  async function load(path, format) {
    await click("На главную");
    await click("Импортировать");
    const pending = page.waitForEvent("filechooser");
    await page.locator(".format").filter({ hasText: format }).click();
    await (await pending).setFiles(path);
    await page.locator(".paper").waitFor();
  }
  for (const ext of ["rsf", "tamus"]) {
    await load("test." + ext, "." + ext);
    assert.equal(await block.getAttribute("fill"), "#ffffff");
    assert.deepEqual(await codes(), ["A0"]);
    assert.equal(await svg.locator("marker").count(), 4);
    assert.equal(await svg.locator("rect[data-id]").count(), 1);
  }
  for (const prefix of ["A2", "A22"]) {
    if (prefix === "A2") await block.dblclick();
    await svg.locator("rect[data-id]").nth(1).dblclick();
    for (const x of [255, 545]) {
      await click("Блок");
      const bounds = await svg.boundingBox();
      await page.mouse.click(
        bounds.x + (bounds.width * x) / 800,
        bounds.y + bounds.height / 2,
      );
      await page.keyboard.press("Enter");
    }
    assert.deepEqual(await codes(), [prefix + "1", prefix + "2"]);
  }
  await shot("codes");
  await click("На уровень выше");
  assert.equal(await marks.count(), 1);
  const legacy = "../ramus/dest/doc/ru/Пример модели.rsf";
  if (fs.existsSync(legacy)) {
    await load(legacy, ".rsf");
    await shot("legacy");
  } else console.log("Пропущен внешний пример Ramus", legacy);
  await click("На главную");
  await click("Создать проект");
  const inputs = page.locator("form input");
  await inputs.nth(0).fill("Проект");
  await inputs.nth(1).fill("Модель");
  await click("Создать проект");
  await click("Блок");
  const r = await svg.boundingBox();
  const point = (x, y) => [
    r.x + (r.width * x) / 800,
    r.y + (r.height * y) / 555,
  ];
  await page.mouse.click(...point(400, 288));
  assert.equal(await block.getAttribute("fill"), "#ffffff");
  await page.locator(".tools input").first().fill("Блок 1");
  await click("Стрелка");
  await page.mouse.move(...point(3, 288));
  await page.mouse.down();
  await page.mouse.move(...point(328, 288), { steps: 5 });
  await page.mouse.up();
  await page.locator(".tools input").first().fill("Данные");
  await shot("draw");
  assert.equal(await svg.locator("marker").count(), 1);
  await page.mouse.move(...point(400, 288));
  await page.mouse.down();
  await page.mouse.move(...point(490, 320), { steps: 5 });
  await page.mouse.up();
  await shot("move");
  await page.keyboard.press("Control+z");
  await click("Стрелка");
  await page.mouse.click(...point(135, 288));
  await page.mouse.click(...point(328, 311));
  assert.equal(await svg.locator("marker").count(), 3);
  await click("Экспорт");
  const branch = page.waitForEvent("download");
  await page.locator(".popup button").filter({ hasText: ".rsf" }).click();
  await (await branch).saveAs("test-branch.rsf");
  await load("test-branch.rsf", ".rsf");
  assert.equal(await svg.locator("marker").count(), 3);
  assert.equal(await svg.locator("[marker-end]").count(), 2);
  await block.dblclick();
  await page.waitForSelector('footer b:text("A0")');
  await click("На уровень выше");
  assert.equal(await marks.count(), 1);
  await block.dblclick();
  await click("На главную");
  await page.locator(".open").first().click();
  await page.waitForSelector('footer b:text("A0")');
  assert.equal(errors.length, 0);
  console.log("OK");
} finally {
  await browser.close();
  await server.close();
}
