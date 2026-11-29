import { api } from "./api.js";
import { $, h } from "./dom.js";
import { confirmModal, modal } from "./modals.js";
import { S, attempt, toast } from "./state.js";

// ---------- the data folder: where it is, opening it, moving it ----------

export async function dataFolderDialog() {
  const dir = S.startup?.dataDir;
  if (!dir) return;
  const v = await modal({
    title: "Data folder",
    body: [
      h("p", {}, "Mods, profiles, backups and settings are kept in:"),
      h("p", { class: "path-text" }, dir),
      h(
        "p",
        { class: "muted" },
        "Keep it on the drive your games are on: mods are linked into the game folder there, and copied from any other drive at every launch.",
      ),
    ],
    actions: [
      { label: "Move…", value: "move", class: "ghost push-left" },
      { label: "Close", value: null, class: "ghost" },
      { label: "Open", value: "open", class: "primary", focus: true },
    ],
  });
  if (v === "open") await attempt(() => api.openFolder(dir));
  else if (v === "move") await moveDataFolder();
}

async function moveDataFolder() {
  if (S.session.phase !== "idle") return toast("Wait for the game session to end before moving the data folder.", "error");
  const to = await attempt(() => api.pickPath("folder"));
  if (!to) return;
  const ok = await confirmModal(
    "Move the data folder?",
    `Everything in ${S.startup.dataDir} moves to ${to} (to a "umm" folder inside it if it has files already). That takes as long as copying it, and UMM restarts afterwards.`,
    "Move",
  );
  if (!ok) return;
  $("#modal-root").replaceChildren(
    h(
      "div",
      { class: "scrim" },
      h("div", { class: "modal", role: "dialog", "aria-modal": "true" }, h("h2", {}, "Moving the data folder…"), h("p", { class: "loading" }, h("span", { class: "spinner" }), "UMM restarts when it is done.")),
    ),
  );
  // On success, UMM restarts and this never returns.
  await attempt(() => api.moveDataFolder(to));
  $("#modal-root").replaceChildren();
}
