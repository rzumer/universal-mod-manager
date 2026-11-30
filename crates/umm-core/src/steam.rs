//! Adding games from the local Steam libraries.

use crate::{CoreError, Result, Session};
use umm_gamedef::steam::{draft_from, inspect, installed_games, to_toml, Inspection};
pub use umm_gamedef::steam::{Draft, Engine, Note, SteamApp};
use umm_gamedef::{
    loader_app_for, loader_app_of, Community, GameDef, LoaderApp, LoaderSetup, BEPINEX_KIND,
};
use umm_sources::thunderstore::ecosystem::SteamMatch;
use umm_sources::thunderstore::Ecosystem;

/// What Thunderstore says about a game, as far as UMM can use it.
#[derive(Debug, Clone, Default)]
pub(crate) struct TsFit {
    /// The community, when UMM supports its mod loader.
    pub community: Option<String>,
    /// That mod loader's kind (`bepinex`, `shimloader`).
    pub loader: Option<String>,
    /// The community's mod loader when UMM does not support it.
    pub other_loader: Option<String>,
}

impl TsFit {
    pub fn of(m: Option<SteamMatch>) -> Self {
        match m {
            Some(m) if m.is_supported() => TsFit {
                community: Some(m.community().to_string()),
                loader: Some(m.loader().to_string()),
                other_loader: None,
            },
            Some(m) => TsFit {
                other_loader: Some(m.loader().to_string()),
                ..Default::default()
            },
            None => TsFit::default(),
        }
    }

    pub fn as_community(&self) -> Option<Community<'_>> {
        Some(Community {
            label: self.community.as_deref()?,
            loader: self.loader.as_deref()?,
        })
    }
}

#[derive(Debug, Clone)]
pub struct SteamCandidate {
    pub app: SteamApp,
    pub engine: Engine,
    /// Id of the game definition that already covers this app, if any.
    pub defined_as: Option<String>,
    /// The game's Thunderstore community, when UMM supports its mod loader there.
    pub community: Option<String>,
    /// That community's mod loader kind (`bepinex`, `shimloader`).
    pub ts_loader: Option<String>,
    /// Thunderstore's mod loader for the game when UMM does not support it.
    pub other_loader: Option<String>,
    /// The setup Add from Steam picks unless told otherwise.
    pub default_setup: LoaderSetup,
    /// Every setup that can be picked, default first.
    pub setups: Vec<LoaderSetup>,
    /// The game's own mod support, which names the generic setup (`None`: files copied in).
    pub own_mods: Option<&'static str>,
    /// The mod loader app it can be set up with (tModLoader, for Terraria), which names that
    /// setup.
    pub loader_app: Option<&'static str>,
}

/// Installed Steam games, plus why Thunderstore's list could not be used, if it could not.
#[derive(Debug, Clone)]
pub struct SteamList {
    pub games: Vec<SteamCandidate>,
    pub thunderstore_error: Option<String>,
}

/// The setups a game can be added with, the default first. Games whose Thunderstore loader
/// UMM supports (`ts_loader`) get it by default; everything else starts generic. BepInEx
/// with your own pack suits Unity games and Thunderstore's BepInEx games.
pub(crate) fn setups_for(engine: Engine, ts_loader: Option<&str>) -> Vec<LoaderSetup> {
    let unity = matches!(engine, Engine::UnityMono | Engine::UnityIl2cpp);
    let mut setups = vec![if ts_loader.is_some() {
        LoaderSetup::Thunderstore
    } else {
        LoaderSetup::Generic
    }];
    if ts_loader.map_or(unity, |k| k == BEPINEX_KIND) {
        setups.push(LoaderSetup::Bepinex);
    }
    if !setups.contains(&LoaderSetup::Generic) {
        setups.push(LoaderSetup::Generic);
    }
    setups
}

/// `loader`: the mod loader app that can run this game, when it is installed (tModLoader,
/// for Terraria), offered first.
fn candidate(
    app: SteamApp,
    found: &Inspection,
    eco: Option<&Ecosystem>,
    defined_as: Option<String>,
    loader: Option<LoaderApp>,
) -> SteamCandidate {
    let fit = TsFit::of(eco.and_then(|e| e.by_steam_app(app.app_id)));
    let mut setups = setups_for(found.engine, fit.loader.as_deref());
    // The loader app itself is set up only as what it is.
    let own_app = found.loader_app().filter(|l| l.app == app.app_id);
    if own_app.is_some() {
        setups = vec![LoaderSetup::LoaderApp];
    } else if loader.is_some() {
        setups.insert(0, LoaderSetup::LoaderApp);
    }
    let default_setup = setups[0];
    SteamCandidate {
        engine: found.engine,
        app,
        defined_as,
        community: fit.community,
        ts_loader: fit.loader,
        other_loader: fit.other_loader,
        default_setup,
        setups,
        own_mods: found.own_mods(),
        loader_app: own_app.or(loader).map(|l| l.name),
    }
}

/// The Steam apps a game covers: its own, and with a mod loader app, the other one of the pair
/// (Terraria and tModLoader are one game in UMM).
fn covered_apps(app: u32) -> Vec<u32> {
    let mut ids = vec![app];
    ids.extend(loader_app_for(app).map(|l| l.app));
    ids.extend(loader_app_of(app).map(|l| l.base));
    ids
}

/// The definition among `defs` that covers one of these Steam apps.
fn covering<'a>(defs: &'a [GameDef], ids: &[u32]) -> Option<&'a GameDef> {
    defs.iter().find(|d| {
        [d.detect.steam_app_id, d.detect.base_app_id]
            .into_iter()
            .flatten()
            .any(|a| ids.contains(&a))
    })
}

/// A draft of the game set up with its mod loader app: from the loader's folder (`loader`, an
/// installed app), under the game's name (`name`), knowing the game's own app.
pub(crate) fn draft_with_loader_app(
    name: &str,
    la: LoaderApp,
    loader: &SteamApp,
) -> std::result::Result<Draft, umm_gamedef::GameDefError> {
    let as_game = SteamApp {
        name: name.to_string(),
        ..loader.clone()
    };
    let mut draft = draft_from(&as_game, &inspect(loader), LoaderSetup::LoaderApp, None)?;
    draft.def.detect.base_app_id = Some(la.base);
    Ok(draft)
}

impl Session {
    /// Installed Steam games, each with its engine, Thunderstore status and whether UMM
    /// already has it.
    pub fn steam_games(&self) -> SteamList {
        self.steam_list(installed_games())
    }

    pub fn steam_list(&self, apps: Vec<SteamApp>) -> SteamList {
        let (eco, thunderstore_error) = match self.ecosystem(false) {
            Ok(e) => (Some(e), None),
            Err(e) => (None, Some(e.to_string())),
        };
        let (defs, _) = self.defs();
        let games = apps
            .iter()
            .map(|app| {
                // A game and its mod loader app (Terraria and tModLoader) are one game: either
                // one's definition covers both.
                let defined_as = covering(&defs, &covered_apps(app.app_id)).map(|d| d.id.clone());
                let found = inspect(app);
                let loader =
                    loader_app_for(app.app_id).filter(|l| apps.iter().any(|a| a.app_id == l.app));
                candidate(app.clone(), &found, eco.as_deref(), defined_as, loader)
            })
            .collect();
        SteamList {
            games,
            thunderstore_error,
        }
    }

    /// Adds an installed Steam game by app id, with `setup` or the default one.
    pub fn add_steam_game(&self, app_id: u32, setup: Option<LoaderSetup>) -> Result<Draft> {
        let app = installed_games()
            .into_iter()
            .find(|a| a.app_id == app_id)
            .ok_or_else(|| CoreError::Invalid(format!("Steam app {app_id} is not installed")))?;
        self.add_steam_app(&app, setup)
    }

    /// Writes a drafted game definition to `games/<id>/game.toml`. Never overwrites a file, and
    /// refuses an app that a definition already covers.
    pub fn add_steam_app(&self, app: &SteamApp, setup: Option<LoaderSetup>) -> Result<Draft> {
        let pair = loader_app_for(app.app_id).is_some() || loader_app_of(app.app_id).is_some();
        let installed = if pair { installed_games() } else { Vec::new() };
        self.add_steam_app_among(app, &installed, setup)
    }

    /// [`Self::add_steam_app`], with the other installed apps (`installed`). A game with a mod
    /// loader app among them (Terraria, with tModLoader) can be set up with it, by default:
    /// drafted from its folder, under the game's name. Adding the loader app itself sets up
    /// the game it runs that way.
    pub fn add_steam_app_among(
        &self,
        app: &SteamApp,
        installed: &[SteamApp],
        setup: Option<LoaderSetup>,
    ) -> Result<Draft> {
        let (defs, _) = self.defs();
        if let Some(d) = covering(&defs, &covered_apps(app.app_id)) {
            return Err(CoreError::Invalid(format!(
                "{} is already set up as `{}`",
                app.name, d.id
            )));
        }
        let eco = self.ecosystem(false).ok();
        let found = inspect(app);
        let installed_app = |id: u32| installed.iter().find(|a| a.app_id == id);
        let loader = loader_app_for(app.app_id).filter(|l| installed_app(l.app).is_some());
        let c = candidate(app.clone(), &found, eco.as_deref(), None, loader);
        let setup = setup.unwrap_or(c.default_setup);
        if !c.setups.contains(&setup) {
            return Err(CoreError::Invalid(format!(
                "{} cannot be set up as {}",
                app.name,
                setup.label(c.ts_loader.as_deref(), c.own_mods, c.loader_app)
            )));
        }
        // The app the game runs as: the loader app's, set up with it.
        let runs = match (setup, loader, loader_app_of(app.app_id)) {
            (LoaderSetup::LoaderApp, Some(l), _) => installed_app(l.app).unwrap_or(app),
            _ => app,
        };
        if !cfg!(windows) && umm_gamedef::proton_user(runs.app_id, Some(&runs.path)).is_none() {
            return Err(crate::not_through_proton(&app.name));
        }
        let mut draft = match (setup, loader, loader_app_of(app.app_id)) {
            (LoaderSetup::LoaderApp, Some(l), _) => draft_with_loader_app(&app.name, l, runs)?,
            // The loader app itself: under the name of the game it runs, when that is here.
            (LoaderSetup::LoaderApp, None, Some(l)) => {
                let name = installed_app(l.base).map_or(app.name.as_str(), |b| b.name.as_str());
                draft_with_loader_app(name, l, app)?
            }
            _ => {
                let fit = TsFit {
                    community: c.community.clone(),
                    loader: c.ts_loader.clone(),
                    other_loader: None,
                };
                draft_from(app, &found, setup, fit.as_community())?
            }
        };
        if let Some(l) = &c.other_loader {
            draft.notes.push(Note::new(
                "thunderstore-other-loader",
                format!("Uses {l} on Thunderstore, which UMM doesn't support yet"),
            ));
        }
        draft.def.id = self.free_game_id(&draft.def.id, &runs.app_id.to_string())?;
        // Steam already knows where it is, so no install path is written.
        self.create_game_file(&draft.def.id, &to_toml(&draft))?;
        Ok(draft)
    }

    /// `base`, or `base-<alt>` when a game already uses `base`; an error if both are taken.
    pub(crate) fn free_game_id(&self, base: &str, alt: &str) -> Result<String> {
        let taken = |id: &str| self.data.game(id).def_path().exists();
        if !taken(base) {
            return Ok(base.to_string());
        }
        let other = format!("{base}-{alt}");
        if !taken(&other) {
            return Ok(other);
        }
        Err(CoreError::Invalid(format!(
            "a game named `{other}` already exists"
        )))
    }
}
