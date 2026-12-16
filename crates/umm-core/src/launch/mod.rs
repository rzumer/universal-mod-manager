//! Deploy → launch → wait for the game to exit → revert.

mod extender;
mod helpers;
mod proton;
mod spec;
mod steam;
#[cfg(test)]
mod tests;

pub(crate) use extender::*;
use helpers::start_helpers;
pub use helpers::HelperStart;
pub(crate) use proton::wine_path;
use proton::*;
pub(crate) use spec::*;
use steam::*;

use crate::loaders::{check_proxy_architecture, Injection, RuntimePaths, Started};
use crate::runtime::{self, SyncReport};
use crate::subscriptions::{DownloadEnd, SteamClient, SubReport};
use crate::{CoreError, Result, Session};
use std::path::{Path, PathBuf};
use umm_deploy::{
    apply, build_plan, prepare, Faults, GameLock, Journal, PlannedFile, RevertReport,
};
use umm_gamedef::{detect::steam_roots, GameDef, LoaderKind, RelPath, SteamRelaunch};
use umm_launch::{LaunchSpec, Tracking};
use umm_store::fsutil::{hash_file, write_atomic, IoCtx};
use umm_store::Profile;

#[derive(Debug, Clone)]
pub enum LaunchEvent {
    /// A deployment left over from a crash was reverted before launching.
    Recovered(RevertReport),
    /// What the deploy is doing before files are placed: applying or merging mods' patches,
    /// downloading a tool for it.
    Preparing(String),
    /// These game files were replaced by a patcher's versions for the session.
    Patched {
        files: Vec<String>,
    },
    /// A script extender's loader starts the game, so that the extender loads.
    /// `started_steam`: Steam was not running, and was started first (a Steam game).
    ExtenderLoader {
        loader: String,
        started_steam: bool,
    },
    Deployed {
        game_files: usize,
        runtime: Option<SyncReport>,
    },
    /// A Windows game run through Proton: started through Steam, which picks its Proton.
    /// `notes`: what the user has to set on Steam themselves for its mods to load.
    Proton {
        notes: Vec<String>,
    },
    /// One of the programs started with the game (`[launch] helpers`), by file name, and how
    /// starting it went.
    Helper {
        name: String,
        start: HelperStart,
    },
    Started {
        pid: u32,
    },
    /// Frosty Mod Manager applies the profile's Frosty mods, as its pack `pack`, and starts
    /// the game.
    Frosty {
        pack: String,
    },
    /// Launched through Steam; waiting for the game's process to appear.
    WaitingForGame,
    GameDetected,
    /// The game exited soon after starting: waiting in case its launcher starts it again
    /// (L.A. Noire through the Rockstar Games Launcher) before restoring the folder.
    AwaitingRelaunch,
    /// It started again.
    Relaunched,
    Exited {
        code: Option<i32>,
    },
    Reverted(RevertReport),
    /// Workshop subscriptions changed for the session (see [`crate::subscriptions`]).
    Subscriptions(SubReport),
    /// Waiting for Steam to download the Workshop items subscribed to: `done` of `total` in.
    Downloading {
        done: usize,
        total: usize,
    },
    /// How waiting for those downloads ended.
    Downloads(DownloadEnd),
    /// Workshop subscriptions changed for a session, undone.
    SubscriptionsRestored(SubReport),
    /// Workshop subscriptions changed for the session could not all be undone now (signed out
    /// of Steam, offline): they are kept to undo later, for this reason.
    SubscriptionsPending(String),
    /// Workshop items subscribed to while playing (in the game's own menu), added to the
    /// profile played, on.
    SubscriptionsAdded {
        profile: String,
        items: Vec<String>,
    },
}

#[derive(Debug, Clone)]
pub struct LaunchOutcome {
    pub exit_code: Option<i32>,
    /// False when a Steam launch never produced a matching process.
    pub game_appeared: bool,
    /// The caller stopped waiting; mods are still deployed and the journal is kept.
    pub abandoned: bool,
    pub played: std::time::Duration,
    pub revert: Option<RevertReport>,
}

/// Splits planned files into those that live in the runtime folder and those for the game.
fn split_runtime(
    files: Vec<PlannedFile>,
    rl: &dyn LoaderKind,
) -> (Vec<PlannedFile>, Vec<PlannedFile>) {
    let dirs = rl.runtime_dirs();
    files.into_iter().partition(|f| {
        f.target
            .first()
            .is_some_and(|c| dirs.iter().any(|d| c.eq_ignore_ascii_case(d)))
    })
}

impl Session {
    /// Brings every profile's existing runtime folder in line with its mod list now, so a
    /// deleted mod's files leave at once rather than at the next launch. Files the game wrote
    /// or edited there are kept, as at launch. Callers hold the game lock and have checked
    /// nothing is deployed.
    pub(crate) fn resync_runtimes(&self, id: &str) -> Result<()> {
        let def = self.def(id)?;
        let Some(rl) = def.def.runtime_loader() else {
            return Ok(());
        };
        let game = self.data.game(id);
        for name in umm_store::list_profiles(&game) {
            let dir = game.runtime_dir(&name);
            if !dir.is_dir() {
                continue;
            }
            let profile = umm_store::load_profile(&game, &name)?;
            let root = self.install_path(&def.def)?.map(|(p, _)| p);
            let plan = build_plan(&game, &def, &profile, root.as_deref())?;
            let (inside, _) = split_runtime(plan.files, rl);
            runtime::sync(&dir, &inside)?;
        }
        Ok(())
    }

    /// Deploys the profile, splitting files between the game folder (journaled) and, for
    /// loaders kept outside the game (Doorstop, Shimloader), the profile's runtime folder
    /// (synced).
    pub(crate) fn deploy_profile(
        &self,
        id: &str,
        profile_name: &str,
        faults: &mut Faults,
        progress: &mut dyn FnMut(&str),
    ) -> Result<(Journal, Option<SyncReport>, Option<Injection>)> {
        let def = self.def(id)?;
        let game = self.data.game(id);
        game.ensure()?;
        let _lock = GameLock::acquire(&game)?;
        if game.journal_path().exists() {
            return Err(CoreError::Deployed(id.into()));
        }
        let root = self.require_install(&def.def)?;
        self.ensure_not_running(&def.def)?;
        let profile = self.deployed_profile(&def.def, profile_name)?;
        let mut plan = build_plan(&game, &def, &profile, Some(&root))?;
        // Folders outside the game folder that mods go to (a Paradox game's user folder).
        plan.folders = self.resolve_folders(&def)?;
        // Patchers' results replace the game's files (a patcher out of date runs first).
        self.add_patches(&def, &profile, &root, &mut plan, true, progress)?;
        // WeiDU mods' installed result (installed again first, when out of date).
        self.add_weidu(&def, &profile, &root, &mut plan, true)?;
        // What the game needs beyond its mods' files: folders named as it wants, its
        // descriptors and lists.
        if let Some(g) = crate::games::integration(&def.def) {
            g.plan(self, &def, &profile, &mut plan)?;
        }
        // A game that loads each mod as a zip: each one's.
        self.plan_zips(&def, &profile, &mut plan)?;
        // UE4SS imported as a mod: its mods where it reads them, each turned on.
        if def.def.loader.is_none() {
            self.plan_ue4ss(&def, &mut plan, &root)?;
        }
        let rl = def.def.runtime_loader();
        // The loader there, and how it is then started.
        let mut injection: Option<Injection> = match rl {
            Some(k) => Some(crate::loaders::integration(k).prepare(self, &def, &mut plan, &root)?),
            None => None,
        };
        if let (Some(proxy), Some(launch)) =
            (injection.as_ref().and_then(|i| i.proxy()), &def.def.launch)
        {
            if let Ok(exe) = RelPath::parse(&launch.exe) {
                check_proxy_architecture(&plan.files, proxy, &root, &exe, &def.def.name)?;
            }
        }

        let runtime = match rl {
            Some(rl) => {
                let (inside, mut outside) = split_runtime(plan.files, rl);
                // What the loader keeps in the game folder for the session.
                let (in_game, inside): (Vec<_>, Vec<_>) = inside
                    .into_iter()
                    .partition(|f| injection.as_ref().is_some_and(|i| i.in_game(f)));
                outside.extend(in_game);
                plan.files = outside;
                let dir = game.runtime_dir(&profile.name);
                let report = runtime::sync(&dir, &inside)?;
                if let Some(i) = injection.as_mut() {
                    i.synced(&dir)?;
                }
                Some(report)
            }
            None => None,
        };
        // Mods' settings files in the game folder: the profile's copies, which keep the
        // game's edits.
        self.use_profile_settings(&game, &profile.name, &mut plan)?;
        let shim_bin = injection.as_ref().and_then(|i| i.exe_dir());

        if let (Some(launch), Some(app_id)) = (&def.def.launch, def.def.detect.steam_app_id) {
            if launch.steam_relaunch == SteamRelaunch::AppidFile {
                let f = steam_appid_file(&game.generated_dir(), app_id)?;
                // An Unreal game's real exe, next to Shimloader, looks for it in its own
                // folder: without it the game restarts through Steam, losing Shimloader's
                // arguments.
                let extra = shim_bin.map(|bin| PlannedFile {
                    target: bin.join(&f.target),
                    ..f.clone()
                });
                // Beside an exe in a folder of its own too (Paradox games' `binaries/`), where
                // the game looks for it when started directly.
                let by_exe = RelPath::parse(&launch.exe)
                    .ok()
                    .and_then(|e| e.parent())
                    .filter(|d| !d.is_root())
                    .map(|d| PlannedFile {
                        target: d.join(&f.target),
                        ..f.clone()
                    });
                for f in std::iter::once(f).chain(extra).chain(by_exe) {
                    plan.files.retain(|p| p.target.key() != f.target.key());
                    plan.files.push(f);
                }
            }
        }

        self.plan_plugin_list(&def, &profile, &mut plan, &root)?;
        plan.ini = self.plan_ini(&def)?;
        let mut journal = prepare(&game, &plan, &root, false)?;
        apply(&game, &mut journal, faults)?;
        if let Some(i) = &injection {
            i.deployed(self, &game, &root, &profile.name);
        }
        Ok((journal, runtime, injection))
    }

    /// Deploys the profile, starts the game, waits until every game process has exited, then
    /// reverts. `stop` is polled while waiting; if it returns true, waiting ends and the mods
    /// stay deployed (the next launch or `recover` reverts them once the game has exited).
    /// Without a Steam client: a profile that needs Workshop subscriptions changed is refused
    /// (see [`Self::launch_with`]).
    pub fn launch(
        &self,
        id: &str,
        profile_name: &str,
        stop: &dyn Fn() -> bool,
        on_event: &mut dyn FnMut(LaunchEvent),
    ) -> Result<LaunchOutcome> {
        self.launch_with(id, profile_name, None, &|| false, stop, on_event)
    }

    /// Undoes the session's Workshop subscription changes, if any, saying how it went; one that
    /// cannot be undone now is kept to undo later.
    fn end_subscriptions(
        &self,
        id: &str,
        steam: Option<&mut dyn SteamClient>,
        on_event: &mut dyn FnMut(LaunchEvent),
    ) {
        if !self.subscriptions_pending(id) {
            return;
        }
        match self.restore_subscriptions(id, steam) {
            Ok(Some(r)) if r.failed.is_empty() => on_event(LaunchEvent::SubscriptionsRestored(r)),
            Ok(Some(r)) => {
                let why = r.failed.first().map(|f| f.1.clone()).unwrap_or_default();
                on_event(LaunchEvent::SubscriptionsRestored(r));
                on_event(LaunchEvent::SubscriptionsPending(why));
            }
            Ok(None) => {}
            Err(e) => on_event(LaunchEvent::SubscriptionsPending(e.to_string())),
        }
    }

    /// [`Self::launch`], changing the game's Workshop subscriptions for the session through
    /// `steam` as the profile needs (see [`crate::subscriptions`]): before anything is deployed,
    /// and undone once the game folder is restored, or when the launch fails. Items subscribed
    /// to are waited for until Steam has downloaded them, unless `skip_downloads` says to go on.
    pub fn launch_with(
        &self,
        id: &str,
        profile_name: &str,
        mut steam: Option<&mut dyn SteamClient>,
        skip_downloads: &dyn Fn() -> bool,
        stop: &dyn Fn() -> bool,
        on_event: &mut dyn FnMut(LaunchEvent),
    ) -> Result<LaunchOutcome> {
        let def = self.def(id)?;
        if def.def.launch.is_none() {
            return Err(CoreError::NoLaunch(id.into()));
        }
        self.ensure_not_running(&def.def)?;
        let proton = self.path_vars(&def.def).prefix_user.is_some();
        let windows_exe = || {
            let root = self.install_path(&def.def).ok().flatten().map(|(r, _)| r);
            let exe = def.def.launch.as_ref().map(|l| l.exe.as_str());
            match (root, exe.and_then(|e| RelPath::parse(e).ok())) {
                (Some(root), Some(exe)) => crate::is_windows_program(&exe.to_path(&root)),
                _ => false,
            }
        };
        if !cfg!(windows) && !proton && windows_exe() {
            return Err(crate::not_through_proton(&def.def.name));
        }
        if let Some(r) = self.revert(id, false, &mut Faults::none())? {
            on_event(LaunchEvent::Recovered(r));
        }
        // Subscriptions an earlier session left changed are undone first; then this session's
        // are made, before anything is deployed: a sign-in they need stops the launch there.
        if self.subscriptions_pending(id) {
            if let Some(r) = self.restore_subscriptions(id, reborrow(&mut steam))? {
                on_event(LaunchEvent::SubscriptionsRestored(r));
            }
        }
        // Subscriptions dropped since UMM last looked stay on in the profiles that had them on;
        // those there are now are noted, to tell the ones made while playing.
        self.keep_unsubscribed(id)?;
        self.begin_session_subscriptions(id, profile_name)?;
        if let Some(r) = self.apply_subscriptions(id, profile_name, reborrow(&mut steam))? {
            let new = r.subscribed.clone();
            on_event(LaunchEvent::Subscriptions(r));
            // Steam downloads them only while it runs: started first, then waited for, before
            // anything is deployed (a game's own mod list names only downloaded items).
            if !new.is_empty() {
                ensure_steam(find_steam());
                let waited =
                    self.wait_for_downloads(id, &new, skip_downloads, &mut |done, total| {
                        on_event(LaunchEvent::Downloading { done, total })
                    });
                match waited {
                    Ok(end) => on_event(LaunchEvent::Downloads(end)),
                    Err(e) => {
                        self.end_subscriptions(id, reborrow(&mut steam), on_event);
                        return Err(e);
                    }
                }
            }
        }

        let deployed = self.deploy_profile(id, profile_name, &mut Faults::none(), &mut |m| {
            on_event(LaunchEvent::Preparing(m.to_string()))
        });
        let (journal, runtime, injection) = match deployed {
            Ok(d) => d,
            Err(e) => {
                self.end_subscriptions(id, reborrow(&mut steam), on_event);
                return Err(e);
            }
        };
        let game_files = journal
            .ops
            .iter()
            .filter(|o| !matches!(o, umm_deploy::Op::Mkdir { .. }))
            .count();
        on_event(LaunchEvent::Deployed {
            game_files,
            runtime,
        });

        let game = self.data.game(id);
        let profile = self.deployed_profile(&def.def, profile_name)?;
        // A patched game exe starts its script extender itself (the Fallout Anniversary
        // Patcher's loads FOSE): the extender's own loader would fail on it.
        let patched = self.patched_in(id, &journal);
        let mut def_launch = def.def.clone();
        if let Some(l) = def_launch.launch.as_mut() {
            if patched.iter().any(|p| p.eq_ignore_ascii_case(&l.exe)) {
                l.ignore_extender_loader = true;
            }
        }
        if !patched.is_empty() {
            on_event(LaunchEvent::Patched { files: patched });
        }
        if proton {
            let mut notes = Vec::new();
            if injection.as_ref().is_some_and(|i| i.external().is_some()) {
                notes.push(
                    "me3 starts the game itself, with the Proton Steam has chosen for it".into(),
                );
            }
            if let Some(exe) = injection.as_ref().and_then(|i| i.program()) {
                notes.push(format!(
                    "Steam starts the game itself under Proton, so the mod loader loads only with \
                     this in the game's launch options on Steam: \"{}\" %command%",
                    wine_path(&exe.to_path(&journal.game_root))
                ));
            }
            if let Some(loader) = extender_loader(&def_launch, &journal.game_root) {
                notes.push(format!(
                    "{} cannot be started through Steam, so the game starts without its script \
                     extender. To use it under Proton, have Steam start it instead of the game.",
                    loader.file_name().unwrap_or_default()
                ));
                if let Some(l) = def_launch.launch.as_mut() {
                    l.ignore_extender_loader = true;
                }
            }
            if let Some(dll) = injection.as_deref().and_then(|i| i.proton_dll()) {
                notes.push(format!(
                    "Under Proton the mod loader loads only with this in the game's launch \
                     options on Steam: WINEDLLOVERRIDES=\"{dll}=n,b\" %command%"
                ));
            } else if let Some(dll) = deployed_proxy(&journal) {
                // A loader imported as a mod (UE4SS's dwmapi.dll), which Wine would pass over
                // for its own copy of the DLL.
                notes.push(format!(
                    "Under Proton the {dll}.dll a mod puts in the game folder (a mod loader's) \
                     loads only with this in the game's launch options on Steam: \
                     WINEDLLOVERRIDES=\"{dll}=n,b\" %command%"
                ));
            }
            on_event(LaunchEvent::Proton { notes });
        } else if injection
            .as_ref()
            .is_some_and(|i| i.program().is_some() || i.external().is_some())
        {
            // The loader's exe starts the game directly; a Steam game needs Steam running for
            // that, else it restarts itself through Steam without the loader.
            if def_launch
                .launch
                .as_ref()
                .is_some_and(|l| l.steam_relaunch != SteamRelaunch::None)
            {
                ensure_steam(find_steam());
            }
        } else if let Some(loader) = extender_loader(&def_launch, &journal.game_root) {
            // A Steam game started outside Steam restarts itself through Steam (without the
            // extender) when Steam is not running: start Steam first.
            let via_steam = def_launch
                .launch
                .as_ref()
                .is_some_and(|l| l.steam_relaunch == SteamRelaunch::ViaSteam);
            let started_steam = via_steam && ensure_steam(find_steam());
            on_event(LaunchEvent::ExtenderLoader {
                loader: loader.file_name().unwrap_or_default().to_string(),
                started_steam,
            });
        } else if def_launch
            .launch
            .as_ref()
            .is_some_and(|l| l.steam_relaunch == SteamRelaunch::AppidFile)
            && def_launch.detect.steam_app_id.is_some()
        {
            // Started directly (a Paradox game, past its launcher): the game needs Steam
            // running to start, else it restarts itself through Steam.
            ensure_steam(find_steam());
        }
        let mut spec = build_spec_on(
            &def_launch,
            &journal.game_root,
            &game.runtime_dir(&profile.name),
            &profile,
            injection.as_deref(),
            find_steam(),
            proton,
        )?;
        if let Some(g) = crate::games::integration(&def.def) {
            spec.args
                .extend(g.launch_args(self, &def, &profile, &journal));
        }
        // Frosty mods: Frosty Mod Manager applies them and starts the game, then closes.
        let frosty = if proton && !self.frosty_mods(id, &profile).is_empty() {
            Err(CoreError::Invalid(
                "Frosty mods are applied by Frosty Mod Manager, which UMM cannot run under \
                 Proton yet"
                    .into(),
            ))
        } else {
            self.prepare_frosty(&def.def, &profile, &mut |m| {
                on_event(LaunchEvent::Preparing(m.to_string()))
            })
        };
        let frosty = match frosty {
            Ok(f) => f,
            Err(e) => {
                self.revert(id, false, &mut Faults::none())?;
                self.end_subscriptions(id, reborrow(&mut steam), on_event);
                return Err(e);
            }
        };
        if let Some(f) = &frosty {
            // A Steam game: Frosty starts it through Steam, which must be running for that.
            if def_launch
                .launch
                .as_ref()
                .is_some_and(|l| l.steam_relaunch != SteamRelaunch::None)
            {
                ensure_steam(find_steam());
            }
            on_event(LaunchEvent::Frosty {
                pack: f.pack.clone(),
            });
            spec = frosty_spec(&def_launch, &profile, f);
        }

        let event = |e| match e {
            umm_launch::Event::Started { pid } => LaunchEvent::Started { pid },
            umm_launch::Event::WaitingForProcess => LaunchEvent::WaitingForGame,
            umm_launch::Event::ProcessDetected => LaunchEvent::GameDetected,
            umm_launch::Event::AwaitingRelaunch => LaunchEvent::AwaitingRelaunch,
            umm_launch::Event::Relaunched => LaunchEvent::Relaunched,
        };
        // Programs started with the game: before it, so one that waits for the game finds it.
        if let Some(l) = &def.def.launch {
            start_helpers(&l.helpers, &mut |name, start| {
                on_event(LaunchEvent::Helper { name, start })
            });
        }
        // Publishers' launchers already open: one the launch starts is told from them.
        let launchers_before = umm_launch::launcher_pids().unwrap_or_default();
        let outcome = umm_launch::run(&spec, stop, &mut |e| on_event(event(e)));
        // Frosty has closed once the run is over (it is followed with the game).
        if let Some(f) = &frosty {
            f.restore.put_back();
        }
        let mut outcome = match outcome {
            Ok(o) => o,
            Err(e) => {
                // The game never started: put the folder back before reporting.
                self.revert(id, false, &mut Faults::none())?;
                self.end_subscriptions(id, reborrow(&mut steam), on_event);
                return Err(e.into());
            }
        };
        // The game's processes are gone, but it may start again: handed off to its
        // publisher's launcher (L.A. Noire's Rockstar Games Launcher, signing in), or
        // restarted through Steam. The folder stays as it is until the session is really over.
        // A Steam game: for as long as Steam counts the app as running. Another: when it exited
        // soon after starting through a publisher's launcher (one it started, which joined its
        // tracked processes; or one started since the launch), while that launcher runs; after
        // a full run, at once, even with a launcher left in the tray. Without either (a crash),
        // it is restored within seconds; should tracking fail, at once.
        let relaunch = self.relaunch;
        if outcome.appeared && !outcome.abandoned {
            let names = def.def.process_names();
            let quick = outcome.duration < relaunch.quick;
            let again = match def.def.detect.steam_app_id {
                Some(app) => umm_launch::await_app(
                    &names,
                    &|| steam::steam_app_running(app),
                    quick,
                    relaunch,
                    stop,
                    &mut |e| on_event(event(e)),
                ),
                None if quick => umm_launch::await_relaunch(
                    &names,
                    &launchers_before,
                    outcome.launcher_seen,
                    relaunch,
                    stop,
                    &mut |e| on_event(event(e)),
                ),
                None => Ok(None),
            };
            if let Ok(Some(again)) = again {
                outcome.duration += again.duration;
                outcome.abandoned = again.abandoned;
                outcome.exit_code = None;
            }
        }
        if outcome.abandoned {
            return Ok(LaunchOutcome {
                exit_code: outcome.exit_code,
                game_appeared: outcome.appeared,
                abandoned: true,
                played: outcome.duration,
                revert: None,
            });
        }
        on_event(LaunchEvent::Exited {
            code: outcome.exit_code,
        });
        let report = self.revert(id, false, &mut Faults::none())?;
        if let Some(r) = &report {
            on_event(LaunchEvent::Reverted(r.clone()));
        }
        self.end_subscriptions(id, reborrow(&mut steam), on_event);
        // Items subscribed to in the game's own Workshop menu: kept, and added to the profile.
        match self.end_session_subscriptions(id) {
            Ok(items) if !items.is_empty() => on_event(LaunchEvent::SubscriptionsAdded {
                profile: profile_name.to_string(),
                items,
            }),
            _ => {}
        }
        Ok(LaunchOutcome {
            exit_code: outcome.exit_code,
            game_appeared: outcome.appeared,
            abandoned: false,
            played: outcome.duration,
            revert: report,
        })
    }
}

/// Runs Frosty Mod Manager in place of the game: `-launch <pack>`, then the game's arguments.
/// It looks for its mods folder from where it runs. Followed until the game and it have exited.
fn frosty_spec(def: &GameDef, profile: &Profile, f: &crate::frosty::FrostyLaunch) -> LaunchSpec {
    let mut args = vec!["-launch".to_string(), f.pack.clone()];
    if let Some(l) = &def.launch {
        args.extend(l.args.iter().cloned());
    }
    args.extend(profile.launch_args.iter().cloned());
    let mut names = def.process_names();
    names.push(crate::frosty::FROSTY_EXE.to_string());
    LaunchSpec {
        program: f.exe.clone(),
        args,
        env: Vec::new(),
        cwd: f.exe.parent().map(Path::to_path_buf),
        tracking: Tracking::names(names),
    }
}

/// The Steam client again, for one more call.
fn reborrow<'a>(steam: &'a mut Option<&mut dyn SteamClient>) -> Option<&'a mut dyn SteamClient> {
    match steam {
        Some(c) => Some(&mut **c),
        None => None,
    }
}
