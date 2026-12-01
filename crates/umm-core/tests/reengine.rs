//! An RE Engine game (Monster Hunter Rise) added from its folder: REFramework's zip imported
//! as a mod puts only its dinput8.dll in the game folder, Fluffy Mod Manager mods' natives/
//! keep their paths, and loose Lua scripts go to reframework/autorun/.

use std::path::Path;
use umm_core::{Faults, ImportOptions, Session, DEFAULT_PROFILE};
use umm_gamedef::steam::inspect_folder;

mod common;
use common::write;

fn import(s: &Session, game: &str, tmp: &Path, id: &str, files: &[&str]) {
    let src = tmp.join("src").join(id);
    for rel in files {
        write(&src.join(rel), rel.as_bytes());
    }
    s.import(
        game,
        &src,
        ImportOptions {
            id: Some(id.into()),
            unwrap: true,
            ..Default::default()
        },
        DEFAULT_PROFILE,
    )
    .unwrap();
}

#[test]
fn reframework_and_its_mods_go_where_the_game_reads_them() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("game");
    write(&root.join("MonsterHunterRise.exe"), "game");
    write(&root.join("re_chunk_000.pak"), "data");
    let s = Session::open(Some(tmp.path().join("data"))).unwrap();
    let found = inspect_folder(&root);
    let d = s
        .add_manual_game(&root, "Monster Hunter Rise", &found.exe, None)
        .unwrap();
    assert_eq!(d.def.launch.as_ref().unwrap().exe, "MonsterHunterRise.exe");
    assert!(d.notes.iter().any(|n| n.key == "reframework"));
    assert_eq!(d.def.setup_label(), "REFramework with your own pack");
    let help = s.loader_choice(&d.def.id).unwrap().own_help.unwrap();
    assert!(help.starts_with("REFramework loads the scripts"), "{help}");
    let game = d.def.id.clone();

    // REFramework's zip: its proxy and the VR runtimes to leave out.
    import(
        &s,
        &game,
        tmp.path(),
        "reframework",
        &["dinput8.dll", "openvr_api.dll", "openxr_loader.dll"],
    );
    // A Fluffy Mod Manager mod: its own folder, description and picture around natives/.
    import(
        &s,
        &game,
        tmp.path(),
        "armor",
        &[
            "Cool Armor/modinfo.ini",
            "Cool Armor/screenshot.png",
            "Cool Armor/natives/STM/player/mod/armor.mesh.2109148288",
        ],
    );
    // A script mod, with and without REFramework's folders around it.
    import(
        &s,
        &game,
        tmp.path(),
        "script",
        &["Better HUD/better_hud.lua"],
    );
    import(
        &s,
        &game,
        tmp.path(),
        "laid-out",
        &["Skip Intro/reframework/autorun/skip_intro.lua"],
    );

    s.deploy(&game, DEFAULT_PROFILE, &mut Faults::none())
        .unwrap();
    for there in [
        "dinput8.dll",
        "natives/STM/player/mod/armor.mesh.2109148288",
        "reframework/autorun/better_hud.lua",
        "reframework/autorun/skip_intro.lua",
    ] {
        assert!(root.join(there).is_file(), "{there}");
    }
    for gone in [
        "openvr_api.dll",
        "openxr_loader.dll",
        "modinfo.ini",
        "screenshot.png",
        "Cool Armor",
    ] {
        assert!(!root.join(gone).exists(), "{gone}");
    }

    s.revert(&game, false, &mut Faults::none()).unwrap();
    for gone in ["dinput8.dll", "natives", "reframework"] {
        assert!(!root.join(gone).exists(), "{gone}");
    }
}
