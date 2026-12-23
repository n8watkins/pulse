// Packs the built web demo (after ./build-web-demo.sh) for Pulse's build
// page, into the folder named on the command line (default `dist`):
//
//   pkg/                         the wasm (after wasm-opt -Oz) and its JS glue
//   poster-light.png, -dark.png  the panel as the CI pictures draw it, shown
//                                until the demo runs and when it cannot
//   demo.json                    version, sizes, functions, scenes, looks
//   notices/                     Slint's attribution note and badges, the SIL
//                                Open Font License texts of Inter and Space
//                                Grotesk
//
// The posters come from the folder DEMO_POSTERS names (`poster-light.png`
// and `poster-dark.png`, which the release workflow takes on a Windows
// runner with scripts/shots.ps1, the CI pictures' `tiles-r11-expanded-*`
// cases); without it, the README's pictures of the panel stand in, and
// demo.json says so.
//
// It publishes nothing itself: the release workflow uploads the folder as a
// workflow artifact, and its publish job sends that to R2 with
// scripts/publish-demo.mjs (docs/RELEASING.md, "Web demo").
import { createHash } from "node:crypto";
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { brotliCompressSync, constants, gzipSync } from "node:zlib";

const DEMO = fileURLToPath(new URL("..", import.meta.url));
const ROOT = join(DEMO, "..", "..");
const out = resolve(process.argv[2] ?? "dist");
// The build to pack: www/pkg, or the folder DEMO_PKG names.
const pkg = resolve(process.env.DEMO_PKG ?? join(DEMO, "www", "pkg"));
const posters = process.env.DEMO_POSTERS ? resolve(process.env.DEMO_POSTERS) : null;

/** Pulse's version: `[workspace.package]` in the root Cargo.toml. */
function pulseVersion() {
  const text = readFileSync(join(ROOT, "Cargo.toml"), "utf8");
  const section = text.split(/^\[/m).find((s) => s.startsWith("workspace.package]"));
  const m = section?.match(/^version\s*=\s*"([^"]+)"/m);
  if (!m) throw new Error("no [workspace.package] version in Cargo.toml");
  return m[1];
}

/** The expanded panel's height, the tallest the canvas gets: `EXPANDED_H` in
 * apps/native/src/view.rs. A page reserves this much before the demo runs. */
function expandedHeight() {
  const m = readFileSync(join(ROOT, "apps", "native", "src", "view.rs"), "utf8").match(/^pub const EXPANDED_H: f32 = ([0-9.]+);/m);
  if (!m) throw new Error("no EXPANDED_H in apps/native/src/view.rs");
  return Number(m[1]);
}

/** A crate's version in a Cargo.lock. */
function locked(lock, name) {
  const m = readFileSync(lock, "utf8").match(new RegExp(`\\[\\[package\\]\\]\\nname = "${name}"\\nversion = "([^"]+)"`));
  if (!m) throw new Error(`no ${name} in ${lock}`);
  return m[1];
}

function files(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? files(join(dir, e.name)) : [join(dir, e.name)],
  );
}

if (!statSync(join(pkg, "pulse_web_demo_bg.wasm"), { throwIfNoEntry: false })) {
  throw new Error("no www/pkg: run ./build-web-demo.sh first");
}

// The demo is the app's panel on the app's Slint: a release never packs one
// built on another version.
const slint = locked(join(DEMO, "Cargo.lock"), "slint");
const appSlint = locked(join(ROOT, "Cargo.lock"), "slint");
if (slint !== appSlint) throw new Error(`the demo has Slint ${slint}, the app ${appSlint}`);

rmSync(out, { recursive: true, force: true });
mkdirSync(join(out, "notices"), { recursive: true });
// The build, without the page's own stand-in poster.
cpSync(pkg, join(out, "pkg"), { recursive: true, filter: (src) => !src.endsWith("poster.png") });

// The posters.
let posterSource;
if (posters) {
  for (const look of ["light", "dark"]) {
    const file = join(posters, `poster-${look}.png`);
    if (!existsSync(file)) throw new Error(`no ${file}`);
    cpSync(file, join(out, `poster-${look}.png`));
  }
  posterSource = "the CI pictures (scripts/shots.ps1, cases tiles-r11-expanded-light and -dark) of this commit";
} else {
  for (const look of ["light", "dark"]) {
    cpSync(join(ROOT, "docs", "media", `pulse-window-${look}.png`), join(out, `poster-${look}.png`));
  }
  posterSource = "docs/media/pulse-window-*.png (no DEMO_POSTERS: not a release pack)";
}

// Notices.
const fonts = join(ROOT, "apps", "native", "fonts");
cpSync(join(fonts, "OFL-Inter.txt"), join(out, "notices", "OFL-Inter.txt"));
cpSync(join(fonts, "OFL-SpaceGrotesk.txt"), join(out, "notices", "OFL-SpaceGrotesk.txt"));
for (const look of ["light", "dark"]) {
  // Slint's badge files, unchanged (CC-BY-ND-4.0): scale them, never edit.
  const name = `MadeWithSlint-logo-${look}.svg`;
  cpSync(join(ROOT, "docs", "media", "slint", name), join(out, "notices", name));
}
writeFileSync(
  join(out, "notices", "SLINT.md"),
  `# Made with Slint

This demo is Pulse's panel built with [Slint](https://slint.dev) ${slint}, compiled to WebAssembly and run on sample readings.
Pulse uses Slint under the Slint Royalty-free Desktop, Mobile, and Web Applications License v2.0 (<https://slint.dev/terms-and-conditions#royalty-free>, and \`LICENSES/LicenseRef-Slint-Royalty-free-2.0.md\` in Slint ${slint}).
The license calls a program "designed to run in the sandbox environment provided by a web browser" a Web Application, and grants its use "as part of a Desktop, Mobile, or Web Application".
Its attribution condition (section 2, option b) asks for the Slint attribution badge on a public webpage, "in such a way that it can be easily found by any visitor to that page": show it near the demo, linked to <https://slint.dev>.
The panel itself also shows Slint's "Made with Slint" badge at the bottom of its Settings.
The badge files here are Slint's own, unchanged (\`MadeWithSlint-logo-light.svg\` and \`MadeWithSlint-logo-dark.svg\`, from <https://github.com/slint-ui/slint/tree/master/logo>), licensed CC-BY-ND-4.0: scale them, but do not change their colors, aspect ratio or anything else.
The demo exposes only Pulse's own functions to the page (\`set_scene\`, \`reset\`, \`set_look\`), never Slint's API (section 3).

The demo embeds the Inter typeface (The Inter Project Authors) and the Space Grotesk typeface (The Space Grotesk Project Authors), both under the SIL Open Font License 1.1 (\`OFL-Inter.txt\`, \`OFL-SpaceGrotesk.txt\`).
`,
);

// demo.json.
const sizes = files(join(out, "pkg"))
  .sort()
  .map((file) => {
    const body = readFileSync(file);
    return {
      path: relative(out, file),
      bytes: body.length,
      gzip: gzipSync(body, { level: 9 }).length,
      brotli: brotliCompressSync(body, { params: { [constants.BROTLI_PARAM_QUALITY]: 11 } }).length,
      sha256: createHash("sha256").update(body).digest("hex"),
    };
  });
const scenes = JSON.parse(readFileSync(join(DEMO, "scenes.json"), "utf8")).scenes.map(({ id, title }) => ({ id, title }));
const demo = {
  name: "Pulse web demo",
  version: pulseVersion(),
  commit: process.env.GITHUB_SHA ?? null,
  slint,
  entry: "pkg/pulse_web_demo.js",
  canvas: { id: "canvas", width: 380, maxHeight: expandedHeight() },
  exports: ["default (init)", "set_scene", "reset", "set_look"],
  scenes,
  looks: ["system", "light", "dark"],
  data: ["ready", "failed", "scene", "look", "tip", "card", "settings", "alerts", "compact"],
  events: ["pulse-demo-ready", "pulse-demo-error"],
  poster: { light: "poster-light.png", dark: "poster-dark.png", source: posterSource },
  notices: [
    "notices/SLINT.md",
    "notices/OFL-Inter.txt",
    "notices/OFL-SpaceGrotesk.txt",
    "notices/MadeWithSlint-logo-light.svg",
    "notices/MadeWithSlint-logo-dark.svg",
  ],
  files: sizes,
};
writeFileSync(join(out, "demo.json"), `${JSON.stringify(demo, null, 2)}\n`);
for (const f of sizes) console.log(`${f.path}: ${f.bytes} bytes, ${f.gzip} gzip, ${f.brotli} brotli`);
console.log(`demo.json: Pulse ${demo.version}, Slint ${slint}, ${scenes.length} scenes, posters from ${posterSource}`);
