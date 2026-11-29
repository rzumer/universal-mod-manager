//! A mod's settings file that goes in the game folder (a game without a mod loader): listed in
//! the Configs tab, kept per profile, and the game's edits to it saved into the profile's copy
//! when mods are restored, rather than set aside. The mod's own copy is never changed.

use umm_core::{Faults, ImportOptions, LoaderSetup, Session, Verify, DEFAULT_PROFILE};
use umm_gamedef::steam::inspect_folder;

mod common;
use common::write;

const SETTINGS: &str = "CommunityPatch/patch-settings.ini";
const LISTED: &str = "@game/CommunityPatch/patch-settings.ini";

#[test]
fn a_mods_settings_in_the_game_folder_are_kept_per_profile() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("game");
    write(&root.join("Game.exe"), "game");
    let s = Session::open(Some(tmp.path().join("data"))).unwrap();
    let found = inspect_folder(&root);
    let game = s
        .add_manual_game(&root, "Game", &found.exe, Some(LoaderSetup::Generic))
        .unwrap()
        .def
        .id;

    let src = tmp.path().join("patch");
    write(&src.join("Patch.dll"), "dll");
    write(&src.join(SETTINGS), "[Patch]\ncheck_for_updates=true\n");
    write(&src.join("manifest.json"), "{}");
    s.import(
        &game,
        &src,
        ImportOptions {
            id: Some("patch".into()),
            ..Default::default()
        },
        DEFAULT_PROFILE,
    )
    .unwrap();

    // Listed in the Configs tab, the manifest not.
    let files = s.config_files(&game, DEFAULT_PROFILE).unwrap();
    let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, [LISTED]);
    assert_eq!(files[0].owner.as_deref(), Some("patch"));

    // The game edits it while deployed: kept for the profile, nothing set aside.
    s.deploy(&game, DEFAULT_PROFILE, &mut Faults::none())
        .unwrap();
    let read = |rel: &str| std::fs::read_to_string(root.join(rel)).unwrap();
    assert_eq!(read(SETTINGS), "[Patch]\ncheck_for_updates=true\n");
    write(&root.join(SETTINGS), "[Patch]\ncheck_for_updates=false\n");
    let report = s
        .revert(&game, false, &mut Faults::none())
        .unwrap()
        .unwrap();
    assert_eq!(report.saved_settings, [SETTINGS]);
    assert!(report.quarantined.is_empty(), "{:?}", report.quarantined);
    assert!(!root.join(SETTINGS).exists());
    let view = s.read_config(&game, DEFAULT_PROFILE, LISTED).unwrap();
    assert_eq!(view.text, "[Patch]\ncheck_for_updates=false\n");
    // The mod as imported.
    let meta = s
        .mods(&game)
        .unwrap()
        .into_iter()
        .find(|m| m.id == "patch")
        .unwrap();
    assert!(
        umm_store::verify_mod(&s.game_dir(&game), &meta, Verify::Contents)
            .unwrap()
            .is_empty()
    );

    // The next launch places the edited one; an edit in UMM too.
    s.deploy(&game, DEFAULT_PROFILE, &mut Faults::none())
        .unwrap();
    assert_eq!(read(SETTINGS), "[Patch]\ncheck_for_updates=false\n");
    s.revert(&game, false, &mut Faults::none()).unwrap();
    s.set_config_text(
        &game,
        DEFAULT_PROFILE,
        LISTED,
        "[Patch]\nauto_update=false\n",
    )
    .unwrap();
    s.deploy(&game, DEFAULT_PROFILE, &mut Faults::none())
        .unwrap();
    assert_eq!(read(SETTINGS), "[Patch]\nauto_update=false\n");
    s.revert(&game, false, &mut Faults::none()).unwrap();

    // Another profile starts from the mod's own.
    s.create_profile(&game, "Other", Some(DEFAULT_PROFILE))
        .unwrap();
    s.deploy(&game, "Other", &mut Faults::none()).unwrap();
    assert_eq!(read(SETTINGS), "[Patch]\ncheck_for_updates=true\n");
    s.revert(&game, false, &mut Faults::none()).unwrap();
    assert!(!root.join("CommunityPatch").exists());
}
