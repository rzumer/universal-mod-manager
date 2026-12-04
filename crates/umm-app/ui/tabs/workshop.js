import { api } from "../api.js";
import { saveProfile, workshopShown } from "../data.js";
import { $, fmtBytes, h, plural, action } from "../dom.js";
import { header } from "../panel.js";
import { S, attempt, toast } from "../state.js";
import { renderMain } from "../main.js";
import { storeBanner, storeCheck, storeRow, storeSearch, storeSelect, storeTab } from "./store.js";
import { fmtCount } from "./thunderstore.js";
import { bbcode } from "../richtext.js";
import { offerWorkshopRequirements, workshopCollectionsView } from "./collections.js";

// ----- Workshop tab -----

/// Whether the Workshop items shown are not the game's: another game's, or its own from before
/// its mod loader changed the Steam app it runs as.
export const workshopStale = () => S.workshop.game !== S.gameId || S.workshop.app !== (S.details?.game.steamApp ?? null);

/// Loads the game's Workshop items (`refresh` asks Steam for their details again; `quiet`
/// keeps the list shown until the new one is there).
export async function loadWorkshop(refresh, quiet = false) {
  const game = S.gameId;
  // The same game on the same Steam app: switching its mod loader can change the app.
  const app = S.details?.game.steamApp ?? null;
  const same = S.workshop.game === game && S.workshop.app === app;
  // Another game starts on its own Workshop, as does one no longer run by a mod loader app.
  const base = same && S.workshop.base && !!S.details?.game.baseWorkshop;
  S.workshop = { ...S.workshop, game, app, base, list: quiet && same ? S.workshop.list : "loading" };
  renderMain();
  // Both Workshops' items, each marked `base` for the game a mod loader app runs.
  const list = await attempt(() => api.workshopItems(game, refresh));
  if (S.gameId !== game) return;
  // Subscriptions the user dropped were added to the profiles that had them on: the profile
  // shown is read again, so saving it does not drop them.
  if (list?.profilesChanged) S.profile = (await attempt(() => api.getProfile(game, S.profileName))) || S.profile;
  S.workshop.list = workshopMerge(game, list || { error: true, items: [] });
  renderMain();
}

/// Steam's record of the game's items, with the subscriptions made here that it does not show
/// yet; those it shows are no longer pending.
export function workshopMerge(game, list) {
  const pend = S.workshop.pending[game];
  if (!pend || !Array.isArray(list?.items)) return list;
  const items = list.items.map((i) => {
    const p = pend[i.id];
    if (p === undefined) return i;
    if (i.subscribed === !!p) {
      delete pend[i.id];
      return i;
    }
    return { ...i, subscribed: !!p };
  });
  for (const [id, p] of Object.entries(pend)) {
    if (list.items.some((i) => i.id === id)) continue;
    if (p) items.push(p);
    else delete pend[id];
  }
  return { ...list, items };
}

/// A profile entry turning on a Workshop item, of the game's own Workshop or (`base`) of the
/// game a mod loader app runs, which the entry names.
export function workshopEntry(id, base) {
  const app = base ? S.details?.game.baseApp : null;
  return { id: `workshop:${id}`, enabled: true, ...(app ? { app } : {}) };
}

/// Searches the game's Workshop (`append`: the next page, after the ones shown).
export function workshopBrowseKey(game, q) {
  return JSON.stringify([game, S.workshop.app, S.workshop.base, q.text.trim(), q.sort, q.tag]);
}

export async function loadWorkshopBrowse(append = false) {
  const game = S.gameId;
  const W = S.workshop;
  const q = W.query;
  q.page = append && W.found?.items ? W.found.page + 1 : 1;
  W.foundKey = workshopBrowseKey(game, q);
  if (!append) W.found = "loading";
  else W.more = true;
  renderMain();
  const base = W.base;
  const page = await attempt(() => api.workshopBrowse(game, q, base));
  if (S.gameId !== game || W.base !== base) return;
  W.more = false;
  if (!page) W.found = append && W.found?.items ? W.found : { error: true, items: [] };
  else if (append && W.found?.items) W.found = { ...page, items: [...W.found.items, ...page.items] };
  else W.found = page;
  renderMain();
}

/// Waits for the answer to a Workshop action from Steam's page: `ok`, `login`, `error`, or
/// `timeout` when none comes.
export const workshopWaiting = new Map();
/// Steam's reason for the last answer that was not `ok`, when it gave one.
export let workshopLastWhy = "";
export function workshopAnswer(e) {
  const key = `${e.game}/${e.action}/${e.item}`;
  if (e.why) console.warn(`Steam Workshop ${e.action} ${e.item}: ${e.why}`);
  workshopLastWhy = e.why || "";
  workshopWaiting.get(key)?.(e.result);
  workshopWaiting.delete(key);
}
export let workshopQueue = Promise.resolve();
export function workshopAct(game, action, item = "") {
  const run = workshopQueue.then(() => workshopActNow(game, action, item));
  workshopQueue = run.catch(() => {});
  return run;
}
export async function workshopActNow(game, action, item) {
  const key = `${game}/${action}/${item}`;
  const answer = new Promise((resolve) => {
    workshopWaiting.set(key, resolve);
    setTimeout(() => {
      if (workshopWaiting.get(key) === resolve) {
        workshopWaiting.delete(key);
        resolve("timeout");
      }
    }, 30000);
  });
  try {
    // The sign-in holds for every Workshop: only an item's own is the one shown.
    await api.workshopAction(game, action, item || null, action !== "status" && S.workshop.base);
  } catch (e) {
    workshopWaiting.delete(key);
    toast(String(e), "error");
    return "error";
  }
  return answer;
}

/// Whether the user is signed in to Steam (in UMM's Steam windows), asked once per game.
export async function checkSteamSignIn() {
  const W = S.workshop;
  if (W.signInChecked) return;
  W.signInChecked = true;
  const r = await workshopAct(S.gameId, "status");
  if (W.signedIn === null) W.signedIn = r === "ok" ? true : r === "login" ? false : null;
  renderMain();
}

/// Opens Steam's sign-in page in UMM's Steam Workshop window. With an item, subscribes to it
/// once the user is signed in.
export async function steamSignIn(g, item = null) {
  const W = S.workshop;
  W.afterSignIn = item ? { game: g.id, item } : null;
  const opened = await attempt(() => api.openSteamSignIn(g.id));
  if (opened === undefined) {
    W.afterSignIn = null;
    return;
  }
  toast(
    item
      ? `Sign in to Steam in the window that opened, and UMM then subscribes to ${item.title}. UMM never sees your password.`
      : "Sign in to Steam in the window that opened. UMM never sees your password.",
  );
}

/// A page shown in the Steam Workshop window: if a sign-in is awaited, whether it is done.
export async function steamWindowPage() {
  const W = S.workshop;
  const wait = W.afterSignIn;
  // Asked again unless known to be signed in: also when the first check said nothing (Steam
  // did not answer), so the prompt it left goes once the window shows a signed-in page.
  if (!wait && W.signedIn === true) return;
  const r = await workshopAct(wait ? wait.game : S.gameId, "status");
  if (r !== "ok") return;
  W.signedIn = true;
  if (wait && W.afterSignIn === wait) {
    W.afterSignIn = null;
    const g = S.games?.find((x) => x.id === wait.game);
    if (g) await workshopSubscribe(g, wait.item, true);
  }
  renderMain();
}

/// Subscribes to an item (or unsubscribes), through Steam's page with the user's session.
export async function workshopSubscribe(g, item, on) {
  const W = S.workshop;
  W.busy = { ...(W.busy || {}), [item.id]: on ? "Subscribing..." : "Unsubscribing..." };
  renderMain();
  const r = await workshopAct(g.id, on ? "subscribe" : "unsubscribe", item.id);
  delete W.busy[item.id];
  if (r === "ok") {
    item.subscribed = on;
    W.signedIn = true;
    toast(on ? `Subscribed to ${item.title}. Steam downloads it while it runs.` : `Unsubscribed from ${item.title}.`, "ok");
    // Shown at once, as Steam's record will show it once Steam notes the change (UMM hears
    // of that and reads it again).
    const pend = (W.pending[g.id] ||= {});
    pend[item.id] = on && {
      id: item.id,
      subscribed: true,
      folder: null,
      size: item.fileSize || 0,
      updatedUnix: item.timeUpdated || 0,
      updatePending: false,
      title: item.title,
      description: item.description || "",
      previewUrl: item.previewUrl || null,
      tags: item.tags || [],
      subscriptions: item.subscriptions || 0,
      favorited: item.favorited || 0,
      createdUnix: 0,
      // Shown in the view of the Workshop it is on.
      base: W.base,
    };
    if (W.game === g.id && Array.isArray(W.list?.items)) W.list = workshopMerge(g.id, W.list);
  } else if (r === "login") {
    W.signedIn = false;
    renderMain();
    await steamSignIn(g, on ? item : null);
  } else {
    const what = on ? "subscribe" : "unsubscribe";
    toast(
      r === "timeout"
        ? `Steam did not answer. Try again, or ${what} on the item's Workshop page.`
        : `Steam turned down the request${workshopLastWhy ? ` (${workshopLastWhy})` : ""}. You can ${what} on the item's Workshop page instead.`,
      "error",
      { label: "Open page", run: () => attempt(() => api.openWorkshopWindow(g.id, item.id, W.base)) },
    );
  }
  renderMain();
}

/// Adds a Workshop item to the profile shown (`on`), or removes it: not subscribed to, it is
/// subscribed to only while the profile is played. Read again from Steam's record after, so the
/// item shows in the Mods tab with its title and picture.
async function setInProfile(item, on) {
  const entries = S.profile?.mods;
  if (!entries) return;
  const id = `workshop:${item.id}`;
  const at = entries.findIndex((e) => e.id === id);
  if (on && at < 0) entries.push(workshopEntry(item.id, S.workshop.base));
  if (!on && at >= 0) entries.splice(at, 1);
  await saveProfile();
  toast(on ? `Added ${item.title || `item ${item.id}`} to ${S.profileName}: subscribed to while you play` : `Removed ${item.title || `item ${item.id}`} from ${S.profileName}`, "ok");
  if (on) await offerWorkshopRequirements([item.id]);
  await loadWorkshop(false, true);
}

/// The Steam Workshop tab: the game's Workshop to browse and subscribe from, and the items
/// subscribed to on this machine.
export function workshopTab(d) {
  const g = d.game;
  const W = S.workshop;
  const q = W.query;
  const mine = W.subscribedOnly;
  // Searched again only when the search is not the one shown (ticking Subscribed off goes
  // back to it as it was).
  const collections = W.view === "collections" && !W.base;
  if (!collections && !mine && W.foundKey !== workshopBrowseKey(g.id, q) && W.found !== "loading" && workshopShown(g)) setTimeout(() => loadWorkshopBrowse(false));
  checkSteamSignIn();
  const pend = W.pending[g.id] || {};
  const playingHere = S.session.phase !== "idle" && S.session.game === g.id;
  const open = (item) => attempt(() => api.openWorkshopWindow(g.id, item, W.base));
  // Subscribed: the items Steam has on this machine, filtered here; otherwise the Workshop.
  const search = () => (W.subscribedOnly ? renderMain() : loadWorkshopBrowse(false));
  const set = (key) => (v) => {
    q[key] = v;
    search();
  };
  const list = W.list;
  // The items of the Workshop shown: the game's own, or that of the game a mod loader app runs.
  const local = list && list !== "loading" && Array.isArray(list.items) ? list.items.filter((i) => !!i.base === !!W.base) : [];
  const p = W.found;
  const banners = [];
  if (mine && list?.stale) banners.push(storeBanner("Steam could not be reached: some titles and pictures may be missing or out of date.", null, true));
  // Items of either Workshop can be added to the profile instead of subscribed to:
  // subscribed to only while it is played.
  const inProfile = (i) => (S.profile?.mods || []).some((e) => e.id === `workshop:${i.id}`);
  const canAdd = !!S.profile;
  const subscribeButton = (i, subscribed) => {
    const busy = W.busy?.[i.id];
    const it = { ...i, title: i.title || `Item ${i.id}` };
    const addable = canAdd && !subscribed;
    const profileButton =
      addable &&
      (inProfile(i)
        ? h("button", { class: "ghost small", disabled: playingHere, onclick: () => setInProfile(it, false) }, "Remove from profile")
        : h("button", { class: "primary small", disabled: playingHere, title: "Subscribed to only while playing with this profile", onclick: () => setInProfile(it, true) }, "Add to profile"));
    const steamButton = busy
      ? h("button", { class: "small", disabled: true }, h("span", { class: "spinner" }), busy)
      : subscribed
        ? h("button", { class: "ghost small", onclick: () => workshopSubscribe(g, it, false) }, "Unsubscribe")
        : h("button", { class: addable ? "ghost small" : "primary small", title: "Subscribed on Steam", onclick: () => workshopSubscribe(g, it, true) }, "Subscribe");
    return profileButton ? h("div", { class: "row" }, profileButton, steamButton) : steamButton;
  };
  // Subscribed: as just changed here, else as Steam's record says now (it lists every item
  // subscribed to), else as when the page was fetched.
  const recorded = list && list !== "loading" && Array.isArray(list.items) ? new Set(list.items.filter((i) => i.subscribed).map((i) => i.id)) : null;
  const found = (i) => {
    const subscribed = pend[i.id] !== undefined ? !!pend[i.id] : recorded ? recorded.has(i.id) : i.subscribed;
    return storeRow({
      image: i.previewUrl,
      name: i.title || `Item ${i.id}`,
      site: "Steam",
      onOpen: () => open(i.id),
      by: i.author,
      chips: [
        subscribed && h("span", { class: "chip ok" }, "Subscribed"),
        !subscribed && canAdd && inProfile(i) && h("span", { class: "chip ok", title: "Subscribed to only while playing with this profile" }, "In profile"),
      ],
      text: bbcode(i.description, { inline: true, max: 200 }),
      meta: [`${fmtCount(i.subscriptions)} subscribers`, i.fileSize ? fmtBytes(i.fileSize) : null, i.timeUpdated ? `updated ${new Date(i.timeUpdated * 1000).toLocaleDateString()}` : null, i.tags.slice(0, 4).join(", ")],
      action: subscribeButton(i, subscribed),
    });
  };
  const here = (i) =>
    storeRow({
      image: i.previewUrl,
      name: i.title || `Item ${i.id}`,
      site: "Steam",
      onOpen: () => open(i.id),
      chips: [
        !i.subscribed && (i.added ? h("span", { class: "chip ok", title: "Added in UMM: subscribed to only while playing with a profile that has it" }, "Added in UMM") : h("span", { class: "chip" }, "Not subscribed")),
        // The game downloads its own (Steam's older Workshop): nothing to warn of here.
        i.subscribed && list.gameDownloads && h("span", { class: "chip ok" }, "Subscribed"),
        i.subscribed && !i.folder && !list.gameDownloads && h("span", { class: "chip warn", title: "Steam has not downloaded it yet; it does while it runs" }, "Not downloaded"),
        i.updatePending && h("span", { class: "chip", title: "Steam has a newer version, which it downloads on its own" }, "Update pending"),
        !i.title && h("span", { class: "chip warn", title: "Steam does not show it: removed from the Workshop, or private" }, "Unavailable"),
      ],
      text: bbcode(i.description, { inline: true, max: 200 }),
      meta: [i.subscriptions ? `${fmtCount(i.subscriptions)} subscribers` : null, i.size ? fmtBytes(i.size) : null, i.updatedUnix ? `updated ${new Date(i.updatedUnix * 1000).toLocaleDateString()}` : null, i.tags.slice(0, 4).join(", ")],
      dim: !i.subscribed && !i.added,
      action: h(
        "div",
        { class: "row" },
        i.folder && h("button", { class: "ghost small", title: i.folder, onclick: () => attempt(() => api.openFolder(i.folder)) }, "Open folder"),
        subscribeButton(i, i.subscribed),
      ),
    });
  const text = q.text.trim().toLowerCase();
  // Sorted as the Workshop sorts, from what Steam says of each item.
  const by = { trend: "subscriptions", subscribers: "subscriptions", rating: "favorited", recent: "createdUnix", updated: "updatedUnix" }[q.sort] || "subscriptions";
  const shown = local
    .filter((i) => (!text || (i.title || i.id).toLowerCase().includes(text) || i.tags.some((t) => t.toLowerCase().includes(text))) && (!q.tag || i.tags.includes(q.tag)))
    .sort((a, b) => (b[by] || 0) - (a[by] || 0) || (a.title || a.id).localeCompare(b.title || b.id));
  const tags = mine ? [...new Set([...local.flatMap((i) => i.tags), ...(q.tag ? [q.tag] : [])])].sort() : p?.tags || [];
  const subscribedCount = local.filter((i) => i.subscribed).length;
  // Run by a mod loader app: its Workshop (`g.setup` names it) or the game's (`g.name`).
  const base = g.baseWorkshop && W.base;
  const control = base
    ? `Steam keeps them; ${g.setup} can load them too.`
    : g.workshop === "profile"
      ? "Add them to a profile in the Mods tab to turn them on or off with it."
      : "The game loads them through Steam; they show in the Mods tab too.";
  const which =
    g.baseWorkshop &&
    h(
      "div",
      { class: "seg", role: "group", "aria-label": "Workshop" },
      [
        [false, g.setup],
        [true, g.name],
      ].map(([b, label]) =>
        h(
          "button",
          {
            class: W.base === b ? "on" : "",
            "aria-pressed": String(W.base === b),
            onclick: () => {
              if (W.base === b) return;
              W.base = b;
              W.found = null;
              W.foundKey = null;
              loadWorkshop(false);
            },
          },
          `${label}'s Workshop`,
        ),
      ),
    );
  // Items, or collections of them (of the game's own Workshop).
  const view =
    !W.base &&
    h(
      "div",
      { class: "seg", role: "group", "aria-label": "Show" },
      [
        ["items", "Items"],
        ["collections", "Collections"],
      ].map(([v, label]) =>
        h(
          "button",
          {
            class: W.view === v ? "on" : "",
            "aria-pressed": String(W.view === v),
            onclick: () => {
              if (W.view === v) return;
              W.view = v;
              renderMain();
            },
          },
          label,
        ),
      ),
    );
  const header = [
    view,
    which,
    h("span", { class: "muted small" }, `${W.signedIn === true ? "Signed in to Steam. " : ""}${list?.gameDownloads ? "The game downloads what you subscribe to when it starts." : "Steam downloads what you subscribe to while it runs."}`),
    // Browsing needs no sign-in; subscribing does, and asks for it then too.
    W.signedIn !== true && h("button", { class: "link", onclick: () => steamSignIn(g) }, "Sign in to Steam"),
    h("button", { class: "link", onclick: () => attempt(() => api.openWorkshopPage(g.id, null, W.base)) }, "Open in the Steam client"),
  ];
  if (collections) return workshopCollectionsView(g, header, playingHere);
  return storeTab({
    header,
    toolbar: [
      storeSearch("Search mods", q, search, mine ? 150 : 400),
        storeSelect(
          "Sort",
          [
            ["trend", "Most popular"],
            ["subscribers", "Most subscribed"],
            ["rating", "Top rated"],
            ["recent", "Most recent"],
            ["updated", "Recently updated"],
          ],
          q.sort,
          set("sort"),
        ),
      storeSelect("Tag", [["", "All tags"], ...tags.map((t) => [t, t])], q.tag, set("tag")),
      storeCheck("Subscribed", mine, (v) => {
        W.subscribedOnly = v;
        renderMain();
      }),
      h(
        "button",
        {
          class: "ghost small",
          disabled: list === "loading" || p === "loading",
          title: "Search the Workshop again, and read Steam's record of the items here",
          onclick: () => {
            loadWorkshop(true);
            if (!W.subscribedOnly) loadWorkshopBrowse(false);
          },
        },
        "Refresh",
      ),
    ],
    banners,
    count: mine
      ? list === "loading"
        ? "Reading Steam's Workshop items..."
        : list?.error
          ? "Could not read the game's Workshop items."
          : local.length
            ? `${plural(subscribedCount, "subscribed item")}${shown.length !== local.length ? ` · ${shown.length} shown` : ""}. ${control}`
            : "No Workshop items for this game on this machine yet. Untick Subscribed to browse the Workshop."
      : p === "loading"
        ? "Searching the Workshop..."
        : p?.error
          ? "The Steam Workshop could not be reached."
          : p
            ? `${fmtCount(p.total)} item${p.total === 1 ? "" : "s"}${q.text.trim() ? ` matching "${q.text.trim()}"` : ""}`
            : null,
    list: h("div", { class: "ts-list" }, mine ? shown.map(here) : (p && p !== "loading" ? p.items : []).map(found)),
    more:
      !mine && p && p !== "loading" && !p.error && p.page < p.totalPages
        ? h("div", { class: "ts-more" }, h("button", { class: "ghost", disabled: W.more, onclick: () => loadWorkshopBrowse(true) }, W.more ? "Loading..." : "Show more"))
        : null,
  });
}
