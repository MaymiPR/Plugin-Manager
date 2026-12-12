// Screenshots of the real UI (ui/) running on sample data. Run by scripts/make_screenshots.sh.
// Usage: node shoot.mjs <repo>/ui <overview.json> <out dir>
// Set CHROME to your Chrome or Chromium binary (default /usr/bin/google-chrome).
import puppeteer from "puppeteer-core";
import fs from "node:fs";
import path from "node:path";

const [uiDir, overviewPath, out] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
const html = fs
  .readFileSync(path.join(uiDir, "index.html"), "utf8")
  .replace('<script src="app.js"></script>',
    `<script>window.__OVERVIEW__=${fs.readFileSync(overviewPath, "utf8")}</script><script src="shim.js"></script><script src="app.js"></script>`);
const page_dir = fs.mkdtempSync("/tmp/pm-ui-");
for (const f of fs.readdirSync(uiDir)) fs.copyFileSync(path.join(uiDir, f), path.join(page_dir, f));
fs.copyFileSync(new URL("./shim.js", import.meta.url), path.join(page_dir, "shim.js"));
fs.writeFileSync(path.join(page_dir, "index.html"), html);

const browser = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", args: ["--no-sandbox", "--allow-file-access-from-files"] });
const page = await browser.newPage();
await page.setViewport({ width: 1180, height: 760, deviceScaleFactor: 2 });
page.on("pageerror", (e) => console.error("pageerror:", e.message));
await page.goto("file://" + path.join(page_dir, "index.html"));
await page.evaluate(() => localStorage.clear());
await page.reload();
await new Promise((r) => setTimeout(r, 800));
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const shot = (name) => page.screenshot({ path: path.join(out, name) });

// 1. Ample tab with a few items selected.
await page.evaluate(() => {
  const rows = [...document.querySelectorAll("#tab-ample tbody tr")].filter((r) => r.querySelector("input[type=checkbox]"));
  for (const i of [0, 2, 3]) rows[i]?.querySelector("input[type=checkbox]").click();
});
await wait(300);
await shot("ample-tab.png");

// 2. Detail row expanded.
await page.evaluate(() => {
  document.querySelectorAll("#tab-ample input[type=checkbox]:checked").forEach((c) => c.click());
  const b = [...document.querySelectorAll('#tab-ample button.chev')].find((x) => x.dataset.key === "AGM");
  b?.click();
});
await wait(300);
await page.evaluate(() => document.querySelector('#tab-ample button.chev.open')?.closest("tr")?.scrollIntoView({ block: "center" }));
await wait(200);
await shot("details.png");
await page.evaluate(() => document.querySelector('#tab-ample button.chev.open')?.click());
await page.evaluate(() => window.scrollTo(0, 0));

// 3. Sonnox tab.
await page.keyboard.down("Control"); await page.keyboard.press("2"); await page.keyboard.up("Control");
await wait(300);
await shot("sonnox-tab.png");
await page.keyboard.down("Control"); await page.keyboard.press("1"); await page.keyboard.up("Control");
await wait(200);

// 4. Install progress (events replayed, nothing is installed).
await page.evaluate(() => {
  const rows = [...document.querySelectorAll("#tab-ample tbody tr")].filter((r) => r.querySelector("input[type=checkbox]"));
  for (const i of [0, 3]) rows[i]?.querySelector("input[type=checkbox]").click();
});
await page.click("#install-btn");
await wait(400);
// Confirm dialog, if any.
await page.evaluate(() => {
  const d = [...document.querySelectorAll("dialog[open]")][0];
  d?.querySelector("button.primary")?.click();
});
await wait(400);
await page.evaluate(() => {
  const p = window.__OVERVIEW__.ample.products;
  const [a, b] = [p[0], p[3]];
  __emit("install-phase", { phase: "installing", detail: a.name });
  __emit("install-download", { vendor: "ample", code: a.code, part: "plugin", state: "done", downloaded: 0, total: 0 });
  __emit("install-download", { vendor: "ample", code: a.code, part: "library", state: "done", downloaded: 0, total: 0 });
  __emit("install-download", { vendor: "ample", code: b.code, part: "plugin", state: "downloading", downloaded: 61_000_000, total: 148_000_000 });
  __emit("install-step", { index: 0, state: "running", label: `${a.name}: install` });
});
await wait(400);
await shot("install-progress.png");
await page.evaluate(() => document.querySelector("#progress")?.classList.add("hidden"));

// 5. Settings.
await page.keyboard.down("Control"); await page.keyboard.press(","); await page.keyboard.up("Control");
await wait(400);
await shot("settings.png");

await browser.close();
