import { S } from "./state.js";
import { $, h } from "./dom.js";
import { settingsPage } from "./settings.js";
import { addGames } from "./addgame.js";
import { modsTab } from "./tabs/mods.js";
import { workshopTab } from "./tabs/workshop.js";
import { tsTab } from "./tabs/thunderstore.js";
import { nexusTab } from "./tabs/nexus.js";
import { gbTab } from "./tabs/gamebanana.js";
import { filesTab, configTab } from "./tabs/configs.js";
import { healthTab } from "./tabs/health.js";
import { actionsTab } from "./tabs/actions.js";
import { header, tabs } from "./panel.js";

// The main panel: the game's header, tabs and the tab shown; Settings; or a welcome.

export function renderMain() {
  if (S.settings) {
    $("#main").replaceChildren(settingsPage());
    return;
  }
  const d = S.details;
  if (!d) {
    $("#main").replaceChildren(
      h(
        "div",
        { class: "empty center" },
        h("img", { src: "icon.png", alt: "", class: "hero-icon" }),
        h("h1", {}, "Universal Mod Manager"),
        h("p", {}, S.games.length ? "Pick a game on the left." : "Add a game to get started."),
        !S.games.length && h("button", { class: "primary", onclick: () => addGames() }, "Add from launcher…"),
      ),
    );
    return;
  }
  const body =
    S.tab === "mods"
      ? modsTab(d)
      : S.tab === "thunderstore"
        ? tsTab(d)
        : S.tab === "nexus"
          ? nexusTab(d)
        : S.tab === "gamebanana"
          ? gbTab(d)
        : S.tab === "workshop"
          ? workshopTab(d)
        : S.tab === "files"
          ? filesTab()
        : S.tab === "config"
          ? configTab(d)
          : S.tab === "health"
            ? healthTab()
            : actionsTab(d);
  $("#main").replaceChildren(header(d), tabs(), body);
}
