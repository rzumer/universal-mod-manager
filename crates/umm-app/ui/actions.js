import { api } from "./api.js";
import { logLine } from "./session.js";
import { loadGame, refreshAll } from "./data.js";
import { fomodDialog } from "./dialogs/fomod.js";
import { patcherDialog, placementDialog } from "./dialogs/install.js";
import { $, h, plural } from "./dom.js";
import { confirmModal, modal } from "./modals.js";
import { S, attempt, toast } from "./state.js";
import { renderMain } from "./main.js";

// ---------- actions ----------

export async function changeInstall() {
  const path = await attempt(() => api.pickPath("folder"));
  if (!path) return;
  await attempt(() => api.setInstallPath(S.gameId, path), "Game folder set");
  await refreshAll();
}

/// A new profile, in one step: its name, and whether it starts as a copy of the profile shown
/// (its mods and their order) or empty.
export async function newProfile() {
  const from = S.profileName;
  const taken = new Set((S.details?.profiles || []).map((p) => p.toLowerCase()));
  const input = h("input", { type: "text", placeholder: "e.g. Vanilla+, Hardcore", "aria-label": "Name" });
  const hint = h("span", { class: "field-hint", hidden: true }, "A profile has this name already.");
  const option = (value, text, checked) =>
    h("label", {}, h("input", { type: "radio", name: "profile-start", value, checked }), h("span", {}, text));
  const choices = h(
    "div",
    { class: "choices", role: "radiogroup", "aria-label": "Start from" },
    option("copy", `A copy of "${from}"`, true),
    option("empty", "Empty", false),
  );
  const done = modal({
    title: "New profile",
    body: [h("label", { class: "field" }, h("span", {}, "Name"), input, hint), h("div", { class: "field" }, h("span", {}, "Start from"), choices)],
    actions: [
      { label: "Cancel", value: null, class: "ghost" },
      { label: "Create", value: "create", class: "primary" },
    ],
  });
  const create = $("#modal-root .primary");
  const check = () => {
    const name = input.value.trim();
    const clash = taken.has(name.toLowerCase());
    hint.hidden = !clash;
    create.disabled = !name || clash;
  };
  check();
  input.addEventListener("input", check);
  input.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !create.disabled) create.click();
  });
  setTimeout(() => input.focus());
  if ((await done) !== "create") return;
  const name = input.value.trim();
  const copy = choices.querySelector("input:checked")?.value === "copy";
  const p = await attempt(() => api.createProfile(S.gameId, name, copy ? from : null), `Created ${name}`);
  if (p) {
    S.profileName = name;
    await loadGame();
  }
}

export async function deleteProfile() {
  // The mods no other profile uses go with it, as removing them from it would.
  const only = (S.details?.mods || []).filter((m) => m.profiles?.length === 1 && m.profiles[0] === S.profileName);
  const names = only.map((m) => m.name);
  const ok = await confirmModal(
    `Delete "${S.profileName}"?`,
    `The profile and its runtime folder will be deleted. Any mods not used by other profiles will also be deleted.`,
    "Delete profile",
    true,
  );
  if (!ok) return;
  if ((await attempt(() => api.deleteProfile(S.gameId, S.profileName), "Profile deleted")) === undefined) return;
  // Default when the game still has it, else its first (see loadGame).
  S.profileName = "";
  await loadGame();
}

/// Renames the profile shown, with what UMM keeps for it (its configs, its copies of mods'
/// settings files).
export async function renameProfile() {
  const from = S.profileName;
  const taken = new Set((S.details?.profiles || []).filter((p) => p !== from).map((p) => p.toLowerCase()));
  const input = h("input", { type: "text", value: from, "aria-label": "Name" });
  const hint = h("span", { class: "field-hint", hidden: true }, "A profile has this name already.");
  const done = modal({
    title: `Rename "${from}"`,
    body: h("label", { class: "field" }, h("span", {}, "Name"), input, hint),
    actions: [
      { label: "Cancel", value: null, class: "ghost" },
      { label: "Rename", value: "rename", class: "primary" },
    ],
  });
  const rename = $("#modal-root .primary");
  const check = () => {
    const name = input.value.trim();
    const clash = taken.has(name.toLowerCase());
    hint.hidden = !clash;
    rename.disabled = !name || clash || name === from;
  };
  check();
  input.addEventListener("input", check);
  input.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !rename.disabled) rename.click();
  });
  setTimeout(() => input.select());
  if ((await done) !== "rename") return;
  const name = input.value.trim();
  const p = await attempt(() => api.renameProfile(S.gameId, from, name), `Renamed to ${name}`);
  if (!p) return;
  S.profileName = p.name;
  await loadGame();
}

export async function importFrom(kind) {
  const path = await attempt(() => api.pickPath(kind));
  if (path) await importPath(path);
}

export async function importPath(path) {
  return importPaths([path]);
}

/// Imports one mod after another. With a single mod, UMM then asks what it still needs (its
/// install options, or where its files go); with several, those wait in the mod list.
export async function importPaths(paths) {
  if (!S.gameId || !paths.length) return;
  const done = [];
  for (const path of paths) {
    S.busy = `Importing ${path.split(/[\\/]/).pop()}...`;
    renderMain();
    const m = await attempt(() => api.importMod(S.gameId, path, S.profileName));
    if (m) done.push(m);
  }
  S.busy = false;
  if (done.length === 1) toast(`Imported ${done[0].name} (${done[0].files} files) into ${S.profileName}`, "ok");
  else if (done.length > 1) {
    const waiting = done.filter((m) => m.installer === "waiting").length;
    toast(`Imported ${done.length} mods into ${S.profileName}${waiting ? `; ${waiting} ${waiting === 1 ? "needs its" : "need their"} install options chosen` : ""}`, "ok");
  }
  await refreshAll();
  if (paths.length === 1) await afterInstall(done[0]);
}

/// Asks what a new mod still needs: its installer's options, or where its files go when UMM
/// could not tell.
/// `fresh`: a new mod, not an update; cancelling its installer removes it again, since
/// nothing of it would ever be installed.
export async function afterInstall(m, fresh = true) {
  // A patcher does nothing until it has run: offered right away.
  const mod = S.details?.mods?.find((x) => x.id === m?.id);
  if (fresh && mod?.patcher) return patcherDialog(mod);
  if (m?.installer === "waiting") {
    const saved = await fomodDialog(m);
    if (!saved && fresh) {
      await attempt(() => api.removeMod(S.gameId, m.id), `Cancelled installing ${m.name}`);
      await refreshAll();
    }
  } else if (m?.placement?.guessed) await placementDialog(m, true);
}

/// What deleting a Thunderstore package breaks, for its confirmation.
/// A deletion's warning, with the installed packages that need the mod listed one per line,
/// by the names the Mods tab shows.
async function deleteBody(m, why) {
  const named = (full) =>
    (S.details?.mods || []).find((x) => x.thunderstore?.toLowerCase() === full.toLowerCase())?.name ||
    full.split("-").slice(1).join("-").replaceAll("_", " ");
  // Names as the Mods tab shows them: Thunderstore packages by `Owner-Name`, others by name.
  const dependents = m.thunderstore
    ? ((await attempt(() => api.tsDependents(S.gameId, m.id))) || []).map(named)
    : m.nexusUrl || m.gamebananaUrl || m.modioUrl
      ? (await attempt(() => api.requiredBy(S.gameId, m.id))) || []
      : [];
  return [
    h("p", {}, `${why} This cannot be undone.`),
    dependents.length > 0 && h("p", {}, dependents.length === 1 ? "This mod needs it and may stop working:" : "These mods need it and may stop working:"),
    dependents.length > 0 && h("ul", { class: "dependents" }, dependents.map((d) => h("li", {}, d))),
  ];
}

/// Deletes a mod no profile has from UMM.
export async function removeFromStore(m) {
  const ok = await confirmModal(`Delete ${m.name}?`, await deleteBody(m, "No profile uses it."), "Delete mod", true);
  if (!ok) return;
  await attempt(() => api.removeMod(S.gameId, m.id), `Deleted ${m.name}`);
  await refreshAll();
}

/// Removes an installed mod from the current profile; when no other profile has it, it is
/// deleted from UMM, once confirmed. Returns whether anything changed.
export async function removeFromProfile(m) {
  const elsewhere = (m.profiles || []).some((p) => p !== S.profileName);
  if (!elsewhere) {
    const ok = await confirmModal(
      `Delete ${m.name}?`,
      await deleteBody(m, "No other profile uses it, so removing it from this profile deletes it from UMM."),
      "Delete mod",
      true,
    );
    if (!ok) return false;
  }
  const deleted = await attempt(() => api.removeFromProfile(S.gameId, S.profileName, m.id), null);
  if (deleted === undefined) return false;
  if (deleted) toast(`Deleted ${m.name}`, "ok");
  await refreshAll();
  return true;
}

export async function revertNow() {
  const r = await attempt(() => api.revert(S.gameId));
  if (r) {
    S.lastReport[S.gameId] = r;
    // Into this game's activity, as a session's own restore is.
    if (S.session.game !== S.gameId) S.session = { game: S.gameId, phase: "idle", log: [] };
    logLine(`Restored the game folder: ${plural(r.restored, "original file")} back, ${plural(r.removed, "mod file")} removed`, "ok");
    toast("Game folder restored", "ok");
  }
  await refreshAll();
}

export async function deleteAllData() {
  const g = S.details.game;
  const input = h("input", { type: "text", "aria-label": "Game id", placeholder: g.id });
  const v = await modal({
    title: `Remove ${g.name} from UMM?`,
    body: [
      h("p", {}, `This removes the game from UMM and permanently deletes its definition, ${S.details.mods.length} mod(s), every profile and its settings. The game itself is not touched. You can add it again from Steam later.`),
      h("label", { class: "field" }, h("span", {}, `Type ${g.id} to confirm`), input),
    ],
    actions: [
      { label: "Cancel", value: null, class: "ghost" },
      { label: "Remove game", value: "go", class: "danger" },
    ],
  });
  if (v !== "go") return;
  if (input.value.trim() !== g.id) {
    toast("The id did not match; nothing was deleted.", "error");
    return;
  }
  const done = await attempt(async () => (await api.deleteGameData(g.id), true), `Removed ${g.name}`);
  if (!done) return;
  S.gameId = null;
  S.details = null;
  S.profileName = "Default";
  await refreshAll();
}
