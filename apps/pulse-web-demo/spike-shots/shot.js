// Usage: node shot.js <outdir> <step>
const { chromium } = require("/home/natkins/n8builds/n8builds-web/node_modules/playwright");
const fs = require("fs");
const out = process.argv[2];
const step = process.argv[3] || "all";
fs.mkdirSync(out, { recursive: true });

// Playwright's deviceScaleFactor alone reports devicePixelContentBoxSize in CSS
// pixels (winit then sizes the canvas wrong); with the matching
// --force-device-scale-factor both agree, as on a real hi-DPI screen.
async function open(_unused, opts = {}) {
  const dpr = opts.dpr || 2;
  const browser = await chromium.launch({ headless: true, args: ["--mute-audio", `--force-device-scale-factor=${dpr}`] });
  const ctx = await browser.newContext({
    viewport: opts.viewport || { width: 440, height: 700 },
    deviceScaleFactor: opts.dpr || 2,
    colorScheme: opts.scheme || "light",
    reducedMotion: opts.reduced ? "reduce" : "no-preference",
  });
  const page = await ctx.newPage();
  if (opts.cpu) {
    const cdp = await ctx.newCDPSession(page);
    await cdp.send("Emulation.setCPUThrottlingRate", { rate: opts.cpu });
  }
  const logs = [];
  page.on("console", (m) => logs.push(`[${m.type()}] ${m.text()}`));
  page.on("pageerror", (e) => logs.push(`[pageerror] ${e.message}`));
  const t0 = Date.now();
  await page.goto("http://127.0.0.1:3561/", { waitUntil: "load" });
  await page.waitForFunction(() => window.pulse !== undefined, null, { timeout: 30000 });
  const initMs = await page.evaluate(() => window.pulseInitMs);
  // First frame: poll until the canvas shows more than one color.
  let firstFrameMs = null;
  for (let i = 0; i < 200; i++) {
    const buf = await page.locator("#canvas").screenshot();
    if (new Set(buf.subarray(200, 4000)).size > 8) {
      // Milliseconds since the page's navigation started (an upper bound:
      // it includes the screenshot that saw the frame).
      firstFrameMs = Math.round(await page.evaluate(() => performance.now()));
      break;
    }
    await page.waitForTimeout(25);
  }
  return { ctx: { close: () => browser.close() }, page, logs, initMs, firstFrameMs };
}

(async () => {
  const browser = { close: async () => {} };
  const report = {};
  {
    const { ctx, page, logs, initMs, firstFrameMs } = await open(browser);
    report.light = { initMs, firstFrameMs };
    const size = await page.evaluate(() => {
      const c = document.getElementById("canvas");
      return { w: c.width, h: c.height, cssW: c.clientWidth, cssH: c.clientHeight, panelH: window.pulse.panel_height() };
    });
    report.canvas = size;
    await page.waitForTimeout(2500);
    await page.locator("#canvas").screenshot({ path: `${out}/01-light-expanded.png` });
    if (step !== "first") {
      const box = await page.locator("#canvas").boundingBox();
      // Click the Memory tile (top-left hero tile) as a person would.
      const cx = Number(process.env.TILE_X || 95), cy = Number(process.env.TILE_Y || 100);
      await page.mouse.click(box.x + cx, box.y + cy);
      await page.waitForTimeout(900);
      await page.locator("#canvas").screenshot({ path: `${out}/02-light-memory-card.png` });
      report.afterTileClickH = await page.evaluate(() => window.pulse.panel_height());
      await page.evaluate(() => window.pulse.open_card(0));
      await page.waitForTimeout(600);
      // Settings by its header button.
      const sx = Number(process.env.SET_X || 0), sy = Number(process.env.SET_Y || 0);
      if (sx) await page.mouse.click(box.x + sx, box.y + sy);
      else await page.evaluate(() => window.pulse.set_settings(true));
      await page.waitForTimeout(900);
      await page.locator("#canvas").screenshot({ path: `${out}/03-light-settings.png` });
      await page.evaluate(() => window.pulse.set_settings(false));
      await page.waitForTimeout(600);
      const vx = Number(process.env.VIEW_X || 0), vy = Number(process.env.VIEW_Y || 0);
      if (vx) await page.mouse.click(box.x + vx, box.y + vy);
      else await page.evaluate(() => window.pulse.set_compact(true));
      await page.waitForTimeout(1200);
      report.compactH = await page.evaluate(() => window.pulse.panel_height());
      await page.locator("#canvas").screenshot({ path: `${out}/04-light-compact.png` });
    }
    report.lightLogs = logs.slice(0, 20);
    await ctx.close();
  }
  if (step !== "first") {
    const { ctx, page, logs, initMs, firstFrameMs } = await open(browser, { scheme: "dark", dpr: 1 });
    report.darkDpr1 = { initMs, firstFrameMs };
    await page.waitForTimeout(2500);
    await page.locator("#canvas").screenshot({ path: `${out}/05-dark-dpr1.png` });
    report.darkLogs = logs.slice(0, 20);
    await ctx.close();
  }
  if (step !== "first") {
    const { ctx, page, logs, initMs, firstFrameMs } = await open(browser, { viewport: { width: 390, height: 844 }, dpr: 3, reduced: true });
    report.phoneReduced = { initMs, firstFrameMs };
    await page.waitForTimeout(2500);
    await page.screenshot({ path: `${out}/06-phone-390-reduced-motion.png` });
    report.phoneTransform = await page.evaluate(() => document.getElementById("frame").style.transform);
    report.phoneLogs = logs.slice(0, 20);
    await ctx.close();
  }
  await browser.close();
  fs.writeFileSync(`${out}/report.json`, JSON.stringify(report, null, 2));
  console.log(JSON.stringify(report, null, 2));
})().catch((e) => { console.error(e); process.exit(1); });
