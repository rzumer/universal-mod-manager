import { api } from "./api.js";
import { refreshAll } from "./data.js";
import { $, h, icon } from "./dom.js";
import { renderSidebar } from "./sidebar.js";
import { banner, modal } from "./modals.js";
import { S, attempt, toast } from "./state.js";

// ----- Add game manually: pick a folder, confirm what UMM found -----

export async function addManually() {
  const info = await attempt(api.pickGameFolder);
  if (!info) return;
  const name = h("input", { type: "text", value: info.name, "aria-label": "Name" });
  const exe = h(
    "select",
    { "aria-label": "Exe to launch" },
    info.exes.map((e, i) => h("option", { value: e, selected: i === 0 }, e)),
    h("option", { value: "" }, "None (UMM only deploys mods)"),
  );
  const setup = h(
    "select",
    { "aria-label": "Mod loader", disabled: info.setups.length < 2 },
    info.setups.map((o) => h("option", { value: o.value }, o.label)),
  );
  const found = [
    info.engine,
    info.community ? "on Thunderstore" : info.otherLoader ? `${info.otherLoader} on Thunderstore` : null,
  ]
    .filter(Boolean)
    .join(" · ");
  const v = await modal({
    title: "Add game manually",
    body: [
      h("p", { class: "muted small path-text" }, info.folder),
      h("p", { class: "muted small" }, `Found: ${found}`),
      info.steamAppId &&
        h("p", { class: "banner warn" }, `This is ${info.steamName} from Steam. Add it from the Steam tab of Add games instead, for better support and integration with Steam.`),
      h("label", { class: "field" }, h("span", {}, "Name"), name),
      h("label", { class: "field" }, h("span", {}, "Exe to launch"), exe),
      h("label", { class: "field" }, h("span", {}, "Mod loader"), setup),
    ],
    actions: [
      { label: "Cancel", value: null, class: "ghost" },
      { label: "Add game", value: "add", class: "primary", focus: true },
    ],
  });
  if (v !== "add") return;
  const r = await attempt(() => api.addManualGame(info.folder, name.value.trim(), exe.value, setup.value || null));
  if (!r) return;
  toast(r.message, "ok");
  S.settings = false;
  S.gameId = r.id;
  S.profileName = "Default";
  await refreshAll();
  await showNotes([r]);
}

// ----- Add games from the launchers: one dialog, a tab per launcher -----

/** How many games' folders are looked at per request, for rows to fill in steadily. */
const DETAILS_BATCH = 40;

/**
 * A launcher's list: a row per game, a box to pick it, and its loader when UMM sets one. The
 * list comes before the games' folders are looked at, which takes a while with many games:
 * each pick's `fill` gives its row what its folder says (engine, loaders) once known.
 */
function launcherRows(list, pick) {
  return list.map((g) => {
    const steam = g.appId != null;
    const box = h("input", { type: "checkbox", disabled: !!g.definedAs, "aria-label": `Add ${g.name}` });
    const meta = h("div", { class: "mod-meta" });
    const showMeta = () => {
      const text = (
        steam
          ? [g.engine, g.community ? "on Thunderstore" : g.otherLoader ? `${g.otherLoader} on Thunderstore` : null, `app ${g.appId}`]
          : [g.engine, g.exe || (g.engine ? "no exe found" : null)]
      )
        .filter(Boolean)
        .join(" · ");
      meta.textContent = text;
      meta.title = `${text}\n${g.path}`;
    };
    showMeta();
    const p = { box, setup: null, g, steam, onChange: null };
    // Its loaders once known; until then, a placeholder in their place.
    const setupSelect = () => {
      const el = g.setups
        ? h(
            "select",
            { class: "setup", "aria-label": `Mod loader for ${g.name}`, title: "Mod loader", disabled: g.setups.length < 2 },
            g.setups.map((o) => h("option", { value: o.value }, o.label)),
          )
        : h("select", { class: "setup", "aria-label": `Mod loader for ${g.name}`, title: "Looking at the game's files", disabled: true }, h("option", { value: "" }, "..."));
      // Changing the loader means the game is wanted.
      el.addEventListener("change", () => {
        box.checked = true;
        p.onChange?.();
      });
      return el;
    };
    if (steam && !g.definedAs) p.setup = setupSelect();
    p.fill = (details) => {
      Object.assign(g, details);
      showMeta();
      if (p.setup) {
        const el = setupSelect();
        p.setup.replaceWith(el);
        p.setup = el;
      }
    };
    // Its folder could not be looked at: added with its default loader.
    p.fail = () => {
      p.setup?.remove();
      p.setup = null;
    };
    if (!g.definedAs) pick.push(p);
    return h(
      "div",
      { class: `steam-row ${g.definedAs ? "added" : ""}`, "data-name": g.name.toLowerCase() },
      h("label", { class: "steam-pick" }, box, h("div", { class: "mod-main" }, h("div", { class: "mod-name" }, g.name), meta)),
      g.definedAs ? h("span", { class: "chip" }, "Added") : p.setup,
    );
  });
}

/** Looks at the folders of the store games picked whose rows have not had theirs yet. */
async function fillStoreDetails(picks) {
  for (let i = 0; i < picks.length; i += DETAILS_BATCH) {
    const part = picks.slice(i, i + DETAILS_BATCH);
    const found = await api.storeGameDetails(part.map((x) => x.g.path)).catch(() => null);
    if (!found) return;
    for (const d of found) for (const x of part.filter((x) => x.g.path === d.path)) x.fill({ engine: d.engine, exe: x.g.exe || d.exe });
  }
}

/**
 * Lists the games Steam, GOG Galaxy and the Epic Games Launcher have installed, a tab for each
 * launcher with games, and adds the ones picked on any tab. Steam games get their Steam
 * details; the others are added like a folder picked by hand.
 */
export async function addGames(first = "steam") {
  $("#modal-root").replaceChildren(
    h(
      "div",
      { class: "scrim" },
      h("div", { class: "modal", role: "status" }, h("div", { class: "loading" }, h("span", { class: "spinner" }), "Looking for installed games...")),
    ),
  );
  const [steam, stores] = await Promise.allSettled([api.steamGames(), api.storeGames()]);
  $("#modal-root").replaceChildren();
  const others = stores.status === "fulfilled" ? stores.value : [];
  const launchers = [
    { key: "steam", label: "Steam", games: steam.status === "fulfilled" ? steam.value.games : [], error: steam.status === "rejected" ? String(steam.reason) : null },
    { key: "gog", label: "GOG", games: others.filter((g) => g.store === "GOG") },
    { key: "epic", label: "Epic Games", games: others.filter((g) => g.store !== "GOG") },
  ];
  if (stores.status === "rejected") launchers[1].error = launchers[2].error = String(stores.reason);
  const shown = launchers.filter((l) => l.games.length || l.error);
  if (!launchers.some((l) => l.games.length)) {
    const why = shown.map((l) => h("p", { class: "banner warn" }, `${l.label}: ${l.error}`));
    const v = await modal({
      title: "No installed games found",
      body: [h("p", {}, "UMM found no games installed by Steam, GOG Galaxy or the Epic Games Launcher. Add other games from their folder."), why],
      actions: [
        { label: "Close", value: null, class: "ghost" },
        { label: "Add from a folder...", value: "manual", class: "primary", focus: true },
      ],
    });
    if (v === "manual") addManually();
    return;
  }

  const pick = [];
  const panes = shown.map((l) => {
    const rows = launcherRows(l.games, (l.picks = []));
    pick.push(...l.picks);
    const fresh = l.games.filter((g) => !g.definedAs).length;
    const intro =
      l.key === "steam"
        ? "UMM creates an entry for each selected game. The mod loader can be changed later."
        : "UMM creates an entry for each selected game. Some launcher features may not be supported.";
    return {
      l,
      rows,
      el: h(
        "div",
        { class: "launcher-pane", role: "tabpanel", "aria-label": l.label },
        l.error && h("p", { class: "banner warn" }, `${l.label} could not be read: ${l.error}`),
        l.games.length > 0 && h("p", { class: "muted" }, `${intro}`),
        l.key === "steam" &&
          steam.value?.thunderstoreError &&
          h("p", { class: "banner warn" }, `Thunderstore's game list could not be loaded, so every game is offered as generic. ${steam.value.thunderstoreError}`),
        l.games.length > 0 && h("div", { class: "steam-list" }, rows),
      ),
    };
  });

  // Each tab names its launcher, its game count, and how many are picked there.
  const tabButtons = panes.map((p) => h("button", { type: "button", role: "tab", onclick: () => show(p) }));
  const label = (p, i) => {
    const n = p.l.picks.filter((x) => x.box.checked).length;
    tabButtons[i].replaceChildren(icon(p.l.key), p.l.label, h("span", { class: "tab-count" }, n ? `${n} picked` : String(p.l.games.length)));
  };
  const relabel = () => panes.forEach(label);
  const show = (p) => {
    panes.forEach((q, i) => {
      q.el.hidden = q !== p;
      tabButtons[i].classList.toggle("active", q === p);
      tabButtons[i].setAttribute("aria-selected", String(q === p));
    });
  };
  for (const x of pick) {
    x.box.addEventListener("change", relabel);
    x.onChange = relabel;
  }
  relabel();
  show(panes.find((p) => p.l.key === first && p.l.games.length) || panes.find((p) => p.l.games.length));

  // One filter for every tab.
  const total = shown.reduce((n, l) => n + l.games.length, 0);
  const filter = h("input", { type: "text", placeholder: "Filter by name", "aria-label": "Filter games" });
  filter.addEventListener("input", () => {
    const q = filter.value.trim().toLowerCase();
    for (const p of panes) for (const r of p.rows) r.hidden = q && !r.dataset.name.includes(q);
  });

  // The games' folders, looked at a batch at a time while the list shows.
  let open = true;
  const fillDetails = async () => {
    const steamPicks = pick.filter((x) => x.steam && !x.g.setups);
    for (let i = 0; i < steamPicks.length && open; i += DETAILS_BATCH) {
      const part = steamPicks.slice(i, i + DETAILS_BATCH);
      const found = await api.steamGameDetails(part.map((x) => x.g.appId)).catch(() => null);
      for (const x of part) {
        const d = found?.find((d) => d.appId === x.g.appId);
        d ? x.fill({ engine: d.engine, setups: d.setups }) : x.fail();
      }
    }
    if (open) await fillStoreDetails(pick.filter((x) => !x.steam && !x.g.engine));
  };
  const asked = modal({
    title: "Add games",
    body: [
      panes.length > 1 && h("div", { class: "tabs launcher-tabs", role: "tablist", "aria-label": "Launcher" }, tabButtons),
      total > 8 && filter,
      ...panes.map((p) => p.el),
    ],
    actions: [
      { label: "Add from a folder...", value: "manual", class: "ghost push-left" },
      { label: "Cancel", value: null, class: "ghost" },
      { label: "Add selected", value: "add", class: "primary" },
    ],
  });
  fillDetails();
  const choice = await asked;
  open = false;
  if (choice === "manual") return addManually();
  if (choice !== "add") return;
  const picked = pick.filter((x) => x.box.checked);
  if (!picked.length) return toast("No games selected.");

  const added = [];
  // A game whose loaders are not known yet gets its default one.
  const steamPicks = picked.filter((x) => x.steam).map((x) => ({ appId: x.g.appId, setup: x.g.setups && x.setup ? x.setup.value : null }));
  if (steamPicks.length) {
    const results = await attempt(() => api.addSteamGames(steamPicks));
    for (const r of results || []) r.ok ? added.push(r) : toast(r.message, "error");
  }
  // Their exe, from their folder when their store does not say.
  await fillStoreDetails(picked.filter((x) => !x.steam && !x.g.engine));
  for (const { g } of picked.filter((x) => !x.steam)) {
    const r = await attempt(() => api.addManualGame(g.path, g.name, g.exe, null));
    if (r) added.push(r);
  }
  if (!added.length) return;
  toast(`Added ${added.map((r) => r.message.replace(/^Added /, "")).join(", ")}`, "ok");
  S.settings = false;
  S.gameId = added[0].id;
  S.profileName = "Default";
  await refreshAll();
  await showNotes(added);
}

// Kinds of note the user asked never to see again ("bepinex", "unknown-engine", ...). A
// convenience of this window only, so it lives in the webview's storage, not in UMM's data.
export const HIDDEN_NOTES = "umm.hiddenNotes";
export function hiddenNotes() {
  try {
    return new Set(JSON.parse(localStorage.getItem(HIDDEN_NOTES) || "[]"));
  } catch {
    return new Set();
  }
}
export function setHiddenNotes(keys) {
  try {
    if (keys.size) localStorage.setItem(HIDDEN_NOTES, JSON.stringify([...keys]));
    else localStorage.removeItem(HIDDEN_NOTES);
  } catch {}
}

export async function showNotes(added) {
  const hidden = hiddenNotes();
  const many = added.length > 1;
  const seen = new Set();
  const items = [];
  for (const r of added) {
    for (const n of r.notes) {
      if (hidden.has(n.key)) continue;
      // The same kind of note for several games: once, naming them all.
      const dup = items.find((i) => i.key === n.key && i.text === n.text);
      if (dup) {
        dup.games.push(r.name);
        continue;
      }
      seen.add(n.key);
      items.push({ key: n.key, text: n.text, games: [r.name] });
    }
  }
  if (!items.length) return;
  const box = h("input", { type: "checkbox" });
  // One note reads as a sentence; several (more games, or more to check) as a list.
  const single = items.length === 1;
  await modal({
    title: single ? `Added ${items[0].games.join(", ")}` : "Check these before adding mods",
    body: [
      single
        ? h("p", {}, items[0].text)
        : h(
            "ul",
            { class: "notes" },
            items.map((i) => h("li", {}, many && h("strong", {}, `${i.games.join(", ")}: `), i.text)),
          ),
      h("label", { class: "check" }, box, items.length === 1 ? "Don't show this message again" : "Don't show these messages again"),
    ],
    actions: [{ label: "OK", value: true, class: "primary", focus: true }],
  });
  if (box.checked) {
    setHiddenNotes(new Set([...hidden, ...seen]));
    renderSidebar();
  }
}
