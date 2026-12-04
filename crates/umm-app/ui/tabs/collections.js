import { api } from "../api.js";
import { refreshAll } from "../data.js";
import { $, fmtBytes, h, icon, plural } from "../dom.js";
import { modal } from "../modals.js";
import { S, attempt, toast } from "../state.js";
import { renderMain } from "../main.js";
import { storeBanner, storeList, storeMore, storePage, storeRow, storeSearch, storeSelect, storeTab, collectionsBack, collectionLoading } from "./store.js";
import { fmtCount } from "./thunderstore.js";
import { bbcode } from "../richtext.js";

// ----- Workshop collections -----

/// After Workshop items (`items`, ids) were added to the profile `profile`: offers to add
/// what they require that it does not have on. Steam's page of each item says, read once for
/// each version of it.
export async function offerWorkshopRequirements(items, profile = S.profileName) {
  const game = S.gameId;
  if (!items.length) return;
  const r = await attempt(() => api.workshopRequirements(game, profile, items));
  if (!r || S.gameId !== game) return;
  const addable = r.items.filter((i) => ["off", "subscribed", "missing"].includes(i.state));
  const cannot = r.items.filter((i) => i.state === "gone" || i.state === "otherGame");
  if (r.partial) toast("Steam did not say what every item requires; some may be missing. Try again later.", "info");
  if (!addable.length && !cannot.length) return;
  const name = (i) => i.title || `item ${i.id}`;
  const row = (i) =>
    h(
      "li",
      {},
      h("strong", {}, name(i)),
      h("span", { class: "muted small" }, ` required by ${i.by.join(", ")}`),
      i.state === "gone" && h("span", { class: "muted small" }, " · no longer on the Workshop"),
      i.state === "otherGame" && h("span", { class: "muted small" }, " · on another game's Workshop"),
    );
  const go = await modal({
    title: addable.length ? `Add ${plural(addable.length, "required item")}?` : "Required items UMM cannot add",
    body: [
      addable.length > 0 && h("p", {}, `These items are required by what was just added, and are not on in ${profile}:`),
      addable.length > 0 && h("ul", { class: "plain-list" }, addable.map(row)),
      cannot.length > 0 && h("p", { class: "muted" }, "Also required, but UMM cannot add them:"),
      cannot.length > 0 && h("ul", { class: "plain-list" }, cannot.map(row)),
    ],
    actions: addable.length
      ? [
          { label: "Not now", value: null, class: "ghost" },
          { label: `Add ${plural(addable.length, "item")}`, value: "add", class: "primary", focus: true },
        ]
      : [{ label: "OK", value: null, class: "primary", focus: true }],
  });
  if (go !== "add") return;
  const prof = await attempt(() => api.getProfile(game, profile));
  if (!prof) return;
  for (const i of addable) {
    const entry = prof.mods.find((e) => e.id === `workshop:${i.id}`);
    if (entry) entry.enabled = true;
    else prof.mods.push({ id: `workshop:${i.id}`, enabled: true, ...(i.app ? { app: i.app } : {}) });
  }
  if ((await attempt(() => api.saveProfile(game, prof))) === undefined) return;
  toast(`Added ${plural(addable.length, "required item")} to ${profile}: subscribed to while you play`, "ok");
  await refreshAll();
}

/// Whether text typed in the collections search is a collection's link or id, to open.
const isCollectionLink = (t) => /^\d{5,}$/.test(t) || /steamcommunity\.com\/.*[?&]id=\d+/.test(t);

/// Loads a page of the game's Workshop collections (the next one with `append`). A
/// collection's link or id typed into the search opens it instead.
export async function loadWorkshopCollections(append = false) {
  const game = S.gameId;
  const W = S.workshop;
  const q = W.cquery;
  const text = q.text.trim();
  if (isCollectionLink(text)) {
    q.text = "";
    return openWorkshopCollection(text);
  }
  q.page = append && W.cfound?.items ? W.cfound.page + 1 : 1;
  W.cfoundKey = JSON.stringify([game, W.app, text, q.sort]);
  if (!append) W.cfound = null;
  renderMain();
  const p = await attempt(() => api.workshopBrowse(game, { text, sort: q.sort, tag: "", page: q.page }, false, true));
  if (S.gameId !== game) return;
  W.cfound = storePage(W.cfound, p, append);
  renderMain();
}

/// Opens a collection (its id or link) as a checklist against the profile shown.
export async function openWorkshopCollection(collection) {
  const W = S.workshop;
  W.open = { game: S.gameId, collection, data: null, error: false };
  renderMain();
  await reloadWorkshopCollection();
}

/// Checks the open collection against the profile again, showing the old checklist until the
/// new one arrives.
export async function reloadWorkshopCollection() {
  const W = S.workshop;
  const o = W.open;
  if (!o) return;
  const data = await attempt(() => api.workshopCollection(o.game, S.profileName, o.collection));
  if (W.open !== o) return;
  if (data) {
    o.data = data;
    o.profile = S.profileName;
  } else if (!o.data) o.error = true;
  if (S.tab === "workshop") renderMain();
}

/// What adding a collection did, in a sentence.
function addedText(r, where) {
  const parts = [r.added && `${plural(r.added, "item")} added`, r.turnedOn && `${r.turnedOn} turned on`, r.skipped && `${r.skipped} left out (removed, private or another game's)`].filter(Boolean);
  return `${where}: ${parts.length ? parts.join(", ") : "nothing to add"}. Each is subscribed to while you play it.`;
}

/// Adds the open collection's items to the profile shown.
async function addCollection(c) {
  const r = await attempt(() => api.addWorkshopCollection(S.gameId, S.profileName, c.id));
  if (!r) return;
  toast(addedText(r, `${c.title} in ${S.profileName}`), "ok");
  await refreshAll();
  await offerWorkshopRequirements(collectionItems(c));
  await reloadWorkshopCollection();
}

/// The ids of a collection's items that a profile can have.
const collectionItems = (c) => c.items.filter((i) => i.state !== "gone" && i.state !== "otherGame").map((i) => i.id);

/// A new profile with the open collection's items, then shown.
async function newProfileFromCollection(c) {
  const taken = new Set((S.details?.profiles || []).map((p) => p.toLowerCase()));
  const input = h("input", { type: "text", value: c.title.slice(0, 60), "aria-label": "Name" });
  const hint = h("span", { class: "field-hint", hidden: true }, "A profile has this name already.");
  const done = modal({
    title: "New profile from this collection",
    body: [
      h("label", { class: "field" }, h("span", {}, "Name"), input, hint),
      h("p", { class: "muted small" }, `The profile has the collection's ${plural(c.items.filter((i) => i.state !== "gone" && i.state !== "otherGame").length, "item")} and nothing else. Each is subscribed to while you play it.`),
    ],
    actions: [
      { label: "Cancel", value: null, class: "ghost" },
      { label: "Create", value: "create", class: "primary" },
    ],
  });
  const create = $("#modal-root .primary");
  const check = () => {
    const name = input.value.trim();
    const clash = taken.has(name.toLowerCase());
    hint.hidden = !clash;
    create.disabled = !name || clash;
  };
  check();
  input.addEventListener("input", check);
  input.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !create.disabled) create.click();
  });
  setTimeout(() => input.select());
  if ((await done) !== "create") return;
  const name = input.value.trim();
  const r = await attempt(() => api.newProfileFromCollection(S.gameId, name, c.id));
  if (!r) return;
  toast(addedText(r, `New profile ${name}`), "ok");
  S.profileName = name;
  await refreshAll();
  await offerWorkshopRequirements(collectionItems(c), name);
  await reloadWorkshopCollection();
}

/// Removes the items the open collection no longer holds from the profile shown.
async function removeDropped(c) {
  const n = await attempt(() => api.removeCollectionDropped(S.gameId, S.profileName, c.id));
  if (n === undefined) return;
  toast(`Removed ${plural(n, "item")} from ${S.profileName}`, "ok");
  await refreshAll();
  await reloadWorkshopCollection();
}

/// How each state of an item shows.
const STATE = {
  on: ["chip ok", "In profile"],
  off: ["chip", "In profile, off"],
  subscribed: ["chip", "Subscribed, not in profile"],
  missing: [null, null],
  gone: ["chip warn", "Removed or private"],
  otherGame: ["chip warn", "Another game's"],
};

/// The Workshop tab's collections: a search over the game's collections, or the one open as a
/// checklist.
export function workshopCollectionsView(g, header, playing) {
  const W = S.workshop;
  if (W.open && W.open.game === g.id) return workshopCollectionChecklist(g, header, playing);
  const q = W.cquery;
  // Searched again only when the search is not the one shown.
  if (W.cfoundKey !== JSON.stringify([g.id, W.app, q.text.trim(), q.sort]) && !isCollectionLink(q.text.trim())) setTimeout(() => loadWorkshopCollections(false));
  const p = W.cfound;
  const open = (id) => attempt(() => api.openWorkshopWindow(g.id, id, false));
  const row = (c) =>
    storeRow({
      image: c.previewUrl,
      name: c.title || `Collection ${c.id}`,
      site: "Steam",
      onOpen: () => open(c.id),
      by: c.author,
      text: bbcode(c.description, { inline: true, max: 200 }),
      meta: [plural(c.children, "item"), c.favorited ? `${fmtCount(c.favorited)} favorites` : null, c.timeUpdated ? `updated ${new Date(c.timeUpdated * 1000).toLocaleDateString()}` : null],
      action: h("button", { class: "small", onclick: () => openWorkshopCollection(c.id) }, "List items..."),
    });
  return storeTab({
    header,
    toolbar: [
      storeSearch("Search collections, or paste a collection link", q, () => loadWorkshopCollections(false), 400),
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
        (v) => {
          q.sort = v;
          loadWorkshopCollections(false);
        },
      ),
      h("button", { class: "ghost small", onclick: () => loadWorkshopCollections(false), title: "Search again" }, "Refresh"),
    ],
    banners: [],
    count: p && !p.error && `${fmtCount(p.total)} collection${p.total === 1 ? "" : "s"} · a collection's items are added to the profile "${S.profileName}", subscribed to while you play it`,
    list: storeList(p, { loading: "Searching the Workshop's collections...", noun: "collection", retry: () => loadWorkshopCollections(false), row }),
    more: p && !p.error && p.page < p.totalPages ? storeMore(p, () => loadWorkshopCollections(true)) : null,
  });
}

/// A collection as a checklist of its items against the profile shown, with what adding it
/// does, and what changed since the profile last added it.
function workshopCollectionChecklist(g, header, playing) {
  const W = S.workshop;
  const o = W.open;
  // Another profile shown: checked against it.
  if (o.data && o.profile !== S.profileName) setTimeout(reloadWorkshopCollection);
  const back = collectionsBack(() => {
    W.open = null;
    renderMain();
  });
  const c = o.data;
  if (!c) return collectionLoading(header, back, o, reloadWorkshopCollection);
  const addable = c.items.filter((i) => ["off", "subscribed", "missing"].includes(i.state));
  const have = c.items.filter((i) => i.state === "on").length;
  const fresh = c.items.filter((i) => i.new);
  const banners = [];
  if (c.partial) banners.push(storeBanner("Steam answered only in part: some titles may be missing.", null, true));
  if (c.addedBefore && fresh.length) banners.push(storeBanner(`${plural(fresh.length, "item")} added to the collection since ${S.profileName} last added it: ${fresh.map((i) => i.title || i.id).join(", ")}`, null));
  if (c.dropped.length)
    banners.push(
      storeBanner(
        `No longer in the collection, still in ${S.profileName}: ${c.dropped.map((i) => i.title || i.id).join(", ")}`,
        h("button", { class: "small", disabled: playing, onclick: () => removeDropped(c) }, c.dropped.length === 1 ? "Remove it" : `Remove ${c.dropped.length}`),
      ),
    );
  const row = (i) => {
    const [cls, label] = STATE[i.state] || [];
    return storeRow({
      image: i.previewUrl,
      name: i.title || `Item ${i.id}`,
      site: "Steam",
      onOpen: () => attempt(() => api.openWorkshopWindow(g.id, i.id, false)),
      chips: [cls && h("span", { class: cls }, label), i.new && c.addedBefore && h("span", { class: "chip" }, "New")],
      text: bbcode(i.description, { inline: true, max: 160 }),
      meta: [i.subscriptions ? `${fmtCount(i.subscriptions)} subscribers` : null, i.fileSize ? fmtBytes(i.fileSize) : null],
      dim: i.state === "on" || i.state === "gone" || i.state === "otherGame",
    });
  };
  return storeTab({
    header,
    toolbar: [
      back,
      h("strong", { class: "collection-name" }, c.title || `Collection ${c.id}`),
      h("button", { class: "link", onclick: () => attempt(() => api.openWorkshopWindow(g.id, c.id, false)) }, "Open on Steam", icon("external")),
      h("span", { class: "spacer" }),
      h("button", { class: "ghost small", onclick: () => reloadWorkshopCollection(), title: "List the collection and check the profile again" }, "Refresh"),
      h("button", { class: "small", disabled: playing, onclick: () => newProfileFromCollection(c) }, "New profile..."),
      h(
        "button",
        { class: "primary small", disabled: playing || !addable.length, onclick: () => addCollection(c) },
        addable.length ? `Add ${plural(addable.length, "item")} to ${S.profileName}` : `All in ${S.profileName}`,
      ),
    ],
    banners,
    count: `${have} of ${plural(c.items.length, "item")} in ${S.profileName} · added items are subscribed to only while you play it, with the items they require if you choose`,
    list: h("div", { class: "ts-list" }, c.items.map(row)),
  });
}
