import { api } from "../api.js";
import { h, icon, openMenu } from "../dom.js";
import { iconImage, modIcon, workshopIcon, workshopId } from "../icons.js";
import { copyText } from "../modals.js";
import { bbcode } from "../richtext.js";
import { S, attempt } from "../state.js";
import { renderMain } from "../main.js";
import { compareVersions } from "./thunderstore.js";
import { loadConfigs, openConfig } from "./configs.js";

// The Mods tab's details panel, beside the load order: the mod picked there, the mods it
// requires (a tree, for Thunderstore packages), those that require it, and its description.
// What a site says is read when the panel first shows a mod, and kept until the game's mods
// are read again. A site's tab shows the same panel beside its list, for a mod installed or
// not (see `showSiteMod`).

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

// ----- In a site's tab -----
//
// A mod of a site's list, as its tab gives it (`item`): `key`, unique in the tab; `site`
// (`thunderstore`, `nexus`, `gamebanana` or `modio`) and `siteId`, its name or number there;
// `name`, `by`, `version`, `image` and `url` (its page, but for a Thunderstore package or a
// Workshop item, whose address UMM makes) as the list shows them; and
// `id`, the installed mod it is when the tab knows (a Thunderstore package, a Workshop item as
// `workshop:<n>`, with the item as listed in `ws`), whose own details then show.

const SITE_NAMES = { thunderstore: "Thunderstore", nexus: "Nexus Mods", gamebanana: "GameBanana", modio: "mod.io" };

/// The mod shown in the panel of the site's tab shown, or `null`.
const siteSel = () => (S.siteSel?.game === S.gameId && S.siteSel.tab === S.tab ? S.siteSel : null);

/// Shows a site's mod in the panel of its tab, or hides it when it is the one shown.
export function showSiteMod(item) {
  S.siteSel = siteSel()?.key === item.key ? null : { game: S.gameId, tab: S.tab, key: item.key, item };
  renderMain();
}

function closeSiteDetails() {
  S.siteSel = null;
  renderMain();
}

/// A row's button for its mod's details, in a site's tab. The row is drawn before the panel:
/// the mod shown takes what the row now says of it (installed since, say).
export function siteDetailsButton(item) {
  const sel = siteSel();
  const open = sel?.key === item.key;
  if (open) sel.item = item;
  return h(
    "button",
    { class: `icon-btn ${open ? "active" : ""}`, title: open ? "Hide its details" : "Show its details", "aria-label": `Details of ${item.name}`, "aria-pressed": open ? "true" : "false", onclick: () => showSiteMod(item) },
    icon("info"),
  );
}

/// Whether a row's mod is the one shown in its tab's panel.
export const siteShownKey = (key) => siteSel()?.key === key;

/// The Mods tab's lookups, for the panel in a site's tab.
function modsContext() {
  const d = S.details;
  const wsLoaded = S.workshop.game === S.gameId && Array.isArray(S.workshop.list?.items);
  return {
    byId: Object.fromEntries((d?.mods || []).map((m) => [m.id, m])),
    wsById: Object.fromEntries((wsLoaded ? S.workshop.list.items : []).map((i) => [i.id, i])),
    wsName: (i) => i.title || `Workshop item ${i.id}`,
    wsSite: (i) => (i.base ? `${d.game.name}'s Steam Workshop` : "Steam Workshop"),
    control: d?.game.workshop,
  };
}

/// The panel of the site's tab shown, or `null`.
export function siteDetailsPanel() {
  const sel = siteSel();
  if (!sel) return null;
  const ctx = modsContext();
  const item = sel.item;
  // Installed as the tab said, unless removed since: then as its site has it.
  const id = item.id && (ctx.byId[item.id] || workshopId(item.id)) ? item.id : null;
  if (!id && !SITE_NAMES[item.site]) {
    S.siteSel = null;
    return null;
  }
  return drawPanel(ctx, id, item, {
    select: (modId) => showSiteMod({ key: modId, id: modId, name: modId }),
    show: showSiteMod,
    close: closeSiteDetails,
  });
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

/// What Thunderstore's list says of a package now, `{ updated, deprecated }`: `undefined` while
/// it is read, and for one not listed. Those installed are read together.
export function listing(fullName) {
  const installed = (S.details?.mods || []).map((m) => m.thunderstore).filter(Boolean);
  const names = installed.includes(fullName) ? installed : [fullName];
  const { data } = kept(`listing/${S.gameId}/${names === installed ? "" : fullName}`, () => api.tsListings(S.gameId, names));
  return data?.find((l) => l.fullName.toLowerCase() === fullName.toLowerCase());
}

/// The tag of a mod whose Thunderstore package is deprecated, else `null`.
export const deprecatedChip = (fullName) =>
  fullName && listing(fullName)?.deprecated ? h("span", { class: "chip warn", title: "Thunderstore lists this package as deprecated" }, "Deprecated") : null;

/// The tag of an installed mod its author marked obsolete on GameBanana, as the last update
/// check found it (`about`: what the site says of the mod shown, once read), else `null`.
export function obsoleteChip(id, about) {
  const obsolete = about ? about.obsolete : S.modUpdates[S.gameId]?.obsolete?.includes(id);
  return obsolete ? h("span", { class: "chip warn", title: "Its author marked it obsolete on GameBanana" }, "Obsolete") : null;
}

/// A time as a site gives it (Unix seconds, or ISO 8601 text) as a date; `null` for none.
function dateOf(t) {
  const d = t ? new Date(typeof t === "number" ? t * 1000 : t) : null;
  return d && !Number.isNaN(d.getTime()) ? d : null;
}

/// Copies the address of a mod's page (`read` gives it).
async function copyUrl(read) {
  const url = await attempt(read);
  if (url) await copyText(url, { title: "Page URL", done: "URL copied" });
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
  // Gone since it was picked (removed, another profile shown without it).
  if (!ctx.byId[id] && !workshopId(id)) {
    S.modSel = null;
    return null;
  }
  return drawPanel(ctx, id, null, { select: selectMod, show: null, close: closeDetails });
}

/// The panel: of the installed mod `id`, else of `item`, a mod of a site's list (see
/// `showSiteMod`). `nav`: what shows another installed mod (`select(id)`), another mod of the
/// site's list (`show(item)`, in a site's tab), and what closes the panel (`close`).
function drawPanel(ctx, id, item, nav) {
  view = ctx;
  const { byId, wsById, wsName, wsSite } = ctx;
  const m = id ? byId[id] : null;
  const wid = id ? workshopId(id) : null;
  const wi = wid ? wsById[wid] || item?.ws || { id: wid, title: null } : null;
  // A mod of a site's list that is not installed: as its site has it.
  const site = !m && !wi ? item.site : null;
  const nameOf = (modId, fallback) => {
    const w = workshopId(modId || "");
    if (w) return wsById[w] ? wsName(wsById[w]) : fallback || `Workshop item ${w}`;
    return byId[modId]?.name || fallback || modId;
  };
  // A mod's name, which shows its details when UMM has it, or in a site's tab, when its
  // list does (`other`, a mod of it).
  const link = (modId, fallback, other) =>
    modId && (byId[modId] || workshopId(modId))
      ? h("button", { class: "link dep-name", title: "Show its details", onclick: () => nav.select(modId) }, nameOf(modId, fallback))
      : other && nav.show
        ? h("button", { class: "link dep-name", title: "Show its details", onclick: () => nav.show(other) }, fallback)
        : h("span", { class: "dep-name" }, fallback || modId);
  const line = (dot, name, extra, state) =>
    h("div", { class: "dep-line" }, h("span", { class: `dep-dot ${dot}` }), name, extra && h("span", { class: "muted small" }, extra), state && h("span", { class: `dep-state ${dot}` }, state));

  const name = wi ? wsName(wi) : m ? m.name : item.name;
  const source = wi ? wsSite(wi) : site ? SITE_NAMES[site] : m.thunderstore ? "Thunderstore" : m.nexusUrl ? "Nexus Mods" : m.gamebananaUrl ? "GameBanana" : m.modioUrl ? "mod.io" : "Imported from a file";
  const version = wi ? null : m ? m.version : item.version;
  // Its page: what opens it, and its address.
  const web = m ? m.nexusUrl || m.gamebananaUrl || m.modioUrl : item?.url;
  const pkg = m ? m.thunderstore : site === "thunderstore" ? item.siteId : null;
  const game = S.gameId;
  const page = wi
    ? { open: () => api.openWorkshopWindow(game, wi.id, wi.base), url: () => api.workshopPageUrl(game, wi.id, wi.base) }
    : web
      ? { open: () => api.openLink(web), url: async () => web }
      : pkg
        ? { open: () => api.openPackagePage(game, pkg), url: () => api.packagePageUrl(game, pkg) }
        : null;
  // What Thunderstore's list says of it now.
  const listed = pkg ? listing(pkg) : null;
  let about = null;
  let updated = wi ? wi.newestUnix || wi.timeUpdated || item?.ws?.timeUpdated : listed?.updated;

  // What it requires, what requires it, and its description, by where it came from.
  let requires;
  let requiredBy = null;
  let description;
  const loading = h("p", { class: "muted small" }, "Loading...");
  if (m?.thunderstore || site === "thunderstore") {
    let g = tsGraph();
    // A package not installed: as Thunderstore has it, with what the profile has of its
    // dependencies.
    let root = id;
    let failed = null;
    if (site) {
      const r = kept(`ts/${S.gameId}/${S.profileName}/${item.siteId}`, () => api.tsPackageDeps(S.gameId, S.profileName, item.siteId));
      failed = r.error;
      g = g && r.data ? new Map(g).set(r.data.modId, r.data) : null;
      root = r.data?.modId;
    }
    if (failed) {
      requires = h("p", { class: "muted small" }, `Thunderstore could not be asked: ${failed}`);
    } else if (!g) {
      requires = loading;
      description = loading.cloneNode(true);
    } else {
      const id = root;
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
        // Not installed: shown from the game's list, in the Thunderstore tab.
        const listed = !dep.modId && { key: `ts:${dep.name}`, site: "thunderstore", siteId: dep.name, name: packageName(dep.name) };
        const row = line(state.cls, link(dep.modId && !by ? dep.modId : null, packageName(dep.name), listed), [`${dep.needs} or later`, by].filter(Boolean).join(" · "), state.text);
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
      requiredBy = site
        ? null
        : dependents.length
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
  } else if (site || m.nexusUrl || m.gamebananaUrl || m.modioUrl) {
    const a = site
      ? kept(`site/${S.gameId}/${site}/${item.siteId}`, () => api.siteModAbout(S.gameId, site, item.siteId))
      : kept(`${S.gameId}/${id}`, () => api.modAbout(S.gameId, id));
    const siteName = site ? SITE_NAMES[site] : m.nexusUrl ? "Nexus Mods" : m.gamebananaUrl ? "GameBanana" : "mod.io";
    const failed = a.error || a.data?.problem;
    updated = a.data?.updated;
    // Not read (offline, say): as the last check found it.
    about = failed ? null : a.data;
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
        : h("p", { class: "muted small" }, failed ? `${siteName} could not be asked.` : `${siteName} does not list dependencies.`);
    const text = a.data?.description;
    description = !a.data && !a.error
      ? loading.cloneNode(true)
      : text
        ? a.data.format === "bbcode"
          ? // Nexus Mods breaks lines twice: with a newline, and with <br />.
            h("div", { class: "details-desc" }, bbcode(text.replace(/\r?\n(?=\s*<br\s*\/?>)/gi, "")))
          : h("p", { class: "details-desc plain" }, text)
        : h("p", { class: "muted small" }, failed ? `${siteName} could not be reached: ${failed}` : "Its page has none.");
  }
  // A file imported by hand knows nothing of what it requires; its name and description are
  // the user's to write.
  const byHand = !!m && !wi && !m.thunderstore && !m.nexusUrl && !m.gamebananaUrl && !m.modioUrl;
  const editing = byHand && S.modEdit?.game === S.gameId && S.modEdit.id === id ? S.modEdit : null;
  if (byHand && !editing && m.description) description = h("p", { class: "details-desc plain" }, m.description);
  if (editing) description = editField(editing, "description");

  // Its config files: those plugins make appear on the game's first run.
  const configs = m && !wi ? kept(`configs/${S.gameId}/${S.profileName}/${id}`, () => api.modConfigs(S.gameId, S.profileName, id)).data : null;

  const date = dateOf(updated);
  const panel = h(
    "aside",
    { class: "mod-details", "aria-label": `Details of ${name}` },
    h(
      "div",
      { class: "details-head" },
      wi ? workshopIcon(wi, name) : m ? modIcon(S.gameId, id, name) : iconImage(`site/${item.image || item.key}`, () => Promise.resolve(item.image || null), name, "mod-icon"),
      h(
        "div",
        { class: "details-title" },
        editing ? editField(editing, "name") : h("h3", {}, name),
        h("div", { class: "muted small" }, [source, site && item.by && `by ${item.by}`, version, site && "not installed"].filter(Boolean).join(" · ")),
        deprecatedChip(pkg),
        obsoleteChip(id, about),
      ),
      h("button", { class: "icon-btn", title: "Close (Esc)", "aria-label": "Close the details", onclick: nav.close }, "×"),
    ),
    page &&
      h(
        "div",
        { class: "details-chips" },
        h(
          "button",
          {
            class: "small ghost",
            onclick: () => attempt(page.open),
            oncontextmenu: (ev) => {
              ev.preventDefault();
              openMenu(ev.clientX, ev.clientY, [{ label: "Copy URL", run: () => copyUrl(page.url) }]);
            },
          },
          `Open on ${wi ? "the Workshop" : source}`,
          " ↗",
        ),
      ),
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
    date && h("div", { class: "details-field" }, h("h4", {}, "Last updated"), h("span", { title: date.toLocaleString() }, date.toLocaleDateString())),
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
  const open = S.tab === "mods" ? selected() : siteSel();
  if (e.key !== "Escape" || !open) return;
  if (document.querySelector("dialog[open], .modal") || e.target.closest?.("input, textarea, select")) return;
  if (S.tab === "mods") closeDetails();
  else closeSiteDetails();
});
