// Time to first frame, 3 runs each: plain, and with 4x CPU slowdown (a rough phone).
process.argv[3] = "first";
const { chromium } = require("/home/natkins/n8builds/n8builds-web/node_modules/playwright");
(async () => {
  for (const cpu of [1, 4]) {
    for (let i = 0; i < 3; i++) {
      const browser = await chromium.launch({ headless: true, args: ["--mute-audio", "--force-device-scale-factor=2"] });
      const ctx = await browser.newContext({ viewport: { width: 440, height: 700 }, deviceScaleFactor: 2 });
      const page = await ctx.newPage();
      const cdp = await ctx.newCDPSession(page);
      await cdp.send("Emulation.setCPUThrottlingRate", { rate: cpu });
      await page.goto("http://127.0.0.1:3561/");
      await page.waitForFunction(() => window.pulse !== undefined, null, { timeout: 60000 });
      const init = await page.evaluate(() => window.pulseInitMs);
      let first = null;
      for (let k = 0; k < 400; k++) {
        const buf = await page.locator("#canvas").screenshot();
        if (new Set(buf.subarray(200, 4000)).size > 8) {
          first = Math.round(await page.evaluate(() => performance.now()));
          break;
        }
      }
      const nav = await page.evaluate(() => {
        const r = performance.getEntriesByType("resource").find((e) => e.name.endsWith(".wasm"));
        return r ? Math.round(r.responseEnd) : null;
      });
      console.log(JSON.stringify({ cpu, run: i, wasmLoadedAt: nav, initMs: Math.round(init), firstFrameAtMs: first }));
      await browser.close();
    }
  }
})();
