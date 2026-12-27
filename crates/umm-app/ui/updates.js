import { api } from "./api.js";
import { plural } from "./dom.js";
import { renderMain } from "./main.js";
import { S, toast } from "./state.js";
import { gbGet } from "./tabs/gamebanana.js";
import { modioGet } from "./tabs/modio.js";
import { nexusGet } from "./tabs/nexus.js";
import { tsUpdate } from "./tabs/thunderstore.js";

// ----- Mod updates: checked for the game shown, by itself and on demand -----

/// How long a game's check stands before the game, shown, is checked again by itself.
const STALE_MS = 60 * 60 * 1000;
/// How often the game shown is looked at for that.
const TICK_MS = 5 * 60 * 1000;

/// The last check of each game: `{ busy, updating, at, map: { [mod id]: update }, obsolete }`
/// (`obsolete`: the ids of the mods GameBanana says their authors marked so), an
/// update being `{ source, to, ... }` with what its source needs to install it.
S.modUpdates = {};

/// Whether some of the game's mods come from a site UMM can check.
export const checkable = (d) => d.mods.some((m) => m.thunderstore || m.nexusUrl || m.gamebananaUrl || m.modioUrl);

/// Asks each source the game's mods come from for newer versions, at once. `quiet`: checked by
/// itself, saying nothing unless asked.
export async function checkUpdates(d, { quiet = false } = {}) {
  const game = d.game.id;
  const r = (S.modUpdates[game] ||= { map: {}, at: 0 });
  if (r.busy) return;
  r.busy = true;
  if (S.gameId === game) renderMain();
  const map = {};
  const failed = [];
  const jobs = [];
  if (d.game.thunderstore && d.mods.some((m) => m.thunderstore))
    jobs.push(
      api
        .tsSearch(game, { ...S.ts.query, text: "", installedOnly: true, offset: 0, limit: 1 })
        .then((p) => {
          for (const [full, , to] of p.updates || []) {
            const m = d.mods.find((x) => x.thunderstore === full);
            if (m) map[m.id] = { source: "thunderstore", to, full };
          }
        })
        .catch(() => failed.push("Thunderstore")),
    );
  if (d.mods.some((m) => m.nexusUrl))
    jobs.push(
      api
        .nexusUpdates(game)
        .then((us) => {
          for (const u of us)
            if (u.state === "newer") map[u.id] = { source: "nexus", to: u.newVersion, domain: u.domain, modId: u.modId, fileId: u.newFileId, name: u.name };
        })
        .catch(() => failed.push("Nexus Mods")),
    );
  if (d.mods.some((m) => m.gamebananaUrl))
    jobs.push(
      api
        .gbUpdates(game)
        .then((us) => {
          for (const u of us) if (u.state === "newer") map[u.id] = { source: "gamebanana", to: u.newVersion, modId: u.modId, fileId: u.newFileId };
          r.obsolete = us.filter((u) => u.obsolete).map((u) => u.id);
        })
        .catch(() => failed.push("GameBanana")),
    );
  if (d.mods.some((m) => m.modioUrl))
    jobs.push(
      api
        .modioUpdates(game)
        .then((us) => {
          for (const u of us) if (u.state === "newer") map[u.id] = { source: "modio", to: u.newVersion, modId: u.modId, fileId: u.newFileId };
        })
        .catch(() => failed.push("mod.io")),
    );
  await Promise.all(jobs);
  // A source that could not be asked keeps what it said last.
  for (const [id, u] of Object.entries(r.map)) if (failed.includes(SITE[u.source]) && !map[id]) map[id] = u;
  r.map = map;
  r.at = Date.now();
  r.busy = false;
  if (S.gameId === game) renderMain();
  if (quiet) return;
  const n = S.details?.game.id === game ? offeredUpdates(S.details).length : Object.keys(map).length;
  if (failed.length) toast(`Could not check ${failed.join(", ")}`, "error");
  else if (!jobs.length) toast("None of this game's mods come from a site UMM can check");
  else toast(n ? `${plural(n, "mod")} ${n === 1 ? "has an update" : "have updates"}` : "Every mod is up to date", "ok");
}

const SITE = { thunderstore: "Thunderstore", nexus: "Nexus Mods", gamebanana: "GameBanana", modio: "mod.io" };

/// The updates offered for the game shown, with the profile shown: those of the profile's mods
/// (on or off) not pinned in it, and not already at that version (updated since the check, here
/// or in a site's tab). A check covers every mod of the game, so switching profiles offers the
/// other profile's at once.
export function offeredUpdates(d) {
  const r = S.modUpdates[d.game.id];
  if (!r) return [];
  const byId = Object.fromEntries(d.mods.map((m) => [m.id, m]));
  const entries = S.profile?.mods || [];
  const inProfile = new Set(entries.map((e) => e.id));
  const pinned = new Set(entries.filter((e) => e.version).map((e) => e.id));
  return Object.entries(r.map)
    .filter(([id, u]) => inProfile.has(id) && byId[id] && byId[id].version !== u.to && !(u.source === "thunderstore" && pinned.has(id)))
    .map(([id, u]) => ({ ...u, id, name: byId[id].name }));
}

/// Installs one update, as its source does (Nexus Mods' through its website). True once done;
/// false when it failed or was called off, its update still offered.
async function install(u) {
  if (u.source === "thunderstore") return !!(await tsUpdate([u.full]));
  if (u.source === "gamebanana") return !!(await gbGet(u.modId, u.fileId));
  if (u.source === "modio") return !!(await modioGet(u.modId, u.fileId));
  return !!(await nexusGet(u.domain, u.modId, u.fileId, u.name));
}

/// Updates one mod; its update is no longer offered once done.
export async function updateOne(d, u) {
  const game = d.game.id;
  if (await install(u)) delete S.modUpdates[game]?.map[u.id];
  if (S.gameId === game) renderMain();
}

/// Checks for updates again, then updates every mod of the profile shown with one offered:
/// Thunderstore's at once, then GameBanana's, mod.io's and Nexus Mods' one by one (Nexus Mods', each on
/// its website).
export async function updateAll(d) {
  const game = d.game.id;
  const r = (S.modUpdates[game] ||= { map: {}, at: 0 });
  if (r.updating) return;
  r.updating = true;
  renderMain();
  try {
    await checkUpdates(d, { quiet: true });
    const shown = () => (S.details?.game.id === game ? S.details : d);
    const list = offeredUpdates(shown());
    const ts = list.filter((u) => u.source === "thunderstore");
    if (ts.length) await tsUpdate(ts.map((u) => u.full));
    for (const u of list.filter((u) => u.source !== "thunderstore")) {
      if (S.gameId !== game) break;
      if (await install(u)) delete r.map[u.id];
    }
    if (S.gameId === game) {
      const left = offeredUpdates(shown()).length;
      if (!list.length) toast("Every mod is up to date", "ok");
      else if (left) toast(`${plural(left, "update")} not installed`, "info");
    }
  } finally {
    r.updating = false;
    if (S.gameId === game) renderMain();
  }
}

/// Checks the game shown by itself when it has not been checked lately: as it is shown, and
/// every few minutes while it is. Not while a game is played.
export function autoCheck() {
  const d = S.details;
  if (!d || d.game.id !== S.gameId || S.session.phase !== "idle" || !checkable(d)) return;
  const r = S.modUpdates[d.game.id];
  if (r && (r.busy || r.updating || Date.now() - r.at < STALE_MS)) return;
  checkUpdates(d, { quiet: true });
}

setInterval(autoCheck, TICK_MS);
