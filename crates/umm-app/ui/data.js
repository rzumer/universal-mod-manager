import { api } from "./api.js";
import { launch } from "./session.js";
import { $, h, icon } from "./dom.js";
import { forgetMissingIcons, forgetMissingLooks } from "./icons.js";
import { renderSidebar } from "./sidebar.js";
import { modal } from "./modals.js";
import { tabs } from "./panel.js";
import { S, attempt, toast } from "./state.js";
import { loadConfigs } from "./tabs/configs.js";
import { gbFilesDialog, loadGb } from "./tabs/gamebanana.js";
import { loadModio } from "./tabs/modio.js";
import { forgetDetails } from "./tabs/moddetails.js";
import { renderMain } from "./main.js";
import { loadActions } from "./tabs/actions.js";
import { loadNexus, nexusFilesDialog } from "./tabs/nexus.js";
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
  if (S.siteAdding && S.siteAdding.game !== S.gameId) S.siteAdding = null;
  if (SITES.some(([id]) => id === S.tab) && !siteShown(S.gameId, S.tab)) S.tab = "mods";
  matchSites(S.gameId);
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

// ---------- mod site tabs ----------

/// The mod sites a game can have a tab for, by id.
export const SITES = [
  ["nexus", "Nexus Mods"],
  ["gamebanana", "GameBanana"],
  ["modio", "mod.io"],
];

/// Whether the game shown has a tab for the site: it has a page there (set in its
/// game.toml), or one is being picked for it (added from the "+ Mod site" menu).
export function siteShown(game, site) {
  const g = S.details?.game;
  return (g?.id === game && g.sites.includes(site)) || (S.siteAdding?.game === game && S.siteAdding.site === site);
}

/// Notes whether the game has a page on the site; its tab follows.
export function setSitePage(game, site, has) {
  if (has && S.siteAdding?.game === game && S.siteAdding.site === site) S.siteAdding = null;
  const g = S.details?.game;
  if (g?.id !== game || g.sites.includes(site) === has) return;
  g.sites = has ? [...g.sites, site] : g.sites.filter((x) => x !== site);
  if (!siteShown(game, site) && S.tab === site) S.tab = "mods";
  renderMain();
}

/// Games matched to their site pages this session (see `matchSites`).
const sitesMatched = new Set();

/// Looks the game up by its name, in the background, on the sites UMM has not looked it up
/// on before (once per site), saving the pages found; their tabs follow. Again after a
/// mod.io API key is added (`rematchSites`).
function matchSites(game) {
  if (sitesMatched.has(game)) return;
  sitesMatched.add(game);
  api
    .matchSitePages(game)
    .then((sites) => {
      for (const [site] of SITES) setSitePage(game, site, sites.includes(site));
    })
    .catch(() => {});
}

/// Matches the game shown again, as a mod.io API key lets UMM look it up there.
export function rematchSites() {
  sitesMatched.clear();
  if (S.gameId) matchSites(S.gameId);
}

/// Opens the site's tab, shown as being added when the game has none for it (a link from the
/// site opened in UMM).
export function showSite(site) {
  if (!siteShown(S.gameId, site)) S.siteAdding = { game: S.gameId, site };
  S.tab = site;
}

/// Adds the site's tab to the game shown, and opens it to pick the game's page there.
export function addSite(site) {
  S.siteAdding = { game: S.gameId, site };
  S.tab = site;
  renderMain();
  if (site === "nexus") loadNexus(true);
  if (site === "gamebanana") loadGb(true);
  if (site === "modio") loadModio(true);
}

/// Removes the game's page on the site from its game.toml: its tab goes until one is added
/// back (UMM does not look the game up by its name again).
export async function removeSite(site) {
  const game = S.gameId;
  const label = SITES.find(([id]) => id === site)[1];
  const done = await attempt(() =>
    site === "nexus" ? api.setNexusDomain(game, "") : site === "gamebanana" ? api.setGbGame(game, null) : api.setModioGame(game, null),
  );
  if (!done) return;
  if (S.siteAdding?.game === game) S.siteAdding = null;
  setSitePage(game, site, false);
  toast(`The ${label} tab is removed. Add it back from "+ Mod site".`, "ok");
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

/// The stated dependencies the profile's enabled mods do not meet, for the Mods tab's
/// warnings: Thunderstore packages' (with `dependency`) and those mods from Nexus Mods,
/// GameBanana and mod.io list on their pages (with `site`). Quietly none when they cannot be
/// worked out.
export async function loadDepIssues() {
  S.depIssues = [];
  if (!S.profile) return;
  const [ts, sites] = await Promise.all([
    S.details?.game.thunderstore ? api.tsDependencyIssues(S.gameId, S.profileName).catch(() => []) : [],
    api.requirementIssues(S.gameId, S.profileName).catch(() => []),
  ]);
  S.depIssues = [...ts, ...sites];
  refreshRequirementsOnce();
}

/// Games whose mods from mod sites were asked about this session, so it happens once.
const requirementsAsked = new Set();

/// What the game's mods from mod sites need, looked up in the background for those installed
/// before UMM kept it. The Mods tab's warnings follow once known.
function refreshRequirementsOnce() {
  const game = S.gameId;
  if (requirementsAsked.has(game)) return;
  requirementsAsked.add(game);
  api
    .refreshRequirements(game)
    .then(async (n) => {
      if (!n || S.gameId !== game) return;
      const sites = await api.requirementIssues(game, S.profileName).catch(() => []);
      S.depIssues = [...(S.depIssues || []).filter((i) => !i.site), ...sites];
      renderMain();
    })
    .catch(() => {});
}

const SITE_NAME = { nexus: "Nexus Mods", gamebanana: "GameBanana", modio: "mod.io" };

export const DEP_PROBLEM = {
  notInstalled: () => "not installed",
  notInProfile: () => "not in this profile",
  disabled: () => "disabled",
  tooOld: (i) => `${i.have} in this profile`,
};

/// A dependency by name: a Thunderstore package's with the version it needs.
const depName = (i) => (i.site ? i.name : `${i.dependency.split("-").slice(1).join("-").replaceAll("_", " ")} ${i.needs} or later`);

export const depLine = (i) => `${depName(i)}: ${DEP_PROBLEM[i.problem](i)}`;

/// Met from the dialog: Thunderstore's and mod.io's are installed, and others installed
/// already turned on. Nexus Mods' and GameBanana's not installed open their files instead.
const depFixable = (i) => !i.site || i.site === "modio" || i.installed;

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

/// The Mods tab's chip for a mod missing dependencies.
export function depChip(m, issues, disabled) {
  if (!issues.length) return null;
  return h(
    "button",
    { class: "chip warn chip-button", disabled, title: `Its stated dependencies:\n${issues.map(depLine).join("\n")}`, onclick: () => depIssuesDialog(m, issues) },
    issues.length === 1 ? "Missing a dependency" : `Missing ${issues.length} dependencies`,
  );
}

/// A mod's unmet dependencies, and meeting them: Thunderstore's and mod.io's installed (with
/// theirs in turn), installed ones turned on or added to the profile, and Nexus Mods' and
/// GameBanana's files opened to pick one.
export async function depIssuesDialog(m, issues) {
  const site = issues[0].site;
  let get = null;
  const getButton = (i) =>
    h(
      "button",
      {
        class: "small",
        onclick: () => {
          get = i;
          document.querySelector("#modal-root .modal-actions button")?.click();
        },
      },
      "Get...",
    );
  const fixes = issues.filter(depFixable);
  const v = await modal({
    title: `${m.name} is missing ${issues.length === 1 ? "a dependency" : "dependencies"}`,
    body: [
      h("p", { class: "muted" }, site ? `Its page on ${SITE_NAME[site]} lists these as dependencies.` : "Its Thunderstore package lists these as dependencies."),
      h(
        "ul",
        { class: "dep-issues" },
        issues.map((i) =>
          h(
            "li",
            {},
            i.url ? h("button", { class: "link", onclick: () => attempt(() => api.openLink(i.url)) }, depName(i), icon("external")) : h("strong", {}, depName(i)),
            h("span", { class: "chip warn" }, DEP_PROBLEM[i.problem](i)),
            !depFixable(i) && getButton(i),
          ),
        ),
      ),
      h("p", { class: "muted small" }, "Some mods work without every dependency they list. If this one does, you can leave it as it is."),
    ],
    actions: [{ label: "Cancel", value: null, class: "ghost" }, fixes.length > 0 && { label: depFixLabel(fixes), value: "go", class: "primary", focus: true }].filter(Boolean),
  });
  if (get) {
    const it = { modId: get.siteModId, name: get.name };
    if (get.site === "nexus") return nexusFilesDialog(it);
    if (get.site === "gamebanana") return gbFilesDialog(it);
    return;
  }
  if (v !== "go") return;
  if (!site) return tsInstall([...new Set(fixes.map((i) => i.dependency))]);
  // Installed ones: on, in this profile.
  const local = fixes.filter((i) => i.installed && i.site !== "modio");
  if (local.length) {
    for (const i of local) {
      const e = S.profile.mods.find((x) => x.id === i.installed);
      if (e) e.enabled = true;
      else S.profile.mods.push({ id: i.installed, enabled: true });
    }
    await saveProfile();
  }
  // mod.io's: installed or turned on there, with what they need in turn.
  if (fixes.some((i) => i.site === "modio")) {
    const r = await attempt(() => api.modioInstallRequirements(S.gameId, m.id, S.profileName));
    await refreshAll();
    if (!r) return;
    const deps = (n) => `${n} ${n === 1 ? "dependency" : "dependencies"}`;
    const added = r.filter((x) => x.outcome === "installed").length;
    const on = r.filter((x) => x.outcome === "turnedOn").length;
    const done = [added && `Installed ${deps(added)}`, on && `${added ? "enabled" : "Enabled"} ${deps(on)}`].filter(Boolean).join(" and ");
    if (done) toast(`${done} of ${m.name}.`, "ok");
    for (const x of r) {
      if (x.outcome === "unavailable") toast(`${m.name} requires ${x.name}, which mod.io no longer has.`, "error");
      if (x.outcome === "failed") toast(`Couldn't install ${x.name}, which ${m.name} requires. ${x.error.charAt(0).toUpperCase()}${x.error.slice(1)}.`, "error");
    }
  }
}

export async function saveProfile() {
  await attempt(() => api.saveProfile(S.gameId, S.profile));
  refreshModCounts();
  await loadDepIssues();
  renderMain();
  S.plan = null;
  if (S.tab === "files") loadPlan();
}
