import { api } from "./api.js";
import { $, h, icon } from "./dom.js";

// ----- Icons -----

/// Icons fetched so far, by `game/<id>` or `mod/<game>/<id>`: a `data:` URL, `null` for none,
/// or the pending fetch.
export const icons = new Map();

/// Asks again for the icons that were not there (a game installed since, a mod's picture
/// fetched when Nexus Mods was unreachable).
export function forgetMissingIcons() {
  for (const [k, v] of icons) if (v === null) icons.delete(k);
}

/// An icon fetched once by `load`: shown as soon as it is known, with a tile of `name`'s
/// first letter standing in while it loads, and when there is none.
export function iconImage(key, load, name, cls) {
  const got = icons.get(key);
  if (typeof got === "string") return h("img", { class: cls, src: got, alt: "" });
  const tile = h("span", { class: `${cls} icon-tile`, "aria-hidden": "true" }, (name || "?").trim().charAt(0).toUpperCase());
  if (got === null) return tile;
  let pending = got;
  if (!pending) {
    pending = load()
      .catch(() => null)
      .then((url) => {
        icons.set(key, url || null);
        return url || null;
      });
    icons.set(key, pending);
  }
  pending.then((url) => url && tile.isConnected && tile.replaceWith(h("img", { class: cls, src: url, alt: "" })));
  return tile;
}

export const gameIcon = (g) => iconImage(`game/${g.id}`, () => api.gameIcon(g.id), g.name, "game-icon");
export const modIcon = (game, id, name) => iconImage(`mod/${game}/${id}`, () => api.modIcon(game, id), name, "mod-icon");
export const workshopIcon = (item, name) => iconImage(`workshop/${item.id}`, () => Promise.resolve(item.previewUrl || null), name, "mod-icon");

/// A profile entry's Workshop item id (`workshop:<id>`), if it names one.
export const workshopId = (id) => (id.startsWith("workshop:") ? id.slice(9) : null);
