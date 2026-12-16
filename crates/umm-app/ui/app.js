import { api } from "./api.js";
import { importPaths } from "./actions.js";
import { logLine, onSession } from "./session.js";
import { loadGames, refreshAll, refreshStatus } from "./data.js";
import { $, h, action } from "./dom.js";
import { renderSidebar } from "./sidebar.js";
import { handleInstallLink } from "./links.js";
import { banner, confirmModal } from "./modals.js";
import { S, attempt, toast } from "./state.js";
import { renderMain } from "./main.js";
import { storeProgress } from "./tabs/store.js";
import { loadWorkshop, steamWindowPage, workshopAnswer } from "./tabs/workshop.js";
import { applyStartupAppearance } from "./settings.js";
import { startupCheck } from "./update.js";

// ---------- startup ----------

function showStartup(st) {
  const restored = st.recovery.filter((r) => r.ok && r.report);
  const failed = st.recovery.filter((r) => !r.ok);
  if (restored.length)
    banner("ok", `Restored the game folder for ${restored.map((r) => r.game).join(", ")} after an interrupted session.`);
  for (const f of failed)
    banner("warn", `${f.game}: ${f.message}`, [
      h("button", { class: "small", onclick: async (e) => {
        const res = await attempt(api.recoverAll);
        if (res?.every((r) => r.ok)) {
          e.target.closest(".banner").remove();
          toast("Recovered", "ok");
        }
        refreshAll();
      } }, "Try again"),
    ]);
  for (const err of st.defErrors) banner("warn", `Game definition not loaded: ${err}`);
  if (st.upgraded)
    banner("ok", `UMM updated its data for this version (${st.upgraded.changes.join("; ") || `format ${st.upgraded.from} to ${st.upgraded.to}`}). A copy of its settings from before is kept for older versions of UMM.`, [
      h("button", { class: "small ghost", onclick: () => attempt(() => api.openFolder(st.upgraded.backup)) }, "Open the copy"),
    ]);
}

function setupDrop() {
  const overlay = $("#drop-overlay");
  api.onDrop?.((p) => {
    if (p.type === "enter" || p.type === "over") overlay.hidden = !S.gameId;
    else if (p.type === "leave") overlay.hidden = true;
    else if (p.type === "drop") {
      overlay.hidden = true;
      if (S.session.phase !== "idle") return toast("Wait for the game session to end before importing.", "error");
      importPaths(p.paths || []);
    }
  });
}

async function main() {
  applyStartupAppearance();
  api.listen("session", onSession);
  // Text cut short with "..." shows in full on hover, wherever it is.
  document.addEventListener("mouseover", (e) => {
    const el = e.target instanceof Element ? e.target.closest(".mod-meta, .mod-name, .ts-desc, .path, .game-name") : null;
    if (el && !el.title && el.scrollWidth > el.clientWidth) el.title = el.textContent;
  });
  api.listen("install-link", (url) => handleInstallLink(url));
  api.listen("ts-progress", (e) => storeProgress(S.ts, e));
  api.listen("nexus-progress", (e) => storeProgress(S.nexus, e));
  api.listen("gb-progress", (e) => storeProgress(S.gb, e));
  api.listen("modio-progress", (e) => storeProgress(S.modio, e));
  api.listen("workshop-action", (e) => workshopAnswer(e));
  api.listen("steam-window-page", () => steamWindowPage());
  // Back in UMM after installing or removing a game on Steam: the sidebar shows it.
  window.addEventListener("focus", () => refreshStatus());
  // In the background (the game in front, say), the "game running" pulse and the spinners
  // stop: animating them would keep WebView2 drawing the window, and taking CPU from the
  // game, all along.
  const background = () => document.documentElement.classList.toggle("background", document.hidden || !document.hasFocus());
  window.addEventListener("focus", background);
  window.addEventListener("blur", background);
  document.addEventListener("visibilitychange", background);
  background();
  // Steam's record of a game's Workshop items changed (an item subscribed to, downloaded or
  // removed, from UMM's Steam Workshop window or Steam itself).
  api.listen("workshop-changed", async (game) => {
    if (game !== S.gameId) return;
    await loadWorkshop(false, true);
    await loadGames();
  });
  api.listen("close-blocked", async () => {
    const ok = await confirmModal(
      "A game is still running",
      "If you close UMM now, the game's mods stay in place until UMM next starts after the game has exited.",
      "Close anyway",
      true,
    );
    if (ok) api.quitAnyway();
  });
  setupDrop();
  renderSidebar();
  renderMain();
  S.startup = await attempt(api.startup);
  if (S.startup) showStartup(S.startup);
  // Loaded again while a game is played (the window's page had died): its session goes on.
  if (S.startup?.playing) {
    S.session = { game: S.startup.playing, phase: "running", log: [] };
    S.gameId = S.startup.playing;
    logLine("UMM's window was loaded again while the game runs; UMM restores its folder when it exits");
  }
  await refreshAll();
  // Started from a Thunderstore install link.
  const link = await attempt(api.takePendingLink);
  if (link) await handleInstallLink(link);
  startupCheck();
  restoreLeftSubscriptions();
}

/// Workshop subscriptions sessions left changed (UMM closed during one, or Steam unreachable
/// after it), restored in the background: a banner for those still left, and why.
async function restoreLeftSubscriptions() {
  const left = await api.restoreSubscriptions(null).catch(() => []);
  for (const r of left || []) {
    const name = S.games?.find((g) => g.id === r.game)?.name || r.game;
    if (r.restored) banner("ok", `${name}: restored the Workshop subscriptions an earlier session changed.`);
    else banner("warn", `${name}: Workshop subscriptions from an earlier session are not restored yet${r.message ? ` (${r.message})` : ""}. Restore them from the Health tab.`);
  }
}

main();
