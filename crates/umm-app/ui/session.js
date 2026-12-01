import { api } from "./api.js";
import { S, attempt, toast } from "./state.js";
import { fmtTime, fmtDuration, plural } from "./dom.js";
import { renderSidebar } from "./sidebar.js";
import { renderMain } from "./main.js";
import { loadHealth, refreshAll } from "./data.js";
import { confirmModal } from "./modals.js";

// A game session in the window: launching, its step-by-step log, and stopping the wait.

export function logLine(text, kind = "") {
  S.session.log.push({ time: fmtTime(), text, kind });
}

export async function launch() {
  S.session = { game: S.gameId, phase: "deploying", log: [] };
  logLine(`Launching with profile ${S.profileName}`);
  S.tab = "health";
  renderSidebar();
  renderMain();
  if (!S.health) loadHealth();
  const ok = await attempt(() => api.launch(S.gameId, S.profileName));
  if (ok === undefined) {
    S.session.phase = "idle";
    renderMain();
    renderSidebar();
  }
}

export async function stopWaiting() {
  const ok = await confirmModal(
    "Stop waiting for the game?",
    "The game keeps running and its mods stay in place. UMM restores the folder the next time it starts after the game has exited, or when you choose Restore now.",
    "Stop waiting",
  );
  if (ok) await attempt(api.stopWaiting);
}

export function onSession(e) {
  const s = S.session;
  if (s.game !== e.game) S.session = { game: e.game, phase: "deploying", log: [] };
  switch (e.kind) {
    case "recovered":
      logLine("Restored the folder after an earlier, interrupted session");
      break;
    case "deployed":
      logLine(
        `Deployed ${e.gameFiles} file(s) to the game folder` +
          (e.runtime ? `; runtime folder: ${e.runtime.placed} placed, ${e.runtime.unchanged} unchanged, ${e.runtime.removed} removed` : ""),
      );
      for (const k of e.runtime?.keptEdited || []) logLine(`Kept your edited ${k}`);
      // The health check shown beside the session should describe the deployed state.
      if (S.tab === "health" && S.gameId === e.game) loadHealth();
      break;
    case "extenderLoader":
      S.session.loader = e.loader;
      if (e.startedSteam) logLine("Started Steam first, so the game can connect to it");
      logLine(`Starting the game with ${e.loader}, so that its script extender loads`);
      break;
    case "proton":
      logLine("Starting the game through Steam, with Proton");
      for (const n of e.notes) logLine(n);
      break;
    case "patched":
      logLine(`Swapped in the patched ${e.files.join(", ")}`);
      break;
    case "preparing":
      logLine(e.message);
      break;
    case "frosty":
      S.session.loader = "Frosty Mod Manager";
      logLine(`Frosty Mod Manager applies the Frosty mods (its pack "${e.pack}") and starts the game`);
      break;
    case "helper":
      if (e.status === "started") logLine(`Started ${e.name}`);
      else if (e.status === "running") logLine(`${e.name} is already running`);
      else logLine(`Could not start ${e.name}: ${e.error}`, "warn");
      break;
    case "started":
      S.session.phase = "running";
      logLine(`Started the game (process ${e.pid})`);
      break;
    case "waitingForGame":
      S.session.phase = "waiting";
      logLine(S.session.loader ? `Started ${S.session.loader}; waiting for the game to appear` : "Launched through Steam; waiting for the game to appear");
      break;
    case "gameDetected":
      S.session.phase = "running";
      logLine("The game is running");
      break;
    case "awaitingRelaunch":
      S.session.phase = "waiting";
      logLine("The game closed soon after starting; waiting in case its launcher starts it again");
      break;
    case "relaunched":
      S.session.phase = "running";
      logLine("The game started again");
      break;
    case "exited":
      S.session.phase = "reverting";
      logLine(e.code == null ? "The game exited" : `The game exited (code ${e.code})`);
      break;
    case "reverted":
      S.lastReport[e.game] = e.report;
      logLine(
        `Restored the game folder: ${plural(e.report.restored, "original file")} back, ${plural(e.report.removed, "mod file")} removed`,
        "ok",
      );
      break;
    case "subscriptions": {
      // Workshop subscriptions changed for the session, or undone after it.
      const what = [
        e.subscribed.length && `subscribed to ${plural(e.subscribed.length, "Workshop item")}`,
        e.unsubscribed.length && `unsubscribed from ${plural(e.unsubscribed.length, "Workshop item")}`,
      ].filter(Boolean);
      if (what.length) logLine(`${e.restored ? "Restored subscriptions: " : "For the session: "}${what.join(", ")}`, e.restored ? "ok" : "");
      // By title, when the game's Workshop items have been read.
      const listed = S.workshop.game === e.game && Array.isArray(S.workshop.list?.items) ? S.workshop.list.items : [];
      const title = (item) => listed.find((i) => i.id === item)?.title;
      for (const [item, why] of e.failed) logLine(`${title(item) ? `${title(item)} (Workshop item ${item})` : `Workshop item ${item}`}: ${why}`, "warn");
      break;
    }
    case "downloading":
      // Waited for before anything is deployed; logged when it starts and as it moves.
      if (S.session.phase !== "downloading") logLine(`Waiting for Steam to download ${plural(e.total, "Workshop item")}`);
      S.session.phase = "downloading";
      S.session.downloads = { done: e.done, total: e.total };
      break;
    case "downloads":
      S.session.phase = "deploying";
      S.session.downloads = null;
      logLine(
        {
          done: "Steam has downloaded them",
          stalled: "Steam is not downloading the rest: starting anyway (the game may get them itself)",
          skipped: "Launched without waiting for the downloads",
          gameDownloads: "The game downloads its Workshop items itself when it starts",
        }[e.end] || "Done waiting for downloads",
        e.end === "done" ? "ok" : e.end === "stalled" ? "warn" : "",
      );
      break;
    case "subscriptionsPending":
      logLine(`Workshop subscriptions not restored yet: ${e.message}. UMM tries again when it next starts, or from the Health tab.`, "warn");
      break;
    case "subscriptionsAdded":
      // Subscribed to in the game's own menu: kept, and on in the profile played.
      logLine(`Subscribed to while playing, added to ${e.profile}: ${plural(e.items.length, "Workshop item")}`, "ok");
      break;
    case "finished":
      S.session.phase = "idle";
      if (e.abandoned) logLine("Stopped waiting. Mods stay deployed until the game exits.", "warn");
      else if (!e.appeared) logLine("The game never started; the folder was restored.", "warn");
      else logLine(`Session over after ${fmtDuration(e.seconds)}`, "ok");
      refreshAll();
      break;
    case "failed":
      S.session.phase = "idle";
      logLine(e.message, "error");
      toast(e.message, "error");
      refreshAll();
      break;
  }
  renderMain();
  renderSidebar();
}
