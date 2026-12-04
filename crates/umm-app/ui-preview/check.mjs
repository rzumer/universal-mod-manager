// Checks UMM's interface without a browser, as CI does: every script parses as the module it
// is loaded as, and the commands the interface calls (ui/api.js), those the app answers
// (src/main.rs) and those the preview's mock answers (ui-preview/mock.js) are the same.
//
//   node crates/umm-app/ui-preview/check.mjs
//
// Needs Node 22 or later. Exits with 1, saying what is wrong, when a check fails.
import { spawnSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const app = join(dirname(fileURLToPath(import.meta.url)), "..");
const problems = [];
const rel = (p) => relative(app, p).replaceAll("\\", "/");

// ----- Every script parses -----

/// The scripts in a folder and the folders in it.
function* scripts(dir) {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, e.name);
    if (e.isDirectory()) yield* scripts(p);
    else if (/\.m?js$/.test(e.name)) yield p;
  }
}

const files = [...scripts(join(app, "ui")), ...scripts(join(app, "ui-preview"))];
for (const f of files) {
  // As a module, as the page loads it: a plain `node --check` would take it for CommonJS.
  const r = spawnSync(process.execPath, ["--input-type=module", "--check"], { input: readFileSync(f) });
  if (r.status !== 0) {
    // Where it fails and why, without Node's own stack after it.
    const lines = String(r.stderr).replaceAll("[stdin]", rel(f)).split("\n");
    const why = lines.findIndex((l) => /^\w*Error\b/.test(l));
    problems.push(`${rel(f)} does not parse:\n${lines.slice(0, why < 0 ? lines.length : why + 1).join("\n").trim()}`);
  }
}

// ----- The commands agree -----

const read = (p) => readFileSync(join(app, p), "utf8");

/// The text of a block, from the line `start` to the first line `end` after it.
function block(text, start, end, what) {
  const a = text.indexOf(start);
  const b = a < 0 ? -1 : text.indexOf(end, a);
  if (b < 0) {
    problems.push(`${what}: not found (the check needs updating)`);
    return "";
  }
  return text.slice(a, b);
}

const names = (text, re) => new Set([...text.matchAll(re)].map((m) => m[1]));
const called = names(read("ui/api.js"), /\binvoke\("([a-z0-9_]+)"/g);
const answered = names(
  block(read("src/main.rs"), "tauri::generate_handler![", "\n        ]", "src/main.rs's list of commands"),
  /^\s*(?:[a-z0-9_]+::)+([a-z0-9_]+),?$/gm,
);
const mocked = names(block(read("ui-preview/mock.js"), "\nconst handlers = {", "\n};", "ui-preview/mock.js's handlers"), /^ {2}([a-z0-9_]+): /gm);

const missing = (from, list) => [...from].filter((c) => !list.has(c)).sort();
const report = (list, what) => list.length && problems.push(`${what}: ${list.join(", ")}`);
report(missing(called, answered), "Called by ui/api.js but not in src/main.rs's list of commands");
report(missing(answered, called), "In src/main.rs's list of commands but never called by ui/api.js");
report(missing(called, mocked), "Called by ui/api.js but not answered by ui-preview/mock.js");

if (problems.length) {
  console.error(problems.join("\n\n"));
  process.exit(1);
}
console.log(`${files.length} scripts parse; ${called.size} commands, the same in ui/api.js, src/main.rs and ui-preview/mock.js.`);
