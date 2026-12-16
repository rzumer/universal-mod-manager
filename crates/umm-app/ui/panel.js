import { api } from "./api.js";
import { changeInstall, deleteProfile, newProfile, renameProfile } from "./actions.js";
import { launch } from "./session.js";
import { SITES, addSite, loadGame, loadHealth, loadPlan, siteShown, workshopShown } from "./data.js";
import { h, icon } from "./dom.js";
import { S, attempt } from "./state.js";
import { loadConfigs } from "./tabs/configs.js";
import { loadGb } from "./tabs/gamebanana.js";
import { loadModio } from "./tabs/modio.js";
import { renderMain } from "./main.js";
import { loadActions } from "./tabs/actions.js";
import { loadNexus, refreshCollections } from "./tabs/nexus.js";
import { loadTs } from "./tabs/thunderstore.js";
import { loadWorkshop, workshopStale } from "./tabs/workshop.js";

// ---------- main panel ----------

export function header(d) {
  const g = d.game;
  const playing = S.session.game === g.id && S.session.phase !== "idle";
  const otherPlaying = S.session.phase !== "idle" && S.session.game !== g.id;
  const canLaunch = g.canLaunch && g.install && !playing && !otherPlaying && !g.running;
  let why = "";
  if (!g.canLaunch) why = "This game definition has no [launch] section.";
  else if (!g.install) why = "Set the game folder first.";
  else if (g.running) why = "The game is already running outside UMM.";
  else if (otherPlaying) why = "Another game is running through UMM.";

  const profileSelect = h(
    "select",
    {
      "aria-label": "Profile",
      disabled: playing,
      onchange: async (e) => {
        S.profileName = e.target.value;
        await loadGame();
      },
    },
    d.profiles.map((p) => h("option", { value: p, selected: p === S.profileName }, p)),
  );

  return h(
    "header",
    { class: "game-header" },
    h(
      "div",
      { class: "title-row" },
      h(
        "div",
        {},
        h("h1", {}, g.name),
        h(
          "div",
          { class: "install" },
          g.install
            ? h(
                "button",
                { class: "link path", title: "Open the game folder", onclick: () => attempt(() => api.openFolder(g.install)) },
                g.install,
              )
            : h("span", { class: "muted" }, "Game folder not found"),
          g.foundVia && h("span", { class: "chip" }, g.foundVia),
          h("button", { class: "link", onclick: changeInstall, disabled: playing }, g.install ? "Change..." : "Set folder..."),
        ),
        h(
          "div",
          { class: "chips" },
          h(
            "button",
            { class: "chip chip-button", title: "Change the mod loader", onclick: () => { S.tab = "actions"; renderMain(); loadActions(); } },
            g.setup,
          ),
          g.deployed && !playing && h("span", { class: "chip warn" }, "Mods are deployed"),
          g.running && h("span", { class: "chip live" }, "Game running"),
        ),
      ),
      h(
        "div",
        { class: "launch-box" },
        h(
          "div",
          { class: "profile-row" },
          h("label", { class: "inline" }, "Profile", profileSelect),
          h("button", { class: "ghost small", onclick: newProfile, disabled: playing }, "New"),
          h("button", { class: "ghost small", onclick: renameProfile, disabled: playing }, "Rename"),
          d.profiles.length > 1 && h("button", { class: "ghost small", onclick: deleteProfile, disabled: playing }, "Delete"),
        ),
        playing
          ? h(
              "button",
              { class: "primary launch", disabled: true },
              // A game that runs waits on nothing: a dot, not a spinner, which would keep
              // WebView2 drawing while the game starts.
              h("span", { class: S.session.phase === "running" ? "dot" : "spinner" }),
              phaseLabel(S.session.phase),
            )
          : h("button", { class: "primary launch", disabled: !canLaunch, title: why || false, onclick: launch }, icon("play"), "Launch"),
        why && !playing && h("div", { class: "hint" }, why),
      ),
    ),
  );
}

export function phaseLabel(p) {
  return (
    {
      deploying: "Deploying mods...",
      downloading: "Downloading Workshop items...",
      running: "Game running",
      waiting: "Waiting for Steam...",
      reverting: "Restoring folder...",
    }[p] || "Working..."
  );
}

export function tabs() {
  const items = [
    ["mods", "Mods"],
    ...(S.details?.game.thunderstore ? [["thunderstore", "Thunderstore"]] : []),
    ...SITES.filter(([id]) => siteShown(S.gameId, id)),
    // Only Steam games have it: "Steam" would only make the tabs too wide to fit.
    ...(workshopShown(S.details?.game) ? [["workshop", "Workshop"]] : []),
    ["files", "Files"],
    ["config", "Configs"],
    ["health", "Health"],
    ["actions", "Actions"],
  ];
  const more = SITES.filter(([id]) => !siteShown(S.gameId, id));
  // After the tabs mods come from (Thunderstore, the sites, the Workshop).
  const at = items.findLastIndex(([id]) => id === "thunderstore" || id === "workshop" || SITES.some(([s]) => s === id)) + 1;
  const buttons = items.map(([id, label]) =>
      h(
        "button",
        {
          role: "tab",
          "aria-selected": S.tab === id ? "true" : "false",
          class: S.tab === id ? "active" : "",
          onclick: () => {
            // A site being added goes when left before its page is picked.
            if (S.siteAdding && S.siteAdding.site !== id) S.siteAdding = null;
            S.tab = id;
            renderMain();
            if (id === "files" && !S.plan) loadPlan();
            if (id === "health" && !S.health) loadHealth();
            if (id === "config") loadConfigs();
            if (id === "actions") loadActions();
            if (id === "thunderstore" && (!S.ts.page || S.ts.game !== S.gameId || S.ts.stale)) loadTs(true);
            if (id === "nexus" && (!S.nexus.page || S.nexus.game?.game !== S.gameId || S.nexus.stale)) loadNexus(true);
            if (id === "gamebanana" && (!S.gb.page || S.gb.game?.game !== S.gameId || S.gb.stale)) loadGb(true);
            if (id === "modio" && (!S.modio.page || S.modio.game?.game !== S.gameId || S.modio.stale)) loadModio(true);
            if (id === "workshop" && workshopStale()) loadWorkshop(false);
            // What is installed may have changed in another tab.
            else if (id === "nexus" && S.nexus.view === "collections") refreshCollections();
          },
        },
        label,
        id === "health" && S.session.game === S.gameId && S.session.phase !== "idle" && h("span", { class: "dot live" }),
      ),
  );
  if (more.length)
    buttons.splice(
      at || 1,
      0,
      h(
        "button",
        {
          class: "tab-add",
          title: "Add a tab for this game's page on a mod site",
          "aria-haspopup": "menu",
          onclick: (e) => siteMenu(e.currentTarget, more),
        },
        "+ Mod site",
      ),
    );
  // Between where mods come from and the tools for those installed.
  buttons.splice((at || 1) + (more.length ? 1 : 0), 0, h("span", { class: "tab-divider", "aria-hidden": "true" }));
  return h("nav", { class: "tabs", role: "tablist" }, buttons);
}

/// The "+ Mod site" menu: the sites the game has no tab for, one picked adding its tab.
function siteMenu(button, sites) {
  document.querySelector(".menu")?.remove();
  const r = button.getBoundingClientRect();
  const close = () => {
    menu.remove();
    document.removeEventListener("pointerdown", outside, true);
    document.removeEventListener("keydown", escape, true);
  };
  const outside = (e) => !menu.contains(e.target) && close();
  const escape = (e) => e.key === "Escape" && close();
  const menu = h(
    "div",
    { class: "menu", role: "menu", style: `top: ${r.bottom + 4}px; left: ${r.left}px` },
    sites.map(([id, label]) =>
      h(
        "button",
        {
          role: "menuitem",
          onclick: () => {
            close();
            addSite(id);
          },
        },
        label,
      ),
    ),
  );
  document.body.append(menu);
  document.addEventListener("pointerdown", outside, true);
  document.addEventListener("keydown", escape, true);
  menu.querySelector("button")?.focus();
}
