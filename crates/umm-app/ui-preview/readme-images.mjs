// Retakes the README's pictures in docs/images from the UI preview and its sample data: still
// screenshots of the Mods tab (light and dark), the Thunderstore tab and the config editor, and
// an animation of a launch.
//
//   node crates/umm-app/ui-preview/readme-images.mjs [browser]
//
// Needs Node 22 or later, Edge or Chrome (found on its own, or named as the argument), and
// ImageMagick 7 (`magick`). optipng, when it is installed, makes the PNGs smaller.
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { extname, join, normalize, sep } from "node:path";
import { fileURLToPath } from "node:url";

const APP = fileURLToPath(new URL("..", import.meta.url));
const OUT = fileURLToPath(new URL("../../../docs/images/", import.meta.url));
// Wide enough for every tab, "+ Mod site" among them.
const W = 1200;
const H = 740;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const magick = (...args) => execFileSync("magick", args.flat(Infinity), { stdio: ["ignore", "pipe", "inherit"] }).toString();

function findBrowser() {
  if (process.argv[2]) return process.argv[2];
  const candidates =
    process.platform === "win32"
      ? [
          join(process.env["ProgramFiles(x86)"] || "", "Microsoft/Edge/Application/msedge.exe"),
          join(process.env.ProgramFiles || "", "Microsoft/Edge/Application/msedge.exe"),
          join(process.env.ProgramFiles || "", "Google/Chrome/Application/chrome.exe"),
          join(process.env.LOCALAPPDATA || "", "Google/Chrome/Application/chrome.exe"),
        ]
      : ["/usr/bin/microsoft-edge", "/usr/bin/google-chrome", "/usr/bin/chromium", "/usr/bin/chromium-browser", "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"];
  const found = candidates.find((p) => existsSync(p));
  if (!found) throw new Error("Edge or Chrome not found: name it as the argument");
  return found;
}

// ----- the preview, served from crates/umm-app as the app's own folder layout -----

const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".png": "image/png", ".json": "application/json", ".woff2": "font/woff2" };
const server = createServer((req, res) => {
  const path = normalize(join(APP, decodeURIComponent(new URL(req.url, "http://x").pathname)));
  if (!path.startsWith(APP) || !existsSync(path) || !statSync(path).isFile()) {
    res.writeHead(404).end();
    return;
  }
  res.writeHead(200, { "content-type": TYPES[extname(path)] || "application/octet-stream" }).end(readFileSync(path));
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const PREVIEW = `http://127.0.0.1:${server.address().port}/ui/index.html`;

// ----- the browser, headless, driven over the DevTools protocol -----

const work = mkdtempSync(join(tmpdir(), "umm-readme-images-"));
const profile = join(work, "profile");
const browser = spawn(findBrowser(), ["--headless=new", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "--hide-scrollbars", "--no-first-run", "--disable-extensions", "--mute-audio", "about:blank"], { stdio: "ignore" });
// Asks the browser to quit, over DevTools, and waits until its processes let go of its
// profile. Edge starts its real browser apart from the process started here, so killing that
// one, or its tree, leaves the browser running.
async function quitBrowser() {
  try {
    const { webSocketDebuggerUrl } = await fetch(`http://127.0.0.1:${port}/json/version`).then((r) => r.json());
    const b = new WebSocket(webSocketDebuggerUrl);
    await new Promise((r) => (b.onopen = r));
    b.send(JSON.stringify({ id: 1, method: "Browser.close" }));
  } catch {
    // Gone already.
  }
  for (let i = 0; i < 40; i++) {
    try {
      rmSync(work, { recursive: true, force: true });
      return;
    } catch {
      await sleep(250);
    }
  }
}
// The fallback when the script stops early: the process started here, with its tree.
function closeBrowser() {
  if (process.platform === "win32") {
    try {
      execFileSync("taskkill", ["/pid", String(browser.pid), "/t", "/f"], { stdio: "ignore" });
    } catch {
      // Ended already.
    }
  } else {
    browser.kill();
  }
}
// However it ends: no browser left running, and no work folder left behind.
process.on("exit", () => {
  closeBrowser();
  try {
    rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
  } catch (e) {
    console.warn(`The browser's work folder ${work} could not be removed (${e.code}): delete it later.`);
  }
});
let port;
for (let i = 0; i < 80 && !port; i++) {
  await sleep(250);
  if (existsSync(join(profile, "DevToolsActivePort"))) port = readFileSync(join(profile, "DevToolsActivePort"), "utf8").split("\n")[0].trim();
}
if (!port) throw new Error("the browser did not start");
const targets = await fetch(`http://127.0.0.1:${port}/json/list`).then((r) => r.json());
const ws = new WebSocket(targets.find((t) => t.type === "page").webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
let next = 0;
const pending = new Map();
ws.onmessage = (m) => {
  const msg = JSON.parse(m.data);
  if (msg.id && pending.has(msg.id)) {
    pending.get(msg.id)(msg);
    pending.delete(msg.id);
  }
};
const send = (method, params = {}) =>
  new Promise((ok, fail) => {
    const id = ++next;
    pending.set(id, (msg) => (msg.error ? fail(new Error(`${method}: ${JSON.stringify(msg.error)}`)) : ok(msg.result)));
    ws.send(JSON.stringify({ id, method, params }));
  });
const js = async (expression) => (await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true })).result.value;
async function until(expression, what) {
  for (let t = 0; !(await js(expression)); t += 100) {
    if (t > 20000) throw new Error(`timed out waiting for ${what}`);
    await sleep(100);
  }
}

async function view(scheme, scale, height = H) {
  await send("Emulation.setDeviceMetricsOverride", { width: W, height, deviceScaleFactor: scale, mobile: false });
  await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: scheme }] });
}

// The preview, without its "sample data" badge, and with a mouse pointer to draw.
async function load() {
  await send("Page.navigate", { url: PREVIEW });
  await sleep(2000);
  await js(`(() => {
    const s = document.createElement("style");
    s.textContent = ".mock-note { display: none !important; } #fake-cursor { position: fixed; z-index: 9999; pointer-events: none; width: 22px; height: 22px; filter: drop-shadow(0 1px 2px rgba(0,0,0,.45)); }";
    document.head.append(s);
  })()`);
}

async function shot(path) {
  const r = await send("Page.captureScreenshot", { format: "png" });
  writeFileSync(path, Buffer.from(r.data, "base64"));
}

const clickTab = (name) => js(`[...document.querySelectorAll('[role=tab]')].find((t) => t.textContent === ${JSON.stringify(name)}).click()`);

await send("Page.enable");
await send("Network.enable");
await send("Network.setCacheDisabled", { cacheDisabled: true });
// A headless page never has focus, and UMM stills its animations (the "game running" pulse,
// the spinners) while its window is in the background: the page is told it has focus.
await send("Emulation.setFocusEmulationEnabled", { enabled: true });

// Stills, at 2x.
for (const scheme of ["dark", "light"]) {
  await view(scheme, 2);
  await load();
  await shot(join(work, `mods-${scheme}.png`));
}
await view("dark", 2);
await load();
await clickTab("Thunderstore");
await sleep(1500);
await shot(join(work, "thunderstore.png"));
await clickTab("Configs");
await sleep(1200);
await js(`[...document.querySelectorAll('.config-row button')][1].click()`);
await sleep(1200);
await shot(join(work, "configs.png"));

// The launch animation's frames, at 1x, taller to show the whole session's log.
await view("dark", 1, 880);
await load();
const frames = [];
async function frame(ms) {
  const name = join(work, `f${String(frames.length).padStart(3, "0")}.png`);
  await shot(name);
  frames.push({ name, ms });
}
const launchAt = await js(`(() => { const b = [...document.querySelectorAll('button')].find((x) => x.textContent.includes('Launch')); const r = b.getBoundingClientRect(); return { x: r.left + r.width * 0.45, y: r.top + r.height * 0.6 }; })()`);
const cursor = (x, y) =>
  js(`(() => {
    let c = document.getElementById("fake-cursor");
    if (!c) {
      c = document.createElement("div");
      c.id = "fake-cursor";
      c.innerHTML = '<svg viewBox="0 0 16 16" width="22" height="22"><path d="M2 1l11 7.5-4.6.8 2.7 5-2 1-2.7-5.1L2 13.5z" fill="#fff" stroke="#111" stroke-width="1"/></svg>';
      document.body.append(c);
    }
    c.style.left = "${x}px";
    c.style.top = "${y}px";
  })()`);
// The pointer glides from the mod list to Launch.
const from = { x: 640, y: 460 };
await cursor(from.x, from.y);
await frame(1400);
const steps = 8;
for (let i = 1; i <= steps; i++) {
  const t = 1 - (1 - i / steps) ** 3;
  await cursor(from.x + (launchAt.x - from.x) * t, from.y + (launchAt.y - from.y) * t);
  await frame(60);
}
await frame(300);
await js(`[...document.querySelectorAll('button')].find((x) => x.textContent.includes('Launch')).click()`);
// Deploying, then the game running: a frame every 200 ms while it changes.
const t0 = Date.now();
while (Date.now() - t0 < 1600) {
  await frame(200);
  await sleep(150);
}
await js(`document.getElementById("fake-cursor")?.remove()`);
await frame(2200);
// The game exits and the folder is restored (the preview's session ends after about 8 s),
// then the health check runs again, on the restored folder.
await until(`document.body.innerText.includes("Session over")`, "the session to end");
await until(`document.body.innerText.includes("Nothing deployed")`, "the health check");
await sleep(150);
await frame(3600);

ws.close();
browser.kill();
server.close();

// ----- the README's images -----

// Rounded corners, and a border 1 CSS px wide in GitHub's own border colours, so the dark
// pictures stand out from GitHub's dark page.
function rounded(input, output, { border, radius, stroke, crop, forGif = false }) {
  const src = crop ? [input, "-crop", crop, "+repage"] : [input];
  const [w, h] = magick(...src, "-format", "%w %h", "info:").trim().split(" ").map(Number);
  const s = stroke / 2;
  magick(
    ...src,
    ["(", "+clone", "-alpha", "transparent", "-fill", "white", "-draw", `roundrectangle 0,0 ${w - 1},${h - 1} ${radius},${radius}`, ")"],
    ["-alpha", "set", "-compose", "DstIn", "-composite"],
    ["(", "+clone", "-alpha", "transparent", "-fill", "none", "-stroke", border, "-strokewidth", stroke, "-draw", `roundrectangle ${s},${s} ${w - 1 - s},${h - 1 - s} ${radius},${radius}`, ")"],
    ["-compose", "Over", "-composite"],
    // A GIF's pixels are either clear or not.
    forGif ? ["-channel", "A", "-threshold", "50%", "+channel"] : [],
    output,
  );
}

const DARK = "#3d444d";
const LIGHT = "#d1d9e0";
// The two shown side by side are only the main panel: no sidebar or header.
const PANEL = `${(W - 280) * 2}x1136+512+256`;
const stills = [
  ["mods-dark.png", "mods-dark.png", DARK],
  ["mods-light.png", "mods-light.png", LIGHT],
  ["thunderstore.png", "thunderstore.png", DARK, PANEL],
  ["configs.png", "configs.png", DARK, PANEL],
];
for (const [from, to, border, crop] of stills) rounded(join(work, from), join(OUT, to), { border, radius: 20, stroke: 2, crop });
try {
  execFileSync("optipng", ["-quiet", "-o2", ...stills.map(([, to]) => join(OUT, to))]);
  // Some versions keep the file they started from.
  for (const [, to] of stills) rmSync(join(OUT, `${to}.bak`), { force: true });
} catch {
  console.log("optipng not found: the PNGs are left as they are");
}

// The animation: the main panel without the sidebar (so it differs from the picture above
// it, and shows close to full size on GitHub), in one palette for every frame.
const cut = frames.map((f) => f.name.replace(/\.png$/, "-cut.png"));
frames.forEach((f, i) => rounded(f.name, cut[i], { border: DARK, radius: 10, stroke: 1, crop: `${W - 264}x820+248+0`, forGif: true }));
const palette = join(work, "palette.png");
magick(cut, "-append", "+dither", "-colors", "128", "-unique-colors", palette);
magick(
  frames.map((f, i) => ["-delay", String(Math.round(f.ms / 10)), cut[i]]),
  ["+dither", "-remap", palette, "-layers", "Optimize", "-loop", "0"],
  join(OUT, "launch.gif"),
);

await quitBrowser();
console.log(`Wrote ${stills.length} pictures and launch.gif (${frames.length} frames) to ${OUT.split(sep).join("/")}`);
