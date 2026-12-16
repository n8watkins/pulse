// The web demo on screens whose pixel ratio is not 1: a phone (2.625), a
// Retina or 125% Windows display (1.25, 1.5, 2, 3). A visitor's browser
// gives the canvas a drawing buffer of its CSS size times that ratio, and the
// window is drawn at that scale, so a buffer of 380 pixels across shows the
// panel about 2.6 times too large and cropped.
//
// Each ratio runs on four pages: our own www/index.html, and three host pages
// with only `<canvas id="canvas">` and the module import, as the website's
// loader may have them (no CSS overrides index.html carries). Each ratio runs
// twice: with Chromium told the scale (a real screen), and with only the
// page's pixel ratio emulated (Playwright's `deviceScaleFactor`, DevTools'
// device mode), where the browser keeps reporting CSS pixels as device pixels.
// Run after ./build-web-demo.sh.
//
// DEMO_DPR_PORT picks the port (3860 by default); DEMO_PICTURES names a
// folder for a picture of each ratio, page and mode.
import { describe, test } from "node:test";
import assert from "node:assert/strict";
import { mkdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { serve } from "./serve.mjs";

const DEMO = fileURLToPath(new URL("..", import.meta.url));
const PORT = Number(process.env.DEMO_DPR_PORT ?? 3860);
const PICTURES = process.env.DEMO_PICTURES;
const RATIOS = [1, 1.25, 1.5, 2, 2.625, 3];

/** A host page with only the canvas and the import: no CSS, no overrides. */
const bare = (attrs) => `<!DOCTYPE html>
<html><head><meta charset="utf-8"><title>bare</title></head>
<body style="margin:0">
<canvas id="canvas"${attrs}></canvas>
<script type="module">
  import init from "./pkg/pulse_web_demo.js";
  try { await init(); } catch (e) {
    if (!String(e).includes("Using exceptions for control flow")) throw e;
  }
</script>
</body></html>`;

const HOSTS = {
  "/bare.html": bare(""),
  // The markup's own size, no CSS.
  "/bare-attrs.html": bare(' width="380" height="620"'),
  // The website's own harness: size in the markup and inline, and the CSS
  // overrides index.html has.
  "/harness.html": bare(' width="380" height="620" style="width:380px;height:620px"').replace(
    "<body",
    "<style>#canvas{min-width:0!important;min-height:0!important;max-width:none!important;max-height:none!important}</style><body",
  ),
};

/** Opens `path` at pixel ratio `ratio` in headless, muted Chromium; resolves
 * to what the visitor sees of the canvas. `forced`: Chromium is told the
 * scale, as on a real screen; otherwise only the page's ratio is emulated. */
async function visit(server, path, ratio, name, forced = true) {
  const browser = await chromium.launch({
    headless: true,
    args: forced ? ["--mute-audio", `--force-device-scale-factor=${ratio}`] : ["--mute-audio"],
  });
  try {
    const context = await browser.newContext({
      viewport: { width: 440, height: 900 },
      deviceScaleFactor: ratio,
      colorScheme: "light",
      // The sample's readings move every 2 s; asking for less motion holds
      // them, so a picture at one ratio can be compared with another's.
      reducedMotion: "reduce",
    });
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    await page.goto(`http://127.0.0.1:${server.address().port}${path}`);
    await page.waitForSelector("#canvas[data-ready=true]", { timeout: 60_000 });
    // The canvas takes the panel's height a frame after the first draw.
    await page.waitForTimeout(1200);
    const canvas = page.locator("#canvas");
    const read = () =>
      canvas.evaluate((c) => ({
        dpr: window.devicePixelRatio,
        cssWidth: c.getBoundingClientRect().width,
        cssHeight: c.getBoundingClientRect().height,
        width: c.width,
        height: c.height,
      }));
    const metrics = await read();
    const png = await canvas.screenshot();
    if (PICTURES) {
      mkdirSync(PICTURES, { recursive: true });
      await canvas.screenshot({ path: `${PICTURES}/${name}${forced ? "" : "-emulated"}-dpr${ratio}.png` });
    }
    // A click lands where it looks: the Processor tile opens its card.
    const box = await canvas.boundingBox();
    await page.mouse.click(box.x + 100, box.y + 110);
    await page.waitForFunction(
      () => document.getElementById("canvas").dataset.card === "processor",
      null,
      { timeout: 5_000 },
    ).catch(() => {});
    const card = await canvas.evaluate((c) => c.dataset.card);
    return { metrics, png, card, errors };
  } finally {
    await browser.close();
  }
}

/** The screenshot `png` as a w x h grayscale list, drawn by the browser
 * itself (no image library), scaled to `w` x `h`. */
async function gray(png, w, h) {
  const browser = await chromium.launch({ headless: true, args: ["--mute-audio"] });
  try {
    const page = await browser.newPage();
    return await page.evaluate(
      async ([b64, w, h]) => {
        const img = new Image();
        img.src = `data:image/png;base64,${b64}`;
        await img.decode();
        const c = new OffscreenCanvas(w, h);
        const g = c.getContext("2d");
        g.drawImage(img, 0, 0, w, h);
        const d = g.getImageData(0, 0, w, h).data;
        const out = [];
        for (let i = 0; i < d.length; i += 4) out.push((d[i] + d[i + 1] + d[i + 2]) / 3);
        return out;
      },
      [png.toString("base64"), w, h],
    );
  } finally {
    await browser.close();
  }
}

describe("the demo at other pixel ratios", () => {
  const pages = { index: "/", bare: "/bare.html", "bare-attrs": "/bare-attrs.html", harness: "/harness.html" };
  const baseline = {};

  for (const [name, path] of Object.entries(pages)) {
    describe(`${name} page`, () => {
      test("draws the panel at 1x", async () => {
        const server = await serve(`${DEMO}www`, PORT, HOSTS);
        try {
          const one = await visit(server, path, 1, name);
          assert.deepEqual(one.errors, []);
          // The panel at 1x is 380 CSS pixels wide and as tall as it is,
          // whatever the host page's CSS.
          assert.equal(one.metrics.cssWidth, 380, "the canvas's width at 1x");
          assert.ok(
            one.metrics.cssHeight >= 200 && one.metrics.cssHeight <= 700,
            `the canvas is ${one.metrics.cssHeight} px tall at 1x`,
          );
          assert.deepEqual(
            [one.metrics.width, one.metrics.height],
            [one.metrics.cssWidth, one.metrics.cssHeight],
            "the buffer at 1x",
          );
          assert.equal(one.card, "processor", "a click on the Processor tile opens its card at 1x");
          baseline[name] = one;
        } finally {
          server.close();
        }
      });

      // On a real screen (Chromium told the scale), and as DevTools' device
      // mode and Playwright's `deviceScaleFactor` alone give it: the page's
      // pixel ratio changes but the browser's observers keep reporting 1x.
      const runs = RATIOS.filter((r) => r !== 1).flatMap((r) => [[r, true], [r, false]]);
      for (const [ratio, forced] of runs) {
        test(`draws the whole panel at ${ratio}x${forced ? "" : " (emulated)"}, sharp, and clicks land`, async () => {
          const s = await serve(`${DEMO}www`, PORT, HOSTS);
          try {
            const base = baseline[name];
            assert.ok(base, "the 1x run came first");
            const got = await visit(s, path, ratio, name, forced);
            const { metrics: m } = got;
            assert.deepEqual(got.errors, []);
            assert.equal(m.dpr, ratio);
            // The panel's logical size is the one at 1x.
            assert.equal(m.cssWidth, base.metrics.cssWidth, `CSS width at ${ratio}x`);
            assert.equal(m.cssHeight, base.metrics.cssHeight, `CSS height at ${ratio}x`);
            // The drawing buffer has one pixel per device pixel.
            assert.ok(
              Math.abs(m.width - m.cssWidth * ratio) <= 1,
              `buffer width ${m.width} for ${m.cssWidth} CSS px at ${ratio}x`,
            );
            assert.ok(
              Math.abs(m.height - m.cssHeight * ratio) <= 1,
              `buffer height ${m.height} for ${m.cssHeight} CSS px at ${ratio}x`,
            );
            // And it shows the same panel: the picture scaled to 1x matches
            // the 1x picture (a zoomed, cropped panel does not).
            const w = Math.round(m.cssWidth);
            const h = Math.round(m.cssHeight);
            const a = await gray(base.png, w, h);
            const b = await gray(got.png, w, h);
            let diff = 0;
            for (let i = 0; i < a.length; i++) diff += Math.abs(a[i] - b[i]);
            const mean = diff / a.length;
            // A zoomed, cropped panel differs by 24 or more; a canvas that
            // sits on a fractional device pixel (the index page at 1.25x)
            // shifts the picture by a pixel and differs by up to about 7.
            assert.ok(mean < 12, `mean difference from the 1x picture is ${mean.toFixed(1)} of 255`);
            assert.equal(got.card, "processor", "a click on the Processor tile opens its card");
          } finally {
            s.close();
          }
        });
      }
    });
  }
});
