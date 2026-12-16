import { S } from "./state.js";
import { $, h } from "./dom.js";
import { settingsPage } from "./settings.js";
import { addGamesButton } from "./sidebar.js";
import { modsTab } from "./tabs/mods.js";
import { workshopTab } from "./tabs/workshop.js";
import { tsTab } from "./tabs/thunderstore.js";
import { nexusTab } from "./tabs/nexus.js";
import { gbTab } from "./tabs/gamebanana.js";
import { modioTab } from "./tabs/modio.js";
import { filesTab, configTab } from "./tabs/configs.js";
import { healthTab } from "./tabs/health.js";
import { actionsTab } from "./tabs/actions.js";
import { header, tabs } from "./panel.js";
import { gameLook, lookKey } from "./icons.js";

// The main panel: the game's header, tabs and the tab shown; Settings; or a welcome.

/// Gives the main panel the game's look (`null` for none): its artwork behind the header and
/// its accent, as CSS variables on #main, which stays across renders. Set once per game.
function applyLook(g) {
  const main = $("#main");
  const id = g ? lookKey(g) : "";
  if (main.dataset.look === id) return;
  main.dataset.look = id;
  main.style.removeProperty("--game-art");
  main.style.removeProperty("--game-accent");
  main.style.removeProperty("--game-glow");
  if (!g) return;
  gameLook(g).then((look) => {
    if (main.dataset.look !== id) return;
    if (look.art) main.style.setProperty("--game-art", `url("${look.art}")`);
    if (look.accent) {
      const { h: hue, s } = look.accent;
      // The lightness is the theme's (--game-l), so the colour stays readable in both.
      main.style.setProperty("--game-accent", `hsl(${hue} ${s}% var(--game-l))`);
      main.style.setProperty("--game-glow", `hsl(${hue} ${s}% var(--game-l) / var(--game-glow-a))`);
    }
  });
}

export function renderMain() {
  if (S.settings) {
    applyLook(null);
    $("#main").replaceChildren(settingsPage());
    return;
  }
  const d = S.details;
  applyLook(d?.game);
  // Nothing while the games, or the one picked, are first read: no welcome for a moment.
  if (!d && (S.games === null || S.gameId)) {
    $("#main").replaceChildren();
    return;
  }
  if (!d) {
    $("#main").replaceChildren(
      h(
        "div",
        { class: "empty center" },
        h("img", { src: "icon.png", alt: "", class: "hero-icon" }),
        h("h1", {}, "Universal Mod Manager"),
        h("p", {}, S.games.length ? "Pick a game on the left." : "Add a game to get started."),
        !S.games.length && addGamesButton("primary"),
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
        : S.tab === "modio"
          ? modioTab(d)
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
