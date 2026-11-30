import { api } from "./api.js";
import { $, h } from "./dom.js";
import { confirmModal } from "./modals.js";
import { S, attempt, toast } from "./state.js";

// ---------- moving the data folder (from Settings) ----------

/** Moves the data folder to one the user picks, after asking; UMM restarts afterwards. */
export async function moveDataFolder() {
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
      h("div", { class: "modal", role: "dialog", "aria-modal": "true" }, h("h2", {}, "Moving the data folder..."), h("p", { class: "loading" }, h("span", { class: "spinner" }), "UMM restarts when it is done.")),
    ),
  );
  // On success, UMM restarts and this never returns.
  await attempt(() => api.moveDataFolder(to));
  $("#modal-root").replaceChildren();
}
