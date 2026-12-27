//! End-to-end tests of deploy / revert / recovery, including a simulated crash at every
//! filesystem step of both apply and revert.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use umm_core::{CoreError, DeployError, Faults, ImportOptions, Session, DEFAULT_PROFILE};

mod common;
use common::{def_file, write};

const GAME: &str = "test-game";

const DEF: &str = r#"
schema = 1
name = "Test Game"
protect = ["*.exe"]
writable = ["**/*.cfg"]

[detect]
marker = "Game.exe"

[loader]
kind = "generic"
source = "mod:loader"

[[install]]
match = "plugins/**"
target = "Mods/{mod}/"

[[install]]
match = "**"
target = ""
"#;

struct Fixture {
    _tmp: tempfile::TempDir,
    session: Session,
    game_root: PathBuf,
    original: BTreeMap<String, Option<String>>,
}

/// Every file (with contents) and folder under `root`.
fn snapshot(root: &Path) -> BTreeMap<String, Option<String>> {
    let mut out = BTreeMap::new();
    for e in walkdir(root) {
        let rel = e
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let v = if e.is_file() {
            Some(fs::read_to_string(&e).unwrap())
        } else {
            None
        };
        out.insert(rel, v);
    }
    out
}

fn walkdir(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p.clone());
            }
            out.push(p);
        }
    }
    out
}

fn mod_dir(base: &Path, name: &str, files: &[(&str, &str)]) -> PathBuf {
    let d = base.join("src").join(name);
    for (p, text) in files {
        write(&d.join(p), text);
    }
    d
}

fn setup() -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path();
    let session = Session::open(Some(base.join("data"))).unwrap();
    fs::write(def_file(&session, "test-game"), DEF).unwrap();

    let game_root = base.join("game");
    write(&game_root.join("Game.exe"), "exe");
    write(&game_root.join("Data/ui.bundle"), "orig ui");
    write(&game_root.join("Data/level1"), "orig level");
    write(&game_root.join("readme.txt"), "readme");
    session.set_install_path(GAME, &game_root).unwrap();

    let opts = |id: &str| ImportOptions {
        id: Some(id.into()),
        ..Default::default()
    };
    let loader = mod_dir(
        base,
        "loader",
        &[("proxy.dll", "proxy"), ("loader/core.dll", "core")],
    );
    session
        .import(GAME, &loader, opts("loader"), DEFAULT_PROFILE)
        .unwrap();
    let a = mod_dir(
        base,
        "a",
        &[
            ("Data/ui.bundle", "A ui"),
            ("plugins/a.dll", "a"),
            ("config/a.cfg", "a cfg"),
            ("Game.exe", "evil exe"),
        ],
    );
    session
        .import(GAME, &a, opts("mod-a"), DEFAULT_PROFILE)
        .unwrap();
    let b = mod_dir(
        base,
        "b",
        &[
            ("Data/ui.bundle", "B ui"),
            ("Data/level1", "B level"),
            ("New/Deep/b.txt", "b"),
        ],
    );
    session
        .import(GAME, &b, opts("mod-b"), DEFAULT_PROFILE)
        .unwrap();

    let original = snapshot(&game_root);
    Fixture {
        _tmp: tmp,
        session,
        game_root,
        original,
    }
}

fn read(root: &Path, rel: &str) -> String {
    fs::read_to_string(root.join(rel)).unwrap()
}

impl Fixture {
    fn assert_clean(&self) {
        assert_eq!(
            snapshot(&self.game_root),
            self.original,
            "game folder not restored"
        );
        let game = self.session.game_dir(GAME);
        assert!(!game.journal_path().exists(), "journal left behind");
        assert!(!game.backups_dir().exists(), "backups left behind");
        for m in self.session.mods(GAME).unwrap() {
            assert!(
                umm_store::verify_mod(&game, &m, umm_store::Verify::Contents)
                    .unwrap()
                    .is_empty(),
                "store changed: {}",
                m.id
            );
        }
    }

    fn deploy(&self, faults: &mut Faults) -> Result<umm_core::Journal, CoreError> {
        self.session.deploy(GAME, DEFAULT_PROFILE, faults)
    }

    fn revert(&self, faults: &mut Faults) -> Result<Option<umm_core::RevertReport>, CoreError> {
        self.session.revert(GAME, false, faults)
    }
}

#[test]
fn plan_resolves_priority_rules_and_protection() {
    let fx = setup();
    let plan = fx.session.plan(GAME, DEFAULT_PROFILE).unwrap();
    let targets: Vec<(String, String)> = plan
        .files
        .iter()
        .map(|f| (f.target.to_string(), f.owner.clone()))
        .collect();
    let has = |t: &str, o: &str| targets.iter().any(|(a, b)| a == t && b == o);
    assert!(
        has("Data/ui.bundle", "mod-b"),
        "later mod wins: {targets:?}"
    );
    assert!(
        has("Mods/mod-a/a.dll", "mod-a"),
        "install rule applied: {targets:?}"
    );
    assert!(
        has("proxy.dll", "loader"),
        "loader deployed as-is: {targets:?}"
    );
    assert!(has("loader/core.dll", "loader"));
    assert_eq!(plan.conflicts.len(), 1);
    assert_eq!(plan.conflicts[0].overridden, ["mod-a"]);
    assert!(plan
        .skipped
        .iter()
        .any(|s| s.file == "Game.exe" && s.owner == "mod-a"));
}

#[test]
fn the_files_a_deployment_changed_are_listed_while_deployed_and_after() {
    let fx = setup();
    let changes = |max| fx.session.deployment_changes(GAME, max).unwrap();
    assert_eq!(changes(100), None);

    fx.deploy(&mut Faults::none()).unwrap();
    let now = changes(100).unwrap();
    assert!(
        now.starts_with("Files changed by the current deployment (profile \"Default\"): "),
        "{now}"
    );
    assert!(
        now.contains("- replaced Data/ui.bundle (from mod-b)\n"),
        "{now}"
    );
    assert!(
        now.contains("- added Mods/mod-a/a.dll (from mod-a)\n"),
        "{now}"
    );

    // The game changes a mod's file: set aside when restoring, which is listed.
    fs::remove_file(fx.game_root.join("proxy.dll")).unwrap();
    write(&fx.game_root.join("proxy.dll"), "changed");
    fx.revert(&mut Faults::none()).unwrap().unwrap();
    let after = changes(100).unwrap();
    assert!(
        after.starts_with("Files changed by the last deployment, since restored"),
        "{after}"
    );
    assert!(
        after.contains("- replaced Data/ui.bundle (from mod-b)\n"),
        "{after}"
    );
    assert!(
        after.contains("- on restore, quarantined (changed while deployed): proxy.dll"),
        "{after}"
    );
    assert!(changes(2).unwrap().contains("\n- ... and "));
}

#[test]
fn deploy_then_revert_restores_everything() {
    let fx = setup();
    let j = fx.deploy(&mut Faults::none()).unwrap();
    let r = &fx.game_root;
    assert_eq!(read(r, "Data/ui.bundle"), "B ui");
    assert_eq!(read(r, "Data/level1"), "B level");
    assert_eq!(read(r, "Mods/mod-a/a.dll"), "a");
    assert_eq!(read(r, "config/a.cfg"), "a cfg");
    assert_eq!(read(r, "Game.exe"), "exe", "protected file replaced");
    assert!(j.ops.iter().any(|o| matches!(o, umm_deploy::Op::Add { method: umm_deploy::Method::Copy, path, .. } if path.as_str() == "config/a.cfg")));

    // A second deploy is refused while the first is active.
    assert!(matches!(
        fx.deploy(&mut Faults::none()),
        Err(CoreError::Deployed(_))
    ));

    let report = fx.revert(&mut Faults::none()).unwrap().unwrap();
    assert_eq!(report.restored, 2);
    assert!(report.quarantined.is_empty() && report.errors.is_empty());
    fx.assert_clean();
    assert!(
        fx.revert(&mut Faults::none()).unwrap().is_none(),
        "nothing left to revert"
    );
}

#[test]
fn crash_at_every_apply_step_is_recoverable() {
    let fx = setup();
    let mut count = Faults::none();
    fx.deploy(&mut count).unwrap();
    let steps = count.steps();
    fx.revert(&mut Faults::none()).unwrap();
    fx.assert_clean();
    assert!(
        steps > 10,
        "expected a meaningful number of steps, got {steps}"
    );

    for n in 0..steps {
        let err = fx.deploy(&mut Faults::crash_at(n)).unwrap_err();
        assert!(err.is_injected_crash(), "step {n}: unexpected error {err}");
        // Recovery after the "crash", as the launcher would do at startup.
        let results = fx.session.recover_all(false);
        for (_, r) in &results {
            assert!(
                r.is_ok(),
                "step {n}: recovery failed: {:?}",
                r.as_ref().err()
            );
        }
        fx.assert_clean();
    }
}

#[test]
fn crash_at_every_revert_step_is_recoverable() {
    let fx = setup();
    fx.deploy(&mut Faults::none()).unwrap();
    let mut count = Faults::none();
    fx.revert(&mut count).unwrap();
    let steps = count.steps();

    for n in 0..steps {
        fx.deploy(&mut Faults::none()).unwrap();
        let err = fx.revert(&mut Faults::crash_at(n)).unwrap_err();
        assert!(err.is_injected_crash(), "step {n}: unexpected error {err}");
        fx.revert(&mut Faults::none()).unwrap();
        fx.assert_clean();
    }
}

#[test]
fn files_changed_during_play_are_kept_not_lost() {
    let fx = setup();
    fx.deploy(&mut Faults::none()).unwrap();
    // The game rewrites a mod config, and a game update replaces a file a mod also replaced.
    fs::write(fx.game_root.join("config/a.cfg"), "edited by game").unwrap();
    fs::remove_file(fx.game_root.join("Data/level1")).unwrap();
    fs::write(fx.game_root.join("Data/level1"), "patched level").unwrap();

    let report = fx.revert(&mut Faults::none()).unwrap().unwrap();
    // The config is the profile's copy: the game's edit is kept there for next time.
    assert_eq!(report.saved_settings, ["config/a.cfg"]);
    assert!(report.quarantined.is_empty(), "{:?}", report.quarantined);
    assert_eq!(
        read(
            &fx.session.game_dir(GAME).settings_dir(DEFAULT_PROFILE),
            "config/a.cfg"
        ),
        "edited by game"
    );
    assert_eq!(report.kept_game_versions, ["Data/level1"]);
    assert_eq!(
        read(&fx.game_root, "Data/level1"),
        "patched level",
        "game update kept"
    );
    assert_eq!(read(&fx.game_root, "Data/ui.bundle"), "orig ui");
    assert!(!fx.game_root.join("config").exists());

    let q = fx.session.game_dir(GAME).quarantine_dir();
    let stamp = fs::read_dir(&q).unwrap().next().unwrap().unwrap().path();
    assert_eq!(
        read(&stamp, "Data/level1"),
        "orig level",
        "outdated original kept aside"
    );
}

/// What the game makes in the folders UMM created while deployed (as a loader its logs and
/// plugins' configs).
fn play(fx: &Fixture) {
    write(&fx.game_root.join("Mods/mod-a/settings.json"), "{}");
    write(&fx.game_root.join("loader/logs/log.txt"), "log");
    write(&fx.game_root.join("New/cache.bin"), "cache");
}

#[test]
fn files_the_game_made_are_kept_with_the_profile_and_come_back() {
    let fx = setup();
    fx.deploy(&mut Faults::none()).unwrap();
    play(&fx);
    let report = fx.revert(&mut Faults::none()).unwrap().unwrap();
    let mut kept = report.kept_aside.clone();
    kept.sort();
    assert_eq!(
        kept,
        [
            "Mods/mod-a/settings.json",
            "New/cache.bin",
            "loader/logs/log.txt"
        ]
    );
    assert!(report.dirs_left.is_empty(), "{:?}", report.dirs_left);
    // The game folder is as it was; the files are the profile's.
    fx.assert_clean();
    let store = fx.session.game_dir(GAME).kept_dir(DEFAULT_PROFILE);
    assert_eq!(read(&store, "loader/logs/log.txt"), "log");

    // Back with the profile, and the game's changes to them kept in turn.
    fx.deploy(&mut Faults::none()).unwrap();
    assert_eq!(read(&fx.game_root, "Mods/mod-a/settings.json"), "{}");
    assert_eq!(read(&fx.game_root, "loader/logs/log.txt"), "log");
    assert_eq!(read(&fx.game_root, "New/cache.bin"), "cache");
    fs::remove_file(fx.game_root.join("loader/logs/log.txt")).unwrap();
    write(&fx.game_root.join("loader/logs/log.txt"), "log 2");
    fx.revert(&mut Faults::none()).unwrap();
    fx.assert_clean();
    assert_eq!(read(&store, "loader/logs/log.txt"), "log 2");
    assert_eq!(read(&store, "New/cache.bin"), "cache");
}

#[test]
fn a_kept_file_the_game_deleted_is_not_kept() {
    let fx = setup();
    fx.deploy(&mut Faults::none()).unwrap();
    play(&fx);
    fx.revert(&mut Faults::none()).unwrap();
    let store = fx.session.game_dir(GAME).kept_dir(DEFAULT_PROFILE);

    fx.deploy(&mut Faults::none()).unwrap();
    // The game clears its logs.
    fs::remove_dir_all(fx.game_root.join("loader/logs")).unwrap();
    let report = fx.revert(&mut Faults::none()).unwrap().unwrap();
    assert!(report.kept_aside.is_empty(), "{:?}", report.kept_aside);
    fx.assert_clean();
    assert!(!store.join("loader").exists());
    assert_eq!(read(&store, "New/cache.bin"), "cache");

    fx.deploy(&mut Faults::none()).unwrap();
    assert!(!fx.game_root.join("loader/logs").exists());
    fx.revert(&mut Faults::none()).unwrap();
    fx.assert_clean();
}

/// A deploy that fails or is interrupted before the files were put back loses none of them.
#[test]
fn crash_at_every_apply_step_keeps_the_kept_files() {
    let fx = setup();
    fx.deploy(&mut Faults::none()).unwrap();
    play(&fx);
    fx.revert(&mut Faults::none()).unwrap();
    let store = fx.session.game_dir(GAME).kept_dir(DEFAULT_PROFILE);
    let kept = snapshot(&store);
    let mut count = Faults::none();
    fx.deploy(&mut count).unwrap();
    let steps = count.steps();
    fx.revert(&mut Faults::none()).unwrap();

    for n in 0..steps {
        let err = fx.deploy(&mut Faults::crash_at(n)).unwrap_err();
        assert!(err.is_injected_crash(), "step {n}: unexpected error {err}");
        // Interrupted again while recovering, then recovered.
        let _ = fx.revert(&mut Faults::crash_at(2));
        for (_, r) in fx.session.recover_all(false) {
            assert!(r.is_ok(), "step {n}: recovery failed: {:?}", r.err());
        }
        fx.assert_clean();
        assert_eq!(snapshot(&store), kept, "step {n}");
    }
}

#[test]
fn a_mods_file_wins_over_a_kept_one() {
    let fx = setup();
    let store = fx.session.game_dir(GAME).kept_dir(DEFAULT_PROFILE);
    write(&store.join("Mods/mod-a/a.dll"), "stale");
    fx.deploy(&mut Faults::none()).unwrap();
    assert_eq!(read(&fx.game_root, "Mods/mod-a/a.dll"), "a");
    fx.revert(&mut Faults::none()).unwrap();
    fx.assert_clean();
    assert_eq!(read(&store, "Mods/mod-a/a.dll"), "stale");
}

#[test]
fn kept_files_stay_out_of_a_folder_that_is_there_already() {
    let fx = setup();
    let store = fx.session.game_dir(GAME).kept_dir(DEFAULT_PROFILE);
    write(&store.join("New/cache.bin"), "cache");
    // The user made the folder meanwhile: it is not UMM's to fill.
    write(&fx.game_root.join("New/theirs.txt"), "theirs");
    fx.deploy(&mut Faults::none()).unwrap();
    assert!(!fx.game_root.join("New/cache.bin").exists());
    write(&fx.game_root.join("New/Deep/game.txt"), "game");
    let report = fx.revert(&mut Faults::none()).unwrap().unwrap();
    // `New/Deep` was UMM's: what the game made in it is kept.
    assert_eq!(report.kept_aside, ["New/Deep/game.txt"]);
    assert_eq!(read(&fx.game_root, "New/theirs.txt"), "theirs");
    assert_eq!(read(&store, "New/cache.bin"), "cache");
}

#[test]
fn another_profile_does_not_get_them() {
    let fx = setup();
    fx.deploy(&mut Faults::none()).unwrap();
    play(&fx);
    fx.revert(&mut Faults::none()).unwrap();
    fx.session
        .create_profile(GAME, "other", Some(DEFAULT_PROFILE))
        .unwrap();
    fx.session
        .deploy(GAME, "other", &mut Faults::none())
        .unwrap();
    assert!(!fx.game_root.join("loader/logs").exists());
    fx.revert(&mut Faults::none()).unwrap();
    fx.assert_clean();
    // Renamed and deleted with it.
    fx.session
        .rename_profile(GAME, DEFAULT_PROFILE, "first")
        .unwrap();
    let game = fx.session.game_dir(GAME);
    assert_eq!(read(&game.kept_dir("first"), "New/cache.bin"), "cache");
    fx.session.delete_profile(GAME, "first").unwrap();
    assert!(!game.kept_dir("first").exists());
}

#[test]
fn crash_at_every_step_of_keeping_files_aside_is_recoverable() {
    let fx = setup();
    fx.deploy(&mut Faults::none()).unwrap();
    play(&fx);
    let mut count = Faults::none();
    fx.revert(&mut count).unwrap();
    let steps = count.steps();
    let store = fx.session.game_dir(GAME).kept_dir(DEFAULT_PROFILE);

    for n in 0..steps {
        fs::remove_dir_all(&store).unwrap();
        fx.deploy(&mut Faults::none()).unwrap();
        play(&fx);
        let err = fx.revert(&mut Faults::crash_at(n)).unwrap_err();
        assert!(err.is_injected_crash(), "step {n}: unexpected error {err}");
        let report = fx.revert(&mut Faults::none()).unwrap().unwrap();
        assert!(
            report.dirs_left.is_empty(),
            "step {n}: {:?}",
            report.dirs_left
        );
        fx.assert_clean();
        assert_eq!(read(&store, "Mods/mod-a/settings.json"), "{}", "step {n}");
        assert_eq!(read(&store, "loader/logs/log.txt"), "log", "step {n}");
        assert_eq!(read(&store, "New/cache.bin"), "cache", "step {n}");
    }
}

/// A file the game still has open is left, with its folder.
#[cfg(windows)]
#[test]
fn a_file_that_cannot_be_moved_is_left_with_its_folder() {
    use std::os::windows::fs::OpenOptionsExt;
    let fx = setup();
    fx.deploy(&mut Faults::none()).unwrap();
    play(&fx);
    let open = fs::OpenOptions::new()
        .read(true)
        .share_mode(0x1)
        .open(fx.game_root.join("loader/logs/log.txt"))
        .unwrap();
    let report = fx.revert(&mut Faults::none()).unwrap().unwrap();
    drop(open);
    // UMM's folder; `logs` in it is the game's.
    assert_eq!(report.dirs_left, ["loader"]);
    assert_eq!(report.kept_aside.len(), 2, "{:?}", report.kept_aside);
    assert_eq!(read(&fx.game_root, "loader/logs/log.txt"), "log");
    assert!(!fx.game_root.join("New").exists());
}

#[test]
fn failed_apply_rolls_back_immediately() {
    let fx = setup();
    // A folder where a mod wants a file: prepare catches this before any change.
    fs::create_dir_all(fx.game_root.join("New/Deep/b.txt")).unwrap();
    let before = snapshot(&fx.game_root);
    let err = fx.deploy(&mut Faults::none()).unwrap_err();
    assert!(
        matches!(err, CoreError::Deploy(DeployError::TargetIsDir(_))),
        "{err}"
    );
    assert_eq!(snapshot(&fx.game_root), before);
    assert!(!fx.session.game_dir(GAME).journal_path().exists());
}

#[test]
fn uninstalling_the_game_never_touches_mods() {
    let fx = setup();
    let mods_before: Vec<String> = fx
        .session
        .mods(GAME)
        .unwrap()
        .into_iter()
        .map(|m| m.id)
        .collect();

    // Uninstalled while deployed: recovery refuses to guess...
    fx.deploy(&mut Faults::none()).unwrap();
    fs::remove_dir_all(&fx.game_root).unwrap();
    let err = fx.revert(&mut Faults::none()).unwrap_err();
    assert!(
        matches!(err, CoreError::Deploy(DeployError::GameRootMissing(_))),
        "{err}"
    );
    assert!(fx.session.game_dir(GAME).journal_path().exists());

    // ...until told to discard the deployment. Mods and profiles survive either way.
    fx.session.revert(GAME, true, &mut Faults::none()).unwrap();
    assert!(!fx.session.game_dir(GAME).journal_path().exists());
    let mods_after: Vec<String> = fx
        .session
        .mods(GAME)
        .unwrap()
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(mods_before, mods_after);
    assert_eq!(
        fx.session
            .profile(GAME, DEFAULT_PROFILE)
            .unwrap()
            .mods
            .len(),
        3
    );

    let findings = fx.session.doctor(GAME, umm_core::Verify::Sizes).unwrap();
    assert!(
        findings
            .iter()
            .any(|f| f.message.contains("uninstalled?")
                && f.fix == Some(umm_core::Fix::SetGameFolder)),
        "{findings:?}"
    );

    // Explicit deletion is the only way the data goes away.
    fx.session.delete_game_data(GAME).unwrap();
    assert!(fx.session.mods(GAME).unwrap().is_empty());
    assert!(fx.session.def(GAME).is_err(), "the game leaves UMM too");
    assert!(fx.session.status().unwrap().is_empty());
}

#[test]
fn doctor_is_clean_after_a_round_trip() {
    let fx = setup();
    fx.deploy(&mut Faults::none()).unwrap();
    // While deployed, it says so, and that restoring the folder fixes it.
    let findings = fx.session.doctor(GAME, umm_core::Verify::Sizes).unwrap();
    assert!(
        findings.iter().any(|f| f.level == umm_core::Level::Warn
            && f.message.contains("Mods deployed")
            && f.fix == Some(umm_core::Fix::Revert)),
        "{findings:?}"
    );
    fx.revert(&mut Faults::none()).unwrap();
    let findings = fx.session.doctor(GAME, umm_core::Verify::Contents).unwrap();
    let bad: Vec<_> = findings
        .iter()
        .filter(|f| f.level >= umm_core::Level::Warn)
        .collect();
    assert!(bad.is_empty(), "{bad:?}");
}
