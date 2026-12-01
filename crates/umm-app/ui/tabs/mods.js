import { api } from "../api.js";
import { importFrom, removeFromProfile, removeFromStore } from "../actions.js";
import { depIssuesDialog, depLine, saveProfile } from "../data.js";
import { fomodDialog } from "../dialogs/fomod.js";
import { patcherChip, pendingInstall, placementDialog } from "../dialogs/install.js";
import { $, fmtBytes, h, icon } from "../dom.js";
import { modIcon, workshopIcon, workshopId } from "../icons.js";
import { S, attempt, toast } from "../state.js";
import { loadGb } from "./gamebanana.js";
import { renderMain } from "../main.js";
import { loadNexus } from "./nexus.js";
import { tsUnpin, tsUnpinAll, tsUpdate } from "./thunderstore.js";
import { weiduPanel } from "./weidu.js";

// ----- Mods tab -----

/** Asks each source the game's mods come from for newer versions, at once. */
async function checkUpdates(d) {
  const game = S.gameId;
  S.modUpdates = { game, busy: true, map: {} };
  renderMain();
  const map = {};
  const failed = [];
  const jobs = [];
  if (d.game.thunderstore && d.mods.some((m) => m.thunderstore))
    jobs.push(
      api
        .tsSearch(game, { ...S.ts.query, text: "", installedOnly: true, offset: 0, limit: 1 })
        .then((p) => {
          for (const [full, , to] of p.updates || []) {
            const m = d.mods.find((x) => x.thunderstore === full);
            if (m) map[m.id] = { source: "thunderstore", to, full };
          }
        })
        .catch(() => failed.push("Thunderstore")),
    );
  if (d.mods.some((m) => m.nexusUrl))
    jobs.push(
      api
        .nexusUpdates(game)
        .then((us) => {
          for (const u of us) if (u.state === "newer") map[u.id] = { source: "nexus", to: u.newVersion };
        })
        .catch(() => failed.push("Nexus Mods")),
    );
  if (d.mods.some((m) => m.gamebananaUrl))
    jobs.push(
      api
        .gbUpdates(game)
        .then((us) => {
          for (const u of us) if (u.state === "newer") map[u.id] = { source: "gamebanana", to: u.newVersion };
        })
        .catch(() => failed.push("GameBanana")),
    );
  await Promise.all(jobs);
  if (S.gameId !== game) return;
  S.modUpdates = { game, busy: false, map };
  renderMain();
  const n = Object.keys(map).length;
  if (failed.length) toast(`Could not check ${failed.join(", ")}`, "error");
  else if (!jobs.length) toast("None of this game's mods come from a site UMM can check");
  else toast(n ? `${n} mod${n === 1 ? " has an update" : "s have updates"}` : "Every mod is up to date", "ok");
}

/** A row's "update available" chip: Thunderstore's installs at once, the others open their tab. */
function updateChip(u, playing) {
  const open = (tab, load) => () => {
    S.tab = tab;
    renderMain();
    load(true);
  };
  const go =
    u.source === "thunderstore"
      ? () => tsUpdate([u.full])
      : u.source === "nexus"
        ? open("nexus", loadNexus)
        : open("gamebanana", loadGb);
  const where = { thunderstore: "Update it now", nexus: "Open the Nexus Mods tab to update it", gamebanana: "Open the GameBanana tab to update it" }[u.source];
  return h("button", { class: "chip ok chip-button", disabled: playing, title: where, onclick: go }, u.to ? `Update to ${u.to}` : "Update available");
}


export function modsTab(d) {
  const playing = S.session.phase !== "idle" && S.session.game === S.gameId;
  const byId = Object.fromEntries(d.mods.map((m) => [m.id, m]));
  const entries = S.profile?.mods || [];
  const inProfile = new Set(entries.map((e) => e.id));
  const notIn = d.mods.filter((m) => !inProfile.has(m.id));
  // Steam Workshop items: in the profile's order where the game's own list loads them; for a
  // game that loads every subscribed item, the user's subscriptions are listed apart (on
  // unless the profile turns them off: unsubscribed from for its sessions).
  const control = d.game.workshop;
  const wsLoaded = S.workshop.game === S.gameId && Array.isArray(S.workshop.list?.items);
  const wsItems = wsLoaded ? S.workshop.list.items.filter((i) => i.subscribed) : [];
  const wsById = Object.fromEntries((wsLoaded ? S.workshop.list.items : []).map((i) => [i.id, i]));
  const wsNotIn = control === "profile" ? wsItems.filter((i) => !inProfile.has(`workshop:${i.id}`)) : [];
  const wsSubs = control === "steam" ? wsItems : [];
  const wsName = (i) => i.title || `Workshop item ${i.id}`;
  // A subscription listed apart, not in the profile's order.
  const apart = (e) => control === "steam" && !!wsById[workshopId(e.id)]?.subscribed;
  const visible = entries.filter((e) => !apart(e));
  const kept = entries.filter(apart);

  // The filter: words that must all be in a mod's name, id or source.
  const words = () => (S.modFilter || "").toLowerCase().split(/\s+/).filter(Boolean);
  const shows = (text) => words().every((w) => text.includes(w));
  // Each row, what it is found by, and whether it can be switched.
  const found = [];

  // Positions among the rows shown in order; subscriptions listed apart keep their place last.
  const move = async (from, to) => {
    if (to < 0 || to >= visible.length || from === to) return;
    const [e] = visible.splice(from, 1);
    visible.splice(to, 0, e);
    entries.splice(0, entries.length, ...visible, ...kept);
    renderMain();
    await saveProfile();
  };

  const rows = visible.map((e, i) => {
    const m = byId[e.id];
    // Reordering uses pointer events, not HTML drag and drop: the app's native file drop
    // (drop an archive on the window to import it) turns HTML drag and drop off in WebView2.
    const grip = h("span", { class: `grip ${playing ? "off" : ""}`, title: playing ? "" : "Drag to reorder" }, icon("grip"));
    if (!playing) {
      grip.addEventListener("pointerdown", (ev) => {
        // Hidden rows have no place to drop between: reordering waits for the filter to clear.
        if (ev.button !== 0 || words().length) return;
        ev.preventDefault();
        grip.setPointerCapture(ev.pointerId);
        const list = row.parentElement;
        row.classList.add("dragging");
        let target = i;
        // The position the row would end up at: before the first row whose middle is below
        // the pointer, counted without the row being dragged.
        const over = (y) => {
          // Locked rows (Workshop items Steam loads) have no place in the order.
          const rows = [...list.children].filter((r) => !r.classList.contains("locked"));
          const before = rows.findIndex((r) => {
            const b = r.getBoundingClientRect();
            return y < b.top + b.height / 2;
          });
          if (before === -1) return rows.length - 1;
          return before > i ? before - 1 : before;
        };
        const mark = () => {
          // Moving up, the row lands above the target row; moving down, below it.
          for (const [k, r] of [...list.children].entries()) {
            r.classList.toggle("drop-target", k === target && target < i);
            r.classList.toggle("drop-after", k === target && target > i);
          }
        };
        const onMove = (mv) => {
          target = over(mv.clientY);
          mark();
        };
        const onUp = () => {
          grip.removeEventListener("pointermove", onMove);
          grip.removeEventListener("pointerup", onUp);
          grip.removeEventListener("pointercancel", onUp);
          row.classList.remove("dragging");
          for (const r of list.children) r.classList.remove("drop-target", "drop-after");
          if (target !== i) move(i, target);
        };
        grip.addEventListener("pointermove", onMove);
        grip.addEventListener("pointerup", onUp);
        grip.addEventListener("pointercancel", onUp);
      });
    }
    // A mod whose installer's options are not chosen yet installs nothing: shown off, and
    // locked off, until they are.
    const waiting = m?.installer === "waiting";
    // Shown off, and locked off, until the mod can do anything: its installer's options
    // chosen, its WeiDU install done, its patcher run. A mod switched off stays switchable.
    const wid = workshopId(e.id);
    const wi = wid ? wsById[wid] || { id: wid, title: null, folder: null, gone: wsLoaded } : null;
    // A Workshop item in the order (the game's own list, or added in UMM) switches like a mod.
    const lock = wi
      ? null
      : waiting
        ? "Off until its install options are chosen"
        : e.enabled
          ? pendingInstall(m)
          : null;
    const on = e.enabled && !lock;
    const source = wi ? "steam workshop" : m?.thunderstore ? "thunderstore" : m?.nexusUrl ? "nexus mods" : m?.gamebananaUrl ? "gamebanana" : "";
    const text = `${wi ? wsName(wi) : m?.name || ""} ${e.id} ${source}`.toLowerCase();
    const row = h(
      "li",
      { class: `mod-row ${on ? "" : "disabled"} ${m || (wi && !wi.gone) ? "" : "missing"}`, hidden: !shows(text) },
      grip,
      h("span", { class: "order" }, i + 1),
      h(
        "label",
        { class: "toggle", title: lock || (on ? "Enabled" : "Disabled") },
        h("input", {
          type: "checkbox",
          checked: on,
          disabled: playing || !!lock,
          "aria-label": `Enable ${wi ? wsName(wi) : m?.name || e.id}`,
          onchange: async (ev) => {
            e.enabled = ev.target.checked;
            renderMain();
            await saveProfile();
          },
        }),
        h("span", { class: "track" }),
      ),
      wi ? workshopIcon(wi, wsName(wi)) : modIcon(S.gameId, e.id, m ? m.name : e.id),
      h(
        "div",
        { class: "mod-main" },
        h("div", { class: "mod-name" }, wi ? wsName(wi) : m ? m.name : e.id, !wi && (e.version || m?.version) && h("span", { class: "version" }, e.version || m.version)),
        h(
          "div",
          { class: "mod-meta" },
          wi
            ? wi.gone
              ? `Steam Workshop · ${wi.id} · removed from the Workshop: remove it from the profile`
              : wi.added
                ? `Steam Workshop · ${wi.id} · subscribed to while you play`
                : `Steam Workshop · ${wi.id}${wi.folder ? (wi.size ? ` · ${fmtBytes(wi.size)}` : "") : S.workshop.list?.gameDownloads ? " · the game downloads it when it starts" : " · not downloaded by Steam yet"}`
            : m
              ? `${m.thunderstore ? "Thunderstore · " : m.nexusUrl ? "Nexus Mods · " : m.gamebananaUrl ? "GameBanana · " : ""}${e.id} · ${m.files} file${m.files === 1 ? "" : "s"} · ${fmtBytes(m.size)}`
              : "No longer installed — remove it from the profile or import it again",
          S.modUpdates?.game === S.gameId && S.modUpdates.map[e.id] && updateChip(S.modUpdates.map[e.id], playing),
          m?.thunderstore && e.version
            ? h(
                "button",
                {
                  class: "chip chip-button",
                  disabled: playing,
                  title: `Pinned to ${e.version} in this profile${m.version !== e.version ? ` (latest installed: ${m.version})` : ""}. Click to follow the latest installed version instead.`,
                  onclick: () => tsUnpin(m.thunderstore),
                },
                "Pinned",
              )
            : m?.patcher
            ? patcherChip(m)
            : m?.installer === "waiting"
            ? h("button", { class: "chip warn chip-button", title: "Nothing of this mod is installed until its installer's options are chosen", onclick: () => fomodDialog(m) }, "Choose its install options")
            : m?.placement?.guessed &&
                h("button", { class: "chip warn chip-button", title: "UMM could not tell where this mod's files go", onclick: () => placementDialog(m) }, "Check deployment"),
          (() => {
            const issues = on && m ? (S.depIssues || []).filter((i) => i.modId === e.id) : [];
            if (!issues.length) return null;
            return h(
              "button",
              { class: "chip warn chip-button", disabled: playing, title: `Its stated dependencies:\n${issues.map(depLine).join("\n")}`, onclick: () => depIssuesDialog(m, issues) },
              issues.length === 1 ? "Missing a dependency" : `Missing ${issues.length} dependencies`,
            );
          })(),
        ),
      ),
      h(
        "div",
        { class: "row-actions" },
        m?.placeable &&
          (m.installer
            ? h("button", { class: "icon-btn", title: "Its installer's options, and where its files go", "aria-label": `Install options for ${m.name}`, disabled: playing, onclick: () => fomodDialog(m) }, icon("sliders"))
            : h("button", { class: "icon-btn", title: "Choose where its files go in the game folder", "aria-label": `Where ${m.name} installs`, disabled: playing, onclick: () => placementDialog(m) }, icon("sliders"))),
        m?.nexusUrl &&
          h("button", { class: "icon-btn", title: "Open its page on Nexus Mods", "aria-label": "Open on Nexus Mods", onclick: () => attempt(() => api.openNexusPage(m.nexusUrl)) }, "↗"),
        m?.gamebananaUrl &&
          h("button", { class: "icon-btn", title: "Open its page on GameBanana", "aria-label": "Open on GameBanana", onclick: () => attempt(() => api.openGbPage(m.gamebananaUrl)) }, "↗"),
        m?.thunderstore &&
          h("button", { class: "icon-btn", title: "Open its page on Thunderstore", "aria-label": "Open on Thunderstore", onclick: () => attempt(() => api.openPackagePage(S.gameId, m.thunderstore)) }, "↗"),
        wi &&
          h("button", { class: "icon-btn", title: "Open its Workshop page", "aria-label": "Open its Workshop page", onclick: () => attempt(() => api.openWorkshopWindow(S.gameId, wi.id)) }, "↗"),
        h("button", { class: "icon-btn", title: "Move up", "aria-label": "Move up", disabled: playing || i === 0, onclick: () => move(i, i - 1) }, icon("up")),
        h(
          "button",
          { class: "icon-btn", title: "Move down", "aria-label": "Move down", disabled: playing || i === visible.length - 1, onclick: () => move(i, i + 1) },
          icon("down"),
        ),
        h(
          "button",
          {
            class: "icon-btn",
            title: m && !(m.profiles || []).some((p) => p !== S.profileName) ? "Remove from this profile (no other profile uses it, so it is deleted)" : "Remove from this profile",
            "aria-label": "Remove from profile",
            disabled: playing,
            onclick: async () => {
              // An installed mod goes through UMM, which deletes it when no other profile has
              // it; a Workshop item or a mod no longer installed only leaves the list.
              if (m) return removeFromProfile(m);
              entries.splice(entries.indexOf(e), 1);
              renderMain();
              await saveProfile();
            },
          },
          "×",
        ),
      ),
    );
    found.push({ row, text, on: e.enabled, set: (v) => (e.enabled = v), switchable: !lock && !playing });
    return row;
  });

  const filterBar = visible.length + wsSubs.length > 5 && (() => {
    const count = h("span", { class: "muted small" });
    const apply = () => {
      let n = 0;
      for (const f of found) {
        f.row.hidden = !shows(f.text);
        if (!f.row.hidden) n++;
      }
      count.textContent = words().length ? `${n} of ${found.length}` : "";
    };
    // Switches every mod the filter shows.
    const setAll = async (enabled) => {
      let changed = false;
      for (const f of found) {
        if (f.switchable && shows(f.text) && f.on !== enabled) {
          f.set(enabled);
          changed = true;
        }
      }
      if (!changed) return;
      renderMain();
      await saveProfile();
    };
    const input = h("input", {
      type: "search",
      class: "mod-filter",
      placeholder: "Filter mods...",
      "aria-label": "Filter mods",
      value: S.modFilter || "",
      oninput: (ev) => {
        S.modFilter = ev.target.value;
        apply();
      },
    });
    setTimeout(apply);
    return h(
      "div",
      { class: "mod-filter-bar" },
      input,
      count,
      h("span", { class: "spacer" }),
      h("button", { class: "small ghost", disabled: playing, title: "Turn on every mod shown", onclick: () => setAll(true) }, "All on"),
      h("button", { class: "small ghost", disabled: playing, title: "Turn off every mod shown", onclick: () => setAll(false) }, "All off"),
    );
  })();

  // The user's subscriptions, for a game that loads every one: after the profile's mods, with
  // no place in the order. On unless the profile turns one off, which unsubscribes from it for
  // the session; one Steam no longer shows stays on, as it could not be subscribed to again.
  const subRows = wsSubs.map((i) => {
    const text = `${wsName(i)} workshop:${i.id} steam workshop`.toLowerCase();
    const entry = entries.find((e) => e.id === `workshop:${i.id}`);
    const on = i.gone || !entry || entry.enabled;
    const set = (v) => {
      if (entry) entry.enabled = v;
      else entries.push({ id: `workshop:${i.id}`, enabled: v });
    };
    const why = i.gone
      ? "Steam no longer shows it: it stays subscribed and on, as it could not be subscribed to again."
      : "Subscribed on Steam. Turned off, UMM unsubscribes from it while you play and subscribes again afterwards.";
    const row = h(
      "li",
      { class: `mod-row locked ${on ? "" : "disabled"}`, title: why, hidden: !shows(text) },
      h("span", { class: "grip off" }),
      h("span", { class: "order" }, ""),
      h(
        "label",
        { class: "toggle", title: i.gone ? why : on ? "Enabled" : "Disabled" },
        h("input", {
          type: "checkbox",
          checked: on,
          disabled: playing || i.gone,
          "aria-label": `Enable ${wsName(i)}`,
          onchange: async (ev) => {
            set(ev.target.checked);
            renderMain();
            await saveProfile();
          },
        }),
        h("span", { class: "track" }),
      ),
      workshopIcon(i, wsName(i)),
      h(
        "div",
        { class: "mod-main" },
        h("div", { class: "mod-name" }, wsName(i)),
        h(
          "div",
          { class: "mod-meta" },
          `Steam Workshop · ${i.id}${i.folder ? (i.size ? ` · ${fmtBytes(i.size)}` : "") : " · not downloaded by Steam yet"}`,
          h("span", { class: i.gone ? "chip warn" : "chip" }, i.gone ? "Removed from the Workshop" : "Subscribed on Steam"),
        ),
      ),
      h(
        "div",
        { class: "row-actions" },
        h("button", { class: "icon-btn", title: "Open its Workshop page", "aria-label": "Open its Workshop page", onclick: () => attempt(() => api.openWorkshopWindow(S.gameId, i.id)) }, "↗"),
      ),
    );
    found.push({ row, text, on, set, switchable: !i.gone && !playing });
    return row;
  });

  return h(
    "section",
    { class: "panel" },
    h(
      "div",
      { class: "toolbar" },
      h("div", {}, h("h2", {}, `Load order · ${S.profileName}`), h("p", { class: "muted" }, "Mods lower in the list win when two ship the same file.")),
      h(
        "div",
        { class: "toolbar-actions" },
        (() => {
          const pinned = entries.filter((e) => e.version && byId[e.id]?.thunderstore);
          return (
            pinned.length > 0 &&
            h(
              "button",
              {
                class: "ghost",
                disabled: playing,
                title: `Pinned in this profile: ${pinned.map((e) => `${byId[e.id].name} ${e.version}`).join(", ")}. Unpinned, they follow the latest installed version and are updated with the others. Nothing is installed now.`,
                onclick: tsUnpinAll,
              },
              `Unpin all (${pinned.length})`,
            )
          );
        })(),
        d.mods.some((m) => m.thunderstore || m.nexusUrl || m.gamebananaUrl) &&
          h(
            "button",
            { class: "ghost", onclick: () => checkUpdates(d), disabled: S.modUpdates?.busy && S.modUpdates.game === S.gameId },
            S.modUpdates?.busy && S.modUpdates.game === S.gameId ? "Checking..." : "Check for updates",
          ),
        h("button", { onclick: () => importFrom("archive"), disabled: playing || S.busy }, "Import archive..."),
        h("button", { onclick: () => importFrom("folder"), disabled: playing || S.busy }, "Import folder..."),
      ),
    ),
    weiduPanel(entries, byId, playing),
    filterBar,
    visible.length || subRows.length
      ? h("ol", { class: "mod-list" }, rows, subRows)
      : h(
          "div",
          { class: "empty drop-hint" },
          h("p", { class: "big" }, "No mods in this profile yet"),
          h("p", {}, "Import an archive (.zip, .7z or .rar) or a folder, or drop one onto this window."),
        ),
    wsNotIn.length > 0 &&
      h(
        "div",
        { class: "store-section" },
        h("h3", {}, "Subscribed on Steam, not in this profile"),
        h("p", { class: "muted small" }, "The game keeps these as they are in its own mod list. Add one to turn it on or off with this profile."),
        h(
          "ul",
          { class: "store-list" },
          wsNotIn.map((i) =>
            h(
              "li",
              {},
              workshopIcon(i, wsName(i)),
              h("div", { class: "mod-main" }, h("div", { class: "mod-name" }, wsName(i)), h("div", { class: "mod-meta" }, `Steam Workshop · ${i.id}`)),
              h(
                "div",
                { class: "row-actions" },
                h("button", { class: "small", disabled: playing, onclick: async () => {
                  entries.push({ id: `workshop:${i.id}`, enabled: true });
                  renderMain();
                  await saveProfile();
                } }, "Add"),
              ),
            ),
          ),
        ),
      ),
    notIn.length > 0 &&
      h(
        "div",
        { class: "store-section" },
        h("h3", {}, "Installed for this game, not in this profile"),
        h(
          "ul",
          { class: "store-list" },
          notIn.map((m) =>
            h(
              "li",
              {},
              modIcon(S.gameId, m.id, m.name),
              h(
                "div",
                { class: "mod-main" },
                h("div", { class: "mod-name" }, m.name),
                h("div", { class: "mod-meta" }, `${m.id} · ${m.files} files · ${fmtBytes(m.size)} · ${m.profiles?.length ? `in ${m.profiles.join(", ")}` : "in no profile"}`),
              ),
              h("div", { class: "row-actions" },
                h("button", { class: "small", disabled: playing, onclick: async () => {
                  entries.push({ id: m.id, enabled: true });
                  renderMain();
                  await saveProfile();
                } }, "Add"),
                // A mod other profiles use goes when the last of them removes it.
                !m.profiles?.length && h("button", { class: "small ghost danger-text", disabled: playing, onclick: () => removeFromStore(m) }, icon("trash"), "Delete"),
              ),
            ),
          ),
        ),
      ),
    S.busy && h("div", { class: "busy-bar" }, h("span", { class: "spinner" }), S.busy),
  );
}
