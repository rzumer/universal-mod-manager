import { $, h, icon, action } from "../dom.js";
import { banner } from "../modals.js";
import { header, tabs } from "../panel.js";
import { S, attempt } from "../state.js";
import { renderMain } from "../main.js";
import { siteDetailsButton, siteDetailsPanel, siteShownKey, showSiteMod } from "./moddetails.js";

// ----- Store tabs (Thunderstore, Nexus Mods): the parts they share -----
//
// Each store tab is a search over a remote list, rows with an install or update button, and
// banners above. These build the common parts; each tab supplies what is its own.

export let storeSearchTimer = null;

/// A search box that calls `onSearch` once typing pauses, keeping the caret at the end of
/// the box when the tab is drawn again.
export function storeSearch(placeholder, query, onSearch, delay = 300) {
  const box = h("input", { type: "search", placeholder, "aria-label": placeholder, value: query.text, "data-store-search": "" });
  box.addEventListener("input", () => {
    query.text = box.value;
    clearTimeout(storeSearchTimer);
    storeSearchTimer = setTimeout(async () => {
      await onSearch();
      const again = $("[data-store-search]");
      if (again) {
        again.focus();
        again.setSelectionRange(again.value.length, again.value.length);
      }
    }, delay);
  });
  return box;
}

/// A drop-down of `[value, label]` options, calling `onChange` with the value picked.
export function storeSelect(label, options, value, onChange) {
  const el = h("select", { "aria-label": label }, options.map(([v, l]) => h("option", { value: v, selected: v === value }, l)));
  el.addEventListener("change", () => onChange(el.value));
  return el;
}

/// A checkbox with its label, calling `onChange` with its state.
export function storeCheck(label, checked, onChange) {
  const el = h("input", { type: "checkbox", checked });
  el.addEventListener("change", () => onChange(el.checked));
  return h("label", { class: "check inline" }, el, label);
}

/// The banners every store tab shows: what it is doing now, and that installs wait while
/// mods are deployed.
export function storeBanners(state, g, playing) {
  return [
    state.busy && h("div", { class: "ts-banner live" }, h("span", { class: "spinner" }), state.busy.message),
    (g.deployed || playing) && h("div", { class: "ts-banner warn" }, "Mods are deployed; installing and updating wait until the game folder is restored."),
  ].filter(Boolean);
}

/// A banner with a message and, when given, a button.
export function storeBanner(text, button, warn = false) {
  return h("div", { class: `ts-banner ${warn ? "warn" : ""}` }, h("span", {}, text), button || null);
}

/// The list of a store tab: loading, failed (with a retry), empty, or its rows.
export function storeList(page, { loading, noun, retry, row }) {
  if (!page) return h("div", { class: "loading" }, h("span", { class: "spinner" }), loading);
  if (page.error) return h("p", { class: "muted" }, `The ${noun} list could not be loaded.`, " ", h("button", { class: "link", onclick: retry }, "Try again"));
  if (!page.items.length) return h("p", { class: "muted" }, `No ${noun}s match.`);
  return h("div", { class: "ts-list" }, page.items.map(row));
}

/// One package or mod in a store list: its picture, its name (opening its page), who made
/// it and which version, what it is, its numbers, and what can be done with it. With
/// `details` (the mod, as `showSiteMod` takes it), a button and a click on the row show its
/// details beside the list.
export function storeRow({ image, imageClass = "", name, site, onOpen, by, version, chips = [], text, meta, action, dim = false, details = null }) {
  const shown = details && siteShownKey(details.key);
  return h(
    "div",
    {
      class: `ts-row ${dim ? "deprecated" : ""} ${details ? "clickable" : ""} ${shown ? "selected" : ""}`,
      onclick: details
        ? (ev) => {
            if (ev.target.closest("button, a, input, label, select")) return;
            showSiteMod(details);
          }
        : null,
    },
    image ? h("img", { class: `ts-icon ${imageClass}`, src: image, alt: "", loading: "lazy" }) : h("div", { class: `ts-icon ${imageClass}` }),
    h(
      "div",
      { class: "ts-main" },
      h(
        "div",
        { class: "ts-title" },
        h("button", { class: "link ts-name", title: `Open its page on ${site}`, onclick: onOpen }, name, icon("external")),
        // One span: in this flexbox, a span's leading space would be dropped.
        (by || version) && h("span", { class: "muted" }, [by && `by ${by}`, version].filter(Boolean).join(" · ")),
        chips,
      ),
      h("div", { class: "ts-desc" }, text),
      h("div", { class: "ts-meta muted" }, meta.filter(Boolean).join(" · ")),
    ),
    action,
    details && siteDetailsButton({ image, by, version, ...details }),
  );
}

/// "Show more", when the list has more than it shows.
export function storeMore(page, onMore) {
  if (!page || page.error || page.items.length >= page.total) return null;
  return h("div", { class: "ts-more" }, h("button", { class: "ghost", onclick: onMore }, "Show more"));
}

/// A store tab's panel: a header line, the toolbar, banners, a count line, the list, and
/// "Show more". With `details`, beside the list, the details of the mod picked in it (see
/// `storeRow`).
export function storeTab({ header, toolbar, banners, count, list, more, details = false }) {
  const panel = details && siteDetailsPanel();
  return h(
    "section",
    { class: "panel" },
    h("div", { class: "ts-share" }, header),
    h("div", { class: "ts-toolbar" }, toolbar),
    banners,
    count && h("p", { class: "muted small" }, count),
    h("div", { class: `mods-split ${panel ? "with-details" : ""}` }, h("div", { class: "mods-col" }, list, more), panel),
  );
}

/// Runs an install or update with its progress at the top of the store tab.
export async function storeRun(state, title, call, after = null) {
  state.busy = { message: title };
  renderMain();
  const r = await attempt(call);
  // What follows (reading the mods again) shows as part of it, so the tab does not look done
  // before the Mods tab is.
  if (after) {
    state.busy.message = "Updating the mod list";
    renderMain();
    await after(r);
  }
  state.busy = null;
  return r;
}

/// Shows a store's install progress in its busy banner.
export function storeProgress(state, e) {
  if (state.busy && e.game === S.gameId) {
    state.busy.message = e.message;
    const b = $(".ts-banner.live");
    if (b) b.lastChild.textContent = e.message;
  }
}

/// A page of results, after the ones shown when `append` (Show more).
export function storePage(old, page, append) {
  if (!page) return { error: true, items: [], total: 0, categories: [], updates: [] };
  if (append && old && !old.error) return { ...page, items: [...old.items, ...page.items] };
  return page;
}

// ----- Finding the game on a mod site (Nexus Mods, GameBanana) -----

/// Searches the site for games by `name` with `find`, the results going in `state.picker`.
export async function storeFindGames(state, find, name) {
  const game = S.gameId;
  state.picker = { name, results: null };
  renderMain();
  const r = await attempt(() => find(name));
  if (S.gameId === game && state.picker) {
    state.picker.results = r || [];
    renderMain();
  }
}

/// The tab while its game on the site (`site`) is not known: being looked up (`found`
/// unset), or the site not reached (`retry` tries again). `null` once it is known.
export function storeGameLookup(site, found, retry) {
  if (!found) return h("section", { class: "panel" }, h("div", { class: "loading" }, h("span", { class: "spinner" }), `Looking for this game on ${site}...`));
  if (found.error) return h("section", { class: "panel" }, h("p", { class: "muted" }, `${site} could not be reached.`, " ", h("button", { class: "link", onclick: retry }, "Try again")));
  return null;
}

/// Asks which game `g` is on the site (`site`), when it was not found by its name: a search
/// (`search(name)`), and the games found (`state.picker`), each shown by `describe(r)` and
/// picked with `use(r)`.
export function storeGamePicker(g, { site, state, search, describe, use }) {
  const P = state.picker || { name: g.name, results: null };
  const field = h("input", { type: "search", value: P.name, placeholder: "Game name", "aria-label": `Game name on ${site}` });
  field.addEventListener("keydown", (e) => e.key === "Enter" && search(field.value));
  return h(
    "section",
    { class: "panel" },
    h("h2", {}, `Which game is this on ${site}?`),
    h("p", { class: "muted" }, `UMM did not find "${g.name}" on ${site} by its name. Search for it and pick it; UMM saves the choice in this game's game.toml.`),
    h("div", { class: "ts-toolbar" }, field, h("button", { onclick: () => search(field.value) }, "Search")),
    P.results === null
      ? h("div", { class: "loading" }, h("span", { class: "spinner" }), "Searching...")
      : P.results.length
        ? h(
            "ul",
            { class: "nexus-games" },
            P.results.map((r) => h("li", {}, describe(r), h("button", { class: "small", onclick: () => use(r) }, "Use this game"))),
          )
        : h("p", { class: "muted" }, "No games found by that name."),
  );
}

// ----- Collections (Nexus Mods, Steam Workshop) -----

/// The button back from a collection to the list of them.
export function collectionsBack(onclick, disabled = false) {
  return h("button", { class: "ghost small", disabled, onclick }, "← Collections");
}

/// A collection's checklist while it loads (`open.data` unset), or when it could not be
/// loaded (`open.error`; `retry` tries again).
export function collectionLoading(header, back, open, retry) {
  return storeTab({
    header,
    toolbar: [back],
    banners: [],
    list: open.error
      ? h("p", { class: "muted" }, "The collection could not be loaded.", " ", h("button", { class: "link", onclick: () => ((open.error = false), renderMain(), retry()) }, "Try again"))
      : h("div", { class: "loading" }, h("span", { class: "spinner" }), "Loading the collection..."),
  });
}
