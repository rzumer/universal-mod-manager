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
  fetchIcon(key, load).then((url) => url && tile.isConnected && tile.replaceWith(h("img", { class: cls, src: url, alt: "" })));
  return tile;
}

/// The icon under `key`, fetched by `load` the first time: its `data:` URL, or `null`.
function fetchIcon(key, load) {
  const got = icons.get(key);
  if (got !== undefined) return Promise.resolve(got);
  const pending = load()
    .catch(() => null)
    .then((url) => {
      icons.set(key, url || null);
      return url || null;
    });
  icons.set(key, pending);
  return pending;
}

const loadGameIcon = (g) => () => api.gameIcon(g.id);
/// What a game's pictures are kept by: its id, and the Steam app they come from, which a game
/// keeps its id through (switching its mod loader, removed and added again) but not its app.
export const lookKey = (g) => `${g.id}/${g.pictureApp ?? ""}`;
export const gameIcon = (g) => iconImage(`game/${lookKey(g)}`, loadGameIcon(g), g.name, "game-icon");

// ----- A game's look: its artwork behind its title, and a colour from its icon -----

const looks = new Map();

/// The game's artwork (a `data:` URL) and accent (`{ h, s }`, a hue and saturation from its
/// icon), each `null` when there is none. Asked for once.
export function gameLook(g) {
  const key = lookKey(g);
  if (!looks.has(key)) {
    looks.set(
      key,
      Promise.all([api.gameArt(g.id).catch(() => null), fetchIcon(`game/${key}`, loadGameIcon(g)).then((url) => url && accentOf(url))]).then(([art, accent]) => ({
        art: art ? blobUrl(art) : null,
        accent: accent || null,
      })),
    );
  }
  return looks.get(key);
}

/// A `data:` URL as a `blob:` one: the browser drops URLs over 2 MB, and Steam's artwork can
/// be larger (3 MB for Dead Island's, 4 MB once in base64).
function blobUrl(data) {
  const comma = data.indexOf(",");
  const type = data.slice(5, comma).split(";")[0];
  const bin = atob(data.slice(comma + 1));
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return URL.createObjectURL(new Blob([bytes], { type }));
}

/// Looks again for the artwork of games that had none (Steam may have downloaded it since).
export function forgetMissingLooks() {
  for (const [id, p] of looks)
    p.then((l) => {
      if (l.art || looks.get(id) !== p) return;
      looks.delete(id);
      // The game shown asks again at its next render.
      const main = $("#main");
      if (main?.dataset.look === id) delete main.dataset.look;
    });
}

/// The icon's most common vivid hue, with its saturation, or `null` for an icon of greys.
/// Hues are counted in 10-degree bins, each pixel by how vivid it is, so a small bright
/// detail does not win over a large coloured area, and black, white and grey count for nothing.
async function accentOf(url) {
  const img = new Image();
  img.src = url;
  try {
    await img.decode();
  } catch {
    return null;
  }
  const size = 32;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const ctx = canvas.getContext("2d", { willReadFrequently: true });
  ctx.drawImage(img, 0, 0, size, size);
  const px = ctx.getImageData(0, 0, size, size).data;
  const bins = Array.from({ length: 36 }, () => ({ w: 0, x: 0, y: 0, s: 0 }));
  let total = 0;
  for (let i = 0; i < px.length; i += 4) {
    if (px[i + 3] < 128) continue;
    const [r, g, b] = [px[i] / 255, px[i + 1] / 255, px[i + 2] / 255];
    const max = Math.max(r, g, b);
    const min = Math.min(r, g, b);
    const l = (max + min) / 2;
    const c = max - min;
    if (c < 0.08) continue;
    const s = c / (1 - Math.abs(2 * l - 1));
    let hue = max === r ? ((g - b) / c) % 6 : max === g ? (b - r) / c + 2 : (r - g) / c + 4;
    hue = (hue * 60 + 360) % 360;
    // Vivid, and neither too dark nor too light.
    const w = s * (1 - Math.abs(2 * l - 1));
    const bin = bins[Math.floor(hue / 10) % 36];
    bin.w += w;
    // Hues averaged as angles, so 355 and 5 come out as 0, not 180.
    bin.x += w * Math.cos((hue * Math.PI) / 180);
    bin.y += w * Math.sin((hue * Math.PI) / 180);
    bin.s += w * s;
    total += w;
  }
  // Each bin with its neighbours, so a hue on a bin's edge is not split in two.
  let best = -1;
  let bestW = 0;
  for (let i = 0; i < 36; i++) {
    const w = bins[(i + 35) % 36].w + bins[i].w + bins[(i + 1) % 36].w;
    if (w > bestW) [best, bestW] = [i, w];
  }
  // Too little colour to call it the icon's.
  if (best < 0 || total < size * size * 0.04) return null;
  const near = [bins[(best + 35) % 36], bins[best], bins[(best + 1) % 36]];
  const x = near.reduce((a, b) => a + b.x, 0);
  const y = near.reduce((a, b) => a + b.y, 0);
  const hue = Math.round(((Math.atan2(y, x) * 180) / Math.PI + 360) % 360);
  const sat = near.reduce((a, b) => a + b.s, 0) / bestW;
  // Saturation kept between muted and loud: the theme sets the lightness.
  return { h: hue, s: Math.round(Math.min(85, Math.max(45, sat * 100))) };
}
export const modIcon = (game, id, name) => iconImage(`mod/${game}/${id}`, () => api.modIcon(game, id), name, "mod-icon");
/// By its picture's address too: an item listed before Steam's details came (Steam not
/// reachable for a moment) gets its picture once they do.
export const workshopIcon = (item, name) => iconImage(`workshop/${item.id}/${item.previewUrl || ""}`, () => Promise.resolve(item.previewUrl || null), name, "mod-icon");

/// A profile entry's Workshop item id (`workshop:<id>`), if it names one.
export const workshopId = (id) => (id.startsWith("workshop:") ? id.slice(9) : null);
