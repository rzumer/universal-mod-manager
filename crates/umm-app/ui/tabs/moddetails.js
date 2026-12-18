import { api } from "../api.js";
import { h } from "../dom.js";
import { modIcon, workshopIcon, workshopId } from "../icons.js";
import { bbcode } from "../richtext.js";
import { S, attempt } from "../state.js";
import { renderMain } from "../main.js";
import { compareVersions } from "./thunderstore.js";
import { loadConfigs, openConfig } from "./configs.js";

// The Mods tab's details panel, beside the load order: the mod picked there, the mods it
// requires (a tree, for Thunderstore packages), those that require it, and its description.
// What a site says is read when the panel first shows a mod, and kept until the game's mods
// are read again.

/// The mod shown, for the game shown; `null` when none.
export const selected = () => (S.modSel?.game === S.gameId ? S.modSel.id : null);

/// Shows a mod's details, or hides them when they are the ones shown.
export function selectMod(id) {
  S.modSel = selected() === id ? null : { game: S.gameId, id };
  // A name or description being edited, left unsaved.
  S.modEdit = null;
  renderMain();
}

/// Opens one of the mod's config files in the Configs tab.
async function editConfig(path) {
  S.tab = "config";
  await loadConfigs();
  await openConfig(path);
}

export function closeDetails() {
  S.modSel = null;
  S.modEdit = null;
  renderMain();
}

/// Forgets what was read about the game's mods: they may have changed (installed, updated,
/// removed, pinned).
export function forgetDetails() {
  S.modGraph = null;
  S.modAbout = {};
}

/// Something read once and kept in `S.modAbout`, under `key`: `{ data }` once read, `{ error }`
/// if it failed, `{}` meanwhile.
function kept(key, read) {
  const have = S.modAbout[key];
  if (have) return have;
  const slot = (S.modAbout[key] = {});
  read().then(
    (data) => {
      if (S.modAbout[key] !== slot) return;
      slot.data = data;
      renderMain();
    },
    (e) => {
      if (S.modAbout[key] !== slot) return;
      slot.error = String(e?.message || e);
      renderMain();
    },
  );
  return slot;
}

/// Every installed Thunderstore package's description and dependencies, at the profile's
/// versions: `null` while it is read.
function tsGraph() {
  const key = `${S.gameId}/${S.profileName}`;
  if (S.modGraph?.key !== key) {
    const slot = (S.modGraph = { key, byMod: null });
    attempt(() => api.tsDependencyGraph(S.gameId, S.profileName)).then((list) => {
      if (S.modGraph !== slot) return;
      slot.byMod = new Map((list || []).map((p) => [p.modId, p]));
      renderMain();
    });
  }
  return S.modGraph.byMod;
}

/// The Mods tab's lookups for the panel drawn last (see `detailsPanel`).
let view = null;

/// Where a mod stands in the profile, as a word and a class (`ok` or `warn`).
function standing(modId) {
  if (!modId) return { cls: "warn", text: "not installed" };
  const e = (S.profile?.mods || []).find((x) => x.id === modId);
  // A game that loads every subscribed item: on unless the profile turns it off.
  const w = workshopId(modId);
  if (!e && w && view?.control === "steam" && view.wsById[w]?.subscribed) return { cls: "ok", text: "on" };
  if (!e) return { cls: "warn", text: "not in this profile" };
  if (!e.enabled) return { cls: "warn", text: "off" };
  // On, but installing nothing until its installer's options are chosen (see the Mods tab).
  if ((S.details?.mods || []).find((m) => m.id === modId)?.installer === "waiting") return { cls: "warn", text: "off until its options are chosen" };
  return { cls: "ok", text: "on" };
}

/// A package's name from its `Owner-Name`.
const packageName = (full) => full.split("-").slice(1).join("-").replaceAll("_", " ") || full;

const SVG = "http://www.w3.org/2000/svg";
/// Room for each lane in the margin, in pixels.
const LANE = 9;

/// A dependency tree with, in a margin on its left, a lane for each dependency several of its
/// mods need: a line from that dependency's row branching out to the row of each mod needing it
/// (`lanes`: `{ from, to }`, rows by their `data-key`). Drawn once the tree is on the page, and
/// again as its rows change height. Hovering a row brings out its lanes.
function drawLanes(tree, lanes) {
  if (!lanes.length) return tree;
  const svg = document.createElementNS(SVG, "svg");
  svg.setAttribute("class", "dep-lanes");
  svg.setAttribute("aria-hidden", "true");
  const wrap = h("div", { class: "dep-laned" }, svg, tree);
  wrap.style.paddingLeft = `${lanes.length * LANE + 6}px`;
  const draw = () => {
    if (!wrap.isConnected) return;
    const box = wrap.getBoundingClientRect();
    svg.setAttribute("width", String(lanes.length * LANE + 6));
    // The tree's height, not the margin's own: what is drawn never makes it taller.
    svg.setAttribute("height", String(tree.offsetHeight));
    // Where a row's dot is, in the margin's frame.
    const at = (k) => {
      const dot = wrap.querySelector(`.dep-line[data-key="${CSS.escape(k)}"] .dep-dot`);
      if (!dot) return null;
      const r = dot.getBoundingClientRect();
      return { x: r.left - box.left, y: r.top + r.height / 2 - box.top };
    };
    svg.replaceChildren(
      ...lanes.flatMap((lane, i) => {
        const from = at(lane.from);
        const to = lane.to.map(at).filter(Boolean);
        if (!from || !to.length) return [];
        const x = 3 + i * LANE;
        const ys = [from.y, ...to.map((p) => p.y)];
        let d = `M${x} ${Math.min(...ys)}V${Math.max(...ys)}`;
        for (const p of [from, ...to]) d += `M${x} ${p.y}H${p.x - 4}`;
        const g = document.createElementNS(SVG, "g");
        g.setAttribute("class", "dep-lane");
        g.dataset.keys = [lane.from, ...lane.to].join("\n");
        const path = document.createElementNS(SVG, "path");
        path.setAttribute("d", d);
        const knot = document.createElementNS(SVG, "circle");
        knot.setAttribute("cx", String(x));
        knot.setAttribute("cy", String(from.y));
        knot.setAttribute("r", "2.5");
        g.append(path, knot);
        return [g];
      }),
    );
  };
  requestAnimationFrame(draw);
  new ResizeObserver(draw).observe(tree);
  const hot = (k) => {
    for (const g of svg.querySelectorAll(".dep-lane")) g.classList.toggle("hot", !!k && g.dataset.keys.split("\n").includes(k));
  };
  wrap.addEventListener("mouseover", (e) => hot(e.target.closest?.(".dep-line")?.dataset.key));
  wrap.addEventListener("mouseleave", () => hot(null));
  return wrap;
}

/// The panel for the mod shown, or `null`. `ctx`: the Mods tab's lookups (`byId`, `wsById`,
/// `wsName`, `wsSite`) and who loads the game's Workshop items (`control`).
export function detailsPanel(ctx) {
  const id = selected();
  if (!id) return null;
  view = ctx;
  const { byId, wsById, wsName, wsSite } = ctx;
  const m = byId[id];
  const wid = workshopId(id);
  const wi = wid ? wsById[wid] || { id: wid, title: null } : null;
  // Gone since it was picked (removed, another profile shown without it).
  if (!m && !wi) {
    S.modSel = null;
    return null;
  }
  const nameOf = (modId, fallback) => {
    const w = workshopId(modId || "");
    if (w) return wsById[w] ? wsName(wsById[w]) : fallback || `Workshop item ${w}`;
    return byId[modId]?.name || fallback || modId;
  };
  // A mod's name, which shows its details when UMM has it.
  const link = (modId, fallback) =>
    modId && (byId[modId] || workshopId(modId))
      ? h("button", { class: "link dep-name", title: "Show its details", onclick: () => selectMod(modId) }, nameOf(modId, fallback))
      : h("span", { class: "dep-name" }, fallback || modId);
  const line = (dot, name, extra, state) =>
    h("div", { class: "dep-line" }, h("span", { class: `dep-dot ${dot}` }), name, extra && h("span", { class: "muted small" }, extra), state && h("span", { class: `dep-state ${dot}` }, state));

  const name = wi ? wsName(wi) : m.name;
  const source = wi ? wsSite(wi) : m.thunderstore ? "Thunderstore" : m.nexusUrl ? "Nexus Mods" : m.gamebananaUrl ? "GameBanana" : m.modioUrl ? "mod.io" : "Imported from a file";
  const version = !wi && m.version;
  const page = wi
    ? () => api.openWorkshopWindow(S.gameId, wi.id)
    : m.nexusUrl
      ? () => api.openLink(m.nexusUrl)
      : m.gamebananaUrl
        ? () => api.openLink(m.gamebananaUrl)
      : m.modioUrl
        ? () => api.openLink(m.modioUrl)
        : m.thunderstore
          ? () => api.openPackagePage(S.gameId, m.thunderstore)
          : null;

  // What it requires, what requires it, and its description, by where it came from.
  let requires;
  let requiredBy = null;
  let description;
  const loading = h("p", { class: "muted small" }, "Loading...");
  if (m?.thunderstore) {
    const g = tsGraph();
    if (!g) {
      requires = loading;
      description = loading.cloneNode(true);
    } else {
      // Every dependency once. One that several mods of the tree need (the loader, most often)
      // sits at the top, saying which; under a mod is only what it alone needs.
      const key = (dep) => dep.modId || `name:${dep.name.toLowerCase()}`;
      const parents = new Map();
      // Each dependency as stated, at the highest version stated for it.
      const stated = new Map();
      const found = [];
      const queue = [id];
      const walked = new Set([id]);
      while (queue.length) {
        const p = queue.shift();
        for (const dep of g.get(p)?.dependencies || []) {
          const k = key(dep);
          if (k === id) continue;
          if (!parents.has(k)) {
            parents.set(k, new Set());
            found.push(k);
          }
          parents.get(k).add(p);
          if (!stated.has(k) || compareVersions(dep.needs, stated.get(k).needs) > 0) stated.set(k, dep);
          if (dep.modId && !walked.has(dep.modId)) {
            walked.add(dep.modId);
            queue.push(dep.modId);
          }
        }
      }
      const top = found.filter((k) => parents.get(k).has(id) || parents.get(k).size > 1);
      const atTop = new Set(top);
      // `path`: the mods above, so that packages needing each other end.
      const node = (k, path) => {
        const dep = stated.get(k);
        let state = standing(dep.modId);
        if (dep.loader) state = { cls: "ok", text: "on" };
        else if (state.cls === "ok" && dep.have && compareVersions(dep.have, dep.needs) < 0) state = { cls: "warn", text: `${dep.have} in this profile` };
        // A loader named that the profile has another pack of: met by that one.
        const by = dep.loader && dep.modId && byId[dep.modId] && byId[dep.modId].thunderstore !== dep.name ? `met by ${byId[dep.modId].name}` : null;
        const kids =
          dep.modId && !path.has(dep.modId)
            ? [...new Set((g.get(dep.modId)?.dependencies || []).map(key))].filter((c) => c !== id && !atTop.has(c))
            : [];
        const below = new Set(path).add(dep.modId);
        const row = line(state.cls, link(dep.modId && !by ? dep.modId : null, packageName(dep.name)), [`${dep.needs} or later`, by].filter(Boolean).join(" · "), state.text);
        row.dataset.key = k;
        // Lines in the margin join it to the others that need it (see `drawLanes`); said in words too.
        const others = needers(k);
        if (others.length) {
          const said = `${parents.get(k).has(id) ? "Also needed by" : "Needed by"} ${others.map((p) => nameOf(p)).join(", ")}`;
          row.title = said;
          row.append(h("span", { class: "sr-only" }, said));
        }
        return h("li", {}, row, kids.length > 0 && h("ul", { class: "dep-tree" }, kids.map((c) => node(c, below))));
      };
      // The mods of the tree, other than the one shown, that need a dependency at the top.
      const needers = (k) => (atTop.has(k) ? [...parents.get(k)].filter((p) => p !== id) : []);
      const lanes = top.filter((k) => needers(k).length).map((k) => ({ from: k, to: needers(k) }));
      requires = top.length
        ? drawLanes(h("ul", { class: "dep-tree top" }, top.map((k) => node(k, new Set([id])))), lanes)
        : h("p", { class: "muted small" }, "Nothing");
      const dependents = [...g.values()].filter((p) => p.modId !== id && p.dependencies.some((d) => d.modId === id));
      requiredBy = dependents.length
        ? h(
            "ul",
            { class: "dep-tree top" },
            dependents
              .map((p) => ({ p, st: standing(p.modId) }))
              .sort((a, b) => (a.st.cls === b.st.cls ? 0 : a.st.cls === "ok" ? -1 : 1))
              .map(({ p, st }) => h("li", {}, line(st.cls, link(p.modId), null, st.text))),
          )
        : h("p", { class: "muted small" }, "No installed package.");
      const text = g.get(id)?.description;
      description = text ? h("p", { class: "details-desc plain" }, text) : h("p", { class: "muted small" }, "Its package has none.");
    }
  } else if (wi) {
    const r = kept(`${S.gameId}/${S.profileName}/${id}`, () => api.workshopRequirements(S.gameId, S.profileName, [wi.id]));
    const WS = { on: "on", off: "off", subscribed: "not in this profile", missing: "not in this profile", gone: "removed from the Workshop", otherGame: "for another game" };
    requires = r.error
      ? h("p", { class: "muted small" }, `Steam could not be asked: ${r.error}`)
      : !r.data
        ? loading
        : r.data.items.length
          ? h(
              "ul",
              { class: "dep-tree top" },
              r.data.items.map((i) => {
                const through = i.by.filter((t) => t !== name);
                return h("li", {}, line(i.state === "on" ? "ok" : "warn", link(`workshop:${i.id}`, i.title || `Workshop item ${i.id}`), through.length ? `through ${through.join(", ")}` : null, WS[i.state] || i.state));
              }),
              r.data.partial && h("li", { class: "muted small" }, "Steam did not say for every item: it may require more."),
            )
          : h("p", { class: "muted small" }, r.data.partial ? "Steam did not say. Try again later." : "Nothing");
    description = wi.description ? h("div", { class: "details-desc" }, bbcode(wi.description)) : h("p", { class: "muted small" }, wi.title ? "Its Workshop page has none." : "Steam has not said.");
  } else if (m.nexusUrl || m.gamebananaUrl || m.modioUrl) {
    const a = kept(`${S.gameId}/${id}`, () => api.modAbout(S.gameId, id));
    const site = m.nexusUrl ? "Nexus Mods" : m.gamebananaUrl ? "GameBanana" : "mod.io";
    const failed = a.error || a.data?.problem;
    const reqs = a.data?.requires;
    requires = !a.data && !a.error
      ? loading
      : reqs
        ? reqs.length
          ? h(
              "ul",
              { class: "dep-tree top" },
              reqs.map((r) => {
                const st = standing(r.modId);
                return h(
                  "li",
                  {},
                  line(st.cls, r.modId ? link(r.modId, r.name) : r.url ? h("button", { class: "link dep-name", title: r.url, onclick: () => attempt(() => api.openLink(r.url)) }, r.name) : h("span", { class: "dep-name" }, r.name), r.notes, st.text),
                );
              }),
            )
          : h("p", { class: "muted small" }, "Nothing")
        : h("p", { class: "muted small" }, failed ? `${site} could not be asked.` : `${site} does not list what mods need.`);
    const text = a.data?.description;
    description = !a.data && !a.error
      ? loading.cloneNode(true)
      : text
        ? a.data.format === "bbcode"
          ? // Nexus Mods breaks lines twice: with a newline, and with <br />.
            h("div", { class: "details-desc" }, bbcode(text.replace(/\r?\n(?=\s*<br\s*\/?>)/gi, "")))
          : h("p", { class: "details-desc plain" }, text)
        : h("p", { class: "muted small" }, failed ? `${site} could not be reached: ${failed}` : "Its page has none.");
  }
  // A file imported by hand knows nothing of what it requires; its name and description are
  // the user's to write.
  const byHand = !!m && !wi && !m.thunderstore && !m.nexusUrl && !m.gamebananaUrl && !m.modioUrl;
  const editing = byHand && S.modEdit?.game === S.gameId && S.modEdit.id === id ? S.modEdit : null;
  if (byHand && !editing && m.description) description = h("p", { class: "details-desc plain" }, m.description);
  if (editing) description = editField(editing, "description");

  // Its config files: those plugins make appear on the game's first run.
  const configs = m && !wi ? kept(`configs/${S.gameId}/${S.profileName}/${id}`, () => api.modConfigs(S.gameId, S.profileName, id)).data : null;

  const panel = h(
    "aside",
    { class: "mod-details", "aria-label": `Details of ${name}` },
    h(
      "div",
      { class: "details-head" },
      wi ? workshopIcon(wi, name) : modIcon(S.gameId, id, name),
      h(
        "div",
        { class: "details-title" },
        editing ? editField(editing, "name") : h("h3", {}, name),
        h("div", { class: "muted small" }, [source, version].filter(Boolean).join(" · ")),
      ),
      h("button", { class: "icon-btn", title: "Close (Esc)", "aria-label": "Close the details", onclick: closeDetails }, "×"),
    ),
    page && h("div", { class: "details-chips" }, h("button", { class: "small ghost", onclick: () => attempt(page) }, `Open on ${wi ? "the Workshop" : source}`, " ↗")),
    configs?.length > 0 &&
      h(
        "div",
        { class: "details-chips" },
        configs.map((f) => h("button", { class: "small ghost", title: f.path.replace(/^@game\//, ""), onclick: () => editConfig(f.path) }, configs.length === 1 ? "Edit config" : `Edit ${f.name}`)),
      ),
    byHand &&
      h(
        "div",
        { class: "details-chips" },
        editing
          ? [
              h("button", { class: "small primary", disabled: !editing.name.trim() || editing.saving, onclick: () => saveEdit() }, editing.saving ? "Saving..." : "Save"),
              h("button", { class: "small ghost", disabled: editing.saving, onclick: cancelEdit }, "Cancel"),
            ]
          : h("button", { class: "small ghost", onclick: () => startEdit(m) }, m.description ? "Edit name and description" : "Edit name, add a description"),
      ),
    requires && h("section", { class: "details-sec" }, h("h4", {}, "Requires"), requires),
    requiredBy && h("section", { class: "details-sec" }, h("h4", {}, "Required by"), requiredBy),
    description && h("section", { class: "details-sec" }, h("h4", {}, "Description"), description),
  );
  // It is drawn again with the tab (a mod switched, say): it keeps its place, and the field
  // being typed in keeps the caret.
  const top = document.querySelector(".mod-details")?.scrollTop;
  const typing = document.activeElement?.closest?.(".mod-details") && document.activeElement.dataset.edit;
  const caret = typing && [document.activeElement.selectionStart, document.activeElement.selectionEnd];
  // Once the tab is on the page: right after this drawing of it.
  queueMicrotask(() => {
    if (top) panel.scrollTop = top;
    const field = typing && panel.querySelector(`[data-edit="${typing}"]`);
    if (field) {
      field.focus();
      field.setSelectionRange(...caret);
    }
  });
  return panel;
}

/// Starts editing a mod's name and description (one imported by hand): the draft is kept in
/// `S.modEdit`, so the panel can be drawn again meanwhile.
function startEdit(m) {
  S.modEdit = { game: S.gameId, id: m.id, name: m.name, description: m.description || "", saving: false };
  renderMain();
  const field = document.querySelector('.mod-details [data-edit="name"]');
  field?.focus();
  field?.select();
}

function cancelEdit() {
  S.modEdit = null;
  renderMain();
}

async function saveEdit() {
  const e = S.modEdit;
  if (!e?.name.trim() || e.saving) return;
  e.saving = true;
  renderMain();
  const saved = await attempt(() => api.setModInfo(e.game, e.id, e.name, e.description));
  if (S.modEdit !== e) return;
  if (!saved) {
    e.saving = false;
    renderMain();
    return;
  }
  // The mod as saved, everywhere it shows; its profiles as they were.
  const mods = S.details?.game.id === e.game ? S.details.mods : null;
  const at = mods ? mods.findIndex((x) => x.id === e.id) : -1;
  if (at >= 0) mods[at] = { ...saved, profiles: mods[at].profiles };
  S.modEdit = null;
  renderMain();
}

/// A field of the draft: the name (a line; Enter saves) or the description (a few lines).
/// Esc in either cancels.
function editField(e, key) {
  const attrs = {
    "data-edit": key,
    "aria-label": key === "name" ? "Mod name" : "Description",
    disabled: e.saving,
    oninput: (ev) => {
      e[key] = ev.target.value;
      // Save works only with a name: said at once, without drawing the panel again.
      if (key === "name") {
        const save = ev.target.closest(".mod-details")?.querySelector(".details-chips .primary");
        if (save) save.disabled = !e.name.trim();
      }
    },
    onkeydown: (ev) => {
      if (ev.key === "Escape") {
        ev.stopPropagation();
        cancelEdit();
      } else if (ev.key === "Enter" && key === "name") {
        ev.preventDefault();
        saveEdit();
      }
    },
  };
  if (key === "name") return h("input", { ...attrs, type: "text", class: "details-name-field", value: e.name, maxlength: "200" });
  const area = h("textarea", { ...attrs, class: "details-desc-field", rows: "6" });
  area.value = e.description;
  return area;
}

// Esc closes the panel, unless something else (a dialog, a field) has it.
document.addEventListener("keydown", (e) => {
  if (e.key !== "Escape" || !selected() || S.tab !== "mods") return;
  if (document.querySelector("dialog[open], .modal") || e.target.closest?.("input, textarea, select")) return;
  closeDetails();
});
