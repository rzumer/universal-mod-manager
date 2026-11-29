// UMM's own updates: a check at startup (unless turned off), a notice with the release's
// notes, and installing it (Windows) or opening its page. A development build has none.

import { api } from "./api.js";
import { h } from "./dom.js";
import { banner, modal } from "./modals.js";
import { attempt, toast } from "./state.js";

const KEY_AUTO = "umm.updates.auto";
const KEY_SKIP = "umm.updates.skip";

// Browser storage may be unavailable (a private window, the preview): then it is as if empty.
function load(key) {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}
function store(key, value) {
  try {
    if (value === null) localStorage.removeItem(key);
    else localStorage.setItem(key, value);
  } catch {
    /* not kept */
  }
}

export const autoCheck = () => load(KEY_AUTO) !== "off";
export function setAutoCheck(on) {
  store(KEY_AUTO, on ? null : "off");
}

/** At startup: checks, and shows a newer release unless it was skipped. */
export async function startupCheck() {
  if (api.isMock || !autoCheck()) return;
  let u;
  try {
    u = await api.checkUpdate();
  } catch {
    return; // Offline, GitHub unavailable, or a development build: nothing to say at startup.
  }
  if (u.version && load(KEY_SKIP) !== u.version) notice(u);
}

/** The sidebar's "Updates…": the version running, the startup check, and a check now. */
export async function updateSettings() {
  const version = await attempt(api.appVersion);
  if (await api.devBuild().catch(() => false)) {
    await modal({
      title: "Updates",
      body: h(
        "div",
        {},
        h("p", {}, `Version v${version ?? "0"}, a development build.`),
        h("p", { class: "muted" }, "Development builds don't check for or install updates. Set UMM_DATA to keep their data apart from an installed UMM's."),
      ),
      actions: [{ label: "Close", value: null, class: "primary", focus: true }],
    });
    return;
  }
  const box = h("input", { type: "checkbox", checked: autoCheck(), onchange: (e) => setAutoCheck(e.target.checked) });
  const choice = await modal({
    title: "Updates",
    body: h(
      "div",
      {},
      h("p", {}, `Currently installed version: v${version ?? "0"}.`),
      h("label", { class: "check" }, box, h("span", {}, "Check for a new version when UMM starts")),
    ),
    actions: [
      { label: "Close", value: null, class: "ghost" },
      { label: "Check now", value: "check", class: "primary", focus: true },
    ],
  });
  if (choice === "check") checkNow();
}

/** Checks now and always says what it found. */
export async function checkNow() {
  const u = await attempt(api.checkUpdate);
  if (!u) return;
  if (!u.version) return toast(`UMM v${u.current} is the latest version`, "ok");
  store(KEY_SKIP, null);
  notice(u);
}

function notice(u) {
  document.querySelector(".banner.update")?.remove();
  banner("info update", `UMM v${u.version} is available (you have v${u.current}).`, [
    h("button", { class: "small ghost", onclick: () => whatsNew(u) }, "What's new"),
    installButton(u),
    h(
      "button",
      {
        class: "small ghost",
        onclick: (e) => {
          store(KEY_SKIP, u.version);
          e.target.closest(".banner").remove();
        },
      },
      "Skip this version",
    ),
  ]);
}

function installButton(u) {
  if (!u.installable)
    return h("button", { class: "small primary", onclick: () => attempt(api.openReleasePage) }, "Download…");
  return h("button", { class: "small primary", onclick: () => install(u) }, "Install and restart");
}

async function whatsNew(u) {
  const choice = await modal({
    title: `What's new in UMM ${u.version}`,
    body: h("pre", { class: "release-notes" }, u.notes.trim() || "This release has no notes."),
    actions: [
      { label: "Release page", value: "page", class: "ghost" },
      { label: u.installable ? "Install and restart" : "Close", value: u.installable ? "install" : null, class: "primary", focus: true },
    ],
  });
  if (choice === "page") attempt(api.openReleasePage);
  if (choice === "install") install(u);
}

async function install(u) {
  const mb = u.size ? ` (${(u.size / 1048576).toFixed(1)} MB)` : "";
  const ok = await modal({
    title: `Install UMM ${u.version}?`,
    body: h("p", {}, `UMM downloads the installer${mb}, checks it against the release's checksum, and closes while it installs. Start UMM again once the installer is done.`),
    actions: [
      { label: "Cancel", value: false, class: "ghost" },
      { label: "Install", value: true, class: "primary", focus: true },
    ],
  });
  if (!ok) return;
  const status = h("span", {}, "Downloading the update…");
  const b = document.querySelector(".banner.update");
  b?.querySelector("div")?.replaceChildren(status);
  const off = await api.listen("update-progress", (p) => {
    status.textContent = p.total
      ? `Downloading the update… ${Math.round((p.done / p.total) * 100)}%`
      : `Downloading the update… ${(p.done / 1048576).toFixed(1)} MB`;
  });
  const res = await attempt(api.installUpdate);
  if (typeof off === "function") off();
  if (res === undefined) status.textContent = `UMM ${u.version} is available.`;
}
