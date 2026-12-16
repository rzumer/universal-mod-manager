//! Choosing a game's mod loader setup. The choice is written into its `game.toml`.

use crate::steam::TsFit;
use crate::{CoreError, Result, Session};
use umm_deploy::GameLock;
use umm_gamedef::steam::{Engine, SteamApp};
use umm_gamedef::{loader_name, GameDef, LoaderSetup, BEPINEX_KIND};

/// The installed Steam app with this id: among `installed`, or else on this machine.
fn installed_app(installed: Option<&[SteamApp]>, app: u32) -> Option<SteamApp> {
    match installed {
        Some(list) => list.iter().find(|a| a.app_id == app).cloned(),
        None => umm_gamedef::steam::installed_games()
            .into_iter()
            .find(|a| a.app_id == app),
    }
}

/// Off Windows, a Steam game must run through Proton for UMM to set it up.
fn proton_check(app: &SteamApp, name: &str) -> Result<()> {
    if !cfg!(windows) && umm_gamedef::proton_user(app.app_id, Some(&app.path)).is_none() {
        return Err(crate::not_through_proton(name));
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct LoaderChoice {
    /// The setup in effect. `None`: a loader none of the setups describes (an ASI loader,
    /// say), set in `game.toml` by hand.
    pub current: Option<LoaderSetup>,
    /// Setups this game can switch to.
    pub available: Vec<LoaderSetup>,
    /// The game's Thunderstore community, if Thunderstore covers it with a loader UMM
    /// supports.
    pub community: Option<String>,
    /// That community's mod loader kind (`bepinex`, `shimloader`).
    pub ts_loader: Option<String>,
    /// Thunderstore's mod loader for the game when UMM does not support it (Northstar, say).
    pub other_loader: Option<String>,
    /// The game's own mod support, which names the generic setup (`None`: files copied in).
    pub own_mods: Option<&'static str>,
    /// What that own mod support does, in a sentence.
    pub own_help: Option<&'static str>,
    /// The mod loader app the game is or can be set up with (tModLoader), which names that
    /// setup.
    pub loader_app: Option<&'static str>,
    /// The engine its folder says (`None`: its folder was not found).
    pub engine: Option<Engine>,
    /// Set up with a mod loader: the id of the mod a pack of it the user imports goes by
    /// (`bepinex`), and whether that mod is installed. With a loader from Thunderstore, it
    /// replaces Thunderstore's pack in profiles that have it on.
    pub own_pack: Option<(String, bool)>,
    /// Set up with a mod loader from Thunderstore (its mods and, by default, its pack).
    pub thunderstore: bool,
}

impl Session {
    /// The game's Thunderstore community and its loader: the loader the definition uses,
    /// else Thunderstore's list of games by the definition's community, Steam app id or exe
    /// name. Empty when offline with nothing cached.
    pub(crate) fn find_community(&self, def: &GameDef) -> TsFit {
        if let (Some(c), Some(l)) = (def.community(), def.ts_loader()) {
            return TsFit {
                community: Some(c.to_string()),
                loader: Some(l.to_string()),
                other_loader: None,
            };
        }
        let Ok(eco) = self.ecosystem(false) else {
            // Offline: a community named in the definition is taken to be a BepInEx one.
            return TsFit {
                community: def.community().map(str::to_string),
                loader: def.community().map(|_| BEPINEX_KIND.to_string()),
                other_loader: None,
            };
        };
        let named = def.community().and_then(|c| eco.community(c));
        let by_app = || def.detect.steam_app_id.and_then(|a| eco.by_steam_app(a));
        let by_exe = || {
            let exe = def.launch.as_ref()?.exe.rsplit('/').next()?.to_string();
            eco.by_exe_name(&exe)
        };
        TsFit::of(named.or_else(by_app).or_else(by_exe))
    }

    /// The engine the game's folder says, when its folder is found.
    fn engine(&self, def: &GameDef) -> Option<Engine> {
        match self.install_path(def) {
            Ok(Some((root, _))) if root.is_dir() => {
                Some(umm_gamedef::steam::inspect_folder(&root).engine)
            }
            _ => None,
        }
    }

    /// Whether the game may be a Unity game, what BepInEx needs: from its folder, and when
    /// its folder cannot be found, it may be.
    fn may_be_unity(engine: Option<Engine>) -> bool {
        engine.is_none_or(|e| matches!(e, Engine::UnityMono | Engine::UnityIl2cpp))
    }

    pub fn loader_choice(&self, id: &str) -> Result<LoaderChoice> {
        self.choice(id, None)
    }

    /// [`Self::loader_choice`], with the Steam apps installed (`installed`).
    pub fn loader_choice_among(&self, id: &str, installed: &[SteamApp]) -> Result<LoaderChoice> {
        self.choice(id, Some(installed))
    }

    fn choice(&self, id: &str, installed: Option<&[SteamApp]>) -> Result<LoaderChoice> {
        let def = self.game_def(id)?;
        // Set up with a mod loader app (tModLoader): that, or the game it runs without it, when
        // that game is installed, named by its own mod support.
        if let Some(l) = def.loader_app() {
            let base = installed_app(installed, l.base).map(|b| umm_gamedef::steam::inspect(&b));
            let mut available = vec![LoaderSetup::LoaderApp];
            if base.is_some() {
                available.push(LoaderSetup::Generic);
            }
            return Ok(LoaderChoice {
                current: Some(LoaderSetup::LoaderApp),
                available,
                community: None,
                ts_loader: None,
                other_loader: None,
                own_mods: base.as_ref().and_then(|b| b.own_mods()),
                own_help: base.as_ref().and_then(|b| b.own_help()),
                loader_app: Some(l.name),
                engine: self.engine(&def),
                own_pack: None,
                thunderstore: false,
            });
        }
        // A game a mod loader app can run (Terraria), when it is installed.
        let loader = def
            .detect
            .steam_app_id
            .and_then(umm_gamedef::loader_app_for)
            .filter(|l| installed_app(installed, l.app).is_some());
        let fit = self.find_community(&def);
        let mut available = Vec::new();
        // A mod loader: Thunderstore's, else BepInEx for a Unity game (none for one whose
        // Thunderstore loader UMM does not support). A game set up with one keeps the choice.
        let engine = self.engine(&def);
        let bepinex = fit.loader.is_none() && Self::may_be_unity(engine);
        if fit.community.is_some() || bepinex || def.setup() == Some(LoaderSetup::Loader) {
            available.push(LoaderSetup::Loader);
        }
        available.push(LoaderSetup::Generic);
        if loader.is_some() {
            available.push(LoaderSetup::LoaderApp);
        }
        Ok(LoaderChoice {
            current: def.setup(),
            available,
            community: fit.community,
            ts_loader: fit.loader,
            other_loader: fit.other_loader,
            own_mods: def.own_mods(),
            own_help: def.own_help(),
            loader_app: loader.map(|l| l.name),
            engine,
            own_pack: def
                .loader
                .as_ref()
                .filter(|_| def.setup() == Some(LoaderSetup::Loader))
                .map(|l| {
                    let pack = l.own_pack().to_string();
                    let installed = umm_store::load_mod(&self.data.game(id), &pack).is_ok();
                    (pack, installed)
                }),
            thunderstore: def.ts_loader().is_some(),
        })
    }

    /// Sets the game up with its mod loader app (`LoaderApp`), or from it with `setup`: the
    /// game is drafted again from the other app's folder, keeping its id, name and mod sites.
    /// Its `game.toml` is written anew, so changes made to it by hand are not kept.
    fn switch_app(
        &self,
        def: &GameDef,
        setup: LoaderSetup,
        installed: Option<&[SteamApp]>,
    ) -> Result<()> {
        let not_installed =
            |app: u32| CoreError::Invalid(format!("Steam app {app} is not installed"));
        let mut draft = if setup == LoaderSetup::LoaderApp {
            let l = def
                .detect
                .steam_app_id
                .and_then(umm_gamedef::loader_app_for)
                .ok_or_else(|| CoreError::Invalid(format!("{} has no mod loader app", def.name)))?;
            let app = installed_app(installed, l.app).ok_or_else(|| not_installed(l.app))?;
            proton_check(&app, &def.name)?;
            crate::steam::draft_with_loader_app(&def.name, l, &app)?
        } else {
            let l = def.loader_app().ok_or_else(|| {
                CoreError::Invalid(format!("{} is not set up with a mod loader app", def.name))
            })?;
            let base = installed_app(installed, l.base).ok_or_else(|| not_installed(l.base))?;
            proton_check(&base, &def.name)?;
            if setup != LoaderSetup::Generic {
                return Err(CoreError::Invalid(format!(
                    "without {}, {} can only be set up with its own mod support",
                    l.name, def.name
                )));
            }
            let found = umm_gamedef::steam::inspect(&base);
            let as_game = SteamApp {
                name: def.name.clone(),
                ..base
            };
            umm_gamedef::steam::draft_from(&as_game, &found, setup, None)?
        };
        draft.def.id = def.id.clone();
        draft.def.nexus = def.nexus.clone();
        draft.def.gamebanana = def.gamebanana.clone();
        draft.def.modio = def.modio.clone();
        let text = umm_gamedef::steam::to_toml(&draft);
        self.edit_game_file(&def.id, |_, _| Ok(text))?;
        Ok(())
    }

    /// Switches the game's mod loader setup by rewriting the loader and install-rule
    /// sections of its `game.toml` (the rest of the file is kept). Refused while mods are
    /// deployed.
    pub fn set_loader(&self, id: &str, setup: LoaderSetup) -> Result<LoaderChoice> {
        self.set(id, setup, None)
    }

    /// [`Self::set_loader`], with the Steam apps installed (`installed`).
    pub fn set_loader_among(
        &self,
        id: &str,
        setup: LoaderSetup,
        installed: &[SteamApp],
    ) -> Result<LoaderChoice> {
        self.set(id, setup, Some(installed))
    }

    fn set(
        &self,
        id: &str,
        setup: LoaderSetup,
        installed: Option<&[SteamApp]>,
    ) -> Result<LoaderChoice> {
        let def = self.game_def(id)?;
        if def.setup() == Some(setup) {
            return self.choice(id, installed);
        }
        let game = self.data.game(id);
        let lock = GameLock::acquire(&game)?;
        if game.journal_path().exists() {
            return Err(CoreError::Deployed(id.into()));
        }
        if setup == LoaderSetup::LoaderApp || def.setup() == Some(LoaderSetup::LoaderApp) {
            self.switch_app(&def, setup, installed)?;
            drop(lock);
            return self.choice(id, installed);
        }
        let fit = self.find_community(&def);
        // Off Thunderstore, the loader is BepInEx, for a Unity game.
        let off_thunderstore = fit.community.is_none() && def.ts_loader().is_none();
        if setup == LoaderSetup::Loader
            && off_thunderstore
            && !Self::may_be_unity(self.engine(&def))
        {
            return Err(CoreError::Invalid(match &fit.other_loader {
                Some(other) => format!(
                    "{} uses {} on Thunderstore, which UMM does not support yet",
                    def.name,
                    loader_name(other)
                ),
                None => format!(
                    "{} is not on Thunderstore (or Thunderstore could not be reached), and it is \
                     not a Unity game, which BepInEx needs",
                    def.name
                ),
            }));
        }
        let community = fit.as_community().filter(|_| setup == LoaderSetup::Loader);
        let new = def.with_setup(setup, community)?;
        self.edit_game_file(id, |text, origin| {
            umm_gamedef::edit::set_setup(text, origin, &new)
        })?;
        drop(lock);
        self.choice(id, installed)
    }
}
