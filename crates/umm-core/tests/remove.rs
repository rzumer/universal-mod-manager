//! Removing a mod from a profile: it is deleted from UMM when no other profile has it.

use std::fs;
use umm_core::{ImportOptions, Session, DEFAULT_PROFILE};
use umm_store::ProfileEntry;

mod common;
use common::{def_file, write};

const GAME: &str = "test-game";

#[test]
fn removing_a_mod_no_other_profile_has_deletes_it() {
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
    for name in ["shared", "alone"] {
        let dir = tmp.path().join(name);
        write(&dir.join(format!("{name}.txt")), name);
        s.import(GAME, &dir, ImportOptions::default(), DEFAULT_PROFILE)
            .unwrap();
    }
    s.create_profile(GAME, "Other", Some(DEFAULT_PROFILE))
        .unwrap();
    let mut other = s.profile(GAME, "Other").unwrap();
    other.mods.retain(|m| m.id == "shared");
    // A Steam Workshop item is only ever in the profile, never stored.
    other.mods.push(ProfileEntry {
        id: "workshop:123".into(),
        enabled: true,
        version: None,
        app: None,
    });
    s.save_profile(GAME, &other).unwrap();
    let in_profiles = s.mod_profiles(GAME).unwrap();
    assert_eq!(in_profiles["shared"], [DEFAULT_PROFILE, "Other"]);
    assert_eq!(in_profiles["alone"], [DEFAULT_PROFILE]);

    let stored = |s: &Session| {
        let mut ids: Vec<String> = s.mods(GAME).unwrap().into_iter().map(|m| m.id).collect();
        ids.sort();
        ids
    };
    let ids = |s: &Session, p: &str| -> Vec<String> {
        s.profile(GAME, p)
            .unwrap()
            .mods
            .into_iter()
            .map(|m| m.id)
            .collect()
    };

    // Another profile has it: it only leaves this one.
    assert!(!s
        .remove_from_profile(GAME, DEFAULT_PROFILE, "shared")
        .unwrap());
    assert_eq!(stored(&s), ["alone", "shared"]);
    assert_eq!(ids(&s, DEFAULT_PROFILE), ["alone"]);
    assert_eq!(ids(&s, "Other"), ["shared", "workshop:123"]);

    // No other profile has it: deleted.
    assert!(s
        .remove_from_profile(GAME, DEFAULT_PROFILE, "alone")
        .unwrap());
    assert_eq!(stored(&s), ["shared"]);
    assert!(ids(&s, DEFAULT_PROFILE).is_empty());

    // The last profile to have it deletes it too; a Workshop item only leaves the profile.
    assert!(s.remove_from_profile(GAME, "Other", "shared").unwrap());
    assert!(stored(&s).is_empty());
    assert!(!s
        .remove_from_profile(GAME, "Other", "workshop:123")
        .unwrap());
    assert!(ids(&s, "Other").is_empty());
}

#[test]
fn deleting_a_profile_deletes_the_mods_no_other_profile_has() {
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
    s.create_profile(GAME, "Other", None).unwrap();
    let import = |name: &str, profile: &str| {
        let dir = tmp.path().join(name);
        write(&dir.join(format!("{name}.txt")), name);
        s.import(GAME, &dir, ImportOptions::default(), profile)
            .unwrap();
    };
    import("shared", DEFAULT_PROFILE);
    import("alone", "Other");
    let mut other = s.profile(GAME, "Other").unwrap();
    other.mods.push(ProfileEntry {
        id: "shared".into(),
        enabled: true,
        version: None,
        app: None,
    });
    other.mods.push(ProfileEntry {
        id: "workshop:123".into(),
        enabled: true,
        version: None,
        app: None,
    });
    s.save_profile(GAME, &other).unwrap();
    assert_eq!(s.mods_only_in(GAME, "Other").unwrap(), ["alone"]);

    // Only the mod no other profile has goes; the one Default has stays, in Default.
    assert_eq!(s.delete_profile(GAME, "Other").unwrap(), ["alone"]);
    let stored: Vec<String> = s.mods(GAME).unwrap().into_iter().map(|m| m.id).collect();
    assert_eq!(stored, ["shared"]);
    assert_eq!(s.profiles(GAME), [DEFAULT_PROFILE]);
    assert_eq!(s.mod_profiles(GAME).unwrap()["shared"], [DEFAULT_PROFILE]);
}
