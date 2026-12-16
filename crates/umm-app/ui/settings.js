import { api } from "./api.js";
import { hiddenNotes, setHiddenNotes } from "./addgame.js";
import { reloadDefinitions } from "./data.js";
import { moveDataFolder } from "./datafolder.js";
import { h } from "./dom.js";
import { renderSidebar } from "./sidebar.js";
import { programOf } from "./links.js";
import { S, attempt, toast } from "./state.js";
import { renderMain } from "./main.js";
import { loadModioKey, modioSaveKey } from "./tabs/modio.js";
import { autoCheck, checkNow, includePrereleases, setAutoCheck, setIncludePrereleases } from "./update.js";

// ---------- Settings: appearance, updates, install buttons on mod sites, mod.io, data folder ----------

const KEY_THEME = "umm.theme";
const KEY_DENSITY = "umm.density";

function load(key) {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}
function store(key, value) {
  try {
    if (value === null) localStorage.removeItem(key);
    else localStorage.setItem(key, value);
  } catch {
    /* not kept */
  }
}

/** The theme chosen: `system`, `light` or `dark`. */
const theme = () => load(KEY_THEME) || "system";
const density = () => load(KEY_DENSITY) || "comfortable";

/** Applies the theme to the page and to the window's own title bar. */
function applyTheme(t) {
  if (t === "light" || t === "dark") document.documentElement.dataset.theme = t;
  else delete document.documentElement.dataset.theme;
  api.setWindowTheme?.(t).catch(() => {});
}

/** At startup: the window's title bar as the page (prefs.js has done the page). */
export function applyStartupAppearance() {
  if (theme() !== "system") applyTheme(theme());
}

export async function openSettings() {
  S.settings = true;
  renderSidebar();
  renderMain();
  const [version, dev, link] = await Promise.all([
    api.appVersion().catch(() => null),
    api.devBuild().catch(() => false),
    api.linkHandler().catch(() => null),
  ]);
  S.settingsInfo = { version, dev, link };
  await loadModioKey();
  if (S.settings) renderMain();
}

export function closeSettings() {
  S.settings = false;
  renderSidebar();
  renderMain();
}

const group = (title, ...rows) => h("section", { class: "settings-group" }, h("h2", {}, title), h("div", { class: "settings-rows" }, rows));

const row = (label, text, ...controls) =>
  h("div", { class: "setting-row" }, h("div", { class: "setting-text" }, h("strong", {}, label), text && h("p", { class: "muted" }, text)), h("div", { class: "setting-controls" }, controls));

function choice(label, value, options, onchange) {
  return h(
    "select",
    { "aria-label": label, onchange: (e) => onchange(e.target.value) },
    options.map(([v, text]) => h("option", { value: v, selected: v === value }, text)),
  );
}

const toggle = (label, checked, onchange) =>
  h("label", { class: "check setting-check" }, h("input", { type: "checkbox", checked, onchange: (e) => onchange(e.target.checked) }), h("span", {}, label));

function appearance() {
  return group(
    "Appearance",
    row(
      "Theme",
      null,
      choice("Theme", theme(), [["system", "System"], ["light", "Light"], ["dark", "Dark"]], (v) => {
        store(KEY_THEME, v === "system" ? null : v);
        applyTheme(v);
      }),
    ),
    row(
      "Density",
      "Compact fits more mods on screen.",
      choice("Density", density(), [["comfortable", "Comfortable"], ["compact", "Compact"]], (v) => {
        store(KEY_DENSITY, v === "compact" ? v : null);
        if (v === "compact") document.documentElement.dataset.density = "compact";
        else delete document.documentElement.dataset.density;
      }),
    ),
  );
}

function updates(i) {
  const version = i?.version ? `v${i.version}` : "";
  if (i?.dev)
    return group("Updates", row(`Version ${version} (dev build)`, "Updates are disabled for development."));
  return group(
    "Updates",
    row(`Version ${version}`, null, h("button", { class: "small", onclick: checkNow }, "Check now")),
    row("When UMM starts", null, toggle("Check for a new version", autoCheck(), setAutoCheck)),
    row("Pre-releases", "Test versions, before they are released to everyone.", toggle("Include pre-releases", includePrereleases(), setIncludePrereleases)),
  );
}

function linkButtons(i) {
  const st = i?.link;
  const what = 'Register UMM as the URL handler for the "Install with Mod Manager" button on thunderstore.io and the "Mod Manager Download" button on nexusmods.com.';
  if (!st) return group("Install buttons on mod sites", row("Install buttons", i ? "Their state could not be read." : "Checking..."));
  if (!st.supported) return group("Install buttons on mod sites", row("Install buttons", "Not available on this system."));
  const now = st.ours ? "On." : st.others.length ? `Off: they open ${st.others.map(programOf).join(", ")}.` : "Off.";
  const set = async (on) => {
    const r = await attempt(() => api.setLinkHandler(on), on ? "Install buttons on mod sites now open UMM" : "Install buttons on mod sites no longer open UMM");
    if (r) {
      S.settingsInfo = { ...S.settingsInfo, link: await api.linkHandler().catch(() => null) };
      renderMain();
    }
  };
  return group(
    "Install buttons on mod sites",
    row(
      "Open UMM from mod sites",
      `${what} ${now}`,
      st.ours ? h("button", { class: "small", onclick: () => set(false) }, "Turn off") : h("button", { class: "small primary", onclick: () => set(true) }, "Turn on"),
    ),
  );
}

function modio() {
  const k = S.modio.key;
  return group(
    "mod.io",
    row(
      "API key",
      !k ? "..." : k.set ? "Saved. UMM uses it to browse and install mods from mod.io." : "Not set. Add one in a game's mod.io tab.",
      k?.set && h("button", { class: "small ghost", onclick: () => modioSaveKey(null) }, "Remove"),
    ),
  );
}

function dataFolder() {
  const dir = S.startup?.dataDir;
  return group(
    "Data folder",
    row(
      "Mods, profiles and backups",
      h("span", { class: "path-text" }, dir || "..."),
      h("button", { class: "small", disabled: !dir, onclick: () => attempt(() => api.openFolder(dir)) }, "Open"),
      h("button", { class: "small ghost", disabled: !dir, onclick: moveDataFolder }, "Move..."),
    ),
    h("p", { class: "muted small settings-note" }, "For optimal performance, keep the data folder on the same drive as modded games."),
  );
}

function more() {
  const hidden = hiddenNotes().size;
  return group(
    "More",
    row("Game definitions", "Reads the game.toml files again, after editing them by hand.", h("button", { class: "small", onclick: reloadDefinitions }, "Reload")),
    row(
      "Hidden messages",
      hidden ? `${hidden} kind${hidden === 1 ? "" : "s"} of message hidden when adding a game.` : "None hidden.",
      h(
        "button",
        {
          class: "small",
          disabled: !hidden,
          onclick: () => {
            setHiddenNotes(new Set());
            toast("Hidden messages will show again", "ok");
            renderMain();
          },
        },
        "Show again",
      ),
    ),
  );
}

export function settingsPage() {
  const i = S.settingsInfo;
  return h(
    "div",
    { class: "settings" },
    h("div", { class: "settings-head" }, h("h1", {}, "Settings"), S.games?.length > 0 && h("button", { class: "small ghost", onclick: closeSettings }, "Done")),
    appearance(),
    updates(i),
    linkButtons(i),
    modio(),
    dataFolder(),
    more(),
  );
}
