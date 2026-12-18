import { api } from "../api.js";
import { afterInstall } from "../actions.js";
import { refreshAll, rematchSites, removeSite, setSitePage } from "../data.js";
import { fmtBytes, h, icon, plural } from "../dom.js";
import { renderMain } from "../main.js";
import { modal } from "../modals.js";
import { S, attempt, toast } from "../state.js";
import { storeBanner, storeBanners, storeCheck, storeList, storeMore, storePage, storeRow, storeRun, storeSearch, storeSelect, storeTab, storeFindGames, storeGameLookup, storeGamePicker } from "./store.js";
import { fmtDate } from "./gamebanana.js";
import { fmtCount } from "./thunderstore.js";

// ----- mod.io tab -----
//
// mod.io answers only requests made with an API key: the user's own, made on their account
// and kept by UMM. Without one, the tab asks for it.

/// Whether a key is saved: loaded once, then kept up to date by `modioSaveKey`.
export async function loadModioKey() {
  const k = await attempt(() => api.modioKey());
  S.modio.key = k || { set: false, keyUrl: "https://mod.io/me/access", error: true };
  return S.modio.key;
}

/// Saves the key typed (or forgets it with `null`), mod.io checking it first.
export async function modioSaveKey(key) {
  const k = await attempt(() => api.setModioKey(key), key ? "mod.io API key saved" : "mod.io API key removed");
  if (!k) return false;
  S.modio.key = k;
  S.modio.game = null;
  S.modio.page = null;
  renderMain();
  if (k.set) rematchSites();
  if (k.set && S.tab === "modio") loadModio(true);
  return true;
}

/// Loads the mod.io list from the first page. `reset` also looks the game up again (and its
/// updates); `append` (Show more) adds the next page instead.
export async function loadModio(reset, append = false) {
  const game = S.gameId;
  const M = S.modio;
  if (!M.key) await loadModioKey();
  if (!M.key.set) return renderMain();
  if (reset || M.game?.game !== game) {
    M.game = null;
    M.page = null;
    M.updates = null;
    M.picker = null;
    renderMain();
    const g = await attempt(() => api.modioGame(game));
    if (S.gameId !== game) return;
    M.game = g ? { ...g, game } : { gameId: null, game, error: true };
    if (M.game.gameId) setSitePage(game, "modio", true);
    else {
      renderMain();
      if (!g) return;
      return modioFindGames(S.details.game.name);
    }
    attempt(() => api.modioUpdates(game)).then((u) => {
      if (S.gameId === game && u) {
        M.updates = u;
        if (S.tab === "modio") renderMain();
      }
    });
  }
  if (!append) {
    M.query.page = 1;
    M.page = null;
    renderMain();
  }
  const q = { ...M.query };
  M.stale = false;
  const p = await attempt(() => api.modioSearch(game, q));
  if (S.gameId !== game) return;
  M.page = storePage(M.page, p, append);
  if (S.tab === "modio") renderMain();
}

export const modioFindGames = (name) => storeFindGames(S.modio, api.modioFindGames, name);

async function modioUseGame(gameId) {
  const g = await attempt(() => api.setModioGame(S.gameId, gameId), "mod.io game saved");
  if (g) loadModio(true);
}

/// The tab without a key: how to make one, and a field to paste it in.
function keyPanel(k) {
  const field = h("input", { type: "password", class: "modio-key", placeholder: "API key", "aria-label": "mod.io API key", autocomplete: "off", spellcheck: "false" });
  const save = async () => {
    const v = field.value.trim();
    if (v) await modioSaveKey(v);
  };
  field.addEventListener("keydown", (e) => e.key === "Enter" && save());
  return h(
    "section",
    { class: "panel" },
    h("h2", {}, "Connect UMM to mod.io"),
    h("p", {}, "mod.io requires an API key to browse and download mods from apps."),
    h(
      "ol",
      { class: "modio-steps" },
      h("li", {}, h("button", { class: "link", onclick: () => attempt(() => api.openLink(k.keyUrl)) }, "Open mod.io's API access page", icon("external")), " and log in."),
      h("li", {}, "Create an API key there."),
      h("li", {}, "Copy the key and paste it below."),
    ),
    h("div", { class: "ts-toolbar" }, field, h("button", { class: "primary", onclick: save }, "Save")),
  );
}

function modioPicker(g) {
  return storeGamePicker(g, {
    site: "mod.io",
    state: S.modio,
    search: modioFindGames,
    describe: (r) => h("span", {}, h("strong", {}, r.name), " ", h("button", { class: "link small", onclick: () => attempt(() => api.openLink(r.url)) }, r.url.replace("https://", ""), icon("external"))),
    use: (r) => modioUseGame(r.gameId),
  });
}

export function modioTab(d) {
  const g = d.game;
  const M = S.modio;
  if (!M.key) return h("section", { class: "panel" }, h("div", { class: "loading" }, h("span", { class: "spinner" }), "Loading..."));
  if (!M.key.set) return keyPanel(M.key);
  const lookup = storeGameLookup("mod.io", M.game?.game === g.id && M.game, () => loadModio(true));
  if (lookup) return lookup;
  if (!M.game.gameId) return modioPicker(g);

  const playing = S.session.phase !== "idle" && S.session.game === g.id;
  const locked = playing || g.deployed || !!M.busy;
  const q = M.query;
  const p = M.page;
  const updatesByMod = {};
  for (const u of M.updates || []) if (u.state === "newer") updatesByMod[u.modId] = u;
  const pending = (M.updates || []).filter((u) => u.state === "newer");
  const set = (key) => (v) => {
    q[key] = v;
    loadModio(false);
  };

  const header = [
    h("span", { class: "muted small" }, `mod.io game: ${M.game.name || M.game.gameId}`),
    M.game.url && h("button", { class: "link", onclick: () => attempt(() => api.openLink(M.game.url)) }, "Open on mod.io", icon("external")),
    h(
      "button",
      {
        class: "link",
        onclick: () => {
          const name = M.game.name || g.name;
          M.game = { gameId: null, game: g.id };
          modioFindGames(name);
        },
      },
      "Change...",
    ),
    h("button", { class: "link", title: "Hide this tab, as this game has no page on mod.io. \"+ Mod site\" adds it back.", onclick: () => removeSite("modio") }, "Remove tab"),
  ];

  const banners = storeBanners(M, g, playing);
  if (pending.length)
    banners.push(
      storeBanner(
        `${plural(pending.length, "update")}: ${pending.map((u) => `${u.name} ${u.version || ""} → ${u.newVersion}`).join(", ")}`,
        pending.length === 1 && h("button", { class: "small", disabled: locked, onclick: () => modioGet(pending[0].modId, pending[0].newFileId) }, "Update"),
      ),
    );

  const row = (it) => {
    const up = updatesByMod[it.modId];
    return storeRow({
      image: it.logo,
      imageClass: "nexus-thumb",
      name: it.name,
      site: "mod.io",
      onOpen: () => attempt(() => api.openLink(it.url)),
      by: it.author,
      version: it.version,
      chips: [it.mature && h("span", { class: "chip", title: "Marked as having mature content" }, "Mature")].filter(Boolean),
      text: it.summary,
      meta: [`${fmtCount(it.downloads)} downloads`, `${fmtCount(it.subscribers)} subscribers`, it.rating, it.updated && `updated ${fmtDate(it.updated)}`],
      details: { key: `modio:${it.modId}`, site: "modio", siteId: it.modId, name: it.name, page: () => api.openLink(it.url) },
      action: up
        ? h("button", { class: "small", disabled: locked, onclick: () => modioGet(it.modId, up.newFileId) }, `Update to ${up.newVersion}`)
        : it.installed.length
          ? h("div", { class: "row" }, h("span", { class: "chip ok" }, `Installed ${it.installed.join(", ")}`), h("button", { class: "ghost small", disabled: locked, onclick: () => modioFilesDialog(it) }, "Files..."))
          : h("button", { class: "primary small", disabled: locked || !it.fileId, title: it.fileId ? null : "This mod has no file", onclick: () => modioFilesDialog(it) }, "Install..."),
    });
  };

  return storeTab({
    header,
    toolbar: [
      storeSearch("Search mods", q, () => loadModio(false)),
      storeSelect(
        "Sort",
        [
          ["downloads", "Most downloaded"],
          ["popular", "Popular today"],
          ["rating", "Highest rated"],
          ["updated", "Recently updated"],
          ["newest", "Newest"],
          ["name", "Name"],
        ],
        q.sort,
        set("sort"),
      ),
      storeCheck("Installed", q.installed, set("installed")),
      h("button", { class: "ghost small", onclick: () => loadModio(true), title: "Load the list and updates again" }, "Refresh"),
    ],
    banners,
    count: p && !p.error && `${plural(p.total, "mod")} · downloads from mod.io · into the profile "${S.profileName}"`,
    list: storeList(p, { loading: "Loading mods...", noun: "mod", retry: () => loadModio(false), row }),
    details: true,
    more:
      p &&
      !p.error &&
      storeMore(p, () => {
        q.page += 1;
        loadModio(false, true);
      }),
  });
}

/// A mod's files (its versions) and the mods it requires, to pick a file and install it.
async function modioFilesDialog(it) {
  const game = S.gameId;
  const f = await attempt(() => api.modioFiles(game, it.modId));
  if (!f) return;
  // Files for other platforms (consoles, ...) last, and not picked for you.
  const files_ = [...f.files.filter((x) => !x.platform), ...f.files.filter((x) => x.platform)];
  const first = files_.find((x) => x.fileId === f.liveFileId && !x.platform) || files_.find((x) => !x.platform) || files_[0];
  const row = (x) =>
    h(
      "label",
      { class: `nexus-file ${x.platform ? "old" : ""}` },
      h("input", { type: "radio", name: "modio-file", value: String(x.fileId), checked: x === first }),
      h(
        "span",
        {},
        h("strong", {}, x.version || x.name),
        x.fileId === f.liveFileId && h("span", { class: "chip" }, "Latest"),
        x.platform && h("span", { class: "chip warn", title: `This file is for ${x.platform}, not this computer` }, `For ${x.platform}`),
        " ",
        h("span", { class: "muted small" }, [x.version && x.name, fmtBytes(x.size), fmtDate(x.added), x.installed ? "installed" : null].filter(Boolean).join(" · ")),
        x.clean === false && h("span", { class: "nexus-file-desc chip warn" }, "mod.io's virus scan flagged this file"),
        x.changelog && h("span", { class: "nexus-file-desc muted small" }, x.changelog),
      ),
    );
  const files = h("div", { class: "nexus-files" }, files_.map(row));
  const requires =
    f.requires.length > 0 &&
    h(
      "div",
      {},
      h("p", { class: "small" }, "Installed with its dependencies, listed below."),
      h(
        "ul",
        { class: "plain small" },
        f.requires.map((r) =>
          h(
            "li",
            {},
            h("button", { class: "link", onclick: () => attempt(() => api.openLink(r.url)) }, r.name, icon("external")),
            " ",
            r.installed ? h("span", { class: "chip ok" }, "Installed") : h("span", { class: "chip warn" }, "Not installed"),
          ),
        ),
      ),
    );
  const body = [
    f.text && h("details", {}, h("summary", { class: "muted small" }, "Description"), h("p", { class: "gb-text small" }, f.text)),
    f.files.length ? files : h("p", { class: "muted" }, "This mod has no files."),
    requires,
    f.files.length > 0 && h("p", { class: "muted small" }, "UMM downloads the file from mod.io, checks it against mod.io's checksum, and installs it."),
    h("p", {}, h("button", { class: "link small", onclick: () => attempt(() => api.openLink(f.url)) }, "Open its page on mod.io", icon("external"))),
  ].filter(Boolean);
  const v = await modal({
    title: f.name,
    body,
    actions: [{ label: "Cancel", value: null, class: "ghost" }, f.files.length > 0 && { label: "Install", value: "go", class: "primary", focus: true }].filter(Boolean),
  });
  if (v !== "go") return;
  // The modal is gone; its radio buttons are still in hand.
  const picked = files.querySelector("input:checked");
  if (!picked) return;
  return modioGet(f.modId, Number(picked.value));
}

/// Downloads and installs one file of a mod, with its progress at the top of the tab.
export async function modioGet(modId, fileId) {
  const game = S.gameId;
  const r = await storeRun(S.modio, "Installing...", () => api.modioInstall(game, modId, fileId, S.profileName), refreshAll);
  // Updates are checked again: the installed file may have been one.
  if (S.tab === "modio" && S.gameId === game) loadModio(true);
  if (!r) return null;
  const v = r.version ? ` ${r.version}` : "";
  const added = r.required.filter((x) => x.outcome === "installed").length;
  const on = r.required.filter((x) => x.outcome === "turnedOn").length;
  const also = [added && `installed ${plural(added, "mod")} it requires`, on && `turned on ${plural(on, "mod")} it requires`].filter(Boolean).join(" and ");
  toast(`${r.replaced ? `Updated ${r.name} to${v || " its newest file"}` : `Installed ${r.name}${v}`}${also ? `, and ${also}` : ""}.`, "ok");
  for (const x of r.required) {
    if (x.outcome === "unavailable") toast(`${r.name} requires ${x.name}, which mod.io no longer has.`, "error");
    if (x.outcome === "failed") toast(`Couldn't install ${x.name}, which ${r.name} requires. ${x.error.charAt(0).toUpperCase()}${x.error.slice(1)}.`, "error");
  }
  await afterInstall({ id: r.id, name: r.name, installer: r.installerWaiting ? "waiting" : null, placement: { guessed: r.placementGuessed } }, !r.replaced);
  return r;
}
