import { $, h, icon } from "./dom.js";
import { S } from "./state.js";
import { api } from "./api.js";
import { gameIcon } from "./icons.js";
import { loadGame } from "./data.js";
import { addGames, addManually } from "./addgame.js";
import { openSettings, closeSettings } from "./settings.js";

// ---------- sidebar ----------

export function gameStatus(g) {
  if (S.session.game === g.id && S.session.phase !== "idle") return ["live", "Playing"];
  if (g.running) return ["live", "Running"];
  if (g.deployed) return ["warn", "Mods deployed"];
  if (!g.install) return ["muted", "Not found"];
  // The mods on in the profile the game shows: the one chosen for the game shown, else its
  // `Default`, which it opens with.
  const n = g.profileModCounts?.[g.id === S.gameId ? S.profileName : "Default"] ?? g.modCount;
  return ["ok", `${n} mod${n === 1 ? "" : "s"}`];
}

export function renderSidebar() {
  // Nothing while the list is first read, rather than "No games yet" for a moment.
  const list = S.games === null
    ? ""
    : S.games.length
    ? h(
        "ul",
        { class: "game-list" },
        S.games.map((g) => {
          const [kind, text] = gameStatus(g);
          return h(
            "li",
            {},
            h(
              "button",
              {
                class: `game-item ${g.id === S.gameId && !S.settings ? "selected" : ""}`,
                "aria-current": g.id === S.gameId && !S.settings ? "true" : false,
                onclick: () => {
                  S.settings = false;
                  S.gameId = g.id;
                  S.profileName = "Default";
                  renderSidebar();
                  loadGame();
                },
              },
              gameIcon(g),
              h("span", { class: "game-text" }, h("span", { class: "game-name" }, g.name), h("span", { class: `status ${kind}` }, h("i", {}), text)),
            ),
          );
        }),
      )
    : h(
        "div",
        { class: "sidebar-empty" },
        h("strong", {}, "No games yet"),
        h("p", {}, "Pick the games you want to mod from your Steam, GOG or Epic libraries."),
        h("button", { class: "primary small", onclick: () => addGames() }, "Add from launcher..."),
        h(
          "p",
          { class: "fine" },
          "For a game from elsewhere, ",
          h("button", { class: "link inline-link", onclick: addManually }, "add it manually"),
          " by picking its folder.",
        ),
      );

  $("#sidebar").replaceChildren(
    h("div", { class: "section-label" }, "Games"),
    list,
    S.games?.length > 0
      ? h(
          "div",
          { class: "add-games" },
          h("button", { class: "ghost small", onclick: () => addGames() }, "+ Add from launcher..."),
          h("button", { class: "ghost small", onclick: addManually }, "+ Add manually..."),
        )
      : "",
    h(
      "div",
      { class: "sidebar-foot" },
      api.isMock && h("div", { class: "mock-note" }, "Preview with sample data"),
      h(
        "button",
        {
          class: `settings-link ${S.settings ? "selected" : ""}`,
          "aria-pressed": S.settings ? "true" : "false",
          onclick: () => (S.settings ? closeSettings() : openSettings()),
        },
        icon("gear"),
        "Settings",
      ),
    ),
  );
}
