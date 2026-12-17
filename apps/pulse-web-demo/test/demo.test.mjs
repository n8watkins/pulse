// The web demo in headless Chromium, as a visitor uses it: every scene by
// the page's `set_scene` and by real clicks on the canvas, the controls that
// need Pulse on a real PC saying so, the looks, less motion, and no console
// error. Also checks that the demo is built on the app's own Slint stack.
//
// Run after ./build-web-demo.sh: `npm test` (DEMO_PORT picks the port,
// 3780 by default; DEMO_PICTURES names a folder for a picture of each step).
import { after, before, describe, test } from "node:test";
import assert from "node:assert/strict";
import { mkdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { serve } from "./serve.mjs";

const DEMO = fileURLToPath(new URL("..", import.meta.url));
const ROOT = fileURLToPath(new URL("../../..", import.meta.url));
const PORT = Number(process.env.DEMO_PORT ?? 3780);
const PICTURES = process.env.DEMO_PICTURES;
const MODULE = "./pkg/pulse_web_demo.js";

/** Every `name` in a Cargo.lock, with its versions. */
function lockVersions(path) {
  const versions = new Map();
  const text = readFileSync(path, "utf8");
  for (const m of text.matchAll(/\[\[package\]\]\nname = "([^"]+)"\nversion = "([^"]+)"/g)) {
    if (!versions.has(m[1])) versions.set(m[1], new Set());
    versions.get(m[1]).add(m[2]);
  }
  return versions;
}

describe("the demo's crates", () => {
  test("Slint is the version the app's lockfile pins", () => {
    const app = lockVersions(`${ROOT}Cargo.lock`).get("slint");
    assert.equal(app?.size, 1, "the app's Cargo.lock has one Slint");
    const [version] = app;
    const m = readFileSync(`${DEMO}Cargo.toml`, "utf8").match(/^slint = \{ version = "=([^"]+)"/m);
    assert.ok(m, "the demo pins slint with =");
    assert.equal(m[1], version);
    const b = readFileSync(`${DEMO}Cargo.toml`, "utf8").match(/^slint-build = "=([^"]+)"/m);
    assert.equal(b?.[1], version, "slint-build is pinned to the same version");
  });

  test("every crate the demo shares with the app is at the app's version", () => {
    const app = lockVersions(`${ROOT}Cargo.lock`);
    const demo = lockVersions(`${DEMO}Cargo.lock`);
    assert.ok(demo.has("slint") && demo.has("i-slint-core"), "the demo's lock has Slint");
    const differ = [];
    for (const [name, versions] of demo) {
      if (!app.has(name)) continue; // the demo's own: FemtoVG, glow, ...
      for (const v of versions) {
        if (!app.get(name).has(v)) differ.push(`${name} ${v} (the app has ${[...app.get(name)].join(", ")})`);
      }
    }
    assert.deepEqual(differ, [], "apps/pulse-web-demo/Cargo.lock differs from the app's Cargo.lock");
  });
});

describe("the demo in a browser", () => {
  let server;
  let browser;
  let page;
  const errors = [];
  let step = 0;

  before(async () => {
    server = await serve(`${DEMO}www`, PORT);
    browser = await chromium.launch({
      headless: true,
      // A real 2x screen: Playwright's emulated scale alone leaves winit's
      // canvas at 1x.
      args: ["--mute-audio", "--force-device-scale-factor=2"],
    });
    const context = await browser.newContext({
      viewport: { width: 440, height: 900 },
      deviceScaleFactor: 2,
      colorScheme: "light",
    });
    page = await context.newPage();
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text());
    });
    page.on("pageerror", (e) => errors.push(e.message));
    await page.goto(`http://127.0.0.1:${PORT}/`);
    await page.waitForSelector("#canvas[data-ready=true]", { timeout: 60_000 });
    if (PICTURES) mkdirSync(PICTURES, { recursive: true });
  });

  after(async () => {
    await browser?.close();
    server?.close();
  });

  const canvas = () => page.locator("#canvas");
  const state = () => canvas().evaluate((c) => ({ ...c.dataset, height: c.clientHeight }));
  /** Waits until the canvas's data says `want` (a subset). */
  const until = async (want, what) => {
    try {
      await page.waitForFunction(
        (w) => {
          const d = document.getElementById("canvas").dataset;
          return Object.entries(w).every(([k, v]) => d[k] === v);
        },
        want,
        { timeout: 5_000 },
      );
    } catch {
      assert.fail(`${what}: wanted ${JSON.stringify(want)}, have ${JSON.stringify(await state())}`);
    }
  };
  const picture = async (name) => {
    step += 1;
    if (!PICTURES) return;
    await page.waitForTimeout(400);
    await canvas().screenshot({ path: `${PICTURES}/${String(step).padStart(2, "0")}-${name}.png` });
  };
  /** Until the canvas keeps its height: the demo fits it to the panel after
   * a frame, and a click measured from the bottom needs the new height. */
  const settled = async () => {
    let last = -1;
    for (let i = 0; i < 40; i++) {
      await page.waitForTimeout(100);
      const { height } = await state();
      if (height === last) return;
      last = height;
    }
  };
  /** A real click at (x, y) in the panel's logical pixels; `y` below 0 counts from the bottom. */
  const click = async (x, y) => {
    await settled();
    const box = await canvas().boundingBox();
    const top = y < 0 ? box.height + y : y;
    await page.mouse.click(box.x + x, box.y + top);
    await page.waitForTimeout(300);
  };
  const wheel = async (dy, y = 300) => {
    const box = await canvas().boundingBox();
    await page.mouse.move(box.x + 190, box.y + y);
    await page.mouse.wheel(0, dy);
    await page.waitForTimeout(500);
  };
  /** `set_scene`, as the page calls it. */
  const scene = async (id) => {
    await page.evaluate(async ([m, s]) => (await import(m)).set_scene(s), [MODULE, id]);
    await settled();
  };
  /** A control that needs Pulse on a real PC: its tip says so. */
  const saysRealPc = async (what, words) => {
    await until({ tip: `On a real PC, this ${words}.` }, what);
  };

  // Every scene in scenes.json, with what the canvas says it shows.
  const SCENES = JSON.parse(readFileSync(`${DEMO}scenes.json`, "utf8")).scenes;
  const shows = (s) => ({
    scene: s.id,
    card: s.card ?? "",
    settings: String(!!s.settings),
    alerts: String(!!s.alerts),
    compact: String(!!s.compact),
  });

  test("starts on the panel, in the browser's look", async () => {
    assert.deepEqual(
      { scene: (await state()).scene, card: (await state()).card, look: (await state()).look },
      { scene: "panel", card: "", look: "system" },
    );
    await picture("start");
  });

  test("set_scene shows every scene", async () => {
    assert.deepEqual(
      SCENES.map((s) => s.id),
      ["panel", "history", "wsl", "alerts", "pins", "update", "compact"],
    );
    for (const s of SCENES) {
      await scene(s.id);
      await until(shows(s), `scene ${s.id}`);
      const { height } = await state();
      assert.ok(height >= 200 && height <= 700, `scene ${s.id} is ${height} px tall`);
      await picture(`scene-${s.id}`);
    }
    await scene("nonsense");
    await until(shows(SCENES[0]), "an unknown scene shows the panel");
  });

  test("the update scene shows the update ready, in view, in every look", async () => {
    for (const look of ["light", "dark"]) {
      await page.evaluate(async ([m, l]) => (await import(m)).set_look(l), [MODULE, look]);
      await scene("update");
      await until({ settings: "true", updateRow: "true" }, `the update row in view (${look})`);
      const { update } = await state();
      assert.match(update, /^Pulse \d+\.\d+\.\d+ is ready$/, "the update is kept ready");
      await picture(`update-scene-${look}`);
    }
    // Install now does not pretend to restart: it says what it does on a real PC.
    await click(315, -162);
    const { update: ready } = await state();
    const version = ready.match(/^Pulse (\S+) is ready$/)[1];
    await saysRealPc("Install now", `closes Pulse, installs Pulse ${version} and starts it again`);
    assert.equal((await state()).settings, "true", "Pulse is still open");
    // Another scene leaves the end behind: Settings from the gear starts at its top.
    await scene("panel");
    await click(324, 24);
    await until({ settings: "true", updateRow: "false" }, "Settings from the gear starts at the top");
    await page.evaluate(async (m) => (await import(m)).set_look("system"), MODULE);
  });

  test("the page's buttons call set_scene, set_look and reset", async () => {
    await page.click('#scenes button[data-scene="history"]');
    await until({ scene: "history", card: "memory" }, "the History button");
    for (const look of ["dark", "light", "system"]) {
      await page.click(`#looks button[data-look="${look}"]`);
      await until({ look }, `the ${look} button`);
      await picture(`look-${look}`);
    }
    await page.evaluate(async (m) => (await import(m)).reset(), MODULE);
    await until(shows(SCENES[0]), "reset");
  });

  test("real clicks: a tile opens its card in one click, and closes it", async () => {
    await scene("panel");
    await click(100, 110);
    await until({ card: "processor" }, "the Processor tile");
    await picture("click-processor-card");
    await click(100, 110);
    await until({ card: "" }, "the Processor tile again");
    await click(280, 110);
    await until({ card: "memory" }, "the Memory tile");
    await page.keyboard.press("Escape");
    await until({ card: "" }, "Escape closes the card");
    // The tiles at the bottom: the card opens joined to its tile.
    await click(190, -90);
    await until({ card: "drives" }, "the Drive tile");
    await picture("click-drive-card");
    await page.keyboard.press("Escape");
    await until({ card: "" }, "Escape closes the Drive card");
    await click(310, -90);
    await until({ card: "network" }, "the Network tile");
    await picture("click-network-card");
    await page.keyboard.press("Escape");
    await until({ card: "" }, "Escape closes the Network card");
  });

  test("real clicks: the alert line opens its list, and it closes", async () => {
    await scene("panel");
    await click(165, 25);
    await until({ alerts: "true" }, "the alert line");
    await picture("click-alert-list");
    await page.keyboard.press("Escape");
    await until({ alerts: "false" }, "Escape closes the alert list");
    await click(165, 25);
    await until({ alerts: "true" }, "the alert line again");
    await click(165, 25);
    await until({ alerts: "false" }, "the alert line closes its list");
  });

  test("real clicks: the view button and Settings", async () => {
    await scene("panel");
    await click(292, 24);
    await until({ compact: "true" }, "the view button");
    await picture("click-compact");
    await click(292, 24);
    await until({ compact: "false" }, "the view button again");
    await click(324, 24);
    await until({ settings: "true" }, "the gear");
    await picture("click-settings");
    // View: Compact, in Settings.
    await click(330, 491);
    await until({ compact: "true" }, "View: Compact in Settings");
    await picture("click-settings-compact");
    await page.keyboard.press("Escape");
    await until({ settings: "false", compact: "true" }, "Escape leaves Settings");
    await picture("click-compact-panel");
  });

  test("what needs Pulse on a real PC says so", async () => {
    await scene("panel");
    await click(356, 24);
    await saysRealPc("Hide", "hides Pulse until you click its tray icon or press its shortcut");
    await picture("tip-hide");

    await scene("update");
    // The scene opens Settings at its end; the rows tested here are at its top.
    await wheel(-3000);
    await click(343, 191);
    await saysRealPc("Start with Windows", "starts Pulse when you sign in to Windows");
    await picture("tip-autostart");
    await click(343, 191);
    await saysRealPc("Start with Windows off", "stops Pulse starting when you sign in to Windows");
    await click(330, 255);
    await saysRealPc("the shortcut field", "takes the new keys that open or close Pulse");
    await picture("tip-shortcut");
    await wheel(3000);
    await picture("settings-bottom");
  });

  test("no console errors", () => {
    assert.deepEqual(errors, []);
  });
});

describe("less motion", () => {
  test("the readings stand still when the browser asks for less motion", async () => {
    const server = await serve(`${DEMO}www`, PORT + 1);
    const browser = await chromium.launch({ headless: true, args: ["--mute-audio", "--force-device-scale-factor=2"] });
    try {
      const context = await browser.newContext({
        viewport: { width: 440, height: 900 },
        deviceScaleFactor: 2,
        reducedMotion: "reduce",
      });
      const page = await context.newPage();
      await page.goto(`http://127.0.0.1:${PORT + 1}/`);
      await page.waitForSelector("#canvas[data-ready=true]", { timeout: 60_000 });
      await page.waitForTimeout(500);
      // Everything above the footer, whose "Updated 4s ago" counts on.
      const box = await page.locator("#canvas").boundingBox();
      const clip = { x: box.x, y: box.y, width: box.width, height: box.height - 50 };
      const first = await page.screenshot({ clip });
      // Two readings later: nothing moved.
      await page.waitForTimeout(4500);
      const later = await page.screenshot({ clip });
      assert.ok(first.equals(later), "the panel changed with less motion asked for");
    } finally {
      await browser.close();
      server.close();
    }
  });
});
