import { api } from "./api.js";
import { fmtBytes, h, icon } from "./dom.js";
import { renderMain } from "./main.js";
import { modal } from "./modals.js";
import { S, attempt, toast } from "./state.js";

/// Saves a copy of the user's, by tool.
const CHOOSE = {
  weidu: (p) => api.setWeiduExe(p),
  frosty: (p) => api.setFrostyExe(p),
};

/// The buttons that get a tool (`{ id, name, page, download, choose }`), the same wherever it
/// is needed: its releases page, UMM's download where it has one, and a copy of the user's
/// where UMM can use one. `done` runs once it is there.
export function toolActions(t, done) {
  const choose = async () => {
    const p = await attempt(() => api.pickPath("exe"));
    if (!p) return;
    if ((await attempt(() => CHOOSE[t.id](p), `${t.name} chosen`)) === undefined) return;
    await done();
  };
  return h(
    "span",
    { class: "fix-pair" },
    h("button", { class: "link", onclick: () => attempt(() => api.openWebPage(t.page)) }, `Get ${t.name}`, icon("external")),
    t.download && h("button", { class: "small", disabled: !!S.busy, onclick: async () => (await downloadTool(t.id)) && (await done()) }, "Download..."),
    t.choose && CHOOSE[t.id] && h("button", { class: "small ghost", onclick: choose }, "Choose..."),
  );
}

// ----- programs UMM downloads when asked -----

/// Downloads a third-party program (`weidu`, `me3`) after saying what it is, how big, where it
/// comes from and under which license. True once it is there.
export async function downloadTool(id) {
  const o = await attempt(() => api.toolOffer(id));
  if (o === undefined) return false;
  if (o === null) {
    toast("UMM cannot download this program for this system", "error");
    return false;
  }
  if (!o.installed) {
    const ok = await modal({
      title: `Download ${o.name}?`,
      body: [
        h("p", {}, `UMM downloads ${o.name} ${o.version} (${fmtBytes(o.size)}) from its project's releases on GitHub, checks it against the checksum UMM expects, and keeps it in its tools folder.`),
        h(
          "p",
          { class: "muted small" },
          `${o.name} is not part of UMM. License: ${o.licence}. `,
          h("button", { class: "link", onclick: () => attempt(() => api.openWebPage(o.source)) }, o.source.replace("https://", ""), icon("external")),
        ),
      ],
      actions: [
        { label: "Cancel", value: null },
        { label: "Download", value: true, class: "primary", focus: true },
      ],
    });
    if (!ok) return false;
  }
  S.busy = `Downloading ${o.name}...`;
  renderMain();
  const r = await attempt(() => api.downloadTool(id), `${o.name} ${o.version} downloaded`);
  S.busy = false;
  renderMain();
  return r !== undefined;
}
