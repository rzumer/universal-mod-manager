//! Serializable shapes sent to the webview. Kept here so the engine crates stay free of
//! UI concerns.

use serde::{Deserialize, Serialize};
use umm_core::{
    Finding, Fix, GameStatus, HelperStart, LaunchEvent, Level, LoaderChoice, LoaderSetup, ModMeta,
    Plan, RevertReport, SyncReport,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDto {
    pub id: String,
    pub name: String,
    pub install: Option<String>,
    pub found_via: Option<&'static str>,
    pub deployed: bool,
    pub running: bool,
    /// The mods its `Default` profile has on.
    pub mod_count: usize,
    /// The mods each profile has on, by profile.
    pub profile_mod_counts: std::collections::BTreeMap<String, usize>,
    pub can_launch: bool,
    pub loader: Option<String>,
    pub inject: Option<String>,
    /// Label of the mod loader setup in effect.
    pub setup: String,
    pub community: Option<String>,
    /// Set up with its mod loader from Thunderstore, so the Thunderstore tab applies.
    pub thunderstore: bool,
    /// A Steam game (it has an app id), so the Workshop tab applies.
    pub steam: bool,
    /// For a Steam game, how far UMM controls its Workshop items: `profile` (each profile
    /// turns them on or off), `launcher` (the game's launcher does) or `steam` (the game
    /// loads every subscribed item).
    pub workshop: Option<&'static str>,
    /// Whether it has a Steam Workshop, as far as this machine says (`null`: ask Steam).
    pub workshop_available: Option<bool>,
    /// Run by a mod loader app (tModLoader): the Workshop of the game it runs (Terraria's) can
    /// be shown too.
    pub base_workshop: bool,
    /// Its Steam app, and the one its pictures come from (the game a mod loader app runs):
    /// what was fetched for it is kept by these, as switching its mod loader can change them.
    pub steam_app: Option<u32>,
    /// The Steam app a mod loader app runs (Terraria, for tModLoader), whose Workshop items a
    /// profile can have too.
    pub base_app: Option<u32>,
    pub picture_app: Option<u32>,
    /// The mod sites it has a page set for (`nexus`, `gamebanana`, `modio`), which get a tab.
    pub sites: Vec<&'static str>,
}

impl GameDto {
    pub fn new(s: GameStatus, workshop_available: Option<bool>) -> Self {
        let loader = s.def.loader.as_ref();
        GameDto {
            setup: match s.def.setup() {
                Some(_) => s.def.setup_label(),
                None => "Loader from the game definition".into(),
            },
            community: s.def.community().map(str::to_string),
            thunderstore: s.def.ts_loader().is_some(),
            steam: s.def.detect.steam_app_id.is_some(),
            workshop: s.def.detect.steam_app_id.map(
                |_| match umm_core::workshop::workshop_control(&s.def) {
                    umm_core::workshop::WorkshopControl::Profile => "profile",
                    umm_core::workshop::WorkshopControl::Steam => "steam",
                },
            ),
            workshop_available,
            base_workshop: s.def.detect.base_app_id.is_some(),
            steam_app: s.def.detect.steam_app_id,
            base_app: s.def.detect.base_app_id,
            picture_app: s.def.detect.base_app_id.or(s.def.detect.steam_app_id),
            sites: [
                ("nexus", s.def.nexus.is_some()),
                ("gamebanana", s.def.gamebanana.is_some()),
                ("modio", s.def.modio.is_some()),
            ]
            .into_iter()
            .filter_map(|(site, has)| has.then_some(site))
            .collect(),
            install: s.install.map(|p| p.display().to_string()),
            found_via: s.found_via.map(umm_core::FoundVia::as_str),
            deployed: s.deployed,
            running: s.running,
            mod_count: s.mod_count,
            profile_mod_counts: s.profile_mod_counts.clone(),
            can_launch: s.def.launch.is_some(),
            loader: loader.map(|l| l.kind.clone()),
            inject: loader.map(|l| format!("{:?}", l.inject).to_lowercase()),
            id: s.def.id,
            name: s.def.name,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModDto {
    pub id: String,
    pub name: String,
    /// What the user wrote about a mod imported by hand.
    pub description: Option<String>,
    pub version: Option<String>,
    pub source: Option<String>,
    pub files: usize,
    pub size: u64,
    pub imported_unix: u64,
    /// `Owner-Name`, for packages installed from Thunderstore.
    pub thunderstore: Option<String>,
    /// The mod's page, for files installed from Nexus Mods.
    pub nexus_url: Option<String>,
    /// The mod's page, for files installed from GameBanana.
    pub gamebanana_url: Option<String>,
    /// The mod's page, for files installed from mod.io.
    pub modio_url: Option<String>,
    /// Where its files go can be changed (not a package laid out for the game).
    pub placeable: bool,
    pub placement: Option<PlacementDto>,
    /// A FOMOD installer: `waiting` until its options are chosen, then `done`.
    pub installer: Option<&'static str>,
    /// Its patcher program (`Patcher.exe`), when the mod is a patcher of the game's files.
    pub patcher: Option<String>,
    /// Its WeiDU installer (`setup-<mod>.exe`), when it is a WeiDU mod.
    pub weidu: Option<String>,
    /// The profiles it is in.
    pub profiles: Vec<String>,
}

/// Where a mod's files go; see `umm_store::Placement`.
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PlacementDto {
    #[serde(default)]
    pub root: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub skip: Vec<String>,
    #[serde(default)]
    pub guessed: bool,
    #[serde(default)]
    pub chosen: bool,
    /// Deployed as a zip in `target` (`None`: as the game's default).
    #[serde(default)]
    pub zip: Option<bool>,
}

impl From<umm_core::Placement> for PlacementDto {
    fn from(p: umm_core::Placement) -> Self {
        PlacementDto {
            root: p.root,
            target: p.target,
            skip: p.skip,
            guessed: p.guessed,
            chosen: p.chosen,
            zip: p.zip,
        }
    }
}

impl From<PlacementDto> for umm_core::Placement {
    fn from(p: PlacementDto) -> Self {
        umm_core::Placement {
            root: p.root,
            target: p.target,
            skip: p.skip,
            guessed: p.guessed,
            chosen: p.chosen,
            zip: p.zip,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlacedFileDto {
    pub file: String,
    pub target: Option<String>,
    pub note: Option<String>,
    pub skipped: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlacementViewDto {
    pub placement: PlacementDto,
    pub suggested: PlacementDto,
    pub folders: Vec<String>,
    pub game_folders: Vec<String>,
    pub files: Vec<PlacedFileDto>,
    /// When the placement shown deploys the mod as a zip: the zip, in the game folder. Files'
    /// targets are then their paths in it.
    pub zip: Option<String>,
    /// Whether the game's mods are deployed as zips unless chosen otherwise, and the folder
    /// they go into then.
    pub zip_default: bool,
    pub zip_folder: Option<String>,
}

impl From<umm_core::PlacementView> for PlacementViewDto {
    fn from(v: umm_core::PlacementView) -> Self {
        PlacementViewDto {
            placement: v.placement.into(),
            suggested: v.suggested.into(),
            folders: v.folders,
            game_folders: v.game_folders,
            zip: v.zip,
            zip_default: v.zip_default,
            zip_folder: v.zip_folder,
            files: v
                .files
                .into_iter()
                .map(|f| PlacedFileDto {
                    file: f.file,
                    target: f.target,
                    note: f.note,
                    skipped: f.skipped,
                })
                .collect(),
        }
    }
}

impl From<ModMeta> for ModDto {
    fn from(m: ModMeta) -> Self {
        let patcher = umm_core::patcher_of(&m);
        let weidu = umm_core::weidu_setup_of(&m);
        let is_weidu = weidu.is_some();
        ModDto {
            patcher,
            weidu,
            // A WeiDU mod goes to the game folder as it is laid out: no placement to choose.
            placeable: m.layout == umm_core::ModLayout::Raw
                && m.thunderstore.is_none()
                && !is_weidu,
            installer: m
                .fomod
                .as_ref()
                .map(|f| if f.done { "done" } else { "waiting" }),
            placement: m.placement.clone().map(Into::into),
            thunderstore: m.thunderstore.as_ref().map(|t| t.full_name.clone()),
            nexus_url: m
                .nexus
                .as_ref()
                .map(|n| umm_sources::nexus::mod_url(&n.domain, n.mod_id)),
            gamebanana_url: m
                .gamebanana
                .as_ref()
                .map(|g| umm_sources::gamebanana::mod_url(g.mod_id)),
            modio_url: m.modio.as_ref().and(m.source.clone()),
            files: m.files.len(),
            size: m.files.values().map(|f| f.size).sum(),
            id: m.id,
            name: m.name,
            description: m.description,
            version: m.version,
            source: m.source,
            imported_unix: m.imported_unix,
            profiles: Vec::new(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDetails {
    pub game: GameDto,
    pub profiles: Vec<String>,
    pub mods: Vec<ModDto>,
    pub data_dir: String,
    /// The programs started with the game, by full path.
    pub helpers: Vec<String>,
    /// Whether one of the game's mods is a Frosty mod (`.fbmod`).
    pub frosty_mods: bool,
    /// Where Frosty Mod Manager is, when chosen.
    pub frosty_exe: Option<String>,
    /// The tools UMM can get (WeiDU, me3, Frosty Mod Manager), by id.
    pub tools: std::collections::BTreeMap<&'static str, crate::tools::ToolDto>,
    /// The folder each mod is deployed into as a zip, for a game that loads mods as
    /// archives; `None`: as files.
    pub zip_mods: Option<String>,
    /// Whether that is UMM's own choice for the game (not set in its definition), and the
    /// folder UMM would use for it.
    pub zip_mods_default: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanDto {
    pub files: Vec<PlanFile>,
    pub conflicts: Vec<ConflictDto>,
    pub skipped: Vec<SkippedDto>,
    /// Protected game files mods were allowed to replace.
    pub allowed: Vec<AllowedDto>,
    /// The game's plugin list while deployed, for games that keep one.
    pub plugins: Option<PluginListDto>,
    /// Ini settings set while deployed.
    pub settings: Vec<IniSettingDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IniSettingDto {
    pub path: String,
    pub section: String,
    pub key: String,
    pub value: String,
    pub current: Option<String>,
    pub exists: bool,
    pub create: bool,
}

impl From<umm_core::IniPreview> for IniSettingDto {
    fn from(s: umm_core::IniPreview) -> Self {
        IniSettingDto {
            path: s.path.display().to_string(),
            section: s.section,
            key: s.key,
            value: s.value,
            current: s.current,
            exists: s.exists,
            create: s.create,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginListDto {
    pub path: String,
    /// `plugins`; `mods` when it lists mods (RimWorld); `dated` when the game loads its
    /// plugins in the order of their file dates instead (Morrowind).
    pub kind: &'static str,
    pub entries: Vec<PluginEntryDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginEntryDto {
    pub name: String,
    pub enabled: bool,
    /// The mod providing it; absent for the user's own entries.
    pub owner: Option<String>,
}

impl From<umm_core::PluginList> for PluginListDto {
    fn from(l: umm_core::PluginList) -> Self {
        PluginListDto {
            path: l.path.display().to_string(),
            kind: l.kind(),
            entries: l
                .entries
                .into_iter()
                .map(|e| PluginEntryDto {
                    name: e.name,
                    enabled: e.enabled,
                    owner: e.owner,
                })
                .collect(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanFile {
    pub target: String,
    pub owner: String,
    pub writable: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictDto {
    pub target: String,
    pub winner: String,
    pub overridden: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedDto {
    pub owner: String,
    pub file: String,
    pub reason: String,
    /// For a protected game file: its path, which the mod can be allowed to replace.
    pub allow: Option<String>,
}

/// A protected game file a mod was allowed to replace.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AllowedDto {
    pub owner: String,
    pub target: String,
}

impl From<Plan> for PlanDto {
    fn from(p: Plan) -> Self {
        PlanDto {
            files: p
                .files
                .into_iter()
                .map(|f| PlanFile {
                    target: f.target.to_string(),
                    owner: f.owner,
                    writable: f.writable,
                })
                .collect(),
            conflicts: p
                .conflicts
                .into_iter()
                .map(|c| ConflictDto {
                    target: c.target.to_string(),
                    winner: c.winner,
                    overridden: c.overridden,
                })
                .collect(),
            skipped: p
                .skipped
                .into_iter()
                .map(|s| SkippedDto {
                    allow: p
                        .protected
                        .iter()
                        .find(|x| !x.allowed && x.owner == s.owner && x.file == s.file)
                        .map(|x| x.target.to_string()),
                    owner: s.owner,
                    file: s.file,
                    reason: s.reason,
                })
                .collect(),
            allowed: p
                .protected
                .iter()
                .filter(|x| x.allowed)
                .map(|x| AllowedDto {
                    owner: x.owner.clone(),
                    target: x.target.to_string(),
                })
                .collect(),
            plugins: None,
            settings: Vec::new(),
        }
    }
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct ReportDto {
    pub restored: usize,
    pub removed: usize,
    pub quarantined: Vec<String>,
    pub kept_game_versions: Vec<String>,
    pub dirs_left: Vec<String>,
    /// Mods' settings files the game edited, kept for the profile.
    pub saved_settings: Vec<String>,
    /// Files the game made while mods were deployed, kept for the profile.
    pub kept_aside: Vec<String>,
    pub errors: Vec<String>,
}

impl From<RevertReport> for ReportDto {
    fn from(r: RevertReport) -> Self {
        ReportDto {
            restored: r.restored,
            removed: r.removed,
            quarantined: r.quarantined,
            kept_game_versions: r.kept_game_versions,
            dirs_left: r.dirs_left,
            saved_settings: r.saved_settings,
            kept_aside: r.kept_aside,
            errors: r.errors,
        }
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SyncDto {
    pub placed: usize,
    pub unchanged: usize,
    pub removed: usize,
    pub kept_edited: Vec<String>,
}

impl From<SyncReport> for SyncDto {
    fn from(s: SyncReport) -> Self {
        SyncDto {
            placed: s.placed,
            unchanged: s.unchanged,
            removed: s.removed,
            kept_edited: s.kept_edited,
        }
    }
}

/// Payload of the `session` event.
#[derive(Serialize, Clone)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SessionEvent {
    Recovered {
        game: String,
        report: ReportDto,
    },
    Deployed {
        game: String,
        game_files: usize,
        runtime: Option<SyncDto>,
    },
    /// Frosty Mod Manager applies the Frosty mods, as its pack `pack`, and starts the game.
    Frosty {
        game: String,
        pack: String,
    },
    /// One of the programs started with the game: `started`, `running` (already), or
    /// `failed`, with why.
    Helper {
        game: String,
        name: String,
        status: &'static str,
        error: Option<String>,
    },
    Started {
        game: String,
        pid: u32,
    },
    Patched {
        game: String,
        files: Vec<String>,
    },
    /// What the deploy is doing before files are placed (applying or merging patches).
    Preparing {
        game: String,
        message: String,
    },
    ExtenderLoader {
        game: String,
        loader: String,
        started_steam: bool,
    },
    Proton {
        game: String,
        notes: Vec<String>,
    },
    WaitingForGame {
        game: String,
    },
    GameDetected {
        game: String,
    },
    AwaitingRelaunch {
        game: String,
    },
    Relaunched {
        game: String,
    },
    Exited {
        game: String,
        code: Option<i32>,
    },
    Reverted {
        game: String,
        report: ReportDto,
    },
    /// Workshop subscriptions changed for the session: before it (`restored` false), or undone
    /// after it.
    Subscriptions {
        game: String,
        restored: bool,
        subscribed: Vec<String>,
        unsubscribed: Vec<String>,
        /// `[item, why]`.
        failed: Vec<(String, String)>,
    },
    /// Waiting for Steam to download the Workshop items subscribed to: `done` of `total` in.
    Downloading {
        game: String,
        done: usize,
        total: usize,
    },
    /// How waiting for those downloads ended: `done`, `stalled` (nothing changed for a while),
    /// `skipped` (launched anyway) or `gameDownloads` (the game gets them itself).
    Downloads {
        game: String,
        end: &'static str,
    },
    /// The session's Workshop subscription changes could not all be undone now: kept to undo
    /// later, for this reason.
    SubscriptionsPending {
        game: String,
        message: String,
    },
    /// Workshop items subscribed to while playing, added to the profile played, on.
    SubscriptionsAdded {
        game: String,
        profile: String,
        items: Vec<String>,
    },
    Finished {
        game: String,
        abandoned: bool,
        appeared: bool,
        seconds: u64,
    },
    Failed {
        game: String,
        message: String,
    },
}

impl SessionEvent {
    fn subscriptions(game: String, restored: bool, r: umm_core::subscriptions::SubReport) -> Self {
        SessionEvent::Subscriptions {
            game,
            restored,
            subscribed: r.subscribed,
            unsubscribed: r.unsubscribed,
            failed: r.failed,
        }
    }

    pub fn from_launch(game: &str, e: LaunchEvent) -> Self {
        let game = game.to_string();
        match e {
            LaunchEvent::Recovered(r) => SessionEvent::Recovered {
                game,
                report: r.into(),
            },
            LaunchEvent::Deployed {
                game_files,
                runtime,
            } => SessionEvent::Deployed {
                game,
                game_files,
                runtime: runtime.map(Into::into),
            },
            LaunchEvent::Frosty { pack } => SessionEvent::Frosty { game, pack },
            LaunchEvent::Helper { name, start } => {
                let (status, error) = match start {
                    HelperStart::Started => ("started", None),
                    HelperStart::AlreadyRunning => ("running", None),
                    HelperStart::Failed(why) => ("failed", Some(why)),
                };
                SessionEvent::Helper {
                    game,
                    name,
                    status,
                    error,
                }
            }
            LaunchEvent::Started { pid } => SessionEvent::Started { game, pid },
            LaunchEvent::Patched { files } => SessionEvent::Patched { game, files },
            LaunchEvent::Preparing(message) => SessionEvent::Preparing { game, message },
            LaunchEvent::ExtenderLoader {
                loader,
                started_steam,
            } => SessionEvent::ExtenderLoader {
                game,
                loader,
                started_steam,
            },
            LaunchEvent::Proton { notes } => SessionEvent::Proton { game, notes },
            LaunchEvent::WaitingForGame => SessionEvent::WaitingForGame { game },
            LaunchEvent::GameDetected => SessionEvent::GameDetected { game },
            LaunchEvent::AwaitingRelaunch => SessionEvent::AwaitingRelaunch { game },
            LaunchEvent::Relaunched => SessionEvent::Relaunched { game },
            LaunchEvent::Exited { code } => SessionEvent::Exited { game, code },
            LaunchEvent::Reverted(r) => SessionEvent::Reverted {
                game,
                report: r.into(),
            },
            LaunchEvent::Subscriptions(r) => SessionEvent::subscriptions(game, false, r),
            LaunchEvent::SubscriptionsRestored(r) => SessionEvent::subscriptions(game, true, r),
            LaunchEvent::Downloading { done, total } => {
                SessionEvent::Downloading { game, done, total }
            }
            LaunchEvent::Downloads(end) => SessionEvent::Downloads {
                game,
                end: match end {
                    umm_core::subscriptions::DownloadEnd::Done => "done",
                    umm_core::subscriptions::DownloadEnd::Stalled => "stalled",
                    umm_core::subscriptions::DownloadEnd::Skipped => "skipped",
                    umm_core::subscriptions::DownloadEnd::GameDownloads => "gameDownloads",
                },
            },
            LaunchEvent::SubscriptionsPending(message) => {
                SessionEvent::SubscriptionsPending { game, message }
            }
            LaunchEvent::SubscriptionsAdded { profile, items } => {
                SessionEvent::SubscriptionsAdded {
                    game,
                    profile,
                    items,
                }
            }
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FindingDto {
    pub level: &'static str,
    pub message: String,
    /// What fixes it, for the button the Health tab shows.
    pub fix: Option<FixDto>,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FixDto {
    Revert,
    SetGameFolder,
    OpenFolder {
        path: String,
    },
    ImportLoader {
        id: String,
    },
    RestoreSubscriptions,
    /// Getting a program the game needs (`tool`).
    DownloadTool {
        tool: crate::tools::ToolDto,
    },
}

impl From<Finding> for FindingDto {
    fn from(f: Finding) -> Self {
        FindingDto {
            level: match f.level {
                Level::Ok => "ok",
                Level::Info => "info",
                Level::Warn => "warn",
                Level::Error => "error",
            },
            message: f.message,
            fix: f.fix.map(|fix| match fix {
                Fix::Revert => FixDto::Revert,
                Fix::SetGameFolder => FixDto::SetGameFolder,
                Fix::OpenFolder(p) => FixDto::OpenFolder {
                    path: p.display().to_string(),
                },
                Fix::ImportLoader(id) => FixDto::ImportLoader { id },
                Fix::RestoreSubscriptions => FixDto::RestoreSubscriptions,
                Fix::DownloadTool(t) => FixDto::DownloadTool { tool: t.into() },
            }),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryDto {
    pub game: String,
    pub ok: bool,
    pub message: String,
    pub report: Option<ReportDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupDto {
    pub data_dir: String,
    pub recovery: Vec<RecoveryDto>,
    pub def_errors: Vec<String>,
    /// The data folder was upgraded from an older format as UMM opened it: what changed, and
    /// where its records from before are.
    pub upgraded: Option<UpgradeDto>,
    /// The game being played (the window was loaded again during its session).
    pub playing: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpgradeDto {
    pub from: u32,
    pub to: u32,
    pub changes: Vec<String>,
    pub backup: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupOption {
    pub value: LoaderSetup,
    pub label: String,
}

/// `ts_loader`: the Thunderstore loader kind the Thunderstore setup would use; `own`: the
/// game's own mod support, which names the generic setup; `app`: the mod loader app, which
/// names its setup.
fn options(
    setups: &[LoaderSetup],
    ts_loader: Option<&str>,
    own: Option<&str>,
    app: Option<&str>,
) -> Vec<SetupOption> {
    setups
        .iter()
        .map(|&value| SetupOption {
            value,
            label: value.label(ts_loader, own, app),
        })
        .collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamGameDto {
    pub app_id: u32,
    pub name: String,
    pub path: String,
    /// What its folder says: absent while it has not been looked at.
    pub engine: Option<&'static str>,
    pub defined_as: Option<String>,
    pub community: Option<String>,
    pub other_loader: Option<String>,
    /// Default first; absent while its folder has not been looked at.
    pub setups: Option<Vec<SetupOption>>,
}

impl From<umm_core::SteamCandidate> for SteamGameDto {
    fn from(c: umm_core::SteamCandidate) -> Self {
        SteamGameDto {
            app_id: c.app.app_id,
            name: c.app.name,
            path: c.app.path.display().to_string(),
            engine: Some(c.engine.label()),
            defined_as: c.defined_as,
            community: c.community,
            other_loader: c.other_loader,
            setups: Some(options(
                &c.setups,
                c.ts_loader.as_deref(),
                c.own_mods,
                c.loader_app,
            )),
        }
    }
}

impl From<umm_core::SteamListed> for SteamGameDto {
    fn from(l: umm_core::SteamListed) -> Self {
        SteamGameDto {
            app_id: l.app.app_id,
            name: l.app.name,
            path: l.app.path.display().to_string(),
            engine: None,
            defined_as: l.defined_as,
            community: l.community,
            other_loader: l.other_loader,
            setups: None,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamListDto {
    pub games: Vec<SteamGameDto>,
    pub thunderstore_error: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamPick {
    pub app_id: u32,
    pub setup: Option<LoaderSetup>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderInfoDto {
    pub folder: String,
    pub engine: &'static str,
    pub name: String,
    pub exes: Vec<String>,
    pub community: Option<String>,
    pub other_loader: Option<String>,
    /// Default first.
    pub setups: Vec<SetupOption>,
    /// Set when the folder is a Steam game's install.
    pub steam_app_id: Option<u32>,
    pub steam_name: Option<String>,
}

impl From<umm_core::FolderInfo> for FolderInfoDto {
    fn from(f: umm_core::FolderInfo) -> Self {
        FolderInfoDto {
            folder: f.folder.display().to_string(),
            engine: f.engine.label(),
            name: f.name,
            exes: f.exes,
            community: f.community,
            other_loader: f.other_loader,
            setups: options(&f.setups, f.ts_loader.as_deref(), f.own_mods, None),
            steam_app_id: f.steam_app.as_ref().map(|s| s.0),
            steam_name: f.steam_app.map(|s| s.1),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoaderChoiceDto {
    /// `None`: the definition's own loader, which no setup describes.
    pub current: Option<LoaderSetup>,
    pub current_label: String,
    pub available: Vec<SetupOption>,
    pub community: Option<String>,
    pub other_loader: Option<String>,
    /// What the game's own mod support does, which its generic setup uses (`None`: it has none,
    /// and mod files are copied into the game folder as they are).
    pub own_help: Option<&'static str>,
    /// The engine the game's folder says (`None`: its folder was not found).
    pub engine: Option<&'static str>,
    /// What the setup in effect does, and where its mod loader comes from.
    pub help: String,
    /// About the pack of the loader the user imports, when there is something to say.
    pub own_pack_note: Option<String>,
}

/// What the setup in effect does, and where its mod loader comes from.
fn setup_help(c: &LoaderChoice) -> String {
    let pack = c.own_pack.as_ref().map_or("bepinex", |(id, _)| id.as_str());
    match c.current {
        Some(LoaderSetup::Loader) => {
            let name = LoaderSetup::Loader.label(c.ts_loader.as_deref(), None, None);
            if c.thunderstore {
                format!(
                    "{name} and the mods come from Thunderstore. A pack of your own, imported as \
                     the mod \"{pack}\", replaces Thunderstore's in profiles that have it on."
                )
            } else {
                format!("{name} through Doorstop, with a pack you import as the mod \"{pack}\".")
            }
        }
        Some(LoaderSetup::Generic) => c
            .own_help
            .unwrap_or("No mod loader: mod files are copied into the game folder as they are.")
            .into(),
        Some(LoaderSetup::LoaderApp) => {
            "A separate Steam application acts as the mod loader.".into()
        }
        None => "Set by hand in this game's game.toml.".into(),
    }
}

/// Whether the user's own loader pack is in, when that matters.
fn own_pack_note(c: &LoaderChoice) -> Option<String> {
    let (pack, installed) = c.own_pack.as_ref()?;
    match (c.thunderstore, installed) {
        (true, true) => Some(format!(
            "Your own pack \"{pack}\" is installed: Thunderstore's is left out where it is on."
        )),
        (false, false) => Some(format!("No pack yet: import one as the mod \"{pack}\".")),
        _ => None,
    }
}

impl From<LoaderChoice> for LoaderChoiceDto {
    fn from(c: LoaderChoice) -> Self {
        let (help, own_pack_note) = (setup_help(&c), own_pack_note(&c));
        LoaderChoiceDto {
            current: c.current,
            current_label: c
                .current
                .map(|s| s.label(c.ts_loader.as_deref(), c.own_mods, c.loader_app))
                .unwrap_or_else(|| umm_core::SET_BY_HAND.into()),
            available: options(
                &c.available,
                c.ts_loader.as_deref(),
                c.own_mods,
                c.loader_app,
            ),
            community: c.community,
            other_loader: c.other_loader,
            help,
            own_pack_note,
            own_help: c.own_help,
            engine: c.engine.map(|e| e.label()),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddedGameDto {
    pub app_id: u32,
    pub ok: bool,
    pub id: Option<String>,
    /// The game's display name, once added.
    pub name: Option<String>,
    pub message: String,
    pub notes: Vec<umm_core::Note>,
}

#[derive(serde::Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct TsQueryDto {
    pub text: String,
    pub category: Option<String>,
    /// "rating", "downloads", "updated" or "name".
    pub sort: Option<String>,
    pub include_deprecated: bool,
    pub include_nsfw: bool,
    pub installed_only: bool,
    pub offset: usize,
    pub limit: usize,
}

impl From<TsQueryDto> for umm_core::TsQuery {
    fn from(q: TsQueryDto) -> Self {
        use umm_core::TsSort;
        umm_core::TsQuery {
            text: q.text,
            category: q.category.filter(|c| !c.is_empty()),
            sort: match q.sort.as_deref() {
                Some("downloads") => TsSort::Downloads,
                Some("updated") => TsSort::Updated,
                Some("name") => TsSort::Name,
                _ => TsSort::Rating,
            },
            include_deprecated: q.include_deprecated,
            include_nsfw: q.include_nsfw,
            installed_only: q.installed_only,
            offset: q.offset,
            limit: q.limit,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TsPackageDto {
    pub full_name: String,
    pub owner: String,
    pub name: String,
    pub description: String,
    pub icon: String,
    pub website: String,
    pub categories: Vec<String>,
    pub rating: i64,
    pub downloads: u64,
    pub deprecated: bool,
    pub latest: Option<String>,
    pub size: u64,
    pub updated: String,
    pub installed: Option<String>,
    pub update: bool,
    pub mod_id: String,
}

impl From<umm_core::TsItem> for TsPackageDto {
    fn from(i: umm_core::TsItem) -> Self {
        let p = i.package;
        let latest = p.latest().cloned();
        TsPackageDto {
            mod_id: umm_core::package_mod_id(&p.full_name),
            latest: latest.as_ref().map(|v| v.version.clone()),
            size: latest.map(|v| v.size).unwrap_or(0),
            full_name: p.full_name,
            owner: p.owner,
            name: p.name,
            description: p.description,
            icon: p.icon,
            website: p.website,
            categories: p.categories,
            rating: p.rating,
            downloads: p.downloads,
            deprecated: p.deprecated,
            updated: p.updated,
            installed: i.installed,
            update: i.update,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TsPageDto {
    pub total: usize,
    pub items: Vec<TsPackageDto>,
    pub categories: Vec<String>,
    pub stale: bool,
    /// The game's mod loader, by name ("BepInEx", "Shimloader").
    pub loader_name: String,
    pub loader_package: Option<String>,
    pub loader_installed: bool,
    /// The installed BepInEx pack cannot load in this game, and why.
    pub loader_warning: Option<String>,
    /// A known pack for the game's build to pre-fill when offering an unlisted install.
    pub loader_suggestion: Option<String>,
    /// Installed packages with a newer version: (Owner-Name, installed, latest).
    pub updates: Vec<(String, String, String)>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TsInstalledDto {
    pub full_name: String,
    pub version: String,
    pub replaced: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TsReportDto {
    pub installed: Vec<TsInstalledDto>,
    pub missing: Vec<String>,
    pub warnings: Vec<String>,
    pub notes: Vec<String>,
    /// Pinned packages older than other packages of the profile need. When there are any,
    /// nothing was installed: the interface asks to downgrade those or remove the pins.
    pub conflicts: Vec<PinConflictDto>,
}

/// A Steam game's Workshop items.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkshopListDto {
    pub app_id: u32,
    pub items: Vec<WorkshopItemDto>,
    pub content_dir: Option<String>,
    pub stale: bool,
    /// The game downloads the items itself when it starts, not Steam.
    pub game_downloads: bool,
    /// Items the user unsubscribed from were added to profiles: read the profile again.
    pub profiles_changed: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkshopItemDto {
    pub id: String,
    pub subscribed: bool,
    pub folder: Option<String>,
    pub size: u64,
    pub updated_unix: u64,
    /// When it was last updated on the Workshop; 0 when unknown.
    pub newest_unix: u64,
    pub update_pending: bool,
    /// Absent when Steam does not show it (removed, private) or could not be reached.
    pub title: Option<String>,
    pub description: String,
    pub preview_url: Option<String>,
    pub tags: Vec<String>,
    /// What Steam says, for sorting: 0 when it says nothing.
    pub subscriptions: u64,
    pub favorited: u64,
    pub created_unix: u64,
    /// Named by a profile without being subscribed to: subscribed to only for sessions.
    pub added: bool,
    /// Steam no longer shows it (removed, or private): never unsubscribed from for a session.
    pub gone: bool,
    /// On the Workshop of the game a mod loader app runs (Terraria's, for tModLoader).
    pub base: bool,
}

/// A Workshop collection, checked against a profile.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkshopCollectionDto {
    pub id: String,
    pub title: String,
    pub description: String,
    pub preview_url: Option<String>,
    pub items: Vec<CollectionItemDto>,
    /// Items the profile got from it that it no longer holds.
    pub dropped: Vec<CollectionItemDto>,
    pub added_before: bool,
    pub partial: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionItemDto {
    pub id: String,
    pub title: Option<String>,
    pub description: String,
    pub preview_url: Option<String>,
    pub file_size: u64,
    pub subscriptions: u64,
    /// `on`, `off`, `subscribed`, `missing`, `gone` or `otherGame`.
    pub state: &'static str,
    /// Added to the collection since the profile last added it.
    pub new: bool,
}

impl From<umm_core::workshop::CollectionItem> for CollectionItemDto {
    fn from(i: umm_core::workshop::CollectionItem) -> Self {
        let d = i.details.unwrap_or_default();
        CollectionItemDto {
            id: i.id,
            title: Some(d.title).filter(|t| !t.is_empty()),
            description: d.description,
            preview_url: d.preview_url,
            file_size: d.file_size,
            subscriptions: d.subscriptions,
            state: item_state(i.state),
            new: i.new,
        }
    }
}

/// A Workshop item's state for a profile, as the interface names it.
fn item_state(s: umm_core::workshop::ItemState) -> &'static str {
    use umm_core::workshop::ItemState;
    match s {
        ItemState::On => "on",
        ItemState::Off => "off",
        ItemState::Subscribed => "subscribed",
        ItemState::Missing => "missing",
        ItemState::Gone => "gone",
        ItemState::OtherGame => "otherGame",
    }
}

/// The items Workshop items require, beyond themselves.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkshopRequirementsDto {
    pub items: Vec<RequiredItemDto>,
    /// Some pages could not be read: the items may require more.
    pub partial: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequiredItemDto {
    pub id: String,
    pub title: Option<String>,
    pub preview_url: Option<String>,
    /// As for a collection's item.
    pub state: &'static str,
    /// The titles of the items that require it.
    pub by: Vec<String>,
    /// The app whose Workshop it is on, when not the game's own (Terraria's, for tModLoader).
    pub app: Option<u32>,
}

impl From<umm_core::workshop::Requirements> for WorkshopRequirementsDto {
    fn from(r: umm_core::workshop::Requirements) -> Self {
        WorkshopRequirementsDto {
            items: r
                .items
                .into_iter()
                .map(|i| {
                    let d = i.details.unwrap_or_default();
                    RequiredItemDto {
                        id: i.id,
                        title: Some(d.title).filter(|t| !t.is_empty()),
                        preview_url: d.preview_url,
                        state: item_state(i.state),
                        by: i.by,
                        app: i.app,
                    }
                })
                .collect(),
            partial: r.partial,
        }
    }
}

impl From<umm_core::workshop::CollectionCheck> for WorkshopCollectionDto {
    fn from(c: umm_core::workshop::CollectionCheck) -> Self {
        WorkshopCollectionDto {
            id: c.id,
            title: c.details.title,
            description: c.details.description,
            preview_url: c.details.preview_url,
            items: c.items.into_iter().map(Into::into).collect(),
            dropped: c.dropped.into_iter().map(Into::into).collect(),
            added_before: c.added_before,
            partial: c.partial,
        }
    }
}

/// What adding a collection to a profile did.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionAddedDto {
    pub added: usize,
    pub turned_on: usize,
    pub skipped: usize,
}

impl From<umm_core::workshop::CollectionAdded> for CollectionAddedDto {
    fn from(a: umm_core::workshop::CollectionAdded) -> Self {
        CollectionAddedDto {
            added: a.added,
            turned_on: a.turned_on,
            skipped: a.skipped,
        }
    }
}

impl From<umm_core::workshop::WorkshopList> for WorkshopListDto {
    fn from(w: umm_core::workshop::WorkshopList) -> Self {
        WorkshopListDto {
            app_id: w.app_id,
            content_dir: w.content_dir.map(|d| d.display().to_string()),
            stale: w.stale,
            game_downloads: w.game_downloads,
            profiles_changed: w.profiles_changed,
            items: w
                .items
                .into_iter()
                .map(|i| {
                    let update_pending = i.update_pending();
                    let newest_unix = i.newest_unix();
                    let d = i.details;
                    WorkshopItemDto {
                        added: i.added,
                        gone: i.gone,
                        base: i.base,
                        id: i.id,
                        subscribed: i.subscribed,
                        folder: i.folder.map(|f| f.display().to_string()),
                        size: i.size,
                        updated_unix: i.updated_unix,
                        newest_unix,
                        update_pending,
                        title: d.as_ref().map(|d| d.title.clone()),
                        description: d
                            .as_ref()
                            .map(|d| d.description.clone())
                            .unwrap_or_default(),
                        preview_url: d.as_ref().and_then(|d| d.preview_url.clone()),
                        subscriptions: d.as_ref().map_or(0, |d| d.subscriptions),
                        favorited: d.as_ref().map_or(0, |d| d.favorited),
                        created_unix: d.as_ref().map_or(0, |d| d.time_created),
                        tags: d.map(|d| d.tags).unwrap_or_default(),
                    }
                })
                .collect(),
        }
    }
}

/// A page of a game's Steam Workshop.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkshopPageDto {
    pub items: Vec<WorkshopFoundDto>,
    pub page: u32,
    pub total_pages: u32,
    pub total: u64,
    pub tags: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkshopFoundDto {
    pub id: String,
    pub title: String,
    pub description: String,
    pub preview_url: Option<String>,
    pub author: Option<String>,
    pub subscriptions: u64,
    pub favorited: u64,
    pub file_size: u64,
    pub time_updated: u64,
    pub tags: Vec<String>,
    pub subscribed: bool,
    /// For a collection: how many items it holds.
    pub children: u64,
}

impl From<umm_core::workshop::WorkshopPage> for WorkshopPageDto {
    fn from(p: umm_core::workshop::WorkshopPage) -> Self {
        WorkshopPageDto {
            page: p.page,
            total_pages: p.total_pages,
            total: p.total,
            tags: p.tags,
            items: p
                .items
                .into_iter()
                .map(|i| WorkshopFoundDto {
                    id: i.id,
                    title: i.title,
                    description: i.description,
                    preview_url: i.preview_url,
                    author: i.author,
                    subscriptions: i.subscriptions,
                    favorited: i.favorited,
                    file_size: i.file_size,
                    time_updated: i.time_updated,
                    tags: i.tags,
                    subscribed: i.subscribed,
                    children: i.children,
                })
                .collect(),
        }
    }
}

/// A stated dependency the profile does not meet.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DepIssueDto {
    pub mod_id: String,
    pub dependency: String,
    pub needs: String,
    /// `notInstalled`, `notInProfile`, `disabled` or `tooOld`.
    pub problem: &'static str,
    /// For `tooOld`: the version the profile uses.
    pub have: Option<String>,
}

impl From<umm_core::DepIssue> for DepIssueDto {
    fn from(i: umm_core::DepIssue) -> Self {
        let (problem, have) = match i.problem {
            umm_core::DepProblem::NotInstalled => ("notInstalled", None),
            umm_core::DepProblem::NotInProfile => ("notInProfile", None),
            umm_core::DepProblem::Disabled => ("disabled", None),
            umm_core::DepProblem::TooOld(v) => ("tooOld", Some(v)),
        };
        DepIssueDto {
            mod_id: i.mod_id,
            dependency: i.dependency,
            needs: i.needs,
            problem,
            have,
        }
    }
}

/// An installed package's description and stated dependencies; see
/// `umm_core::TsPackageDeps`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TsPackageDepsDto {
    pub mod_id: String,
    pub description: Option<String>,
    pub dependencies: Vec<TsDependencyDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TsDependencyDto {
    /// `Owner-Name`.
    pub name: String,
    pub needs: String,
    /// The installed mod that meets it.
    pub mod_id: Option<String>,
    /// The version the profile uses of it.
    pub have: Option<String>,
    /// A mod loader, met by the loader pack on in the profile.
    pub loader: bool,
}

impl From<umm_core::TsPackageDeps> for TsPackageDepsDto {
    fn from(p: umm_core::TsPackageDeps) -> Self {
        TsPackageDepsDto {
            mod_id: p.mod_id,
            description: p.description,
            dependencies: p
                .dependencies
                .into_iter()
                .map(|d| TsDependencyDto {
                    name: d.name,
                    needs: d.needs,
                    mod_id: d.mod_id,
                    have: d.have,
                    loader: d.loader,
                })
                .collect(),
        }
    }
}

/// What Thunderstore's list says of a package; see `umm_core::TsListing`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TsListingDto {
    pub full_name: String,
    pub updated: String,
    pub deprecated: bool,
}

impl From<umm_core::TsListing> for TsListingDto {
    fn from(l: umm_core::TsListing) -> Self {
        TsListingDto {
            full_name: l.full_name,
            updated: l.updated,
            deprecated: l.deprecated,
        }
    }
}

/// What a mod's site says about it; see `umm_core::ModAbout`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModAboutDto {
    pub description: Option<String>,
    /// `plain` or `bbcode`.
    pub format: &'static str,
    /// When it was last updated there: Unix seconds, or ISO 8601 text.
    pub updated: Option<umm_core::SiteTime>,
    pub obsolete: bool,
    pub requires: Option<Vec<ModRequirementDto>>,
    pub problem: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModRequirementDto {
    pub name: String,
    pub mod_id: Option<String>,
    pub url: Option<String>,
    pub notes: Option<String>,
}

impl From<umm_core::ModAbout> for ModAboutDto {
    fn from(a: umm_core::ModAbout) -> Self {
        ModAboutDto {
            description: a.description,
            updated: a.updated,
            obsolete: a.obsolete,
            format: match a.format {
                umm_core::TextFormat::Plain => "plain",
                umm_core::TextFormat::BbCode => "bbcode",
            },
            requires: a.requires.map(|r| {
                r.into_iter()
                    .map(|r| ModRequirementDto {
                        name: r.name,
                        mod_id: r.mod_id,
                        url: r.url,
                        notes: r.notes,
                    })
                    .collect()
            }),
            problem: a.problem,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PinConflictDto {
    pub dependent: String,
    pub dependent_version: String,
    pub pinned: String,
    pub pin: String,
    pub needs: String,
    pub can_unpin: bool,
}

impl TsReportDto {
    pub fn conflicts(c: Vec<umm_core::PinConflict>) -> Self {
        TsReportDto {
            installed: Vec::new(),
            missing: Vec::new(),
            warnings: Vec::new(),
            notes: Vec::new(),
            conflicts: c
                .into_iter()
                .map(|c| PinConflictDto {
                    dependent: c.dependent,
                    dependent_version: c.dependent_version,
                    pinned: c.pinned,
                    pin: c.pin,
                    needs: c.needs,
                    can_unpin: c.can_unpin,
                })
                .collect(),
        }
    }
}

/// A version of a package, offered to change to.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TsVersionDto {
    pub version: String,
    pub size: u64,
    /// The version the profile uses.
    pub installed: bool,
    /// The version the profile is pinned to.
    pub pinned: bool,
    /// Stored already: no download needed.
    pub stored: bool,
    /// Packages of the profile needing a newer version than this one.
    pub needed_by: Vec<TsNeedDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TsNeedDto {
    pub name: String,
    pub version: String,
}

impl From<umm_core::TsVersionChoice> for TsVersionDto {
    fn from(c: umm_core::TsVersionChoice) -> Self {
        TsVersionDto {
            version: c.version,
            size: c.size,
            installed: c.installed,
            pinned: c.pinned,
            stored: c.stored,
            needed_by: c
                .needed_by
                .into_iter()
                .map(|(name, version)| TsNeedDto { name, version })
                .collect(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TsLookupDto {
    pub package: TsPackageDto,
    pub listed: bool,
    pub review_status: Option<String>,
}

impl From<umm_core::TsLookup> for TsLookupDto {
    fn from(l: umm_core::TsLookup) -> Self {
        TsLookupDto {
            package: umm_core::TsItem {
                package: l.package,
                installed: None,
                update: false,
            }
            .into(),
            listed: l.listed,
            review_status: l.review_status,
        }
    }
}

impl From<umm_core::TsInstallReport> for TsReportDto {
    fn from(r: umm_core::TsInstallReport) -> Self {
        TsReportDto {
            installed: r
                .installed
                .into_iter()
                .map(|(full_name, version, replaced)| TsInstalledDto {
                    full_name,
                    version,
                    replaced,
                })
                .collect(),
            missing: r.missing,
            warnings: r.warnings,
            notes: r.notes,
            conflicts: Vec::new(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportPreviewDto {
    pub mods: usize,
    pub files: Vec<String>,
    pub left_out: Vec<String>,
    pub size: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportDto {
    pub profile: String,
    pub installed: TsReportDto,
    pub notes: Vec<String>,
    pub files: usize,
    pub skipped: Vec<String>,
}

impl From<umm_core::ProfileImport> for ImportDto {
    fn from(i: umm_core::ProfileImport) -> Self {
        ImportDto {
            profile: i.profile,
            installed: i.installed.into(),
            notes: i.notes,
            files: i.files,
            skipped: i.skipped,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkHandlerDto {
    /// Link handling can be set up on this system.
    pub supported: bool,
    /// UMM handles every kind of link.
    pub ours: bool,
    /// Commands of other programs that handle some of them.
    pub others: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkGameDto {
    pub id: String,
    pub name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkDto {
    pub full_name: String,
    pub owner: String,
    pub name: String,
    pub version: Option<String>,
    pub games: Vec<LinkGameDto>,
}

/// Payload of a store's install progress events (`ts-progress`, `nexus-progress`).
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct StoreProgressDto {
    pub game: String,
    pub message: String,
}

/// A file installed from a mod site (Nexus Mods, GameBanana, mod.io).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteInstallDto {
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub replaced: bool,
    /// The game's game on the site was saved by this install.
    pub game_set: bool,
    /// UMM could not tell where the files go: the interface asks.
    pub placement_guessed: bool,
    /// Its FOMOD installer's options need choosing.
    pub installer_waiting: bool,
}

impl From<umm_core::SiteInstallReport> for SiteInstallDto {
    fn from(r: umm_core::SiteInstallReport) -> Self {
        SiteInstallDto {
            placement_guessed: r.meta.placement.as_ref().is_some_and(|p| p.guessed),
            installer_waiting: r.meta.fomod.as_ref().is_some_and(|f| !f.done),
            id: r.meta.id,
            name: r.meta.name,
            version: r.meta.version,
            replaced: r.replaced,
            game_set: r.game_set,
        }
    }
}

#[cfg(test)]
mod session_event_tests {
    use super::*;

    #[test]
    fn fields_are_camel_case_like_the_interface_reads_them() {
        let e = SessionEvent::Deployed {
            game: "g".into(),
            game_files: 3,
            runtime: None,
        };
        let v = serde_json::to_value(e).unwrap();
        assert_eq!(v["kind"], "deployed");
        assert_eq!(v["gameFiles"], 3);
    }
}
