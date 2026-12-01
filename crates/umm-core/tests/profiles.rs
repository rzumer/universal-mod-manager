//! Profiles: the Default profile can be deleted like any other while the game has another,
//! and profiles can be renamed with what UMM keeps for them.

use std::fs;
use umm_core::{Session, DEFAULT_PROFILE};

mod common;
use common::{def_file, write};

const GAME: &str = "test-game";

fn session() -> (tempfile::TempDir, Session) {
    let tmp = tempfile::tempdir().unwrap();
    let s = Session::open(Some(tmp.path().join("data"))).unwrap();
    let root = tmp.path().join("game");
    write(&root.join("Game.exe"), "exe");
    fs::write(
        def_file(&s, GAME),
        "schema = 1\nname = \"Test Game\"\n[detect]\nmarker = \"Game.exe\"\n\
         [[install]]\nmatch = \"**\"\ntarget = \"\"\n",
    )
    .unwrap();
    s.set_install_path(GAME, &root).unwrap();
    (tmp, s)
}

#[test]
fn the_default_profile_can_go_while_another_stays() {
    let (_tmp, s) = session();
    // A new game has Default, before anything is saved; its only profile stays.
    assert_eq!(s.profiles(GAME), [DEFAULT_PROFILE]);
    assert!(s.delete_profile(GAME, DEFAULT_PROFILE).is_err());

    // Another profile keeps Default, saved as it was.
    s.create_profile(GAME, "Other", None).unwrap();
    assert_eq!(s.profiles(GAME), [DEFAULT_PROFILE, "Other"]);

    s.delete_profile(GAME, DEFAULT_PROFILE).unwrap();
    assert_eq!(s.profiles(GAME), ["Other"]);
    assert_eq!(s.main_profile(GAME), "Other");
    assert!(s.profile(GAME, DEFAULT_PROFILE).is_err());
    let err = s.delete_profile(GAME, "Other").unwrap_err();
    assert!(err.to_string().contains("only profile"), "{err}");

    // A profile named Default again is an ordinary one.
    s.create_profile(GAME, DEFAULT_PROFILE, Some("Other"))
        .unwrap();
    assert_eq!(s.profiles(GAME), [DEFAULT_PROFILE, "Other"]);
    assert_eq!(s.main_profile(GAME), DEFAULT_PROFILE);
}

#[test]
fn a_renamed_profile_keeps_its_configs_and_settings() {
    let (_tmp, s) = session();
    s.create_profile(GAME, "Modded", None).unwrap();
    let game = s.data().game(GAME);
    write(&game.runtime_dir("Modded").join("config/a.cfg"), "a = 1");
    write(&game.settings_dir("Modded").join("mod.ini"), "x=1");

    let p = s.rename_profile(GAME, "Modded", "Hardcore").unwrap();
    assert_eq!(p.name, "Hardcore");
    assert_eq!(s.profiles(GAME), [DEFAULT_PROFILE, "Hardcore"]);
    assert_eq!(s.profile(GAME, "Hardcore").unwrap().name, "Hardcore");
    assert!(s.profile(GAME, "Modded").is_err());
    assert_eq!(
        fs::read_to_string(game.runtime_dir("Hardcore").join("config/a.cfg")).unwrap(),
        "a = 1"
    );
    assert!(game.settings_dir("Hardcore").join("mod.ini").is_file());
    assert!(!game.runtime_dir("Modded").exists());

    // Another profile's name is refused, whatever its case; its own case may change.
    assert!(s.rename_profile(GAME, "Hardcore", "default").is_err());
    assert!(s.rename_profile(GAME, "Hardcore", "  ").is_err());
    assert!(s.rename_profile(GAME, "Hardcore", "a/b").is_err());
    s.rename_profile(GAME, "Hardcore", "hardcore").unwrap();
    assert_eq!(s.profiles(GAME), [DEFAULT_PROFILE, "hardcore"]);
    assert!(game.runtime_dir("hardcore").join("config/a.cfg").is_file());

    // Default, never saved, can be renamed too.
    let (_tmp2, s2) = session();
    s2.rename_profile(GAME, DEFAULT_PROFILE, "Main").unwrap();
    assert_eq!(s2.profiles(GAME), ["Main"]);
}
