// Thin wrapper over Tauri's global API. When the page is opened in an ordinary browser
// (for UI work), a mock backend stands in; it is never loaded inside the app.

const tauri = window.__TAURI__;
let backend;

if (tauri) {
  backend = {
    invoke: (cmd, args) => tauri.core.invoke(cmd, args),
    listen: (event, cb) => tauri.event.listen(event, (e) => cb(e.payload)),
    onDrop: (cb) =>
      tauri.webview.getCurrentWebview().onDragDropEvent((e) => cb(e.payload)),
    isMock: false,
  };
} else {
  const mock = await import("../ui-preview/mock.js");
  backend = { ...mock.backend, isMock: true };
}

export const api = {
  isMock: backend.isMock,
  listen: backend.listen,
  onDrop: backend.onDrop,
  startup: () => backend.invoke("startup"),
  recoverAll: () => backend.invoke("recover_all"),
  listGames: () => backend.invoke("list_games"),
  gameDetails: (game) => backend.invoke("game_details", { game }),
  getProfile: (game, profile) => backend.invoke("get_profile", { game, profile }),
  saveProfile: (game, profile) => backend.invoke("save_profile", { game, profile }),
  createProfile: (game, name, copyFrom) =>
    backend.invoke("create_profile", { game, name, copyFrom }),
  deleteProfile: (game, profile) => backend.invoke("delete_profile", { game, profile }),
  renameProfile: (game, profile, name) => backend.invoke("rename_profile", { game, profile, name }),
  previewPlan: (game, profile) => backend.invoke("preview_plan", { game, profile }),
  pickPath: (kind) => backend.invoke("pick_path", { kind }),
  fomodView: (game, id, choices, target) => backend.invoke("fomod_view", { game, id, choices, target }),
  patcherStatus: (game, id) => backend.invoke("patcher_status", { game, id }),
  weiduStatus: (game, profile) => backend.invoke("weidu_status", { game, profile }),
  runWeidu: (game, profile) => backend.invoke("run_weidu", { game, profile }),
  toolOffer: (id) => backend.invoke("tool_offer", { id }),
  downloadTool: (id) => backend.invoke("download_tool", { id }),
  // Points UMM at the user's own copy of a tool (`weidu`, `frosty`).
  setToolExe: (id, path) => backend.invoke("set_tool_exe", { id, path }),
  weiduComponents: (game, profile, id, language) => backend.invoke("weidu_components", { game, profile, id, language }),
  setWeiduChoice: (game, profile, id, language, components) => backend.invoke("set_weidu_choice", { game, profile, id, language, components }),
  configFiles: (game, profile) => backend.invoke("config_files", { game, profile }),
  readConfig: (game, profile, path) => backend.invoke("read_config", { game, profile, path }),
  setConfigValues: (game, profile, path, changes) => backend.invoke("set_config_values", { game, profile, path, changes }),
  setConfigText: (game, profile, path, text) => backend.invoke("set_config_text", { game, profile, path, text }),
  runPatcher: (game, id) => backend.invoke("run_patcher", { game, id }),
  fomodApply: (game, id, choices, target) => backend.invoke("fomod_apply", { game, id, choices, target }),
  modImage: (game, id, path) => backend.invoke("mod_image", { game, id, path }),
  gameIcon: (game) => backend.invoke("game_icon", { game }),
  gameArt: (game) => backend.invoke("game_art", { game }),
  tsVersions: (game, name, profile) => backend.invoke("ts_versions", { game, name, profile }),
  tsInstallVersion: (game, name, version, profile, choice) => backend.invoke("ts_install_version", { game, name, version, profile, choice }),
  tsUnpin: (game, name, profile) => backend.invoke("ts_unpin", { game, name, profile }),
  tsUnpinAll: (game, profile) => backend.invoke("ts_unpin_all", { game, profile }),
  modIcon: (game, id) => backend.invoke("mod_icon", { game, id }),
  placementView: (game, id, placement) => backend.invoke("placement_view", { game, id, placement }),
  setPlacement: (game, id, placement) => backend.invoke("set_placement", { game, id, placement }),
  // Names and describes a mod imported by hand; a blank description clears it.
  setModInfo: (game, id, name, description) => backend.invoke("set_mod_info", { game, id, name, description: description || null }),
  allowReplace: (game, id, target, allow) => backend.invoke("allow_replace", { game, id, target, allow }),
  importMod: (game, path, profile, id) =>
    backend.invoke("import_mod", { game, path, profile, id: id || null }),
  removeMod: (game, id) => backend.invoke("remove_mod", { game, id }),
  removeFromProfile: (game, profile, id) => backend.invoke("remove_from_profile", { game, profile, id }),
  setInstallPath: (game, path) => backend.invoke("set_install_path", { game, path }),
  setHelpers: (game, helpers) => backend.invoke("set_helpers", { game, helpers }),
  setZipMods: (game, folder) => backend.invoke("set_zip_mods", { game, folder }),
  openFrosty: () => backend.invoke("open_frosty"),
  launch: (game, profile) => backend.invoke("launch", { game, profile }),
  stopWaiting: () => backend.invoke("stop_waiting"),
  skipDownloads: () => backend.invoke("skip_downloads"),
  // Workshop subscriptions a session left changed: the game's, or with none every game's.
  restoreSubscriptions: (game) => backend.invoke("restore_subscriptions", { game: game || null }),
  revert: (game, discardIfMissing = false) =>
    backend.invoke("revert", { game, discardIfMissing }),
  doctor: (game, verify = false) => backend.invoke("doctor", { game, verify }),
  deleteGameData: (game) => backend.invoke("delete_game_data", { game }),
  openFolder: (path) => backend.invoke("open_folder", { path }),
  moveDataFolder: (path) => backend.invoke("move_data_folder", { path }),
  diagnostics: (game) => backend.invoke("diagnostics", { game: game || null }),
  openPackagePage: (game, fullName) => backend.invoke("open_package_page", { game, fullName }),
  quitAnyway: () => backend.invoke("quit_anyway"),
  steamGames: () => backend.invoke("steam_games"),
  steamGameDetails: (appIds) => backend.invoke("steam_game_details", { appIds }),
  // picks: [{ appId, setup }] where setup is "loader" | "generic" | "loader_app" | null
  addSteamGames: (picks) => backend.invoke("add_steam_games", { picks }),
  loaderChoice: (game) => backend.invoke("loader_choice", { game }),
  setLoader: (game, setup) => backend.invoke("set_loader", { game, setup }),
  pickGameFolder: () => backend.invoke("pick_game_folder"),
  addManualGame: (folder, name, exe, setup) => backend.invoke("add_manual_game", { folder, name, exe, setup }),
  tsSearch: (game, query) => backend.invoke("ts_search", { game, query }),
  tsRefresh: (game) => backend.invoke("ts_refresh", { game }),
  // packages: "Owner-Name" or "Owner-Name@1.2.3"
  tsInstall: (game, packages, profile, choice) => backend.invoke("ts_install", { game, packages, profile, choice }),
  tsUpdate: (game, packages, profile, choice) => backend.invoke("ts_update", { game, packages, profile, choice }),
  tsDependents: (game, modId) => backend.invoke("ts_dependents", { game, modId }),
  tsDependencyIssues: (game, profile) => backend.invoke("ts_dependency_issues", { game, profile }),
  // Every installed package's description and stated dependencies, at the profile's versions.
  tsDependencyGraph: (game, profile) => backend.invoke("ts_dependency_graph", { game, profile }),
  // What a mod's site says about it: { description, format, requires, problem }.
  modAbout: (game, id) => backend.invoke("mod_about", { game, id }),
  // `base`: the Workshop of the game a mod loader app runs (Terraria's, for tModLoader).
  // The game's Workshop items, those of the game a mod loader app runs too (each `base`).
  workshopItems: (game, refresh) => backend.invoke("workshop_items", { game, refresh: !!refresh }),
  openWorkshopPage: (game, item, base) => backend.invoke("open_workshop_page", { game, item: item || null, base: !!base }),
  openWorkshopWindow: (game, item, base) => backend.invoke("open_workshop_window", { game, item: item || null, base: !!base }),
  openSteamSignIn: (game) => backend.invoke("open_steam_sign_in", { game }),
  workshopAvailable: (game) => backend.invoke("workshop_available", { game }),
  workshopBrowse: (game, q, base, collections) =>
    backend.invoke("workshop_browse", { game, q: { text: q.text, sort: q.sort, tag: q.tag || null, page: q.page, collections: !!collections }, base: !!base }),
  workshopCollection: (game, profile, collection) => backend.invoke("workshop_collection", { game, profile, collection }),
  // The items Workshop items (ids) require, checked against the profile.
  workshopRequirements: (game, profile, items) => backend.invoke("workshop_requirements", { game, profile, items }),
  addWorkshopCollection: (game, profile, collection) => backend.invoke("add_workshop_collection", { game, profile, collection }),
  newProfileFromCollection: (game, name, collection) => backend.invoke("new_profile_from_collection", { game, name, collection }),
  removeCollectionDropped: (game, profile, collection) => backend.invoke("remove_collection_dropped", { game, profile, collection }),
  // Whether the user is signed in to Steam in UMM's Steam windows: answered by a
  // `workshop-action` event.
  steamSignInStatus: (game) => backend.invoke("steam_sign_in_status", { game }),
  tsLookup: (game, name) => backend.invoke("ts_lookup", { game, name }),
  tsInstallUnlisted: (game, name, version, profile, choice) =>
    backend.invoke("ts_install_unlisted", { game, name, version: version || null, profile, choice }),
  exportPreview: (game, profile) => backend.invoke("profile_export_preview", { game, profile }),
  exportCode: (game, profile) => backend.invoke("profile_export_code", { game, profile }),
  exportFile: (game, profile) => backend.invoke("profile_export_file", { game, profile }),
  importCode: (game, code) => backend.invoke("profile_import_code", { game, code }),
  importFile: (game) => backend.invoke("profile_import_file", { game }),
  linkHandler: () => backend.invoke("link_handler"),
  setLinkHandler: (on) => backend.invoke("set_link_handler", { on }),
  nexusGame: (game) => backend.invoke("nexus_game", { game }),
  nexusFindGames: (name) => backend.invoke("nexus_find_games", { name }),
  setNexusDomain: (game, domain) => backend.invoke("set_nexus_domain", { game, domain }),
  nexusSearch: (game, query) => backend.invoke("nexus_search", { game, query }),
  nexusFiles: (game, modId) => backend.invoke("nexus_files", { game, modId }),
  nexusDownloadStart: (game, domain, modId, fileId) => backend.invoke("nexus_download_start", { game, domain, modId, fileId }),
  nexusDownloadPoll: () => backend.invoke("nexus_download_poll"),
  nexusDownloadCancel: () => backend.invoke("nexus_download_cancel"),
  nexusDownloadInBrowser: () => backend.invoke("nexus_download_in_browser"),
  nexusDownloadReopen: () => backend.invoke("nexus_download_reopen"),
  nexusDownloadInstall: (profile, path, trust) => backend.invoke("nexus_download_install", { profile, path, trust }),
  nexusDownloadPass: (path) => backend.invoke("nexus_download_pass", { path }),
  nexusResolveLink: (url) => backend.invoke("nexus_resolve_link", { url }),
  nexusUpdates: (game) => backend.invoke("nexus_updates", { game }),
  nexusCollections: (game, query) => backend.invoke("nexus_collections", { game, query }),
  nexusCollection: (game, slug, revision) => backend.invoke("nexus_collection", { game, slug, revision }),
  nexusCollectionLink: (url) => backend.invoke("nexus_collection_link", { url }),
  gbGame: (game) => backend.invoke("gb_game", { game }),
  gbFindGames: (name) => backend.invoke("gb_find_games", { name }),
  setGbGame: (game, gameId) => backend.invoke("set_gb_game", { game, gameId: gameId ?? null }),
  gbSearch: (game, query) => backend.invoke("gb_search", { game, query }),
  gbFiles: (game, modId) => backend.invoke("gb_files", { game, modId }),
  gbInstall: (game, modId, fileId, profile) => backend.invoke("gb_install", { game, modId, fileId, profile }),
  gbUpdates: (game) => backend.invoke("gb_updates", { game }),
  // mod.io, with the user's own API key (kept in the data folder).
  modioKey: () => backend.invoke("modio_key"),
  setModioKey: (key) => backend.invoke("set_modio_key", { key: key ?? null }),
  modioGame: (game) => backend.invoke("modio_game", { game }),
  modioFindGames: (name) => backend.invoke("modio_find_games", { name }),
  setModioGame: (game, gameId) => backend.invoke("set_modio_game", { game, gameId: gameId ?? null }),
  modioSearch: (game, query) => backend.invoke("modio_search", { game, query }),
  modioFiles: (game, modId) => backend.invoke("modio_files", { game, modId }),
  modioInstall: (game, modId, fileId, profile) => backend.invoke("modio_install", { game, modId, fileId, profile }),
  modioInstallRequirements: (game, modId, profile) => backend.invoke("modio_install_requirements", { game, modId, profile }),
  requirementIssues: (game, profile) => backend.invoke("requirement_issues", { game, profile }),
  refreshRequirements: (game) => backend.invoke("refresh_requirements", { game }),
  requiredBy: (game, modId) => backend.invoke("required_by", { game, modId }),
  modioUpdates: (game) => backend.invoke("modio_updates", { game }),
  takePendingLink: () => backend.invoke("take_pending_link"),
  resolveLink: (url) => backend.invoke("resolve_link", { url }),
  storeGames: () => backend.invoke("store_games"),
  storeGameDetails: (paths) => backend.invoke("store_game_details", { paths }),
  checkUpdate: (prerelease = false) => backend.invoke("check_update", { prerelease }),
  appVersion: () => backend.invoke("app_version"),
  devBuild: () => backend.invoke("dev_build"),
  setWindowTheme: (theme) => backend.invoke("set_window_theme", { theme }),
  openReleasePage: () => backend.invoke("open_release_page"),
  // Opens a web page in the browser: web addresses only.
  openLink: (url) => backend.invoke("open_link", { url }),
  installUpdate: () => backend.invoke("install_update"),
};
