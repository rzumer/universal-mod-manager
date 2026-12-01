import { api } from "../api.js";
import { deleteAllData, revertNow } from "../actions.js";
import { h, action, icon } from "../dom.js";
import { S, attempt } from "../state.js";
import { confirmModal } from "../modals.js";
import { refreshAll } from "../data.js";
import { renderMain } from "../main.js";

// ----- Actions tab -----

export function actionsTab(d) {
  const g = d.game;
  const playing = S.session.phase !== "idle" && S.session.game === g.id;
  return h(
    "section",
    { class: "panel" },
    h(
      "div",
      { class: "actions-grid" },
      loaderAction(g, playing),
      (d.frostyMods || S.loader?.engine === "Frostbite") && frostyAction(d, playing),
      g.canLaunch && helpersAction(d, playing),
      action("Restore the game folder", "Undo a deployment left in place (after a crash or interrupted deployment).", "Restore now", revertNow, !g.deployed || playing),
      action("Open UMM's data for this game", "Mods, profiles, backups and runtime folders.", "Open folder", () => attempt(() => api.openFolder(d.dataDir)), false),
      action(
        "Remove this game from UMM",
        "Permanently deletes the game entry and every mod, profile and setting UMM stores for it.",
        "Remove...",
        deleteAllData,
        playing || g.deployed,
        true,
      ),
    ),
  );
}

/// Loads what the Actions tab shows: the mod loader choices.
export async function loadActions() {
  const game = S.gameId;
  const c = await attempt(() => api.loaderChoice(game));
  if (c && S.gameId === game) {
    S.loader = { ...c, game };
    if (S.tab === "actions") renderMain();
  }
}

/// Frosty Mod Manager, which applies Frosty mods (.fbmod) and starts the game with them.
function frostyAction(d, playing) {
  const choose = async () => {
    const p = await attempt(() => api.pickPath("exe"));
    if (!p) return;
    if ((await attempt(() => api.setFrostyExe(p), "Frosty Mod Manager chosen")) === undefined) return;
    d.frostyExe = p;
    renderMain();
  };
  return h(
    "div",
    { class: "action" },
    h(
      "div",
      {},
      h("strong", {}, "Frosty Mod Manager"),
      h(
        "p",
        { class: "muted" },
        "Frosty mods (.fbmod) are applied by Frosty Mod Manager: when a profile has some on, UMM hands them to it, in the profile's order, and it starts the game with them. Open it once and pick the game before the first launch.",
      ),
      h(
        "p",
        { class: "muted small" },
        d.frostyExe || "FrostyModManager.exe not chosen yet.",
        " ",
        h("button", { class: "link", onclick: () => attempt(() => api.openWebPage("https://github.com/CadeEvs/FrostyToolsuite/releases")) }, "Get Frosty", icon("external")),
      ),
    ),
    h("button", { disabled: playing, onclick: choose }, d.frostyExe ? "Change..." : "Choose..."),
  );
}

/// The programs started with the game: a companion app, a trainer, a timer.
function helpersAction(d, playing) {
  const g = d.game;
  const helpers = d.helpers || [];
  const save = async (list, done) => {
    const kept = await attempt(() => api.setHelpers(g.id, list), done);
    if (kept === undefined) return;
    d.helpers = kept;
    renderMain();
  };
  const name = (p) => p.split(/[\\/]/).pop();
  const add = async () => {
    const p = await attempt(() => api.pickPath("exe"));
    if (p) await save([...helpers, p], `${name(p)} starts with the game`);
  };
  return h(
    "div",
    { class: "action helpers-action" },
    h(
      "div",
      {},
      h("strong", {}, "Programs started with the game"),
      h(
        "p",
        { class: "muted" },
        "A companion app, a trainer or a timer: each one not already running starts just before the game, and stays open after it.",
      ),
      helpers.length > 0 &&
        h(
          "ul",
          { class: "helper-list" },
          helpers.map((p) =>
            h(
              "li",
              {},
              h("span", { title: p }, name(p)),
              h(
                "button",
                {
                  class: "ghost small",
                  disabled: playing,
                  "aria-label": `Stop starting ${name(p)} with the game`,
                  onclick: () => save(helpers.filter((o) => o !== p), `${name(p)} no longer starts with the game`),
                },
                "Remove",
              ),
            ),
          ),
        ),
    ),
    h("button", { disabled: playing, onclick: add }, "Add program..."),
  );
}

export function loaderAction(g, playing) {
  const c = S.loader;
  if (!c) return h("div", { class: "action" }, h("div", { class: "loading" }, h("span", { class: "spinner" }), "Mod loader..."));
  const select = h(
    "select",
    { "aria-label": "Mod loader" },
    c.available.map((o) => h("option", { value: o.value, selected: o.value === c.current }, o.label)),
    c.current === null && h("option", { value: "", selected: true }, c.currentLabel),
  );
  const notes = [
    c.ownPackNote,
    c.engine && `Engine: ${c.engine}.`,
    c.community && `Thunderstore community: ${c.community}.`,
    c.otherLoader && `On Thunderstore this game uses ${c.otherLoader}, which UMM does not support yet.`,
  ].filter(Boolean);
  const apply = async () => {
    const value = select.value;
    if (!value || value === c.current) return;
    // To or from a mod loader app, the game runs as another Steam app: drafted again.
    const app = value === "loader_app" || c.current === "loader_app";
    const ok = await confirmModal(
      "Change the mod loader?",
      app
        ? "UMM will overwrite the game definition (game.toml). Any changes made to it manually will be lost. Existing mods and profiles will be kept."
        : "UMM will rewrite the loader and install rule sections of the game definition (game.toml). Any install rules configured manually will be lost. Everything else will be kept.",
      "Change",
    );
    if (!ok) return;
    const r = await attempt(() => api.setLoader(g.id, value), "Mod loader changed");
    if (r) {
      S.loader = { ...r, game: g.id };
      S.plan = null;
      await refreshAll();
    }
  };
  return h(
    "div",
    { class: "action loader-action" },
    h(
      "div",
      {},
      h("strong", {}, "Mod loader"),
      h("p", { class: "muted" }, c.help),
      notes.length > 0 && h("p", { class: "muted small" }, notes.join(" ")),
      g.deployed && h("p", { class: "muted small" }, "Restore the game folder before changing it."),
    ),
    h("div", { class: "row" }, select, h("button", { disabled: playing || g.deployed, onclick: apply }, "Apply")),
  );
}
