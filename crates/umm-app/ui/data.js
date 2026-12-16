import { api } from "./api.js";
import { launch } from "./session.js";
import { $, h } from "./dom.js";
import { forgetMissingIcons, forgetMissingLooks } from "./icons.js";
import { renderSidebar } from "./sidebar.js";
import { modal } from "./modals.js";
import { tabs } from "./panel.js";
import { S, attempt } from "./state.js";
import { loadConfigs } from "./tabs/configs.js";
import { loadGb } from "./tabs/gamebanana.js";
import { loadModio } from "./tabs/modio.js";
import { forgetDetails } from "./tabs/moddetails.js";
import { renderMain } from "./main.js";
import { loadActions } from "./tabs/actions.js";
import { loadNexus } from "./tabs/nexus.js";
import { loadTs, tsInstall } from "./tabs/thunderstore.js";
import { loadWorkshop, workshopStale } from "./tabs/workshop.js";

// ---------- data loading ----------

/// Reloads UMM's window (and so the game definitions), coming back to the game, profile and
/// tab shown.
export function reloadDefinitions() {
  try {
    sessionStorage.setItem("umm-view", JSON.stringify({ game: S.gameId, profile: S.profileName, tab: S.tab }));
  } catch {}
  location.reload();
}

export async function loadGames() {
  S.games = (await attempt(api.listGames)) || [];
  // What was shown before "Reload game definitions", if the game is still there.
  let kept = null;
  try {
    kept = JSON.parse(sessionStorage.getItem("umm-view") || "null");
    sessionStorage.removeItem("umm-view");
  } catch {}
  if (kept && S.games.some((g) => g.id === kept.game)) {
    S.gameId = kept.game;
    if (kept.profile) S.profileName = kept.profile;
    if (kept.tab) S.tab = kept.tab;
  }
  // Else the game shown when UMM last closed, if it is still there.
  if (!S.gameId) {
    const last = lastGame();
    if (last && S.games.some((g) => g.id === last)) S.gameId = last;
  }
  if (!S.gameId && S.games.length) S.gameId = S.games[0].id;
  renderSidebar();
}

/// The game shown last, kept between runs of UMM: opened first at the next start.
const KEY_LAST_GAME = "umm.lastGame";
function lastGame() {
  try {
    return localStorage.getItem(KEY_LAST_GAME);
  } catch {
    return null;
  }
}
function keepLastGame(id) {
  try {
    localStorage.setItem(KEY_LAST_GAME, id);
  } catch {
    /* not kept */
  }
}

/// Reads the games' status again (found, deployed, running), as Steam or the user may have
/// installed or removed one outside UMM: the sidebar shows it, and the game shown is read
/// again when its own changed. Not during a session, which keeps it up to date itself.
let statusAt = 0;
export async function refreshStatus() {
  if (S.session.phase !== "idle" || Date.now() - statusAt < 2000) return;
  statusAt = Date.now();
  const games = await api.listGames().catch(() => null);
  if (!games || S.session.phase !== "idle") return;
  const was = S.games?.find((g) => g.id === S.gameId);
  S.games = games;
  renderSidebar();
  const now = games.find((g) => g.id === S.gameId);
  if (was && now && (was.install !== now.install || was.deployed !== now.deployed || was.running !== now.running)) await loadGame();
}

/// Reads again how many mods each profile has on, for the sidebar: after a profile changes, or
/// another is shown.
export async function refreshModCounts() {
  const games = await api.listGames().catch(() => null);
  if (!games) return;
  for (const g of S.games || []) {
    const now = games.find((x) => x.id === g.id);
    if (now) Object.assign(g, { modCount: now.modCount, profileModCounts: now.profileModCounts });
  }
  renderSidebar();
}

export async function loadGame() {
  if (!S.gameId) {
    S.details = null;
    renderMain();
    return;
  }
  keepLastGame(S.gameId);
  // Its mods' updates, checked by itself when not lately (see updates.js).
  setTimeout(() => import("./updates.js").then((u) => u.autoCheck()), 1500);
  const d = await attempt(() => api.gameDetails(S.gameId));
  if (!d) return;
  S.details = d;
  if (S.tab === "workshop" && !workshopShown(d.game)) S.tab = "mods";
  // The profile shown is gone (deleted, renamed): Default when the game has it, else its first.
  if (!d.profiles.includes(S.profileName)) S.profileName = d.profiles.includes("Default") ? "Default" : d.profiles[0];
  S.profile = await attempt(() => api.getProfile(S.gameId, S.profileName));
  // The sidebar counts the mods on in the profile shown.
  refreshModCounts();
  // The details panel reads its mods again, as they show.
  forgetDetails();
  await loadDepIssues();
  S.plan = null;
  S.health = null;
  if (S.loader && S.loader.game !== S.gameId) S.loader = null;
  renderMain();
  if (S.tab === "files") loadPlan();
  if (S.tab === "health") loadHealth();
  if (S.tab === "config") loadConfigs();
  if (S.tab === "actions") loadActions();
  if (S.tab === "nexus" && S.nexus.game?.game !== S.gameId) loadNexus(true);
  if (S.tab === "gamebanana" && S.gb.game?.game !== S.gameId) loadGb(true);
  if (S.tab === "modio" && S.modio.game?.game !== S.gameId) loadModio(true);
  // Workshop items show in the Mods tab too.
  if (d.game.steam && workshopStale()) loadWorkshop(false);
  if (d.game.steam && d.game.workshopAvailable == null && S.workshopAvailable[S.gameId] == null && !workshopChecking.has(S.gameId)) checkWorkshopAvailable(S.gameId);
  if (S.tab === "workshop") {
    if (workshopShown(d.game)) {
      if (workshopStale()) loadWorkshop(false);
    } else {
      S.tab = "mods";
      renderMain();
    }
  }
  if (S.tab === "thunderstore") {
    if (d.game.thunderstore) loadTs(S.ts.game !== S.gameId);
    else {
      S.tab = "mods";
      renderMain();
    }
  }
}

/// Whether the game's Steam Workshop tab shows: only once it is known to have a Workshop.
export function workshopShown(g) {
  return !!g?.steam && (S.workshopAvailable[g.id] ?? g.workshopAvailable) === true;
}

/// Asks Steam whether a Steam game has a Workshop, when this machine does not say; its tab
/// shows when it has one.
export const workshopChecking = new Set();
export async function checkWorkshopAvailable(game) {
  workshopChecking.add(game);
  const has = await api.workshopAvailable(game).catch(() => null);
  workshopChecking.delete(game);
  S.workshopAvailable[game] = has;
  if (S.gameId === game && has === true) renderMain();
}

export async function loadPlan() {
  S.plan = "loading";
  renderMain();
  S.plan = (await attempt(() => api.previewPlan(S.gameId, S.profileName))) || null;
  renderMain();
}

/// The health checks. `verify` reads every installed mod's files to compare them with what was
/// imported; otherwise only their sizes are checked, which is quick enough to run at every launch.
export async function loadHealth(verify = false) {
  S.health = "loading";
  S.healthVerifying = verify;
  renderMain();
  S.health = (await attempt(() => api.doctor(S.gameId, verify))) || null;
  S.healthVerifying = false;
  renderMain();
  // What it found (the game no longer installed, say) shows in the sidebar too.
  refreshStatus();
}

export async function refreshAll() {
  // Mods may have changed (deleted, imported, installed), so the Thunderstore and Nexus
  // tabs' "installed" and "update" marks are out of date until they load again.
  S.ts.stale = true;
  S.nexus.stale = true;
  S.gb.stale = true;
  S.modio.stale = true;
  // A launch may have run a patcher again (after a game update): checked again, showing the
  // last state meanwhile.
  S.patchersGen++;
  forgetMissingIcons();
  forgetMissingLooks();
  await loadGames();
  await loadGame();
}

/// The stated dependencies the profile's enabled Thunderstore packages do not meet, for the
/// Mods tab's warnings. Quietly none when they cannot be worked out.
export async function loadDepIssues() {
  S.depIssues = [];
  if (!S.details?.game.thunderstore || !S.profile) return;
  try {
    S.depIssues = await api.tsDependencyIssues(S.gameId, S.profileName);
  } catch {
    S.depIssues = [];
  }
}

export const DEP_PROBLEM = {
  notInstalled: () => "not installed",
  notInProfile: () => "not in this profile",
  disabled: () => "disabled",
  tooOld: (i) => `${i.have} in this profile`,
};

export const depLine = (i) => `${i.dependency.split("-").slice(1).join("-").replaceAll("_", " ")} ${i.needs} or later: ${DEP_PROBLEM[i.problem](i)}`;

/// What meeting unmet dependencies does, by what is wrong with them: "Install" (not installed),
/// "Add to profile", "Enable" (in the profile, off) or "Update" (too old); several, joined
/// ("Install and enable").
const DEP_FIX = { notInstalled: "Install", notInProfile: "Add to profile", disabled: "Enable", tooOld: "Update" };
export function depFixLabel(issues) {
  const verbs = Object.keys(DEP_FIX)
    .filter((p) => issues.some((i) => i.problem === p))
    .map((p, n) => (n ? DEP_FIX[p].toLowerCase() : DEP_FIX[p]));
  return verbs.length > 1 ? `${verbs.slice(0, -1).join(", ")} and ${verbs.at(-1)}` : verbs[0] || "Install";
}

/// A package's unmet dependencies, and installing or enabling them.
export async function depIssuesDialog(m, issues) {
  const v = await modal({
    title: `${m.name} is missing ${issues.length === 1 ? "a dependency" : "dependencies"}`,
    body: [
      h("p", { class: "muted" }, "Its Thunderstore package says it needs:"),
      h("ul", {}, issues.map((i) => h("li", {}, depLine(i)))),
      h("p", { class: "muted" }, "Some packages state dependencies they do not really need, so it can stay as it is. Otherwise, install and enable them in this profile."),
    ],
    actions: [
      { label: "Cancel", value: null, class: "ghost" },
      { label: depFixLabel(issues), value: "go", class: "primary" },
    ],
  });
  if (v !== "go") return;
  await tsInstall([...new Set(issues.map((i) => i.dependency))]);
}

export async function saveProfile() {
  await attempt(() => api.saveProfile(S.gameId, S.profile));
  refreshModCounts();
  await loadDepIssues();
  renderMain();
  S.plan = null;
  if (S.tab === "files") loadPlan();
}
