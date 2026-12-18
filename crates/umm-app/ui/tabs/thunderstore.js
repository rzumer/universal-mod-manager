import { api } from "../api.js";
import { refreshAll } from "../data.js";
import { $, fmtBytes, h, plural } from "../dom.js";
import { banner, modal } from "../modals.js";
import { S, attempt, toast } from "../state.js";
import { renderMain } from "../main.js";
import { storePage, storeRun, storeBanner, storeBanners, storeCheck, storeList, storeMore, storeRow, storeSearch, storeSelect, storeTab } from "./store.js";
import { importProfile, shareProfile } from "../share.js";

// ----- Thunderstore tab -----

/// Loads the Thunderstore list from the top. `reset` also shows the loading state when the
/// game changed; `append` (Show more) adds the page at the current offset instead.
export async function loadTs(reset, append = false) {
  const game = S.gameId;
  if (!append) S.ts.query.offset = 0;
  if (reset) {
    // A new search keeps showing the last results until the new ones arrive.
    if (S.ts.game !== game) S.ts.page = null;
    S.ts.game = game;
    renderMain();
  }
  const page = await attempt(() => api.tsSearch(game, S.ts.query));
  if (S.gameId !== game) return;
  S.ts.page = storePage(S.ts.page, page, append);
  if (page && !append) S.ts.stale = false;
  if (S.tab === "thunderstore") renderMain();
}

export function fmtCount(n) {
  if (n >= 1e6) return `${(n / 1e6).toFixed(1)}M`;
  if (n >= 1e3) return `${Math.round(n / 1e3)}k`;
  return String(n);
}

/// Runs a Thunderstore install. `call(choice)` installs; when pinned packages are in the way
/// (older than another package of the profile needs), nothing is installed and the user
/// chooses to downgrade those packages or remove the pins, and it runs again. Returns what was
/// installed, or null when it failed or was called off.
export async function tsRun(title, call) {
  let r = await storeRun(S.ts, title, () => call(null));
  while (r?.conflicts?.length) {
    const choice = await pinConflictDialog(r.conflicts);
    if (!choice) {
      r = null;
      break;
    }
    r = await storeRun(S.ts, title, () => call(choice));
  }
  if (r) {
    const names = r.installed.map((i) => (i.replaced ? `${i.fullName} ${i.replaced} → ${i.version}` : `${i.fullName} ${i.version}`));
    toast(names.length ? `Installed ${names.join(", ")}` : "Everything needed was already installed", "ok");
    for (const m of r.missing) toast(`Dependency ${m} is no longer on Thunderstore; skipped`, "error");
    for (const w of r.warnings || []) toast(w, "error");
    for (const n of r.notes || []) toast(n, "info");
  }
  await refreshAll();
  await loadTs(false);
  return r;
}

/// Asks what to do about pinned packages older than other packages of the profile need:
/// "downgrade" those packages, "unpin" (when every pin in the way can go), or null.
export async function pinConflictDialog(conflicts) {
  const short = (n) => n.split("-").slice(1).join("-").replaceAll("_", " ");
  const dependents = [...new Set(conflicts.map((c) => short(c.dependent)))];
  const canUnpin = conflicts.every((c) => c.canUnpin);
  return modal({
    title: "Pinned versions are in the way",
    body: [
      h("p", { class: "muted" }, `In "${S.profileName}":`),
      h(
        "ul",
        {},
        conflicts.map((c) =>
          h("li", {}, `${short(c.dependent)} ${c.dependentVersion} needs ${short(c.pinned)} ${c.needs} or later, but ${c.canUnpin ? "this profile is pinned to" : "you are pinning it to"} ${c.pin}.`),
        ),
      ),
      h(
        "p",
        { class: "muted" },
        canUnpin
          ? `Downgrade ${dependents.join(", ")} to versions that work with the pins (pinned there), or remove the pins so those packages follow their latest version.`
          : `Downgrade ${dependents.join(", ")} to versions that work with the pins; they are pinned there. Other profiles keep theirs.`,
      ),
    ],
    actions: [
      { label: "Cancel", value: null, class: "ghost" },
      ...(canUnpin ? [{ label: "Remove the pins", value: "unpin" }] : []),
      { label: `Downgrade ${dependents.length === 1 ? dependents[0] : "them"}`, value: "downgrade", class: "primary" },
    ],
  });
}

/// Makes the profile follow a package's latest version again, removing its pin.
/// Lifts the current profile's pin on a package: it follows the latest installed version,
/// and is updated with the others from then on. Nothing is installed, so nothing is said.
export async function tsUnpin(fullName) {
  if ((await attempt(() => api.tsUnpin(S.gameId, fullName, S.profileName))) === undefined) return;
  await refreshAll();
  await loadTs(false);
}

/// Lifts every pin the current profile has on a package (a profile imported from r2modman
/// comes pinned to its versions).
export async function tsUnpinAll() {
  const n = await attempt(() => api.tsUnpinAll(S.gameId, S.profileName));
  if (n === undefined) return;
  if (n) toast(`${plural(n, "package")} now follow${n === 1 ? "s" : ""} the latest installed version`, "ok");
  await refreshAll();
  await loadTs(false);
}

/// The version the current profile is pinned to for a package, if any.
export function pinnedVersion(fullName) {
  const m = (S.details?.mods || []).find((x) => x.thunderstore === fullName);
  return m ? S.profile?.mods.find((e) => e.id === m.id)?.version || null : null;
}

export const REVIEW_TEXT = {
  rejected: "This game's Thunderstore moderators rejected it for this game.",
  unreviewed: "It is waiting for this game's Thunderstore moderators to review it.",
};

// Installs a package by Owner-Name. One the game's list does not show (not submitted for this
// game, unreviewed, or rejected by its moderators) is installed only after saying so.
export async function installByName(prefill) {
  const game = S.gameId;
  const field = h("input", { type: "text", placeholder: "Owner-Name or Owner-Name@1.2.3", "aria-label": "Package", value: prefill || "" });
  const v = await modal({
    title: "Install an unlisted package",
    body: [
      h("p", { class: "muted" }, "A Thunderstore package this game's list does not show, by the name on its Thunderstore page (Owner-Name). Its dependencies are installed too."),
      field,
    ],
    actions: [
      { label: "Cancel", value: null, class: "ghost" },
      { label: "Look up", value: "go", class: "primary", focus: false },
    ],
  });
  const text = field.value.trim();
  if (v !== "go" || !text) return;
  const [name, version] = text.split("@");
  const found = await attempt(() => api.tsLookup(game, name));
  if (!found) return;
  if (found.listed) return tsInstall([text]);
  const p = found.package;
  const why = REVIEW_TEXT[found.reviewStatus] || "It is not listed for this game.";
  const ok = await modal({
    title: `${p.name.replaceAll("_", " ")} is not listed for this game`,
    body: [
      h("p", {}, `${p.fullName} ${version || p.latest}: ${p.description}`),
      h("p", { class: "banner warn" }, `${why} UMM installs it only because you ask, and it will not offer updates for it.`),
    ],
    actions: [
      { label: "Cancel", value: null, class: "ghost" },
      { label: "Install anyway", value: "go", class: "danger" },
    ],
  });
  if (ok !== "go") return;
  await tsRun("Installing...", (c) => api.tsInstallUnlisted(game, p.fullName, version, S.profileName, c));
}

/// Compares two version numbers part by part ("1.10.0" comes after "1.9.2").
export function compareVersions(a, b) {
  const pa = String(a).split(/[.\-+]/);
  const pb = String(b).split(/[.\-+]/);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
    const x = parseInt(pa[i] ?? "0", 10) || 0;
    const y = parseInt(pb[i] ?? "0", 10) || 0;
    if (x !== y) return x - y;
  }
  return 0;
}

/// Pins the current profile to another version of an installed package, older or newer;
/// other profiles keep theirs. A version older than another package of the profile needs
/// can be picked too: those packages are then downgraded, after asking.
export async function tsVersionsDialog(it) {
  const game = S.gameId;
  const versions = await attempt(() => api.tsVersions(game, it.fullName, S.profileName));
  if (!versions?.length) return;
  const current = versions.find((v) => v.installed)?.version || it.installed;
  const pinned = versions.find((v) => v.pinned)?.version || null;
  // Picking the version already pinned changes nothing; picking the one in use pins it.
  let chosen = pinned || current;
  const label = () => (chosen === pinned ? "Pinned" : `Pin to ${chosen}`);
  const refresh = () => {
    const go = $("#modal-root .modal-actions button.primary");
    if (go) {
      go.textContent = label();
      go.disabled = chosen === pinned;
    }
  };
  const rows = versions.map((v, i) => {
    const older = v.neededBy.length > 0;
    return h(
      "label",
      { class: `version-row ${older ? "blocked" : ""}` },
      h("input", {
        type: "radio",
        name: "ts-version",
        value: v.version,
        checked: v.version === chosen,
        onchange: () => {
          chosen = v.version;
          refresh();
        },
      }),
      h("span", { class: "version-num" }, v.version),
      i === 0 && h("span", { class: "chip" }, "Latest"),
      v.pinned ? h("span", { class: "chip ok" }, "Pinned") : v.installed && h("span", { class: "chip ok" }, "In use"),
      v.size && !v.stored ? h("span", { class: "muted small version-size" }, fmtBytes(v.size)) : null,
      older && h("span", { class: "muted small version-why" }, `${v.neededBy.map((n) => `${n.name} needs ${n.version} or later`).join(", ")}: picking this downgrades ${v.neededBy.length === 1 ? "it" : "them"}`),
    );
  });
  const pending = modal({
    title: `${it.name.replaceAll("_", " ")} versions`,
    body: [
      h(
        "p",
        { class: "muted" },
        `Pin "${S.profileName}" to a version. Other profiles keep theirs, and a pinned version is not updated with the others. ${pinned ? `This profile is pinned to ${pinned}.` : "This profile follows the latest installed version."}`,
      ),
      h("div", { class: "version-list", role: "radiogroup", "aria-label": "Versions" }, rows),
    ],
    actions: [
      { label: "Cancel", value: null, class: "ghost" },
      ...(pinned ? [{ label: "Follow latest", value: "follow" }] : []),
      { label: label(), value: "go", class: "primary" },
    ],
  });
  refresh();
  const v = await pending;
  if (v === "follow") return tsUnpin(it.fullName);
  if (v !== "go" || chosen === pinned) return;
  await tsRun(compareVersions(chosen, current) < 0 ? "Downgrading..." : "Pinning...", (c) =>
    api.tsInstallVersion(game, it.fullName, chosen, S.profileName, c),
  );
}

export const tsInstall = (pkgs) => tsRun("Installing...", (c) => api.tsInstall(S.gameId, pkgs, S.profileName, c));
export const tsUpdate = (names) => tsRun("Updating...", (c) => api.tsUpdate(S.gameId, names, S.profileName, c));

/// The Thunderstore tab: the game's community's packages to browse, install and update, and
/// r2modman profile codes to share or import.
export function tsTab(d) {
  const g = d.game;
  const playing = S.session.phase !== "idle" && S.session.game === g.id;
  const locked = playing || g.deployed || !!S.ts.busy;
  const q = S.ts.query;
  const p = S.ts.page;
  // Sets one search option and searches again.
  const set = (key) => (v) => {
    q[key] = v;
    loadTs(true);
  };
  const refresh = async () => {
    const fresh = await attempt(() => api.tsRefresh(g.id));
    if (fresh === false) toast("Thunderstore could not be reached; showing the last list downloaded", "error");
    loadTs(true);
  };

  const banners = storeBanners(S.ts, g, playing);
  if (p && !p.error && !p.loaderInstalled && p.loaderPackage)
    banners.push(
      storeBanner(
        `${p.loaderName} is not installed yet. It comes with the first mod you install, or install it now.`,
        h("button", { class: "primary small", disabled: locked, onclick: () => tsInstall([p.loaderPackage]) }, `Install ${p.loaderName}`),
      ),
    );
  if (p?.updates?.length)
    banners.push(
      storeBanner(
        `${plural(p.updates.length, "update")} available: ${p.updates.map((u) => u[0].split("-").slice(1).join("-")).join(", ")}`,
        h("button", { class: "small", disabled: locked, onclick: () => tsUpdate([]) }, "Update all"),
      ),
    );
  if (p?.stale) banners.push(storeBanner("Thunderstore could not be reached; this is the last list downloaded.", null, true));
  if (p?.loaderWarning)
    banners.push(
      storeBanner(
        p.loaderWarning,
        h("button", { class: "small", disabled: locked, onclick: () => installByName(p.loaderSuggestion || "") }, "Install unlisted package..."),
        true,
      ),
    );

  const row = (it) =>
    storeRow({
      image: it.icon,
      name: it.name.replaceAll("_", " "),
      site: "thunderstore.io",
      onOpen: () => attempt(() => api.openPackagePage(g.id, it.fullName)),
      by: it.owner,
      version: it.latest,
      chips: it.deprecated && h("span", { class: "chip warn" }, "Deprecated"),
      text: it.description,
      meta: [`${fmtCount(it.downloads)} downloads`, `${it.rating} likes`, it.size && fmtBytes(it.size), it.categories.join(", ")],
      dim: it.deprecated,
      details: {
        key: `ts:${it.fullName}`,
        site: "thunderstore",
        siteId: it.fullName,
        name: it.name.replaceAll("_", " "),
        page: () => api.openPackagePage(g.id, it.fullName),
        // Installed: its own details, as the Mods tab shows them.
        id: (d.mods || []).find((m) => m.thunderstore?.toLowerCase() === it.fullName.toLowerCase())?.id || null,
      },
      action: it.installed
        ? h(
            "div",
            { class: "row" },
            pinnedVersion(it.fullName)
              ? h(
                  "button",
                  {
                    class: "chip chip-button",
                    disabled: locked,
                    title: `Pinned to ${pinnedVersion(it.fullName)} in this profile. Click to follow the latest installed version instead.`,
                    onclick: () => tsUnpin(it.fullName),
                  },
                  `Pinned ${pinnedVersion(it.fullName)}`,
                )
              : it.update
              ? h("button", { class: "small", disabled: locked, onclick: () => tsUpdate([it.fullName]) }, `Update to ${it.latest}`)
              : h("span", { class: "chip ok" }, `Installed ${it.installed}`),
            h("button", { class: "ghost small", disabled: locked, title: "Install another version, older or newer", onclick: () => tsVersionsDialog(it) }, "Versions..."),
          )
        : h("button", { class: "primary small", disabled: locked, onclick: () => tsInstall([it.fullName]) }, "Install"),
    });

  return storeTab({
    header: [
      h("span", { class: "muted small" }, "r2modman profiles:"),
      h("button", { class: "link", disabled: locked, onclick: shareProfile }, `Share "${S.profileName}"...`),
      h("button", { class: "link", disabled: locked, onclick: importProfile }, "Import a profile..."),
    ],
    toolbar: [
      storeSearch("Search mods", q, () => loadTs(true), 250),
      storeSelect("Category", [["", "All categories"], ...(p?.categories || []).map((c) => [c, c])], q.category, set("category")),
      storeSelect(
        "Sort",
        [
          ["rating", "Top rated"],
          ["downloads", "Most downloaded"],
          ["updated", "Recently updated"],
          ["name", "Name"],
        ],
        q.sort,
        set("sort"),
      ),
      storeCheck("Installed", q.installedOnly, set("installedOnly")),
      h("button", { class: "ghost small", onclick: refresh, title: "Download the package list again" }, "Refresh"),
      h("button", { class: "ghost small", disabled: locked, onclick: () => installByName(""), title: "Install a Thunderstore package this game's list does not show" }, "Install unlisted package..."),
    ],
    banners,
    count: p && !p.error && `${plural(p.total, "package")} · installs into the profile "${S.profileName}" with dependencies`,
    list: storeList(p, { loading: "Loading packages... the first time can take a while for big communities.", noun: "package", retry: () => loadTs(true), row }),
    details: true,
    more: storeMore(p, () => {
      q.offset = p.items.length;
      loadTs(false, true);
    }),
  });
}
