// In-memory stand-in for the Tauri backend, used only when ui/index.html is opened in an
// ordinary browser (python -m http.server from crates/umm-app, then /ui/index.html).
// Not part of the app: Tauri serves only the ui/ folder.

const listeners = {};
const emit = (event, payload) => (listeners[event] || []).forEach((cb) => cb(payload));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
// Protected game files mods were allowed to replace: `<mod>/<target>`.
const allowedReplaces = new Set();
// The sample Steam session: signed in once the sign-in page is opened.
const mockSteam = { signedIn: false, subscribed: new Set() };
/// A square icon in two colours, as a `data:` URL.
const mockIcon = (bg, fg) =>
  "data:image/svg+xml;base64," +
  btoa(`<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><rect width="64" height="64" rx="12" fill="${bg}"/><path d="M14 46 L28 24 L38 38 L44 30 L52 46 Z" fill="${fg}"/><circle cx="44" cy="20" r="6" fill="${fg}"/></svg>`);

// The programs started with each game ([launch] helpers).
const helpers = { "example-unity-game": ["C:\\Tools\\LiveSplit\\LiveSplit.exe"] };
let pickedHelper = 0;
let frostyExe = null;

// Whether the Actions tab is showing.
const onActions = () => !!document.querySelector(".helpers-action");

const games = {
  "example-unity-game": {
    id: "example-unity-game",
    name: "Example Unity Game",
    install: "D:\\SteamLibrary\\steamapps\\common\\Example Game",
    foundVia: "steam",
    // `?deployed` leaves mods deployed, as after a crash.
    deployed: new URLSearchParams(location.search).has("deployed"),
    running: false,
    canLaunch: true,
    loader: "bepinex",
    setup: "BepInEx",
    community: "example-game",
    inject: "doorstop",
  },
  "example-asi-game": {
    id: "example-asi-game",
    name: "Example ASI Game",
    install: null,
    foundVia: null,
    deployed: false,
    running: false,
    canLaunch: true,
    loader: "asi",
    setup: "Loader from the game definition",
    community: null,
    inject: "files",
  },
};
games["example-unity-game"].thunderstore = true;
games["example-asi-game"].thunderstore = false;

// A small Thunderstore community, with drawn icons (the preview has no network).
const tsPackages = [
  { fullName: "BepInEx-BepInExPack", updated: "2025-11-02T10:12:00Z", icon: mockIcon("#7c3aed", "#ddd6fe"), owner: "BepInEx", name: "BepInExPack", description: "BepInEx pack for Mono Unity games. Preconfigured and ready to use.", categories: ["Libraries"], rating: 1048, downloads: 34_438_007, latest: "5.4.2305", size: 600_000, deps: [] },
  { fullName: "Ann-Lantern_Tweaks", updated: "2026-10-18T18:40:21.120000Z", icon: mockIcon("#d97706", "#fde68a"), owner: "Ann", name: "Lantern_Tweaks", description: "Brighter, longer-lasting lanterns and a configurable flicker.", categories: ["Mods", "Client-side"], rating: 312, downloads: 1_204_331, latest: "1.2.0", size: 48_000, deps: ["BepInEx-BepInExPack", "Lib-CoreAPI"] },
  { fullName: "Lib-CoreAPI", updated: "2026-08-30T07:05:00Z", icon: mockIcon("#0891b2", "#a5f3fc"), owner: "Lib", name: "CoreAPI", description: "Shared networking and config helpers used by many mods.", categories: ["Libraries"], rating: 840, downloads: 9_874_002, latest: "2.0.1", size: 220_000, deps: ["BepInEx-BepInExPack"] },
  { fullName: "Bob-Quiet_Footsteps", updated: "2024-03-09T21:30:00Z", icon: mockIcon("#16a34a", "#bbf7d0"), owner: "Bob", name: "Quiet_Footsteps", description: "Makes footsteps quieter in the fog.", categories: ["Audio", "Client-side"], rating: 95, downloads: 402_118, latest: "0.4.0", size: 12_000, deps: ["BepInEx-BepInExPack"] },
  { fullName: "Old-Map_Pins", updated: "2022-06-14T12:00:00Z", icon: mockIcon("#dc2626", "#fecaca"), owner: "Old", name: "Map_Pins", description: "Pins on the map. Replaced by the base game's own pins.", categories: ["Mods"], rating: 40, downloads: 88_000, latest: "1.0.3", size: 30_000, deps: [], deprecated: true },
];
const linkOurs = { ror2mm: false, nxm: false };
// Workshop items seen while browsing, by id: what the list of the game's items shows of one
// added to a profile from there.
const wsKnown = new Map();
// "Launch anyway" while a launch waits for Workshop downloads (`?downloads`).
let skipDownloads = false;
// Games with Workshop subscriptions an earlier session left changed (`?subspending`).
const subsPending = new Set(new URLSearchParams(location.search).has("subspending") ? ["example-unity-game"] : []);
const linkOthers = {
  ror2mm: String.raw`"C:\Users\you\AppData\Local\Programs\r2modman\r2modman.exe" "%1"`,
  nxm: String.raw`"C:\Program Files\Black Tree Gaming Ltd\Vortex\Vortex.exe" -d "%1"`,
};
const q = new URLSearchParams(location.search);
// `?nopick` makes the Unity game unknown to Nexus; `?unrecognised` makes downloads unknown
// by hash.
const nexusDomains = { "example-unity-game": null, "example-asi-game": null };
// GameBanana: the game each UMM game is set to (null: not set), and its mods. `?gbpick`
// previews a game not found by its name.
const gbGames = { "example-unity-game": null, "example-asi-game": null };
const gbMods = [
  { modId: 428457, name: "Gaster Blaster", author: "BlueSheep3", version: "1.2", category: "Game files", likes: 62, views: 199184, updated: 1678916491, rated: false, obsolete: false, hasFiles: true },
  { modId: 496958, name: "Red & Yellow", author: "Joe Applebrook", version: "1.4.0", category: "Gameplay", likes: 151, views: 402113, updated: 1786599226, rated: true, obsolete: false, hasFiles: true },
  { modId: 233745, name: "Old Font Pack", author: "Someone", version: "0.9", category: "Text changes", likes: 4, views: 2210, updated: 1500000000, rated: false, obsolete: true, hasFiles: true },
];
const gbFiles = {
  496958: [
    { fileId: 1782602, name: "red_and_yellow_v140.zip", description: "v1.4.0", version: null, size: 39_103_150, added: 1786599226, downloads: 1200, clean: true, containsExe: [] },
    { fileId: 1472284, name: "red_and_yellow_v120_mac.zip", description: "v1.2.0 (Mac)", version: null, size: 68_352_833, added: 1751782767, downloads: 300, clean: true, containsExe: [], platform: "Mac" },
    { fileId: 1307994, name: "red_and_yellow_v120.zip", description: "v1.2.0", version: null, size: 38_125_640, added: 1729967498, downloads: 5400, clean: true, containsExe: [] },
  ],
};
const gbFilesOf = (modId) =>
  gbFiles[modId] || [{ fileId: modId * 10, name: `mod_${modId}.zip`, description: "", version: null, size: 1_408_780, added: 1678916481, downloads: 77916, clean: true, containsExe: ["DeltaPatcher.exe"] }];
// mod.io: whether a key is saved (`?modiokey` starts with one), the game each UMM game is set
// to, and its mods.
let modioKeySet = q.has("modiokey");
const modioGames = { "example-unity-game": null, "example-asi-game": null };
const modioMods = [
  { modId: 1792770, name: "Mod Hub", author: "GoldBl4d3", summary: "A centralized hub for modding user interfaces.", downloads: 3714663, subscribers: 610096, rating: "Very Positive", updated: 1700000000, mature: false, tags: ["Framework"] },
  { modId: 2100331, name: "Brighter Objects", author: "Lumen", summary: "Makes minerals, artifacts and objectives easier to spot.", downloads: 2510000, subscribers: 401000, rating: "Overwhelmingly Positive", updated: 1760000000, mature: false, tags: ["Visual"] },
  { modId: 3004410, name: "Gorier Bugs", author: "Splat", summary: "More of what happens when a bug meets a shotgun.", downloads: 88000, subscribers: 12000, rating: "Mostly Positive", updated: 1730000000, mature: true, tags: ["Visual"] },
];
const modioFilesOf = (modId) =>
  modId === 1792770
    ? [
        { fileId: 9002, name: "modhub-1.2.5.zip", version: "1.2.5", changelog: "Works with the season 5 update.", size: 1_760_000, added: 1700000000, clean: true, platform: null },
        { fileId: 9001, name: "modhub-1.2.4.zip", version: "1.2.4", changelog: "Fixes.", size: 1_680_000, added: 1690000000, clean: true, platform: null },
      ]
    : [{ fileId: modId * 10, name: `mod_${modId}.zip`, version: "1.0", changelog: "", size: 820_000, added: 1700000000, clean: true, platform: null }];
const nexusFiles = [
  { fileId: 4100, name: "Lantern Light", version: "2.0.1", category: "MAIN", size: 1_800_000, date: 300, description: "Everything in one archive.", old: false, group: 1 },
  { fileId: 4101, name: "Warm Colours", version: "2.0.1", category: "OPTIONAL", size: 220_000, date: 290, description: "Orange light instead of white.", old: false, group: 2 },
  { fileId: 3900, name: "Lantern Light", version: "1.9", category: "OLD_VERSION", size: 1_700_000, date: 200, description: null, old: true, group: 1 },
];
const nexusMods = [
  { modId: 77, name: "Lantern Light", summary: "Warmer, brighter lanterns that light the whole road.", author: "Ann", version: "2.0.1", endorsements: 914, downloads: 23_762, updatedAt: "2026-10-03T22:17:02Z", category: "Visuals" },
  { modId: 12, name: "Quieter Footsteps", summary: "Footsteps at half volume, so the music carries.", author: "Bob", version: "1.2", endorsements: 410, downloads: 9_120, updatedAt: "2025-03-14T00:07:39Z", category: "Audio" },
  { modId: 31, name: "Road Signs Reworked", summary: "Readable road signs with the real town names.", author: "Cy", version: "0.8", endorsements: 88, downloads: 1_204, updatedAt: "2024-07-06T14:59:11Z", category: "Visuals" },
  { modId: 45, name: "Lantern Oil Never Runs Out", summary: "For those who would rather not count oil.", author: "Dee", version: "1.0", endorsements: 52, downloads: 3_301, updatedAt: "2023-01-01T00:00:00Z", category: "Cheats" },
];
let nexusPending = null;
/// Games whose mods are deployed as zips by default: the folder.
const zipMods = {};

/// What a mod from a mod site needs, as kept with it: `key` is the field of an installed mod
/// holding its number on that site.
function siteRequires(m) {
  if (m.nexusMod === 77) return [{ site: "nexus", key: "nexusMod", siteModId: 12, name: "Quieter Footsteps", url: "https://www.nexusmods.com/exampleunitygame/mods/12" }];
  if (m.gbMod === 496958) return [{ site: "gamebanana", key: "gbMod", siteModId: 428457, name: "Gaster Blaster", url: "https://gamebanana.com/mods/428457" }];
  if (m.modioMod === 2100331) return [{ site: "modio", key: "modioMod", siteModId: 1792770, name: "Mod Hub", url: "https://mod.io/g/example/m/1792770" }];
  return null;
}

/// What a mod.io mod requires: installed with its latest file, or turned on.
async function modioRequired(game, modId, profile) {
  const required = [];
  for (const r of handlers.modio_files({ game, modId }).requires) {
    const entry = profiles[game][profile].mods.find((e) => e.id === r.installed);
    if (!r.installed) {
      const done = await handlers.modio_install({ game, modId: r.modId, fileId: modioFilesOf(r.modId)[0].fileId, profile });
      required.push({ name: r.name, id: done.id, outcome: "installed", error: null });
    } else if (!entry || !entry.enabled) {
      if (entry) entry.enabled = true;
      else profiles[game][profile].mods.push({ id: r.installed, enabled: true });
      required.push({ name: r.name, id: r.installed, outcome: "turnedOn", error: null });
    }
  }
  return required;
}
// The Configs tab's files: a BepInEx config of each setting type, and a plain one.
const mockConfigs = {
  "BepInEx/config/BepInEx.cfg": {
    file: { path: "BepInEx/config/BepInEx.cfg", name: "BepInEx.cfg", version: null, guid: null, size: 4200, modifiedUnix: 1795400000, bepinex: true },
    sections: [
      { name: "Logging.Console", entries: [
        { key: "Enabled", value: "true", description: "Enables showing a console for log output.", kind: "Boolean", default: "false", acceptable: [], range: null },
        { key: "LogLevels", value: "Fatal, Error, Warning, Message, Info", description: "Only displays the specified log levels in the console output.", kind: "LogLevel", default: "Fatal, Error, Warning, Message, Info", acceptable: ["None", "Fatal", "Error", "Warning", "Message", "Info", "Debug", "All"], range: null },
      ] },
    ],
  },
  "BepInEx/config/com.example.betterui.cfg": {
    file: { path: "BepInEx/config/com.example.betterui.cfg", name: "Better UI", version: "2.1.0", guid: "com.example.betterui", size: 900, modifiedUnix: 1795410000, bepinex: true },
    sections: [
      { name: "General", entries: [
        { key: "Show Clock", value: "true", description: "Show the clock in the top right corner.", kind: "Boolean", default: "true", acceptable: [], range: null },
        { key: "Scale", value: "1.25", description: "How big the interface is.", kind: "Single", default: "1", acceptable: [], range: ["0.5", "2"] },
        { key: "Toggle Key", value: "F8", description: "Shows or hides the interface.", kind: "KeyboardShortcut", default: "F8", acceptable: [], range: null },
      ] },
      { name: "Colors", entries: [
        { key: "Theme", value: "Dark", description: "", kind: "Theme", default: "Dark", acceptable: ["Dark", "Light", "System"], range: null },
      ] },
    ],
  },
  "BepInEx/config/lantern/settings.json": {
    file: { path: "BepInEx/config/lantern/settings.json", name: "settings.json", version: null, guid: null, size: 60, modifiedUnix: 1795300000, bepinex: false },
    text: '{\n  "brightness": 1.4,\n  "warm": true\n}\n',
  },
  // A mod's settings file in the game folder: the profile's copy.
  "@game/Example_Data/hd-textures.ini": {
    file: { path: "@game/Example_Data/hd-textures.ini", owner: "hd-textures", name: "hd-textures.ini", version: null, guid: null, size: 48, modifiedUnix: 1795400000, bepinex: false },
    text: "[Textures]\nresolution=4096\nsharpen=true\n",
  },
};
function mockConfigView(path) {
  const c = mockConfigs[path];
  if (!c) throw `${path} is not a config file`;
  const text = c.sections
    ? c.sections.map((s) => `[${s.name}]\n\n` + s.entries.map((e) => `## ${e.description}\n# Setting type: ${e.kind}\n# Default value: ${e.default}\n${e.key} = ${e.value}\n`).join("\n")).join("\n")
    : c.text;
  return { file: { ...c.file }, text, sections: c.sections ? structuredClone(c.sections) : null };
}
// Programs UMM downloads when asked, as `tool_offer` describes them.
const toolOffers = {
  weidu: { name: "WeiDU", version: "251", size: 2_322_613, licence: "GPL-2.0", source: "https://github.com/WeiDUorg/weidu" },
  me3: { name: "me3", version: "0.13.0", size: 7_402_971, licence: "Apache-2.0 or MIT", source: "https://github.com/garyttierney/me3" },
  frosty: { name: "Frosty Mod Manager", version: "1.0.6.3", size: 83_316_582, licence: "CC BY-NC-ND 4.0", source: "https://github.com/CadeEvs/FrostyToolsuite" },
};
const toolsDownloaded = new Set();
// The tools as the game's details give them, for the buttons that get them.
const tools = Object.fromEntries(
  Object.entries(toolOffers).map(([id, o]) => [id, { id, name: o.name, page: `${o.source}/releases`, download: true, choose: id !== "me3" }]),
);

const weiduState = {
  state: "needsChoices",
  // `?noweidu`: a mod comes without its installer, and no WeiDU is at hand.
  needsWeidu: q.has("noweidu"),
  installed: [],
  files: 0,
  output: "",
  error: null,
  ranUnix: 0,
  mods: [
    { modId: "ascension", setup: "setup-ascension.exe", chosen: false, components: [] },
    { modId: "tweaks-anthology", setup: "setup-cdtweaks.exe", chosen: false, components: [] },
  ],
};
const patcherState = { exe: "Patcher.exe", approved: false, state: "notRun", files: [], output: "", error: null, ranUnix: 0 };
const nexusCollections = [
  { slug: "lnt3rn", name: "Lantern Road", summary: "Brighter roads, quieter nights: the essentials for a first evening walk.", author: "Ann", endorsements: 703, downloads: 13_472, revision: 7, modCount: 5, size: 52_000_000, tile: null },
  { slug: "qu13t5", name: "Quiet Country", summary: "Calmer sounds everywhere.", author: "Bob", endorsements: 120, downloads: 2_210, revision: 2, modCount: 2, size: 300_000, tile: null },
];
// The files of "Lantern Road", in its order.
const collectionFiles = [
  { modId: 77, fileId: 4100, optional: false, modName: "Lantern Light", fileName: "Lantern Light", version: "2.0.1", size: 1_800_000 },
  { modId: 88, fileId: 8800, optional: false, modName: "Better Rocks", fileName: "Better Rocks", version: "2.0", size: 48_000_000 },
  { modId: 12, fileId: 1200, optional: false, modName: "Quieter Footsteps", fileName: "Quieter Footsteps", version: "1.2", size: 150_000 },
  { modId: 31, fileId: 3100, optional: false, modName: "Road Signs Reworked", fileName: "Road Signs Reworked", version: "0.8", size: 150_000 },
  { modId: 77, fileId: 4101, optional: true, modName: "Lantern Light", fileName: "Warm Colours", version: "2.0.1", size: 220_000 },
];
let pendingTaken = false;
const tsModId = (full) => full.toLowerCase().replace(/[^a-z0-9]+/g, "-");
const tsInstalledVersion = (game, full) => {
  const m = (mods[game] || []).find((x) => x.thunderstore === full);
  return m ? m.version : null;
};
const tsNewer = (a, b) => a.localeCompare(b, undefined, { numeric: true }) > 0;
/// The version a profile is pinned to for a package, if any.
function tsPin(game, profile, full) {
  const m = (mods[game] || []).find((x) => x.thunderstore === full);
  return (m && profiles[game][profile]?.mods.find((e) => e.id === m.id)?.version) || null;
}

function tsSetPin(game, profile, full, version) {
  const m = (mods[game] || []).find((x) => x.thunderstore === full);
  const e = m && profiles[game][profile]?.mods.find((x) => x.id === m.id);
  if (!e) return;
  if (version) e.version = version;
  else delete e.version;
}

function tsInstallOne(game, full) {
  const p = tsPackages.find((x) => x.fullName === full);
  const list = mods[game];
  const existing = list.find((x) => x.thunderstore === full);
  if (existing) existing.version = p.latest;
  else {
    const id = full === "BepInEx-BepInExPack" ? "bepinex" : tsModId(full);
    list.push({ id, name: p.name.replaceAll("_", " "), version: p.latest, files: 3, size: p.size, thunderstore: full });
    profiles[game].Default.mods.push({ id, enabled: true });
  }
}

// `?empty` previews the first-run screen.
if (new URLSearchParams(location.search).has("empty")) for (const k of Object.keys(games)) delete games[k];

const mods = {
  "example-unity-game": [
    { id: "bepinex", name: "BepInEx Pack", version: "5.4.2100", files: 42, size: 3_400_000, thunderstore: "BepInEx-BepInExPack" },
    { id: "better-ui", name: "Better UI", version: "2.1.0", files: 3, size: 220_000, placeable: true },
    { id: "hd-textures", name: "HD Textures", version: "1.4", files: 312, size: 2_150_000_000, placeable: true, placement: { root: "HD Textures 1.4", target: "Example_Data", skip: ["HD Textures 1.4/Nexus page.url", "HD Textures 1.4/README.txt"], guessed: false, chosen: false } },
    { id: "quality-of-life", name: "Quality of Life Tweaks", version: "0.9.2", files: 5, size: 95_000 },
    { id: "old-map-mod", name: "Old Map Mod", version: "0.3", files: 2, size: 40_000, placeable: true, placement: { root: "OldMap", target: "", skip: [], guessed: true, chosen: false } },
    { id: "rock-textures", name: "Better Rocks", version: "2.0", files: 9, size: 48_000_000, placeable: true, installer: "waiting", nexusUrl: "https://www.nexusmods.com/exampleunitygame/mods/88", nexusMod: 88, nexusFile: 8800 },
    { id: "anniversary-patcher", name: "Anniversary Patcher", version: "1.5", files: 6, size: 6_600_000, placeable: true, patcher: "Patcher.exe" },
    ...(q.has("weidu")
      ? [
          { id: "ascension", name: "Ascension", version: "2.0.24", files: 120, size: 2_400_000, placeable: true, weidu: "setup-ascension.exe" },
          { id: "tweaks-anthology", name: "Tweaks Anthology", version: "v19", files: 900, size: 9_100_000, placeable: true, weidu: "setup-cdtweaks.exe" },
        ]
      : []),
    { id: "lantern-light", name: "Lantern Light", version: "1.9", files: 6, size: 1_700_000, nexusUrl: "https://www.nexusmods.com/exampleunitygame/mods/77", nexusMod: 77, nexusFile: 3900, placeable: true },
  ],
  "example-asi-game": [],
};

/// What UMM suggests for each mod, fixed once first asked.
const modSuggestions = {};

/// A FOMOD installer, run the way UMM runs one: steps, groups, options and their files.
const rockInstaller = {
  name: "Better Rocks",
  steps: [
    {
      name: "Resolution",
      groups: [
        {
          name: "Textures",
          kind: "exactly_one",
          options: [
            { name: "2K", description: "Sharper rocks, for cards with 4 GB of memory or more.\n\nRecommended for most players.", image: "Better Rocks/fomod/images/2k.png", kind: "recommended", files: ["textures/rock.dds", "textures/rock_n.dds"] },
            { name: "1K", description: "Lighter on memory.", image: null, kind: "optional", files: ["textures/rock.dds"] },
          ],
        },
      ],
    },
    {
      name: "Extras",
      visibleWith: "2K",
      groups: [
        {
          name: "Moss",
          kind: "any",
          options: [
            { name: "Moss", description: "Moss on the north side of rocks.", image: null, kind: "optional", files: ["textures/moss.dds"] },
            { name: "Lichen", description: "Needs the Lichen mod, which is not installed.", image: null, kind: "not_usable", files: [] },
          ],
        },
        {
          name: "Paths",
          kind: "at_most_one",
          options: [
            { name: "Dusty paths", description: "Dust between the rocks.", image: null, kind: "optional", files: ["textures/dust.dds"] },
            { name: "Muddy paths", description: "Mud between the rocks.", image: null, kind: "optional", files: ["textures/mud.dds"] },
          ],
        },
      ],
    },
  ],
};
let rockSaved = null;

function runRockInstaller(choices, target) {
  const pick = (s, g) => choices?.find((c) => c.step === s && c.group === g)?.plugins;
  let flag = null;
  const files = ["Rocks.esp"];
  const kept = [];
  const steps = rockInstaller.steps.map((s) => {
    const visible = !s.visibleWith || flag === s.visibleWith;
    const groups = s.groups.map((g) => {
      const given = pick(s.name, g.name);
      let sel = g.options.map((o) => o.kind !== "not_usable" && (given ? given.includes(o.name) : o.kind === "recommended"));
      if (!given && g.kind === "exactly_one" && !sel.some(Boolean)) sel[0] = true;
      const count = sel.filter(Boolean).length;
      const problem = visible && g.kind === "exactly_one" && count !== 1 ? "choose one option" : null;
      if (visible) {
        g.options.forEach((o, i) => sel[i] && files.push(...o.files));
        kept.push({ step: s.name, group: g.name, plugins: g.options.filter((_, i) => sel[i]).map((o) => o.name) });
      }
      return { name: g.name, kind: g.kind, problem, options: g.options.map((o, i) => ({ name: o.name, description: o.description, image: o.image, kind: o.kind, selected: visible && sel[i] })) };
    });
    if (s.name === "Resolution") flag = groups[0].options.find((o) => o.selected)?.name || null;
    return { name: s.name, visible, groups };
  });
  return {
    name: rockInstaller.name,
    image: null,
    steps,
    complete: steps.every((s) => s.groups.every((g) => !g.problem)),
    needsUnmet: false,
    files: [...new Set(files)].map((d) => ({ source: `Better Rocks/${d}`, destination: d })),
    missing: [],
    choices: kept,
    target: target ?? rockSaved?.target ?? "Example_Data",
    suggestedTarget: "Example_Data",
    gameFolders: ["BepInEx", "Example_Data", "Example_Data/StreamingAssets", "MonoBleedingEdge"],
  };
}

/// Files inside some mods, for the "Where its files go" dialog.
const modFiles = {
  "hd-textures": ["HD Textures 1.4/sharedassets0.assets", "HD Textures 1.4/ui.bundle", "HD Textures 1.4/StreamingAssets/sky.bundle", "HD Textures 1.4/README.txt", "HD Textures 1.4/Nexus page.url"],
  "old-map-mod": ["OldMap/map.dat", "OldMap/icons/pin.png"],
  "better-ui": ["BetterUI/BetterUI.dll", "BetterUI/BetterUI.pdb", "BetterUI/CHANGELOG.md"],
};

const profiles = {
  "example-unity-game": {
    Default: {
      name: "Default",
      mods: [
        { id: "bepinex", enabled: true },
        { id: "better-ui", enabled: true },
        { id: "hd-textures", enabled: true },
        { id: "quality-of-life", enabled: false },
        { id: "lantern-light", enabled: true },
        { id: "rock-textures", enabled: true },
        { id: "anniversary-patcher", enabled: true },
        ...(q.has("weidu") ? [{ id: "ascension", enabled: true }, { id: "tweaks-anthology", enabled: true }] : []),
      ],
    },
    Vanilla: { name: "Vanilla", mods: [{ id: "bepinex", enabled: true }] },
  },
  "example-asi-game": { Default: { name: "Default", mods: [] } },
};

const clone = (x) => JSON.parse(JSON.stringify(x));
// The sample game's count includes its four subscribed Workshop items.
// `?baseworkshop` previews the sample game as one run by a mod loader app (as Terraria by
// tModLoader), with the Workshop of the game it runs beside its own. A game added from the
// launcher list says its own (`steamStatus`).
// The mods each profile has on: its enabled mods and Workshop items, and the subscriptions it
// does not name (the sample game loads every subscribed item).
const profileModCounts = (game) => {
  const subs = game === "example-unity-game" && (q.get("workshop") || "steam") === "steam" ? ["818773962", "2009463077", "3011223344", "1600000002", ...mockSteam.subscribed] : [];
  return Object.fromEntries(
    Object.values(profiles[game] || {}).map((p) => [
      p.name,
      p.mods.filter((e) => e.enabled && (e.id.startsWith("workshop:") || mods[game].some((m) => m.id === e.id))).length +
        subs.filter((i) => !p.mods.some((e) => e.id === `workshop:${i}`)).length,
    ]),
  );
};
const status = (g) => ({
  ...g,
  modCount: profileModCounts(g.id).Default ?? 0,
  profileModCounts: profileModCounts(g.id),
  steam: g.id === "example-unity-game",
  workshop: g.id === "example-unity-game" ? q.get("workshop") || "steam" : null,
  workshopAvailable: g.id === "example-unity-game" ? (q.get("workshop") === "ask" ? null : q.get("workshop") !== "none") : null,
  baseWorkshop: g.id === "example-unity-game" && q.has("baseworkshop"),
  baseApp: g.id === "example-unity-game" && q.has("baseworkshop") ? 105600 : null,
  ...g.steamStatus,
  sites: [nexusDomains[g.id] && "nexus", gbGames[g.id] && "gamebanana", modioGames[g.id] && "modio"].filter(Boolean),
});

/// The sites each game was looked up on by its name (once each; see match_site_pages).
const siteLookups = {};

// As LoaderSetup::label names them (umm-gamedef's setup.rs), for a BepInEx game.
const SETUP_LABELS = {
  loader: "BepInEx",
  generic: "Generic (no mod loader)",
  loader_app: "tModLoader",
};
const BUILT_IN_MODS = "Built-in mod support";
const SET_BY_HAND = "Set by hand in game.toml";
const setupOptions = (values) => values.map((value) => ({ value, label: SETUP_LABELS[value] }));
// Terraria's: with tModLoader (a Steam app of its own), or with its own resource packs.
const TERRARIA_SETUPS = [
  { value: "loader_app", label: SETUP_LABELS.loader_app },
  { value: "generic", label: BUILT_IN_MODS },
];
// Per game: the setup its definition says (null = a loader no setup covers), and one chosen in UMM.
const loaders = {
  "example-unity-game": { defined: "loader", override: null, community: "example-game", otherLoader: null, engine: "Unity (Mono)" },
  "example-asi-game": { defined: null, override: null, community: null, otherLoader: null, engine: "Unknown engine" },
};
function loaderChoice(game) {
  const l = loaders[game];
  const current = l.defined;
  return {
    current,
    currentLabel: (l.setups || []).find((o) => o.value === current)?.label || SETUP_LABELS[current] || SET_BY_HAND,
    available: l.setups || setupOptions(["loader", "generic"]),
    community: l.community,
    otherLoader: l.otherLoader,
    help: {
      loader: l.community
        ? 'BepInEx and the mods come from Thunderstore. A pack of your own, imported as the mod "bepinex", replaces Thunderstore\'s in profiles that have it on.'
        : 'BepInEx through Doorstop, with a pack you import as the mod "bepinex".',
      generic: l.setups === TERRARIA_SETUPS ? "The game's own mod support: mod files go where the game reads them." : "No mod loader: mod files are copied into the game folder as they are.",
      loader_app: "A separate Steam application acts as the mod loader.",
    }[current] || "Set by hand in this game's game.toml.",
    ownPackNote: current === "loader" && !l.community ? 'No pack yet: import one as the mod "bepinex".' : null,
    engine: l.engine ?? null,
  };
}

// The sample game's Workshop collections, of the sample items.
const wsCollections = [
  { id: "3500000001", title: "Cozy Nights", author: "Ann", description: "Lanterns, fog and a quiet sky: everything for [b]calm nights[/b].", previewUrl: null, favorited: 1200, timeUpdated: 1_760_000_000, items: ["3000000000", "3000000001", "3000000004", "3000000044", "3000000045", "3000000009"] },
  { id: "3500000002", title: "Explorer's Kit", author: "Cy", description: "Map pins and quiet steps for long walks.", previewUrl: null, favorited: 640, timeUpdated: 1_750_000_000, items: ["3000000003", "3000000002", "3000000008"] },
];

const handlers = {
  startup: () => ({
    dataDir: "C:\\Users\\you\\AppData\\Roaming\\umm",
    recovery: [],
    defErrors: [],
    upgraded: null,
  }),
  recover_all: () => [],
  // Workshop items Steam has for the sample game: subscribed, one not downloaded, one with an
  // update coming, one removed from the Workshop, and one downloaded but unsubscribed.
  workshop_items: async ({ game }) => {
    await sleep(300);
    const dir = "C:\\Program Files (x86)\\Steam\\steamapps\\workshop\\content\\123456";
    const item = (id, title, extra) => ({
      id,
      subscribed: true,
      folder: `${dir}\\${id}`,
      size: 1_250_000,
      updatedUnix: 1_760_000_000,
      updatePending: false,
      title,
      description: title ? `[b]${title}[/b]: a sample Workshop item.
More text.` : "",
      previewUrl: null,
      tags: title ? ["Mod", "1.5"] : [],
      subscriptions: title ? 1000 * title.length : 0,
      favorited: 10,
      createdUnix: 1_700_000_000,
      ...extra,
    });
    return {
      appId: 123456,
      contentDir: dir,
      stale: false,
      items: (() => {
        const items = [
          item("818773962", "Better Lanterns"),
          item("2009463077", "Fog Tweaks", { updatePending: true }),
          item("3011223344", "Map Pins Redux", { folder: null, size: 0, updatedUnix: 0 }),
          item("1700000001", "Old Shaders", { subscribed: false }),
          // Steam no longer shows it: removed from the Workshop.
          item("1600000002", null, { gone: true }),
        ];
        // Items subscribed to in the preview's Workshop, as Steam's record lists them.
        for (const id of mockSteam.subscribed) {
          const known = wsKnown.get(id);
          items.push(item(id, known?.title || null, { folder: null, size: 0, updatedUnix: 0, description: known?.description || "", previewUrl: known?.previewUrl || null }));
        }
        // Items the game's profiles name without a subscription: added in UMM.
        const named = new Set(Object.values(profiles[game] || {}).flatMap((p) => p.mods.map((e) => e.id).filter((id) => id.startsWith("workshop:")).map((id) => id.slice(9))));
        for (const id of named) {
          if (items.some((i) => i.id === id)) continue;
          const known = wsKnown.get(id);
          items.push(item(id, known?.title || null, { subscribed: false, folder: null, size: 0, updatedUnix: 0, description: known?.description || "", previewUrl: known?.previewUrl || null }));
        }
        // `?baseworkshop`: the game runs another's (as tModLoader runs Terraria), whose
        // resource packs are subscribed to too.
        if (status(games[game]).baseWorkshop) {
          items.push(item("2563309347", "Sharper Tiles", { base: true }), item("2563309348", "Night Palette", { base: true, folder: null, size: 0, updatedUnix: 0 }));
        }
        return items.map((i) => ({ newestUnix: i.updatedUnix, gone: false, base: false, ...i, added: !i.subscribed && named.has(i.id) }));
      })(),
    };
  },
  open_workshop_page: () => null,
  // `?workshop=none`: the sample game has no Workshop.
  // `?workshop=ask`: this machine does not say; Steam is asked (and says yes).
  workshop_available: async () => {
    await sleep(800);
    return q.get("workshop") !== "none";
  },
  open_workshop_window: () => null,
  workshop_page_url: ({ item }) => `https://steamcommunity.com/sharedfiles/filedetails/?id=${item}`,
  // A sample collection, against the profile: one item removed from the Workshop, one of
  // another game's, and (after adding it once) one added since and one dropped.
  workshop_collection: async ({ game, profile, collection }) => {
    await sleep(500);
    const id = (collection.match(/\d{5,}/) || [""])[0];
    const c = wsCollections.find((x) => x.id === id);
    if (!c) throw `Workshop item ${id || collection} is not a collection (or is no longer shown)`;
    const prof = profiles[game][profile];
    const record = (prof.collections || []).find((r) => r.id === c.id);
    const items = record ? [...c.items, "3000000060"] : c.items;
    const state = (i) => {
      const e = prof.mods.find((m) => m.id === `workshop:${i}`);
      if (e) return e.enabled ? "on" : "off";
      if (i === "3000000044") return "gone";
      if (i === "3000000045") return "otherGame";
      return mockSteam.subscribed.has(i) ? "subscribed" : "missing";
    };
    const item = (i) => {
      const n = Number(i) - 3000000000;
      return {
        id: i,
        title: i === "3000000044" ? null : ["Lantern Lights", "Fog Machine", "Quiet Steps", "Map Pins", "Night Sky"][n % 5] + ` ${n + 1}`,
        description: "A sample Workshop item.",
        previewUrl: null,
        fileSize: 1_200_000,
        subscriptions: 10000 - n * 100,
        state: state(i),
        new: !!record && !record.items.includes(i),
      };
    };
    const dropped = record ? record.items.filter((i) => !items.includes(i) && prof.mods.some((m) => m.id === `workshop:${i}`)) : [];
    return { id: c.id, title: c.title, description: c.description, previewUrl: null, items: items.map(item), dropped: dropped.map(item), addedBefore: !!record, partial: false };
  },
  // Sample requirements: each Lantern Lights item requires Night Sky 5 and an item removed
  // from the Workshop, and Fog Tweaks requires Better Lanterns.
  workshop_requirements: async ({ game, profile, items }) => {
    await sleep(600);
    const prof = profiles[game][profile];
    const state = (i) => {
      const e = prof.mods.find((m) => m.id === `workshop:${i}`);
      if (e) return e.enabled ? "on" : "off";
      if (i === "3000000044") return "gone";
      return mockSteam.subscribed.has(i) ? "subscribed" : "missing";
    };
    const out = new Map();
    const need = (id, title, by) => {
      if (items.includes(id)) return;
      if (!out.has(id)) out.set(id, { id, title, previewUrl: null, state: state(id), by: [] });
      if (!out.get(id).by.includes(by)) out.get(id).by.push(by);
    };
    for (const i of items) {
      const n = Number(i) - 3000000000;
      if (n >= 0 && n < 100 && n % 5 === 0) {
        need("3000000004", "Night Sky 5", `Lantern Lights ${n + 1}`);
        need("3000000044", null, `Lantern Lights ${n + 1}`);
      }
      if (i === "2009463077") need("818773962", "Better Lanterns", "Fog Tweaks");
    }
    return { items: [...out.values()].map((i) => ({ app: null, ...i })), partial: false };
  },
  add_workshop_collection: async ({ game, profile, collection }) => {
    const c = await handlers.workshop_collection({ game, profile, collection });
    const prof = profiles[game][profile];
    const r = { added: 0, turnedOn: 0, skipped: 0 };
    for (const i of c.items) {
      if (i.state === "off") {
        prof.mods.find((m) => m.id === `workshop:${i.id}`).enabled = true;
        r.turnedOn++;
      } else if (i.state === "missing" || i.state === "subscribed") {
        prof.mods.push({ id: `workshop:${i.id}`, enabled: true });
        r.added++;
      } else if (i.state !== "on") r.skipped++;
    }
    // The collection as added, less one item, which the next listing shows as dropped.
    prof.collections = [...(prof.collections || []).filter((x) => x.id !== c.id), { id: c.id, title: c.title, items: [...c.items.map((i) => i.id), "3000000061"] }];
    if (!prof.mods.some((m) => m.id === "workshop:3000000061")) prof.mods.push({ id: "workshop:3000000061", enabled: true });
    return r;
  },
  new_profile_from_collection: async ({ game, name, collection }) => {
    profiles[game][name] = { mods: [] };
    return handlers.add_workshop_collection({ game, profile: name, collection });
  },
  remove_collection_dropped: async ({ game, profile, collection }) => {
    const c = await handlers.workshop_collection({ game, profile, collection });
    const prof = profiles[game][profile];
    const drop = new Set(c.dropped.map((i) => `workshop:${i.id}`));
    prof.mods = prof.mods.filter((m) => !drop.has(m.id));
    const r = prof.collections.find((x) => x.id === c.id);
    r.items = c.items.map((i) => i.id);
    return drop.size;
  },
  // The sign-in page, then (as if the user signed in) the Workshop it goes on to.
  open_steam_sign_in: () => {
    setTimeout(() => emit("steam-window-page"), 300);
    setTimeout(() => {
      mockSteam.signedIn = true;
      emit("steam-window-page");
    }, 2500);
    return null;
  },
  // A page of the Workshop: sample items, searched by title, 30 per page of 3; or with
  // `collections`, sample collections of them.
  workshop_browse: async ({ q: { text, sort, tag, page, collections } }) => {
    await sleep(300);
    if (collections) {
      const found = wsCollections.filter((c) => !text || c.title.toLowerCase().includes(text.toLowerCase()));
      return { items: found.map((c) => ({ ...c, children: c.items.length, subscriptions: 0, subscribed: false })), page: 1, totalPages: 1, total: found.length, tags: [] };
    }
    const all = Array.from({ length: 75 }, (_, n) => ({
      id: String(3000000000 + n),
      title: ["Lantern Lights", "Fog Machine", "Quiet Steps", "Map Pins", "Night Sky"][n % 5] + ` ${n + 1}`,
      description: "A sample Workshop item, with [b]markup[/b] Steam uses.",
      previewUrl: null,
      author: ["Ann", "Bob", "Cy"][n % 3],
      subscriptions: 100000 - n * 1000,
      favorited: 50,
      fileSize: 1_200_000,
      timeUpdated: 1_760_000_000 - n * 86400,
      tags: n % 2 ? ["Mod"] : ["Mod", "Visual"],
      subscribed: mockSteam.subscribed.has(String(3000000000 + n)),
    }));
    for (const i of all) wsKnown.set(i.id, i);
    const found = all.filter((i) => (!text || i.title.toLowerCase().includes(text.toLowerCase())) && (!tag || i.tags.includes(tag)));
    if (sort === "recent") found.reverse();
    return { items: found.slice((page - 1) * 30, page * 30), page, totalPages: Math.max(1, Math.ceil(found.length / 30)), total: found.length, tags: ["Mod", "Visual"] };
  },
  // Answered as Steam's page would, through the workshop-action event: not signed in until
  // the sign-in page is opened.
  steam_sign_in_status: ({ game }) => {
    setTimeout(() => emit("workshop-action", { game, action: "status", item: "", result: mockSteam.signedIn ? "ok" : "login" }), 600);
    return null;
  },
  list_games: () => Object.values(games).map(status),
  game_details: ({ game }) => ({
    game: status(games[game]),
    profiles: Object.keys(profiles[game]).sort(),
    mods: mods[game].map((m) => ({ ...m, source: null, importedUnix: 0, profiles: Object.keys(profiles[game]).filter((p) => profiles[game][p].mods.some((e) => e.id === m.id)).sort() })),
    dataDir: `C:\\Users\\you\\AppData\\Roaming\\umm\\games\\${game}`,
    helpers: clone(helpers[game] || []),
    // `?frosty` previews a game with Frosty mods.
    frostyMods: q.has("frosty"),
    frostyExe: frostyExe,
    tools,
    zipMods: zipMods[game] ?? null,
    zipModsDefault: null,
  }),
  // The Unity game is found by its name on each site (unless `?nopick`, `?gbpick` or
  // `?modiopick`); the ASI game on none. mod.io needs a key to look it up.
  match_site_pages: async ({ game }) => {
    await sleep(300);
    const done = (siteLookups[game] ||= new Set());
    const unity = game === "example-unity-game";
    if (!nexusDomains[game] && !done.has("nexus")) {
      if (unity && !q.has("nopick")) nexusDomains[game] = "exampleunitygame";
      done.add("nexus");
    }
    if (!gbGames[game] && !done.has("gamebanana")) {
      if (unity && !q.has("gbpick")) gbGames[game] = 5506;
      done.add("gamebanana");
    }
    if (!modioGames[game] && !done.has("modio") && modioKeySet) {
      if (unity && !q.has("modiopick")) modioGames[game] = 2475;
      done.add("modio");
    }
    return status(games[game]).sites;
  },
  set_zip_mods: ({ game, folder }) => {
    zipMods[game] = folder || null;
    return zipMods[game];
  },
  open_frosty: () => null,
  set_helpers: ({ game, helpers: list }) => {
    helpers[game] = [...new Set(list)];
    return clone(helpers[game]);
  },
  get_profile: ({ game, profile }) => clone(profiles[game][profile]),
  save_profile: ({ game, profile }) => {
    profiles[game][profile.name] = clone(profile);
  },
  create_profile: ({ game, name, copyFrom }) => {
    if (profiles[game][name]) throw `a profile named "${name}" already exists`;
    const p = copyFrom ? clone(profiles[game][copyFrom]) : { mods: [] };
    p.name = name;
    profiles[game][name] = p;
    return p;
  },
  rename_profile: ({ game, profile, name }) => {
    if (Object.keys(profiles[game]).some((p) => p !== profile && p.toLowerCase() === name.toLowerCase())) throw `a profile named "${name}" already exists`;
    const p = profiles[game][profile];
    delete profiles[game][profile];
    p.name = name;
    profiles[game][name] = p;
    return clone(p);
  },
  delete_profile: ({ game, profile }) => {
    if (Object.keys(profiles[game]).length <= 1) throw "a game's only profile cannot be deleted: create another first";
    const only = profiles[game][profile].mods
      .map((e) => e.id)
      .filter((id) => mods[game].some((m) => m.id === id) && !Object.values(profiles[game]).some((p) => p.name !== profile && p.mods.some((e) => e.id === id)));
    delete profiles[game][profile];
    for (const id of only) handlers.remove_mod({ game, id });
    return only;
  },
  preview_plan: ({ game, profile }) => {
    const on = profiles[game][profile].mods.filter((m) => m.enabled).map((m) => m.id);
    const files = [];
    if (on.includes("bepinex"))
      files.push(
        { target: "winhttp.dll", owner: "bepinex", writable: false },
        { target: "doorstop_config.ini", owner: "bepinex", writable: false },
        { target: "BepInEx/core/BepInEx.Preloader.dll", owner: "bepinex", writable: false },
      );
    if (on.includes("better-ui"))
      files.push({ target: "BepInEx/plugins/better-ui/BetterUI.dll", owner: "better-ui", writable: false });
    if (on.includes("hd-textures"))
      files.push({ target: "Example_Data/sharedassets0.assets", owner: "hd-textures", writable: false });
    if (on.includes("quality-of-life"))
      files.push({ target: "BepInEx/config/qol.cfg", owner: "quality-of-life", writable: true });
    const conflicts =
      on.includes("better-ui") && on.includes("hd-textures")
        ? [{ target: "Example_Data/ui.bundle", winner: "hd-textures", overridden: ["better-ui"] }]
        : [];
    if (conflicts.length) files.push({ target: "Example_Data/ui.bundle", owner: "hd-textures", writable: false });
    return {
      files,
      conflicts,
      // `?plugins` previews a game with a plugin list (a Bethesda game).
      plugins: q.has("plugins")
        ? {
            path: String.raw`C:\Users\you\AppData\Local\Skyrim Special Edition\plugins.txt`,
            kind: q.get("plugins") || "plugins",
            entries: [
              { name: "ccBGSSSE001-Fish.esm", enabled: true, owner: null },
              { name: "OldThing.esp", enabled: false, owner: null },
              { name: "BetterRocks.esm", enabled: true, owner: "rock-textures" },
              { name: "BetterRocks.esp", enabled: true, owner: "rock-textures" },
              { name: "LanternLight.esp", enabled: true, owner: "lantern-light" },
            ],
          }
        : null,
      skipped:
        on.includes("hd-textures") && !allowedReplaces.has("hd-textures/ExampleGame.exe")
          ? [{ owner: "hd-textures", file: "ExampleGame.exe", reason: "ExampleGame.exe is a game file protected by the game definition", allow: "ExampleGame.exe" }]
          : [],
      allowed: on.includes("hd-textures") && allowedReplaces.has("hd-textures/ExampleGame.exe") ? [{ owner: "hd-textures", target: "ExampleGame.exe" }] : [],
    };
  },
  allow_replace: ({ id, target, allow }) => {
    if (allow) allowedReplaces.add(`${id}/${target}`);
    else allowedReplaces.delete(`${id}/${target}`);
    return mods[Object.keys(mods).find((g) => mods[g].some((m) => m.id === id))].find((m) => m.id === id);
  },
  // A program for the Actions tab's "Programs started with the game"; nothing otherwise.
  pick_path: ({ kind }) => (kind === "exe" && onActions() ? `C:\\Tools\\Trainer${++pickedHelper}.exe` : null),
  import_mod: () => {
    throw "The preview cannot open files. In the app, this opens a file picker.";
  },
  placement_view: ({ game, id, placement }) => {
    const m = mods[game].find((x) => x.id === id);
    const files = modFiles[id] || ["Mod/plugin.dll", "Mod/readme.txt"];
    const zipDefault = !!zipMods[game];
    const p = { ...(placement || m.placement || { root: "", target: "", skip: [], guessed: false, chosen: false }) };
    // As a zip: chosen so, else the game's default (when not chosen as files).
    const zipped = p.zip ?? (m.placement?.chosen ? m.placement.zip : undefined) ?? zipDefault;
    if (zipped && !placement && !(m.placement?.chosen && m.placement.zip)) Object.assign(p, { root: "", target: zipMods[game] || "", skip: [] });
    p.zip = zipped;
    if (p.root && !files.some((f) => f.toLowerCase().startsWith(p.root.toLowerCase() + "/"))) throw `placement: the mod has no folder "${p.root}"`;
    if (p.target.includes("..")) throw `placement: game folder "${p.target}": the path leaves the folder it is relative to`;
    const folders = [...new Set(files.flatMap((f) => f.split("/").slice(0, -1).map((_, i, a) => a.slice(0, i + 1).join("/"))))].sort();
    const placed = files.map((f) => {
      const skipped = p.skip.some((s) => s.toLowerCase() === f.toLowerCase());
      const inside = !p.root || f.toLowerCase().startsWith(p.root.toLowerCase() + "/");
      if (skipped) return { file: f, target: null, note: "left out: documentation or similar", skipped: true };
      if (!inside) return { file: f, target: null, note: "outside the folder this mod installs from", skipped: false };
      const rel = p.root ? f.slice(p.root.length + 1) : f;
      if (zipped) return { file: f, target: rel, note: null, skipped: false };
      return { file: f, target: p.target ? `${p.target.replace(/\/$/, "")}/${rel}` : rel, note: null, skipped: false };
    });
    const loose = (modSuggestions[id] ??= { root: "", target: "", skip: [], guessed: false, chosen: false, ...(m.placement || {}), chosen: false });
    const suggested = zipped ? { root: "", target: zipMods[game] || "", skip: [], guessed: false, chosen: false, zip: true } : { ...loose, zip: false };
    const zip = zipped ? `${p.target ? `${p.target.replace(/\/$/, "")}/` : ""}${id}.zip` : null;
    return { placement: p, suggested, folders, gameFolders: ["BepInEx", "BepInEx/plugins", "Example_Data", "Example_Data/StreamingAssets", "MonoBleedingEdge", "mods"], files: placed, zip, zipDefault, zipFolder: zipMods[game] || null };
  },
  config_files: ({ game }) => ({
    dir: String.raw`C:\Users\you\AppData\Roaming\umm\games\example-unity-game\runtime\Default`,
    files: game === "example-unity-game" && !q.has("noconfigs") ? Object.values(mockConfigs).map((c) => c.file) : [],
  }),
  mod_configs: ({ game, id }) => {
    // As UMM matches them: the mod's own settings files, and plugins' files named like it.
    const key = (n) => n.toLowerCase().replace(/[^a-z0-9]/g, "").replace(/(.{4,})(plugin|pack)$/, "$1");
    const m = (mods[game] || []).find((x) => x.id === id);
    if (!m || game !== "example-unity-game" || q.has("noconfigs")) return [];
    const keys = [m.name, id, m.thunderstore?.split("-").slice(1).join("-") || ""].map(key).filter((k) => k.length >= 4);
    return Object.values(mockConfigs)
      .map((c) => c.file)
      .filter((f) => (f.owner ? f.owner === id : [f.name, f.guid || "", f.path.split("/").pop().replace(/\.[^.]*$/, "")].flatMap((n) => [key(n), key(n.split(".").pop())]).some((k) => k.length >= 4 && keys.includes(k))));
  },
  read_config: ({ path }) => mockConfigView(path),
  set_config_values: ({ path, changes }) => {
    const c = mockConfigs[path];
    for (const ch of changes) {
      const e = c.sections.find((s) => s.name === ch.section)?.entries.find((x) => x.key === ch.key);
      if (!e) throw `this file has no setting ${ch.key} in [${ch.section}]`;
      e.value = ch.value;
    }
    c.file.modifiedUnix = Math.floor(Date.now() / 1000);
    return mockConfigView(path);
  },
  set_config_text: ({ path, text }) => {
    mockConfigs[path].text = text;
    return mockConfigView(path);
  },
  weidu_status: () => (q.has("weidu") ? structuredClone(weiduState) : null),
  weidu_components: async ({ id, language }) => {
    await sleep(500);
    const lang = language ?? weiduState.mods.find((m) => m.modId === id)?.language ?? 0;
    const fr = lang === 1 ? " (fr)" : "";
    const components =
      id === "ascension"
        ? [[0, `Ascension (core)${fr}`], [10, `Tougher Irenicus${fr}`], [20, `Final Battle -> Original Ending${fr}`], [21, `Final Battle -> Extended Ending${fr}`]]
        : [[1, `Remove Helmet Animations${fr}`], [2050, `Higher HP on Level Up${fr}`], [3000, `Stores -> Sell Everything${fr}`], [3001, `Stores -> Buy Everything${fr}`]];
    const m = weiduState.mods.find((x) => x.modId === id);
    return {
      languages: [[0, "English"], [1, "Francais"]],
      language: lang,
      components,
      chosen: m?.chosen ? { language: m.language ?? 0, components: m.components.map(([n]) => n) } : null,
    };
  },
  set_weidu_choice: ({ id, language, components }) => {
    const m = weiduState.mods.find((x) => x.modId === id);
    Object.assign(m, { chosen: true, language, components });
    if (weiduState.state === "current") weiduState.state = "outdated";
    else if (weiduState.state === "needsChoices") weiduState.state = "notRun";
    return structuredClone(weiduState);
  },
  set_tool_exe: ({ id, path }) => {
    if (id === "frosty") frostyExe = path;
    if (id === "weidu") weiduState.needsWeidu = false;
    return null;
  },
  tool_offer: ({ id }) => {
    const o = toolOffers[id];
    return o ? { ...o, installed: toolsDownloaded.has(id) } : null;
  },
  download_tool: async ({ id }) => {
    await sleep(1200);
    // `?tooldownloadfails`: the download does not match its checksum.
    if (q.has("tooldownloadfails")) throw `the ${toolOffers[id].name} download does not match its checksum (got 00, expected a5); try again`;
    toolsDownloaded.add(id);
    if (id === "weidu") weiduState.needsWeidu = false;
    if (id === "frosty") frostyExe = "C:\\Users\\you\\AppData\\Roaming\\umm\\tools\\frosty\\1.0.6.3\\FrostyModManager\\FrostyModManager.exe";
    return null;
  },
  run_weidu: async () => {
    await sleep(1200);
    Object.assign(weiduState, {
      installed: weiduState.mods.filter((m) => m.chosen).map((m) => m.modId),
      state: "current",
      files: 214,
      error: null,
      ranUnix: Math.floor(Date.now() / 1000),
      output: "=== Ascension (setup-ascension.exe) ===\nSUCCESSFULLY INSTALLED      Ascension (core)\n=== Tweaks Anthology (setup-cdtweaks.exe) ===\nSUCCESSFULLY INSTALLED      Remove Helmet Animations\nSUCCESSFULLY INSTALLED      Higher HP on Level Up",
    });
    return structuredClone(weiduState);
  },
  patcher_status: ({ id }) => (id === "anniversary-patcher" ? { ...patcherState } : null),
  run_patcher: async () => {
    await sleep(900);
    if (q.has("patchfail")) {
      Object.assign(patcherState, { approved: true, state: "failed", error: "it changed none of the game's files (an unsupported game version?)", output: "Invalid executable", ranUnix: Math.floor(Date.now() / 1000) });
      throw "Patcher.exe did not patch the game: it changed none of the game's files (an unsupported game version?)";
    }
    Object.assign(patcherState, { approved: true, state: "current", files: ["Fallout3.exe"], output: "Patched Fallout3.exe (1.7.0.4 -> 1.7.0.3)", error: null, ranUnix: Math.floor(Date.now() / 1000) });
    return { ...patcherState };
  },
  fomod_view: ({ choices, target }) => runRockInstaller(choices ?? rockSaved?.choices, target),
  fomod_apply: ({ game, id, choices, target }) => {
    const v = runRockInstaller(choices, target);
    if (!v.complete) throw "every shown group needs its options chosen first";
    rockSaved = { choices: v.choices, target };
    const m = mods[game].find((x) => x.id === id);
    m.installer = "done";
    return { ...m, source: null, importedUnix: 0 };
  },
  // A tiny picture, standing in for an option's image.
  // A drawn icon for the example game and the mods from Thunderstore or Nexus Mods; none for
  // the rest, which show a letter.
  game_icon: async ({ game }) => (game === "example-unity-game" ? mockIcon("#2563eb", "#93c5fd") : null),
  // A drawn landscape standing in for Steam's artwork, for the example game only.
  game_art: async ({ game }) =>
    game === "example-unity-game"
      ? "data:image/svg+xml;base64," +
        btoa(`<svg xmlns="http://www.w3.org/2000/svg" width="1920" height="620" viewBox="0 0 1920 620">
<defs><linearGradient id="sky" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#1e3a8a"/><stop offset=".6" stop-color="#6d5bd0"/><stop offset="1" stop-color="#f59e72"/></linearGradient></defs>
<rect width="1920" height="620" fill="url(#sky)"/>
<path d="M0 330 L220 210 L380 290 L560 160 L760 280 L940 190 L1140 300 L1320 180 L1520 270 L1720 170 L1920 250 V620 H0Z" fill="#4c3d99"/>
<path d="M0 400 L180 320 L400 380 L620 290 L860 370 L1080 310 L1300 380 L1540 300 L1760 370 L1920 330 V620 H0Z" fill="#2c2363"/>
<path d="M0 470 Q480 410 960 460 T1920 450 V620 H0Z" fill="#17113a"/>
</svg>`)
      : null,
  mod_icon: async ({ id }) => {
    await sleep(150);
    return { bepinex: mockIcon("#7c3aed", "#ddd6fe"), "lantern-light": mockIcon("#d97706", "#fde68a"), "rock-textures": mockIcon("#57534e", "#d6d3d1") }[id] || null;
  },
  mod_image: () =>
    "data:image/svg+xml;base64," +
    btoa('<svg xmlns="http://www.w3.org/2000/svg" width="320" height="180"><rect width="320" height="180" fill="#6b7280"/><circle cx="110" cy="120" r="50" fill="#9ca3af"/><circle cx="210" cy="110" r="60" fill="#4b5563"/></svg>'),
  set_placement: ({ game, id, placement }) => {
    const m = mods[game].find((x) => x.id === id);
    m.placement = placement ? { ...placement, guessed: false, chosen: true } : { ...(modSuggestions[id] || m.placement), chosen: false };
    return { ...m, source: null, importedUnix: 0 };
  },
  set_mod_info: ({ game, id, name, description }) => {
    const m = mods[game].find((x) => x.id === id);
    if (m.thunderstore || m.nexusUrl || m.gamebananaUrl || m.modioUrl) throw `${m.name}'s name and description come from the site it was installed from`;
    if (!name.trim()) throw "a mod needs a name";
    m.name = name.trim();
    m.description = description?.trim() || null;
    return { ...m, source: null, importedUnix: 0 };
  },
  remove_mod: ({ game, id }) => {
    mods[game] = mods[game].filter((m) => m.id !== id);
    for (const p of Object.values(profiles[game])) p.mods = p.mods.filter((e) => e.id !== id);
  },
  remove_from_profile: ({ game, profile, id }) => {
    const stored = mods[game].some((m) => m.id === id);
    const elsewhere = Object.values(profiles[game]).some((p) => p.name !== profile && p.mods.some((e) => e.id === id));
    if (stored && !elsewhere) {
      handlers.remove_mod({ game, id });
      return true;
    }
    profiles[game][profile].mods = profiles[game][profile].mods.filter((e) => e.id !== id);
    return false;
  },
  set_install_path: () => {
    throw "The preview cannot pick folders.";
  },
  launch: ({ game }) => {
    skipDownloads = false;
    (async () => {
      // `?downloads` previews Workshop items subscribed to for the session, waited for until
      // Steam has them (one every two seconds), or until "Launch anyway".
      if (q.has("downloads")) {
        const items = ["2001", "2002", "2003"];
        await sleep(400);
        emit("session", { kind: "subscriptions", game, restored: false, subscribed: items, unsubscribed: ["1005"], failed: [] });
        let done = 0;
        emit("session", { kind: "downloading", game, done, total: items.length });
        while (done < items.length && !skipDownloads) {
          await sleep(2000);
          if (skipDownloads) break;
          emit("session", { kind: "downloading", game, done: ++done, total: items.length });
        }
        emit("session", { kind: "downloads", game, end: skipDownloads ? "skipped" : "done" });
      }
      await sleep(600);
      games[game].deployed = true;
      emit("session", { kind: "deployed", game, gameFiles: 3, runtime: { placed: 4, unchanged: 38, removed: 0, keptEdited: [] } });
      await sleep(500);
      for (const p of helpers[game] || []) emit("session", { kind: "helper", game, name: p.split("\\").pop(), status: "started", error: null });
      emit("session", { kind: "started", game, pid: 18244 });
      await sleep(6000);
      emit("session", { kind: "exited", game, code: 0 });
      await sleep(700);
      games[game].deployed = false;
      const report = { restored: 1, removed: 3, quarantined: [], keptGameVersions: [], dirsLeft: [], keptAside: ["BepInEx/LogOutput.log", "BepInEx/config/BepInEx.cfg"], errors: [] };
      emit("session", { kind: "reverted", game, report });
      if (q.has("downloads")) emit("session", { kind: "subscriptions", game, restored: true, subscribed: ["1005"], unsubscribed: ["2001", "2002", "2003"], failed: [] });
      emit("session", { kind: "finished", game, abandoned: false, appeared: true, seconds: 7 });
    })();
  },
  skip_downloads: () => {
    skipDownloads = true;
  },
  stop_waiting: () => {},
  // `?subspending` previews Workshop subscriptions an earlier session left changed: not
  // restored at startup (signed out of Steam), then restored from the Health tab.
  restore_subscriptions: async ({ game }) => {
    if (!subsPending.has("example-unity-game")) return [];
    await sleep(400);
    if (!game) return [{ game: "example-unity-game", restored: false, message: "sign in to Steam in UMM's Workshop tab first" }];
    subsPending.delete(game);
    return [{ game, restored: true, message: null }];
  },
  revert: ({ game }) => {
    if (!games[game].deployed) return null;
    games[game].deployed = false;
    return { restored: 1, removed: 4, quarantined: [], keptGameVersions: [], dirsLeft: [], keptAside: [], errors: [] };
  },
  doctor: async ({ game, verify }) => {
    const data = `C:\\Users\\you\\AppData\\Roaming\\umm\\games\\${game}`;
    if (!games[game].install) return [{ level: "warn", message: "Game folder not found", fix: { kind: "setGameFolder" } }];
    // Reading every mod file takes a moment.
    if (verify) await new Promise((r) => setTimeout(r, 1200));
    const n = mods[game].length;
    return [
      { level: "ok", message: `Installed at ${games[game].install} (via steam)` },
      games[game].deployed
        ? { level: "warn", message: 'Mods deployed (profile "Default")', fix: { kind: "revert" } }
        : { level: "ok", message: "Nothing deployed" },
      { level: "info", message: `2 files quarantined (changed while deployed): ${data}\\quarantine`, fix: { kind: "openFolder", path: `${data}\\quarantine` } },
      { level: "ok", message: `${n}/${n} mods intact (${verify ? "contents" : "sizes"} checked)` },
      // `?nome3`: the game runs through me3, which is not installed.
      ...(q.has("nome3") && !toolsDownloaded.has("me3") ? [{ level: "warn", message: "me3 is needed to start the game with its mods, and is not installed", fix: { kind: "downloadTool", tool: tools.me3 } }] : []),
      ...(q.has("weidu") && weiduState.needsWeidu ? [{ level: "warn", message: "WeiDU is needed for a mod that comes without its installer, and is not here", fix: { kind: "downloadTool", tool: tools.weidu } }] : []),
      ...(q.has("frosty") && !frostyExe ? [{ level: "warn", message: "Frosty Mod Manager is needed for the Frosty mods, and is not here", fix: { kind: "downloadTool", tool: tools.frosty } }] : []),
      ...(subsPending.has(game) ? [{ level: "warn", message: "Workshop subscriptions from a session not restored: 1 subscribed, 2 unsubscribed", fix: { kind: "restoreSubscriptions" } }] : []),
    ];
  },
  delete_game_data: ({ game }) => {
    delete games[game];
    delete mods[game];
    delete profiles[game];
  },
  open_folder: () => {},
  diagnostics: ({ game }) =>
    `UMM 0.4.0 (preview) on windows x86_64\nData folder: C:\\Users\\you\\AppData\\Roaming\\umm\n\nGame "${game}", game.toml:\n(sample)\n\nLog (last lines):\n2026-11-29 12:00:00 UMM 0.4.0 started`,
  move_data_folder: async () => {
    await sleep(1500);
    throw "The preview cannot move folders. In the app, UMM moves its data and restarts.";
  },
  open_package_page: () => {},
  package_page_url: ({ fullName }) => `https://thunderstore.io/c/example/p/${fullName.replace("-", "/")}/`,
  quit_anyway: () => {},
  // The list comes at once; each game's folder (engine, loaders) after, as in the app.
  steam_games: () => {
    const full = handlers.steam_full();
    return { ...full, games: full.games.map((g) => ({ ...g, engine: null, setups: null })) };
  },
  steam_game_details: async ({ appIds }) => {
    await sleep(700);
    return handlers.steam_full().games.filter((g) => appIds.includes(g.appId));
  },
  steam_full: () => ({
    thunderstoreError: null,
    games: [
      { appId: 1001, name: "Example Unity Game", path: String.raw`D:\SteamLibrary\steamapps\common\Example Game`, engine: "Unity (Mono)", definedAs: "example-unity-game", community: "example-game", otherLoader: null, setups: [] },
      { appId: 1005, name: "Lantern Keepers", path: String.raw`D:\SteamLibrary\steamapps\common\LanternKeepers`, engine: "Unity (Mono)", definedAs: null, community: "lantern-keepers", otherLoader: null, setups: setupOptions(["loader", "generic"]) },
      { appId: 1006, name: "Moss Garden", path: String.raw`D:\SteamLibrary\steamapps\common\MossGarden`, engine: "Unity (Mono)", definedAs: null, community: null, otherLoader: null, setups: setupOptions(["generic", "loader"]) },
      { appId: 1002, name: "Brickworks Tycoon", path: String.raw`D:\SteamLibrary\steamapps\common\Brickworks`, engine: "Unity (IL2CPP)", definedAs: null, community: null, otherLoader: "melonloader", setups: setupOptions(["generic"]) },
      { appId: 1007, name: "RV There Yet? — The Extremely Long Road Trip Edition: Director's Cut", path: String.raw`D:\SteamLibrary\steamapps\common\RV There Yet The Extremely Long Road Trip Edition`, engine: "Unreal Engine", definedAs: null, community: null, otherLoader: "shimloader", setups: setupOptions(["generic"]) },
      { appId: 1003, name: "Night Courier", path: String.raw`C:\Program Files (x86)\Steam\steamapps\common\NightCourier`, engine: "Unreal Engine", definedAs: null, community: null, otherLoader: null, setups: setupOptions(["generic"]) },
      { appId: 1004, name: "Pixel Harbor", path: String.raw`C:\Program Files (x86)\Steam\steamapps\common\PixelHarbor`, engine: "Unknown engine", definedAs: null, community: null, otherLoader: null, setups: setupOptions(["generic"]) },
      // A game with a mod loader that is a Steam app of its own, installed too.
      { appId: 105600, name: "Terraria", path: String.raw`D:\SteamLibrary\steamapps\common\Terraria`, engine: "XNA / FNA", definedAs: null, community: null, otherLoader: null, setups: TERRARIA_SETUPS },
    ],
  }),
  add_steam_games: ({ picks }) =>
    picks.map(({ appId, setup }) => {
      const g = handlers.steam_full().games.find((x) => x.appId === appId);
      const id = g.name.toLowerCase().replace(/[^a-z0-9]+/g, "-");
      const label = g.setups.find((o) => o.value === setup)?.label || SETUP_LABELS[setup];
      const pair = g.setups === TERRARIA_SETUPS;
      const viaLoaderApp = setup === "loader_app";
      games[id] = {
        id,
        name: g.name,
        install: viaLoaderApp ? String.raw`D:\SteamLibrary\steamapps\common	ModLoader` : g.path,
        foundVia: "steam",
        deployed: false,
        running: false,
        canLaunch: true,
        loader: ["generic", "loader_app"].includes(setup) ? null : "bepinex",
        inject: ["generic", "loader_app"].includes(setup) ? null : "doorstop",
        setup: label,
        community: g.community,
        steamStatus: pair ? { steam: true, workshop: viaLoaderApp ? "profile" : "steam", workshopAvailable: true, baseWorkshop: viaLoaderApp, baseApp: viaLoaderApp ? 105600 : null } : undefined,
      };
      loaders[id] = { defined: setup, override: null, community: g.community, otherLoader: g.otherLoader, engine: g.engine, setups: pair ? TERRARIA_SETUPS : undefined };
      mods[id] = [];
      profiles[id] = { Default: { name: "Default", mods: [] } };
      const notes = {
        loader: g.community
          ? [{ key: "thunderstore", text: "Set up for BepInEx: get mods from the Thunderstore tab. A pack of your own, imported with the mod id `bepinex`, replaces Thunderstore's" }]
          : [{ key: "bepinex", text: "Set up for BepInEx: import a BepInEx 5.4 or 6 pack with the mod id `bepinex`" }],
        generic: {
          "Unity (Mono)": [{ key: "generic-unity", text: "Unity game, no mod loader: for BepInEx mods, pick one in the Actions tab" }],
          "Unity (IL2CPP)": [{ key: "unity-il2cpp", text: "IL2CPP Unity game, no mod loader: for BepInEx 6 mods, pick one in the Actions tab" }],
          "Unreal Engine": [{ key: "unreal", text: "Unreal Engine game: .pak/.utoc/.ucas to NightCourier/Content/Paks/~mods/, LogicMods to NightCourier/Content/Paks/LogicMods/; UE4SS and Interpose work as mods" }],
          "Unknown engine": [{ key: "unknown-engine", text: "Engine not recognised: mod files keep their paths in the game folder" }],
        }[g.engine],
      }[setup] || [];
      return { appId, ok: true, id, name: g.name, message: `Added ${g.name} (${label})`, notes };
    }),
  ts_search: ({ game, query }) => {
    const words = (query.text || "").toLowerCase().split(/\s+/).filter(Boolean);
    let hits = tsPackages
      .filter((p) => !p.deprecated || query.includeDeprecated || tsInstalledVersion(game, p.fullName))
      .filter((p) => !query.category || p.categories.includes(query.category))
      .filter((p) => !query.installedOnly || tsInstalledVersion(game, p.fullName))
      .filter((p) => words.every((w) => `${p.name} ${p.owner} ${p.description}`.toLowerCase().includes(w)));
    const by = { downloads: (a, b) => b.downloads - a.downloads, name: (a, b) => a.name.localeCompare(b.name) }[query.sort] || ((a, b) => b.rating - a.rating);
    hits = [...hits].sort(by);
    const items = hits.slice(query.offset, query.offset + query.limit).map((p) => {
      const installed = tsInstalledVersion(game, p.fullName);
      return { ...p, website: "", installed, update: !!installed && tsNewer(p.latest, installed), modId: tsModId(p.fullName), deprecated: !!p.deprecated };
    });
    const updates = tsPackages
      .map((p) => [p.fullName, tsInstalledVersion(game, p.fullName), p.latest])
      .filter(([, have, latest]) => have && tsNewer(latest, have));
    return {
      total: hits.length,
      items,
      categories: [...new Set(tsPackages.flatMap((p) => p.categories))].sort(),
      stale: false,
      loaderName: "BepInEx",
      loaderPackage: "BepInEx-BepInExPack",
      loaderInstalled: !!tsInstalledVersion(game, "BepInEx-BepInExPack"),
      // `?mismatch` previews a pack built for the other architecture.
      ...(new URLSearchParams(location.search).has("mismatch")
        ? {
            loaderWarning: "BepInExPack AmongUs is 32-bit, but Example Unity Game is 64-bit, so BepInEx will not load. You can try installing an unlisted BepInEx pack built for 64-bit.",
            loaderSuggestion: "BepInEx-BepInExPack_IL2CPP",
          }
        : { loaderWarning: null, loaderSuggestion: null }),
      updates,
    };
  },
  ts_refresh: () => true,
  ts_lookup: ({ name }) => {
    const listed = tsPackages.find((p) => p.fullName.toLowerCase() === name.toLowerCase());
    if (listed) return { package: { ...listed, website: "", installed: null, update: false, modId: tsModId(listed.fullName) }, listed: true, reviewStatus: null };
    if (name !== "BepInEx-BepInExPack_IL2CPP") throw `could not reach Thunderstore (https://thunderstore.io/api/experimental/package/${name.replace("-", "/")}/): 404 Not Found`;
    return {
      package: { fullName: name, owner: "BepInEx", name: "BepInExPack_IL2CPP", description: "BepInEx pack for IL2CPP x64 Unity games.", categories: [], rating: 5, downloads: 1_204_000, latest: "6.0.788", size: 0, icon: "", website: "", updated: "", installed: null, update: false, modId: tsModId(name), deprecated: false },
      listed: false,
      reviewStatus: "rejected",
    };
  },
  ts_install_unlisted: async ({ game, name }) => {
    emit("ts-progress", { game, message: "Downloading BepInExPack_IL2CPP 6.0.788" });
    await sleep(600);
    return { installed: [{ fullName: name, version: "6.0.788", replaced: null }], missing: [], warnings: [], notes: ["Turned off BepInEx-BepInExPack in this profile; BepInEx-BepInExPack_IL2CPP replaces it"] };
  },
  // Versions, as the profile sees them: the latest and a few before it; for BepInEx, the
  // oldest is too old for a mod.
  ts_versions: ({ game, name, profile }) => {
    const p = tsPackages.find((x) => x.fullName === name);
    const latest = tsInstalledVersion(game, name);
    const pin = tsPin(game, profile, name);
    const list =
      name === "BepInEx-BepInExPack" ? ["5.4.2305", "5.4.2100", "5.4.2000", "5.4.1900"] : [p.latest, "1.1.0", "1.0.0"].filter((v, i, a) => a.indexOf(v) === i);
    return list.map((version) => ({
      version,
      size: p.size,
      installed: version === (pin || latest),
      pinned: version === pin,
      stored: version === latest || version === pin,
      neededBy: name === "BepInEx-BepInExPack" && version === "5.4.1900" ? [{ name: "Ann-Lantern_Tweaks", version: "5.4.2000" }] : [],
    }));
  },
  // Pins the profile; the version BepInEx is too old for asks first, then downgrades the mod.
  ts_install_version: async ({ game, name, version, profile, choice }) => {
    if (name === "BepInEx-BepInExPack" && version === "5.4.1900" && !choice)
      return {
        installed: [],
        missing: [],
        warnings: [],
        notes: [],
        conflicts: [{ dependent: "Ann-Lantern_Tweaks", dependentVersion: "1.2.0", pinned: name, pin: version, needs: "5.4.2000", canUnpin: false }],
      };
    emit("ts-progress", { game, message: `Downloading ${name.split("-").slice(1).join("-")} ${version}` });
    await sleep(600);
    const notes = [];
    tsSetPin(game, profile, name, version);
    if (choice === "downgrade") {
      tsSetPin(game, profile, "Ann-Lantern_Tweaks", "1.0.0");
      notes.push("Pinned Ann-Lantern_Tweaks at 1.0.0, which works with this profile's pins");
    }
    return { installed: [{ fullName: name, version, replaced: null }], missing: [], warnings: [], notes, conflicts: [] };
  },
  // Stated dependencies (the sample packages' deps) the profile does not meet.
  ts_dependency_issues: ({ game, profile }) => {
    const p = profiles[game]?.[profile];
    const list = mods[game] || [];
    const issues = [];
    for (const e of p?.mods || []) {
      const m = list.find((x) => x.id === e.id);
      if (!e.enabled || !m?.thunderstore) continue;
      for (const dep of tsPackages.find((x) => x.fullName === m.thunderstore)?.deps || []) {
        const needs = tsPackages.find((x) => x.fullName === dep)?.latest || "1.0.0";
        const dm = list.find((x) => x.thunderstore === dep);
        const de = dm && p.mods.find((x) => x.id === dm.id);
        const problem = !dm ? "notInstalled" : !de ? "notInProfile" : !de.enabled ? "disabled" : null;
        if (problem) issues.push({ modId: e.id, dependency: dep, needs, problem, have: null });
      }
    }
    return issues;
  },
  // Every installed package's description and dependencies (the sample packages').
  ts_dependency_graph: ({ game, profile }) => {
    const p = profiles[game]?.[profile];
    const list = mods[game] || [];
    const on = (id) => !!p?.mods.find((e) => e.id === id && e.enabled);
    const loaderOn = list.find((m) => m.thunderstore === "BepInEx-BepInExPack" && on(m.id))?.id || null;
    return list
      .filter((m) => m.thunderstore)
      .map((m) => {
        const pkg = tsPackages.find((x) => x.fullName === m.thunderstore);
        return {
          modId: m.id,
          description: pkg?.description || null,
          dependencies: (pkg?.deps || []).map((dep) => {
            const dm = list.find((x) => x.thunderstore === dep);
            const loader = dep === "BepInEx-BepInExPack" && !!loaderOn;
            return { name: dep, needs: tsPackages.find((x) => x.fullName === dep)?.latest || "1.0.0", modId: dm?.id || null, have: dm?.version || null, loader };
          }),
        };
      });
  },
  // What the list says of packages now.
  ts_listings: ({ names }) => tsPackages.filter((p) => names.includes(p.fullName)).map((p) => ({ fullName: p.fullName, updated: p.updated, deprecated: !!p.deprecated })),
  // One package of the list, installed or not, as the graph has it.
  ts_package_deps: ({ game, profile, fullName }) => {
    const m = (mods[game] || []).find((x) => x.thunderstore === fullName);
    if (m) return handlers.ts_dependency_graph({ game, profile }).find((x) => x.modId === m.id);
    const p = profiles[game]?.[profile];
    const list = mods[game] || [];
    const loaderOn = list.find((x) => x.thunderstore === "BepInEx-BepInExPack" && p?.mods.find((e) => e.id === x.id && e.enabled))?.id || null;
    const pkg = tsPackages.find((x) => x.fullName === fullName);
    return {
      modId: tsModId(fullName),
      description: pkg?.description || null,
      dependencies: (pkg?.deps || []).map((dep) => {
        const dm = list.find((x) => x.thunderstore === dep);
        const loader = dep === "BepInEx-BepInExPack" && !!loaderOn;
        return { name: dep, needs: tsPackages.find((x) => x.fullName === dep)?.latest || "1.0.0", modId: dm?.id || (loader ? loaderOn : null), have: dm?.version || null, loader };
      }),
    };
  },
  // What a site says about one of its mods shown in its tab, installed or not.
  site_mod_about: async ({ game, site, modId }) => {
    await sleep(400);
    const list = mods[game] || [];
    const holding = (key, id) => list.find((x) => x[key] === id)?.id || null;
    if (site === "nexus") {
      const installed = list.find((x) => x.nexusMod === modId);
      if (installed) return handlers.mod_about({ game, id: installed.id });
      const f = handlers.nexus_files({ game, modId });
      const m = nexusMods.find((x) => x.modId === modId);
      return {
        description: `[b]${m.name}[/b]\n<br />${m.summary}\n<br />\n<br />Install it with UMM, then start the game.`,
        format: "bbcode",
        updated: m.updatedAt,
        requires: f.requirements.map((r) => ({ name: r.name, modId: r.modId ? holding("nexusMod", r.modId) : null, url: r.url, notes: r.notes })),
        problem: null,
      };
    }
    if (site === "gamebanana") {
      const f = handlers.gb_files({ game, modId });
      return { description: f.text, format: "plain", updated: gbMods.find((x) => x.modId === modId)?.updated, obsolete: !!gbMods.find((x) => x.modId === modId)?.obsolete, requires: f.requirements.map((r) => ({ name: r.name, modId: r.modId ? holding("gbMod", r.modId) : null, url: r.url, notes: null })), problem: null };
    }
    if (site === "modio") {
      const f = handlers.modio_files({ game, modId });
      return { description: f.text, format: "plain", updated: modioMods.find((x) => x.modId === modId)?.updated, requires: f.requires.map((r) => ({ name: r.name, modId: r.installed, url: r.url, notes: null })), problem: null };
    }
    throw `UMM does not read mods' details from ${site}`;
  },
  // What a mod's site says about it.
  mod_about: async ({ game, id }) => {
    await sleep(400);
    const m = (mods[game] || []).find((x) => x.id === id);
    if (m?.nexusMod === 77)
      return {
        description: "[b]Lantern Light[/b] makes lanterns light the fog around you.\n<br />\n<br />[size=4]Features[/size]\n<br />[list][*]Warmer light[*]A longer reach in fog[*]Works with [url=https://example.org/tweaks]Lantern Tweaks[/url][/list]\n<br />Needs Better Rocks for its stone lantern models.",
        format: "bbcode",
        updated: "2026-09-12T08:00:00Z",
        requires: [
          { name: "Better Rocks", modId: "rock-textures", url: "https://www.nexusmods.com/exampleunitygame/mods/88", notes: "For the stone lantern models" },
          { name: "Unity Explorer", modId: null, url: "https://example.org/unity-explorer", notes: null },
        ],
        problem: null,
      };
    if (m?.nexusMod) return { description: "Sharper rocks, cliffs and pebbles, at four times the resolution.", format: "bbcode", updated: "2025-05-20T08:00:00Z", requires: [], problem: null };
    if (m?.gbMod) return { description: "A GameBanana mod.\nWith two lines.", format: "plain", updated: gbMods.find((x) => x.modId === m.gbMod)?.updated, obsolete: !!gbMods.find((x) => x.modId === m.gbMod)?.obsolete, requires: null, problem: null };
    if (m?.modioMod) {
      const requires = handlers.modio_files({ game, modId: m.modioMod }).requires.map((r) => ({ name: r.name, modId: r.installed, url: r.url, notes: null }));
      return { description: modioMods.find((x) => x.modId === m.modioMod)?.summary || null, format: "plain", updated: modioMods.find((x) => x.modId === m.modioMod)?.updated, requires, problem: null };
    }
    return { description: null, format: "plain", requires: null, problem: null };
  },
  ts_unpin: ({ game, name, profile }) => {
    tsSetPin(game, profile, name, null);
    return null;
  },
  ts_unpin_all: ({ game, profile }) => {
    const packages = new Set((mods[game] || []).filter((m) => m.thunderstore).map((m) => m.id));
    let n = 0;
    for (const e of profiles[game][profile].mods)
      if (e.version && packages.has(e.id)) {
        delete e.version;
        n++;
      }
    return n;
  },
  ts_install: async ({ game, packages, profile }) => {
    const order = [];
    const visit = (full) => {
      const p = tsPackages.find((x) => x.fullName === full);
      p.deps.forEach(visit);
      if (!order.includes(full)) order.push(full);
    };
    packages.forEach((full) => visit(full.split("@")[0]));
    const todo = order.filter((f) => !tsInstalledVersion(game, f));
    const installed = [];
    for (const [i, full] of todo.entries()) {
      emit("ts-progress", { game, message: `Downloading ${full.split("-").slice(1).join("-")} (${i + 1} of ${todo.length})` });
      await sleep(600);
      tsInstallOne(game, full);
      installed.push({ fullName: full, version: tsPackages.find((p) => p.fullName === full).latest, replaced: null });
    }
    // As UMM does: every package asked for and needed is on in the profile, added if missing.
    const prof = profiles[game]?.[profile];
    for (const full of prof ? order : []) {
      const id = (mods[game] || []).find((m) => m.thunderstore === full)?.id;
      const e = id && prof.mods.find((x) => x.id === id);
      if (e) e.enabled = true;
      else if (id) prof.mods.push({ id, enabled: true });
    }
    return { installed, missing: [] };
  },
  ts_update: async ({ game, packages }) => {
    // `?tsfail` previews an update that fails, a mod's files held open by another program.
    if (q.has("tsfail")) {
      await sleep(600);
      throw `moving C:\\Users\\you\\AppData\\Roaming\\umm\\games\\${game}\\mods\\some-mod\\files: Access is denied. (os error 5). Another program has a file or folder in it open. Close it and try again.`;
    }
    const installed = [];
    for (const p of tsPackages) {
      const have = tsInstalledVersion(game, p.fullName);
      if (!have || !tsNewer(p.latest, have) || (packages.length && !packages.includes(p.fullName))) continue;
      emit("ts-progress", { game, message: `Downloading ${p.name} ${p.latest}` });
      await sleep(600);
      tsInstallOne(game, p.fullName);
      installed.push({ fullName: p.fullName, version: p.latest, replaced: have });
    }
    return { installed, missing: [] };
  },
  ts_dependents: ({ game, modId }) => {
    const m = mods[game].find((x) => x.id === modId);
    if (!m?.thunderstore) return [];
    return mods[game].filter((x) => x.thunderstore && tsPackages.find((p) => p.fullName === x.thunderstore)?.deps.includes(m.thunderstore)).map((x) => x.thunderstore);
  },
  profile_export_preview: ({ game, profile }) => {
    const ids = profiles[game][profile].mods.map((m) => m.id);
    const list = mods[game].filter((m) => ids.includes(m.id));
    return { mods: list.filter((m) => m.thunderstore).length, files: ["BepInEx/config/BepInEx.cfg", "BepInEx/config/lanterns.cfg"], leftOut: list.filter((m) => !m.thunderstore).map((m) => m.name), size: 4_812 };
  },
  profile_export_code: () => "01923b7e-5f2a-7c41-9d3e-8a6b1c2d3e4f",
  profile_export_file: ({ profile }) => String.raw`C:\Users\you\Documents\${profile}.r2z`,
  profile_import_code: async ({ game, code }) => {
    if (!code) throw "`` does not look like a profile code";
    emit("ts-progress", { game, message: "Downloading the profile" });
    await sleep(800);
    const name = `Friends${Object.keys(profiles[game]).includes("Friends") ? " (2)" : ""}`;
    profiles[game][name] = { name, mods: [{ id: "bepinex", enabled: true }, { id: "better-ui", enabled: true }] };
    return { profile: name, installed: { installed: [{ fullName: "Bob-Quiet_Footsteps", version: "0.4.0", replaced: null }], missing: [] }, notes: [], files: 3, skipped: [] };
  },
  profile_import_file: () => null,
  store_games: () => [
    { store: "GOG", name: "The Witcher 3: Wild Hunt", path: "D:\\GOG Games\\The Witcher 3", exe: "bin/x64/witcher3.exe", engine: null, definedAs: null },
    // Its store names no exe: it comes from its folder.
    { store: "Epic Games", name: "Cyberpunk 2077", path: "C:\\Program Files\\Epic Games\\Cyberpunk2077", exe: "", engine: null, definedAs: null },
    { store: "GOG", name: "Stardew Valley", path: "D:\\GOG Games\\Stardew Valley", exe: "Stardew Valley.exe", engine: null, definedAs: "stardew-valley" },
  ],
  store_game_details: async ({ paths }) => {
    await sleep(700);
    const found = { Cyberpunk2077: ["Unknown engine", "bin/x64/Cyberpunk2077.exe"], "The Witcher 3": ["Unknown engine", "bin/x64/witcher3.exe"] };
    return paths.map((path) => {
      const [engine, exe] = found[path.split("\\").pop()] || ["Unknown engine", ""];
      return { path, engine, exe };
    });
  },
  app_version: () => "1.0.0",
  // `?dev` previews a development build.
  dev_build: () => q.has("dev"),
  check_update: ({ prerelease }) => ({
    current: "1.0.0",
    version: prerelease ? "1.1.0-beta.1" : "1.0.1",
    notes: "## Fixed\n- L.A. Noire's mods stay while the Rockstar Games Launcher signs in",
    installable: true,
    size: 9437184,
  }),
  set_window_theme: () => null,
  open_release_page: () => null,
  install_update: () => {
    throw "The preview cannot install updates";
  },
  link_handler: () => ({ supported: true, ours: linkOurs.ror2mm && linkOurs.nxm, others: Object.keys(linkOurs).filter((k) => !linkOurs[k]).map((k) => linkOthers[k]) }),
  set_link_handler: ({ on }) => {
    linkOurs.ror2mm = linkOurs.nxm = on;
    return handlers.link_handler();
  },
  nexus_resolve_link: ({ url }) => {
    const m = url.match(/^nxm:\/\/([a-z0-9_-]+)\/mods\/(\d+)\/files\/(\d+)/i);
    if (!m) throw "not a Nexus Mods download link UMM can use";
    const f = nexusFiles.find((x) => x.fileId === Number(m[3]));
    return {
      domain: m[1].toLowerCase(), modName: "Lantern Light", fileName: f?.name || null, version: f?.version || null,
      modId: Number(m[2]), fileId: Number(m[3]),
      games: Object.values(games).map((g) => ({ id: g.id, name: g.name, matches: g.id === "example-unity-game" })),
    };
  },
  nexus_game: ({ game }) => {
    const domain = nexusDomains[game] || null;
    return { domain, name: domain ? (domain === "exampleunitygame" ? "Example Unity Game" : domain) : null, modCount: domain ? nexusMods.length : null, url: domain ? `https://www.nexusmods.com/${domain}` : null };
  },
  nexus_find_games: ({ name }) =>
    [
      { domain: "exampleasigame", name: "Example ASI Game", modCount: 12 },
      { domain: "exampleasigame2", name: "Example ASI Game 2", modCount: 3 },
      { domain: "exampleunitygame", name: "Example Unity Game", modCount: 4 },
    ].filter((g) => g.name.toLowerCase().includes(name.toLowerCase().slice(0, 7))),
  set_nexus_domain: ({ game, domain }) => {
    const d = domain.trim().toLowerCase();
    if (d && !/^[a-z0-9_-]+$/.test(d)) throw `"${d}" is not a Nexus Mods game name (lower-case letters, digits, - and _)`;
    nexusDomains[game] = d || null;
    return handlers.nexus_game({ game });
  },
  nexus_search: ({ game, query }) => {
    let items = nexusMods.filter((m) => m.name.toLowerCase().includes(query.text.toLowerCase()));
    if (query.installed) items = items.filter((m) => mods[game].some((x) => x.nexusMod === m.modId));
    const by = { downloads: (m) => -m.downloads, updated: (m) => -Date.parse(m.updatedAt), name: (m) => m.name, endorsements: (m) => -m.endorsements }[query.sort];
    items = [...items].sort((a, b) => (by(a) < by(b) ? -1 : by(a) > by(b) ? 1 : 0));
    const domain = handlers.nexus_game({ game }).domain;
    return {
      total: items.length,
      items: items.slice(query.offset, query.offset + query.count).map((m) => ({
        ...m,
        thumbnail: null,
        url: `https://www.nexusmods.com/${domain}/mods/${m.modId}`,
        installed: mods[game].filter((x) => x.nexusMod === m.modId).map((x) => x.version),
      })),
    };
  },
  nexus_collections: ({ game, query }) => {
    const domain = handlers.nexus_game({ game }).domain;
    let items = nexusCollections.filter((c) => c.name.toLowerCase().includes(query.text.toLowerCase()));
    const by = { downloads: (c) => -c.downloads, updated: (c) => -c.revision, endorsements: (c) => -c.endorsements }[query.sort];
    items = [...items].sort((a, b) => by(a) - by(b));
    return { total: items.length, items: items.slice(query.offset, query.offset + query.count).map((c) => ({ ...c, url: `https://www.nexusmods.com/games/${domain}/collections/${c.slug}` })) };
  },
  nexus_collection: ({ game, slug, revision }) => {
    const c = nexusCollections.find((x) => x.slug === slug);
    if (!c) throw `Nexus Mods has no collection ${slug}`;
    const domain = handlers.nexus_game({ game }).domain;
    const files = (slug === "lnt3rn" ? collectionFiles : collectionFiles.slice(2, 4)).map((f) => {
      const same = mods[game].find((x) => x.nexusFile === f.fileId);
      const other = !same && !f.optional && mods[game].find((x) => x.nexusMod === f.modId && !collectionFiles.some((c) => c.fileId === x.nexusFile));
      return {
        ...f,
        thumbnail: null,
        url: `https://www.nexusmods.com/${domain}/mods/${f.modId}`,
        state: same ? "installed" : other ? "other" : "missing",
        installedId: (same || other)?.id || null,
        installedVersion: other ? other.version : null,
      };
    });
    return { slug, name: c.name, revision: revision || c.revision, domain, url: `https://www.nexusmods.com/games/${domain}/collections/${slug}`, files };
  },
  nexus_collection_link: ({ url }) => {
    const m = url.match(/^(?:nxm:\/\/|https:\/\/(?:www\.|next\.)?nexusmods\.com\/(?:games\/)?)([a-z0-9_-]+)\/collections\/([a-z0-9]+)(?:\/revisions\/(\d+))?/i);
    if (!m) return null;
    return { domain: m[1].toLowerCase(), slug: m[2], revision: m[3] ? Number(m[3]) : null, games: Object.values(games).map((g) => ({ id: g.id, name: g.name, matches: g.id === "example-unity-game" })) };
  },
  nexus_files: ({ game, modId }) => {
    const m = nexusMods.find((x) => x.modId === modId);
    const have = mods[game].filter((x) => x.nexusMod === modId).map((x) => x.nexusFile);
    const files = modId === 77 ? nexusFiles : [{ fileId: modId * 100, name: m.name, version: m.version, category: "MAIN", size: 150_000, date: 100, description: null, old: false }];
    const has = (id) => mods[game].some((x) => x.nexusMod === id);
    const requirements =
      modId === 31
        ? [
            { name: "Lantern Light", modId: 77, notes: "For the lamp-post signs", url: "https://www.nexusmods.com/exampleunitygame/mods/77", installed: has(77) },
            { name: "Quieter Footsteps", modId: 12, notes: null, url: "https://www.nexusmods.com/exampleunitygame/mods/12", installed: has(12) },
            { name: "Unity Explorer", modId: null, notes: "Any recent version", url: "https://example.org/unity-explorer", installed: false },
          ]
        : [];
    return { domain: handlers.nexus_game({ game }).domain, modId, name: m.name, files: files.map((f) => ({ ...f, installed: have.includes(f.fileId) })), requirements };
  },
  nexus_download_start: ({ game, modId, fileId }) => {
    nexusPending = { game, modId, fileId, at: Date.now() };
    return String.raw`C:\Users\you\Downloads`;
  },
  nexus_download_poll: () => {
    // `?closewindow` previews the user closing the Nexus Mods window.
    if (nexusPending && q.has("closewindow") && !nexusPending.reopened) return { path: null, failed: false, closed: Date.now() - nexusPending.at > 1200 };
    if (!nexusPending || Date.now() - nexusPending.at < 2500) return { path: null, failed: false, closed: false };
    return { path: String.raw`C:\Users\you\AppData\Local\Temp\umm-downloads\1\Lantern Light-77-2-0-1-300.zip`, failed: false, closed: false };
  },
  nexus_download_reopen: () => {
    if (nexusPending) Object.assign(nexusPending, { reopened: true, at: Date.now() });
    return null;
  },
  nexus_download_in_browser: () => {
    if (nexusPending) nexusPending.at = Date.now();
    return null;
  },
  nexus_download_cancel: () => {
    nexusPending = null;
    return null;
  },
  nexus_download_pass: () => null,
  nexus_download_install: async ({ profile, path, trust }) => {
    if (!nexusPending) throw "no download is waiting";
    if (q.has("unrecognised") && !trust) return { installed: null, unrecognised: true };
    // `?othermod`: the first archive found is another mod's, passed over.
    if (q.has("othermod") && !nexusPending.passed) {
      nexusPending.passed = true;
      return { installed: null, unrecognised: false, other: "Fallout Script Extender (FOSE)" };
    }
    const p = nexusPending;
    nexusPending = null;
    return { installed: await nexusInstall(p.game, profile, p.modId, p.fileId), unrecognised: false };
  },
  nexus_updates: ({ game }) =>
    mods[game].filter((m) => m.nexusMod).map((m) => {
      const newer = m.nexusMod === 77 && m.nexusFile === 3900;
      return { id: m.id, name: m.name, domain: "examplegame", modId: m.nexusMod, version: m.version, state: newer ? "newer" : "current", newFileId: newer ? 4100 : null, newVersion: newer ? "2.0.1" : null };
    }),
  gb_game: ({ game }) => {
    const id = gbGames[game] || null;
    return { gameId: id, name: id ? "EXAMPLE UNITY GAME" : null, modCount: id ? 549 : null, url: id ? `https://gamebanana.com/games/${id}` : null };
  },
  gb_find_games: ({ name }) =>
    [
      { gameId: 5506, name: "EXAMPLE UNITY GAME", icon: null, url: "https://gamebanana.com/games/5506" },
      { gameId: 6713, name: "EXAMPLE UNITY GAME (Switch)", icon: null, url: "https://gamebanana.com/games/6713" },
      { gameId: 7001, name: "Example ASI Game", icon: null, url: "https://gamebanana.com/games/7001" },
    ].filter((g) => g.name.toLowerCase().includes(name.toLowerCase().slice(0, 7))),
  set_gb_game: ({ game, gameId }) => {
    gbGames[game] = gameId;
    return handlers.gb_game({ game });
  },
  gb_search: ({ game, query }) => {
    let items = gbMods.filter((m) => m.name.toLowerCase().includes(query.text.toLowerCase()));
    if (query.installed) items = items.filter((m) => mods[game].some((x) => x.gbMod === m.modId));
    const by = { downloads: (m) => -m.views, likes: (m) => -m.likes, updated: (m) => -m.updated, newest: (m) => -m.updated, name: (m) => m.name }[query.sort] || ((m) => -m.views);
    items = [...items].sort((a, b) => (by(a) < by(b) ? -1 : by(a) > by(b) ? 1 : 0));
    return {
      total: items.length,
      complete: true,
      items: items.map((m) => ({ ...m, thumbnail: null, url: `https://gamebanana.com/mods/${m.modId}`, installed: mods[game].filter((x) => x.gbMod === m.modId).map((x) => x.version) })),
    };
  },
  // Sample requirements: Lantern Light needs Quieter Footsteps (not installed) on Nexus
  // Mods; Red & Yellow needs Gaster Blaster on GameBanana; Brighter Objects needs Mod Hub on
  // mod.io.
  requirement_issues: ({ game, profile }) => {
    const prof = profiles[game]?.[profile];
    if (!prof) return [];
    const issues = [];
    for (const e of prof.mods.filter((x) => x.enabled)) {
      const m = (mods[game] || []).find((x) => x.id === e.id);
      for (const r of (m && siteRequires(m)) || []) {
        const holder = mods[game].find((x) => x[r.key] === r.siteModId);
        const entry = holder && prof.mods.find((x) => x.id === holder.id);
        if (entry?.enabled) continue;
        issues.push({ modId: e.id, site: r.site, siteModId: r.siteModId, name: r.name, url: r.url, installed: holder?.id || null, problem: !holder ? "notInstalled" : entry ? "disabled" : "notInProfile" });
      }
    }
    return issues;
  },
  refresh_requirements: () => 0,
  required_by: ({ game, modId }) => {
    const target = mods[game].find((x) => x.id === modId);
    return mods[game].filter((m) => m.id !== modId && (siteRequires(m) || []).some((r) => target && target[r.key] === r.siteModId)).map((m) => m.name);
  },
  gb_files: ({ game, modId }) => {
    const m = gbMods.find((x) => x.modId === modId);
    const have = mods[game].filter((x) => x.gbMod === modId);
    return {
      requirements: modId === 496958 ? [{ name: "Gaster Blaster", modId: 428457, url: "https://gamebanana.com/mods/428457", notes: null, installed: mods[game].some((x) => x.gbMod === 428457) }, { name: "UndertaleModTool", modId: null, url: "https://github.com/UnderminersTeam/UndertaleModTool", notes: null, installed: false }] : [],
      modId,
      name: m.name,
      version: m.version,
      author: m.author,
      text: "Adds the mod's feature.\n\nPatch 1.1:\n- sound effects\n- fixes",
      downloads: 80987,
      url: `https://gamebanana.com/mods/${modId}`,
      files: gbFilesOf(modId).map((f) => ({ ...f, installed: have.find((x) => x.gbFile === f.fileId)?.id || null })),
    };
  },
  gb_install: async ({ game, modId, fileId, profile }) => {
    const m = gbMods.find((x) => x.modId === modId);
    const f = gbFilesOf(modId).find((x) => x.fileId === fileId);
    for (const step of ["Looking the mod up on GameBanana", `Downloading ${f.description || f.name}: 12 of 37 MB`, `Downloading ${f.description || f.name}: 37 of 37 MB`, "Checking the download", "Unpacking"]) {
      emit("gb-progress", { game, message: step });
      await sleep(500);
    }
    const id = m.name.toLowerCase().replace(/[^a-z0-9]+/g, "-");
    const list = mods[game];
    const existing = list.find((x) => x.id === id);
    const newest = Math.max(...gbFilesOf(modId).map((x) => x.added)) === f.added;
    const version = f.version || (newest ? m.version : f.description || null);
    if (existing) Object.assign(existing, { version, gbFile: fileId });
    else {
      list.push({ id, name: m.name, version, files: 3, size: f.size, gbMod: modId, gbFile: fileId, gamebananaUrl: `https://gamebanana.com/mods/${modId}` });
      profiles[game][profile].mods.push({ id, enabled: true });
    }
    const gameSet = !gbGames[game];
    gbGames[game] ||= 5506;
    return { id, name: m.name, version, replaced: !!existing, gameSet, placementGuessed: false, installerWaiting: false };
  },
  gb_updates: ({ game }) =>
    mods[game].filter((m) => m.gbMod).map((m) => {
      const newer = m.gbMod === 496958 && m.gbFile === 1307994;
      return { id: m.id, name: m.name, modId: m.gbMod, fileId: m.gbFile, version: m.version, state: newer ? "newer" : "current", newFileId: newer ? 1782602 : null, newVersion: newer ? "v1.4.0" : null, obsolete: !!gbMods.find((x) => x.modId === m.gbMod)?.obsolete };
    }),
  modio_key: () => ({ set: modioKeySet, keyUrl: "https://mod.io/me/access" }),
  set_modio_key: async ({ key }) => {
    await sleep(400);
    if (key !== null && !/^[A-Za-z0-9]{32}$/.test(key)) throw "mod.io did not accept the API key (Invalid credentials.); check it, or make a new one at https://mod.io/me/access";
    modioKeySet = key !== null;
    return handlers.modio_key();
  },
  modio_game: ({ game }) => {
    if (!modioKeySet) throw "add your mod.io API key first (in the mod.io tab)";
    const id = modioGames[game] || null;
    return { gameId: id, name: id ? "Example Unity Game" : null, url: id ? "https://mod.io/g/example" : null };
  },
  modio_find_games: ({ name }) =>
    [
      { gameId: 2475, name: "Example Unity Game", icon: null, url: "https://mod.io/g/example" },
      { gameId: 9, name: "Example Unity Game: Survivor", icon: null, url: "https://mod.io/g/example-survivor" },
    ].filter((g) => g.name.toLowerCase().includes(name.toLowerCase().slice(0, 7))),
  set_modio_game: ({ game, gameId }) => {
    modioGames[game] = gameId;
    return handlers.modio_game({ game });
  },
  modio_search: ({ game, query }) => {
    let items = modioMods.filter((m) => m.name.toLowerCase().includes(query.text.toLowerCase()));
    if (query.installed) items = items.filter((m) => mods[game].some((x) => x.modioMod === m.modId));
    const by = { downloads: (m) => -m.downloads, popular: (m) => -m.subscribers, rating: (m) => -m.subscribers, updated: (m) => -m.updated, newest: (m) => -m.updated, name: (m) => m.name }[query.sort] || ((m) => -m.downloads);
    items = [...items].sort((a, b) => (by(a) < by(b) ? -1 : by(a) > by(b) ? 1 : 0));
    return {
      total: items.length,
      items: items.map((m) => {
        const live = modioFilesOf(m.modId)[0];
        return { ...m, logo: null, url: `https://mod.io/g/example/m/${m.modId}`, version: live.version, fileId: live.fileId, installed: mods[game].filter((x) => x.modioMod === m.modId).map((x) => x.version) };
      }),
    };
  },
  modio_files: ({ game, modId }) => {
    const m = modioMods.find((x) => x.modId === modId);
    const have = mods[game].find((x) => x.modioMod === modId);
    const files = modioFilesOf(modId);
    return {
      modId,
      name: m.name,
      author: m.author,
      text: `${m.summary}\n\nInstall it, then start the game.`,
      url: `https://mod.io/g/example/m/${modId}`,
      liveFileId: files[0].fileId,
      files: files.map((f) => ({ ...f, installed: have?.modioFile === f.fileId })),
      requires: modId === 2100331 ? [{ modId: 1792770, name: "Mod Hub", url: "https://mod.io/g/example/m/1792770", installed: mods[game].find((x) => x.modioMod === 1792770)?.id || null }] : [],
      installed: have?.id || null,
    };
  },
  modio_install_requirements: async ({ game, modId, profile }) => {
    const m = mods[game].find((x) => x.id === modId);
    emit("modio-progress", { game, message: "Looking the mod up on mod.io" });
    await sleep(400);
    return modioRequired(game, m.modioMod, profile);
  },
  modio_install: async ({ game, modId, fileId, profile }) => {
    const required = await modioRequired(game, modId, profile);
    const m = modioMods.find((x) => x.modId === modId);
    const f = modioFilesOf(modId).find((x) => x.fileId === fileId);
    for (const step of ["Looking the mod up on mod.io", `Downloading ${f.name}: 1 of 2 MB`, `Downloading ${f.name}: 2 of 2 MB`, "Checking the download", "Unpacking"]) {
      emit("modio-progress", { game, message: step });
      await sleep(500);
    }
    const id = m.name.toLowerCase().replace(/[^a-z0-9]+/g, "-");
    const list = mods[game];
    const existing = list.find((x) => x.modioMod === modId);
    const version = f.version || f.name;
    if (existing) Object.assign(existing, { version, modioFile: fileId });
    else {
      list.push({ id, name: m.name, version, files: 3, size: f.size, modioMod: modId, modioFile: fileId, modioUrl: `https://mod.io/g/example/m/${modId}` });
      profiles[game][profile].mods.push({ id, enabled: true });
    }
    const gameSet = !modioGames[game];
    modioGames[game] ||= 2475;
    return { id: existing?.id || id, name: m.name, version, replaced: !!existing, gameSet, placementGuessed: false, installerWaiting: false, required };
  },
  modio_updates: ({ game }) =>
    mods[game].filter((m) => m.modioMod).map((m) => {
      const live = modioFilesOf(m.modioMod)[0];
      const newer = live.fileId !== m.modioFile;
      return { id: m.id, name: m.name, modId: m.modioMod, fileId: m.modioFile, version: m.version, state: newer ? "newer" : "current", newFileId: newer ? live.fileId : null, newVersion: newer ? live.version : null };
    }),
  open_link: () => null,
  take_pending_link: () => {
    const l = new URLSearchParams(location.search).get("link");
    return pendingTaken ? null : ((pendingTaken = true), l);
  },
  resolve_link: ({ url }) => {
    const m = url.match(/^ror2mm:\/\/v1\/install\/thunderstore\.io\/([A-Za-z0-9_]+)\/([A-Za-z0-9_]+)\/?([0-9.]*)/);
    if (!m) throw `not a Thunderstore install link: ${url}`;
    const fullName = `${m[1]}-${m[2]}`;
    const known = tsPackages.some((p) => p.fullName === fullName);
    return { fullName, owner: m[1], name: m[2], version: m[3] || null, games: known ? [{ id: "example-unity-game", name: "Example Unity Game" }] : [] };
  },
  loader_choice: ({ game }) => loaderChoice(game),
  set_loader: ({ game, setup }) => {
    if (games[game].deployed) throw "mods are deployed; revert first";
    const l = loaders[game];
    l.defined = setup;
    games[game].setup = (l.setups || []).find((o) => o.value === setup)?.label || SETUP_LABELS[setup];
    games[game].loader = ["generic", "loader_app"].includes(setup) ? null : "bepinex";
    games[game].thunderstore = setup === "loader" && !!l.community;
    // Terraria with or without tModLoader: another app's folder and Workshop.
    if (games[game].steamStatus) {
      const viaLoaderApp = setup === "loader_app";
      games[game].steamStatus = { ...games[game].steamStatus, workshop: viaLoaderApp ? "profile" : "steam", baseWorkshop: viaLoaderApp, baseApp: viaLoaderApp ? 105600 : null };
      games[game].install = viaLoaderApp ? String.raw`D:\SteamLibrary\steamapps\common\tModLoader` : String.raw`D:\SteamLibrary\steamapps\common\Terraria`;
    }
    return loaderChoice(game);
  },
  pick_game_folder: () => ({
    folder: String.raw`D:\Games\Lantern Keepers`,
    engine: "Unity (Mono)",
    name: "Lantern Keepers",
    exes: ["LanternKeepers.exe", "Launcher.exe"],
    community: "lantern-keepers",
    otherLoader: null,
    setups: setupOptions(["loader", "generic"]),
    steamAppId: null,
    steamName: null,
  }),
  add_manual_game: ({ folder, name, exe, setup }) => {
    if (!name) throw "give the game a name";
    const id = name.toLowerCase().replace(/[^a-z0-9]+/g, "-");
    if (games[id]) throw `a game named "${id}" already exists`;
    games[id] = { id, name, install: folder, foundVia: "manual", deployed: false, running: false, canLaunch: !!exe, loader: setup === "generic" ? null : "bepinex", inject: null, setup: SETUP_LABELS[setup], community: "lantern-keepers", thunderstore: setup === "loader" };
    loaders[id] = { defined: setup, community: "lantern-keepers", otherLoader: null, engine: "Unity (Mono)" };
    mods[id] = [];
    profiles[id] = { Default: { name: "Default", mods: [] } };
    const notes = setup === "loader" ? [{ key: "thunderstore", text: "Set up for BepInEx: get mods from the Thunderstore tab. A pack of your own, imported with the mod id `bepinex`, replaces Thunderstore's" }] : [];
    return { appId: 0, ok: true, id, name, message: `Added ${name} (${SETUP_LABELS[setup || "generic"]})`, notes };
  },
};

async function nexusInstall(game, profile, modId, fileId) {
  const m = nexusMods.find((x) => x.modId === modId);
  const f = (modId === 77 ? nexusFiles : []).find((x) => x.fileId === fileId) || { fileId, name: m.name, version: m.version, category: "MAIN", size: 150_000, group: fileId };
  for (const step of ["Checking the file with Nexus Mods", "Unpacking"]) {
    emit("nexus-progress", { game, message: step });
    await sleep(600);
  }
  const main = f.category === "MAIN" || f.category === "OLD_VERSION";
  const id = main ? m.name.toLowerCase().replace(/[^a-z0-9]+/g, "-") : `${m.name} ${f.name}`.toLowerCase().replace(/[^a-z0-9]+/g, "-");
  const list = mods[game];
  const existing = list.find((x) => x.id === id);
  if (existing) Object.assign(existing, { version: f.version, nexusFile: f.fileId });
  else {
    list.push({ id, name: main ? m.name : `${m.name} - ${f.name}`, version: f.version, files: 6, size: f.size, nexusUrl: `https://www.nexusmods.com/exampleunitygame/mods/${modId}`, nexusMod: modId, nexusFile: f.fileId });
    profiles[game][profile].mods.push({ id, enabled: true });
  }
  nexusDomains[game] ||= "exampleunitygame";
  // `?installer` previews a downloaded mod with a FOMOD installer.
  const waiting = q.has("installer") && !existing;
  if (waiting) Object.assign(list.find((x) => x.id === id), { installer: "waiting", placeable: true });
  return { id, name: existing?.name || m.name, version: f.version, replaced: !!existing, installerWaiting: waiting };
}

export const backend = {
  async invoke(cmd, args = {}) {
    await sleep(120);
    const fn = handlers[cmd];
    if (!fn) throw `mock: no handler for ${cmd}`;
    // A command that returns nothing gives `null` in the app, never `undefined`, which
    // `attempt` returns for a failure.
    return (await fn(args)) ?? null;
  },
  listen(event, cb) {
    (listeners[event] ||= []).push(cb);
    return Promise.resolve(() => {});
  },
  onDrop() {
    return Promise.resolve(() => {});
  },
};
