import { api } from "../api.js";
import { deleteAllData, revertNow } from "../actions.js";
import { h, action } from "../dom.js";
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
      action("Restore the game folder", "Undo a deployment left in place (after a crash, or after you stopped waiting).", "Restore now", revertNow, !g.deployed || playing),
      action("Open UMM's data for this game", "Mods, profiles, backups and runtime folders.", "Open folder", () => attempt(() => api.openFolder(d.dataDir)), false),
      action(
        "Remove this game from UMM",
        "Permanently deletes its definition and every mod, profile and setting UMM stores for it. Uninstalling the game never does this.",
        "Remove…",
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

export const SETUP_HELP = {
  thunderstore: "Mods and the mod loader come from Thunderstore, laid out the way r2modman does.",
  bepinex: "BepInEx 5 or 6 through Doorstop, with a pack you import yourself as the mod “bepinex”.",
  generic: "No mod loader: mod files are copied into the game folder as they are.",
};

export function loaderAction(g, playing) {
  const c = S.loader;
  if (!c) return h("div", { class: "action" }, h("div", { class: "loading" }, h("span", { class: "spinner" }), "Mod loader…"));
  const select = h(
    "select",
    { "aria-label": "Mod loader" },
    c.available.map((o) => h("option", { value: o.value, selected: o.value === c.current }, o.label)),
    c.current === null && h("option", { value: "", selected: true }, c.currentLabel),
  );
  const notes = [
    c.community && `Thunderstore community: ${c.community}.`,
    c.otherLoader && `On Thunderstore this game uses ${c.otherLoader}, which UMM does not support yet.`,
  ].filter(Boolean);
  const apply = async () => {
    const value = select.value;
    if (!value || value === c.current) return;
    const ok = await confirmModal(
      "Change the mod loader?",
      "UMM rewrites the loader and install rule sections of this game's game.toml. Install rules you wrote there by hand are replaced; the rest of the file is kept.",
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
      h("p", { class: "muted" }, SETUP_HELP[c.current] || "Set by hand in this game's game.toml."),
      notes.length > 0 && h("p", { class: "muted small" }, notes.join(" ")),
      g.deployed && h("p", { class: "muted small" }, "Restore the game folder before changing it."),
    ),
    h("div", { class: "row" }, select, h("button", { disabled: playing || g.deployed, onclick: apply }, "Apply")),
  );
}
