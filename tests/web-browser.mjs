// Optional browser regression test for the native Rust HTML exporter.
// No dev server is involved, and Chromium cannot access the network.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { chromium } from "playwright";

const executable = process.argv[2] ?? "target/debug/tamus";
const dir = mkdtempSync(join(tmpdir(), "tamus-"));
const browser = await chromium.launch(
  process.env.CHROME_BIN
    ? { executablePath: process.env.CHROME_BIN }
    : { channel: "chrome" },
);
const app = (...args) => execFileSync(resolve(executable), args);
try {
  const project = join(dir, "Модель с пробелами.rsf"),
    web = join(dir, "Демо.html");
  app("demo", project);
  app("web", project, web);
  const context = await browser.newContext({ offline: true });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (e) => {
    if (e.type() === "error") errors.push(e.text());
  });
  let seq = 0,
    url;
  page.on("request", (r) => {
    if (/^https?:/.test(r.url()) && r.url() !== url) errors.push(r.url());
  });
  page.setDefaultTimeout(5000);
  for (const name of [web, ...process.argv.slice(3)]) {
    url = "http://127.0.0.1/test-" + ++seq + ".html";
    await page.route(url, (route) =>
      route.fulfill({
        path: resolve(name),
        contentType: "text/html; charset=utf-8",
      }),
    );
    await page.goto(url);
    const counts = await page.evaluate(async () => {
      await document.fonts.ready;
      const ids = [...document.querySelectorAll("[id]")].map((e) => e.id);
      const links = [...document.querySelectorAll("a[href]")].map((a) =>
        a.getAttribute("href"),
      );
      const missing = links.filter(
        (s) =>
          !s.startsWith("data:application/octet-stream;") &&
          (!s.startsWith("#") || !document.getElementById(s.slice(1))),
      );
      return {
        links: links.length,
        missing: missing.slice(0, 5),
        duplicates: ids.length - new Set(ids).size,
        executable: document.querySelectorAll("script,iframe,object,embed")
          .length,
        fonts: document.fonts.check("16px 'Liberation Sans'"),
      };
    });
    assert.equal(counts.executable, 0);
    assert.equal(counts.duplicates, 0);
    assert.deepEqual(counts.missing, []);
    assert.ok(counts.fonts);
    const current = page.locator("article:visible");
    const active = async (pattern) => {
      assert.equal(await current.count(), 1);
      assert.match(await current.getAttribute("id"), pattern);
      assert.ok(
        await page.evaluate(
          () => document.documentElement.scrollWidth <= innerWidth + 1,
        ),
      );
    };
    for (const viewport of [
      { width: 1440, height: 940 },
      { width: 390, height: 844 },
    ]) {
      await page.setViewportSize(viewport);
      await page.goto(url + "#home");
      const snap = async (label) => {
        if (!process.env.TAMUS_SHOTS) return;
        const path = join(
          process.env.TAMUS_SHOTS,
          name.split(/[\\/]/).pop() +
            "-" +
            viewport.width +
            "-" +
            label +
            ".png",
        );
        await page.screenshot({ path });
      };
      await active(/^home$/);
      await snap("contents");
      const visit = async (key) => {
        await page
          .locator('#home a[href^="#' + key + '-"]')
          .first()
          .click();
        await active(new RegExp("^" + key + "-"));
      };
      for (const key of ["page", "catalog", "matrix", "report", "chart"]) {
        if (!(await page.locator('#home a[href^="#' + key + '-"]').count()))
          continue;
        await visit(key);
        await snap(key);
        if (key === "page" || key === "chart") {
          const scene = current.locator(".scene");
          if (await scene.count()) {
            const svg = scene.locator(":scope > svg");
            const width = (await svg.boundingBox()).width;
            await current.getByText("150 %", { exact: true }).click();
            assert.ok((await svg.boundingBox()).width > width + 1);
            await current.getByText("400 %", { exact: true }).click();
            assert.ok((await svg.boundingBox()).width > width * 3);
            await current.getByText("Целиком", { exact: true }).click();
            if (viewport.width === 1440) {
              const pdf = await page.pdf({
                format: "A4",
                printBackground: true,
              });
              assert.ok(
                pdf.length > 9000 && pdf.subarray(0, 5).toString() === "%PDF-",
              );
            }
          }
        }
        if (
          key === "page" &&
          (await current.locator("svg a[href^='#item-']").count())
        ) {
          await current.locator("svg a[href^='#item-'] .hit").first().click();
          await active(/^item-/);
          await snap("block");
          await current.getByText("На диаграмму", { exact: true }).click();
          await active(/^page-/);
          if (await current.locator("a[href^='#flow-'] .hit").count()) {
            await current.locator("a[href^='#flow-'] .hit").first().click();
            await active(/^flow-/);
            await snap("flow");
            await page.goBack();
            await active(/^page-/);
          }
        }
        if (
          key === "catalog" &&
          (await current.locator('a[href^="#item-"]').count())
        ) {
          await current.locator('a[href^="#item-"]').first().click();
          await active(/^item-/);
        }
        await page.locator(".top a[href='#home']").last().click();
        await active(/^home$/);
      }
      await page.locator(".top a[href='#index']").click();
      await active(/^index$/);
      await page.locator(".top a[href='#about']").click();
      await active(/^about$/);
    }
    console.log(name, counts);
  }
  assert.deepEqual(errors, []);
} finally {
  await browser.close();
  rmSync(dir, { recursive: true, force: true });
}
