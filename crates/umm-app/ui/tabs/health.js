import { changeInstall, revertNow } from "../actions.js";
import { stopWaiting } from "../session.js";
import { api } from "../api.js";
import { loadHealth, refreshAll } from "../data.js";
import { $, h } from "../dom.js";
import { phaseLabel } from "../panel.js";
import { modal } from "../modals.js";
import { S, attempt, toast } from "../state.js";
import { toolActions } from "../tools.js";

// ----- Health tab: the current or last session, then the doctor checks -----

export function reportView(r) {
  if (!r) return null;
  const lines = [
    `Restored ${r.restored} original file${r.restored === 1 ? "" : "s"}, removed ${r.removed} mod file${r.removed === 1 ? "" : "s"}.`,
  ];
  return h(
    "div",
    { class: "report" },
    h("p", {}, lines),
    r.keptGameVersions?.length > 0 && h("p", {}, `Kept the game's newer version of: ${r.keptGameVersions.join(", ")}`),
    r.quarantined?.length > 0 && h("p", {}, `Quarantined (changed during play): ${r.quarantined.join(", ")}`),
    r.savedSettings?.length > 0 && h("p", {}, `Settings kept for this profile: ${r.savedSettings.join(", ")}`),
    r.keptAside?.length > 0 &&
      h(
        "p",
        { title: r.keptAside.join("\n") },
        `Kept ${r.keptAside.length} file${r.keptAside.length === 1 ? "" : "s"} the game made for this profile; ${r.keptAside.length === 1 ? "it comes" : "they come"} back with it.`,
      ),
    r.dirsLeft?.length > 0 && h("p", { class: "muted" }, `Folders left because the game added files: ${r.dirsLeft.join(", ")}`),
  );
}

export function sessionView() {
  const s = S.session;
  const mine = s.game === S.gameId;
  const active = mine && s.phase !== "idle";
  return [
    active &&
      h(
        "div",
        { class: "live-card" },
        h("div", { class: "pulse" }),
        h(
          "div",
          {},
          h("h2", {}, phaseLabel(s.phase)),
          s.phase === "downloading"
            ? h("p", {}, `Steam is downloading the Workshop items this profile needs: ${s.downloads?.done ?? 0} of ${s.downloads?.total ?? "?"} in. The game starts once they are, or if Steam stops downloading.`)
            : h("p", {}, "UMM restores the game folder as soon as the game and every process it started have exited."),
        ),
        s.phase === "downloading"
          ? h("button", { class: "ghost", onclick: () => attempt(api.skipDownloads) }, "Launch anyway")
          : h("button", { class: "ghost", onclick: stopWaiting }, "Stop waiting"),
      ),
    !active && S.lastReport[S.gameId] && h("div", { class: "done-card" }, h("h2", {}, "Last session"), reportView(S.lastReport[S.gameId])),
  ];
}

// The session's step-by-step log, only once there is one for this game.
export function activityView() {
  const s = S.session;
  if (s.game !== S.gameId || !s.log.length) return null;
  return [h("h3", {}, "Activity"), h("ol", { class: "log" }, s.log.map((l) => h("li", { class: l.kind }, h("time", {}, l.time), l.text)))];
}

/// Imports the loader mod the game definition expects, under the id it expects.
async function importLoader(id) {
  const path = await attempt(() => api.pickPath("archive"));
  if (!path) return;
  await attempt(() => api.importMod(S.gameId, path, S.profileName, id), `Imported ${id}`);
  await refreshAll();
}

/// Copies what a bug report needs (versions, the game's definition, health, the end of UMM's
/// log), or shows it to copy by hand when the clipboard refuses.
async function copyDiagnostics() {
  const text = await attempt(() => api.diagnostics(S.gameId));
  if (!text) return;
  try {
    await navigator.clipboard.writeText(text);
    toast("Diagnostics copied: paste them into your issue", "ok");
  } catch {
    await modal({
      title: "Diagnostics",
      body: [h("p", {}, "Copy this into your issue:"), h("textarea", { class: "config-text", readonly: true, "aria-label": "Diagnostics" }, text)],
      actions: [{ label: "Close", value: null, class: "primary", focus: true }],
    });
  }
}

/// Undoes the Workshop subscription changes a session left for this game, then checks again.
async function restoreSubscriptions() {
  const game = S.gameId;
  const [r] = (await attempt(() => api.restoreSubscriptions(game))) || [];
  if (r?.restored) toast("Workshop subscriptions restored", "ok");
  else if (r?.message) toast(r.message, "error");
  if (S.gameId === game) loadHealth();
}

// The button that fixes a finding, when one does.
function fixButton(fix) {
  const playing = S.session.phase !== "idle" && S.session.game === S.gameId;
  switch (fix?.kind) {
    case "revert":
      return h("button", { class: "small", onclick: revertNow, disabled: playing, title: playing ? "The game is running: UMM restores the folder when it exits." : null }, "Restore now");
    case "setGameFolder":
      return h("button", { class: "small", onclick: changeInstall }, "Set folder...");
    case "openFolder":
      return h("button", { class: "small ghost", onclick: () => attempt(() => api.openFolder(fix.path)) }, "Open folder");
    case "importLoader":
      return h("button", { class: "small", onclick: () => importLoader(fix.id) }, "Import...");
    case "downloadTool":
      return toolActions(fix.tool, async () => {
        await refreshAll();
        await loadHealth();
      });
    case "restoreSubscriptions":
      return h("button", { class: "small", onclick: restoreSubscriptions, disabled: playing }, "Restore now");
    default:
      return null;
  }
}

/// A finding as shown: subscriptions left changed are this session's while it runs (before the
/// game starts too, waiting for downloads), restored when it ends.
function shown(f) {
  const playing = S.session.phase !== "idle" && S.session.game === S.gameId;
  const left = "Workshop subscriptions from a session not restored: ";
  if (!playing || f.fix?.kind !== "restoreSubscriptions" || !f.message.startsWith(left)) return f;
  return { level: "info", message: `Workshop subscriptions changed for this session (${f.message.slice(left.length)}): restored when the game exits`, fix: null };
}

export function healthTab() {
  const findings =
    S.health === "loading" || S.health === null
      ? h("div", { class: "loading" }, h("span", { class: "spinner" }), S.healthVerifying ? "Reading every installed mod's files..." : "Checking...")
      : h(
          "ul",
          { class: "findings" },
          S.health.map(shown).map((f) => h("li", { class: f.level }, h("span", { class: "badge" }, f.level), h("span", { class: "finding-text" }, f.message), fixButton(f.fix))),
        );
  const busy = S.health === "loading";
  return h(
    "section",
    { class: "panel" },
    sessionView(),
    h(
      "div",
      { class: "toolbar" },
      h("h2", {}, "Health check"),
      h(
        "div",
        { class: "toolbar-actions" },
        h("button", { onclick: () => loadHealth(), disabled: busy }, "Run again"),
        h(
          "button",
          {
            onclick: () => loadHealth(true),
            disabled: busy,
            title: "Reads every file of every installed mod and compares it with what was imported. Takes a while for big mods.",
          },
          "Verify files",
        ),
        h("button", { class: "ghost", onclick: copyDiagnostics, title: "Copies UMM's version, this game's definition and health, and the end of UMM's log, for a bug report." }, "Copy diagnostics"),
      ),
    ),
    findings,
    activityView(),
  );
}
