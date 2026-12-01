//! Cyberpunk 2077 and The Witcher 3, added from their folders: mods laid out from the game
//! folder keep their paths, and what comes loose goes where each game reads it.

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
fn cyberpunk_mods_go_where_the_game_reads_them() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("game");
    write(&root.join("bin/x64/Cyberpunk2077.exe"), "game");
    write(&root.join("archive/pc/content/basegame.archive"), "game");
    let s = Session::open(Some(tmp.path().join("data"))).unwrap();
    let d = s
        .add_manual_game(&root, "Cyberpunk 2077", &inspect_folder(&root).exe, None)
        .unwrap();
    assert_eq!(
        d.def.launch.as_ref().unwrap().exe,
        "bin/x64/Cyberpunk2077.exe"
    );
    let game = d.def.id.clone();
    assert!(d.notes.iter().any(|n| n.key == "cyberpunk"));
    assert_eq!(d.def.setup_label(), umm_gamedef::BUILT_IN_MODS);

    import(
        &s,
        &game,
        tmp.path(),
        "loose",
        &[
            "Cool Jacket/CoolJacket.archive",
            "Cool Jacket/CoolJacket.xl",
        ],
    );
    import(
        &s,
        &game,
        tmp.path(),
        "laid-out",
        &[
            "bin/x64/plugins/cyber_engine_tweaks/mods/Fly/init.lua",
            "r6/scripts/Fly/fly.reds",
        ],
    );
    import(&s, &game, tmp.path(), "script", &["better.reds"]);

    s.deploy(&game, DEFAULT_PROFILE, &mut Faults::none())
        .unwrap();
    for rel in [
        "archive/pc/mod/CoolJacket.archive",
        "archive/pc/mod/CoolJacket.xl",
        "bin/x64/plugins/cyber_engine_tweaks/mods/Fly/init.lua",
        "r6/scripts/Fly/fly.reds",
        "r6/scripts/script/better.reds",
    ] {
        assert!(root.join(rel).is_file(), "{rel}");
    }
    s.revert(&game, false, &mut Faults::none()).unwrap();
    assert!(!root.join("archive/pc/mod").exists());
}

#[test]
fn witcher_mods_keep_their_own_folder_in_mods() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("game");
    write(&root.join("bin/x64/witcher3.exe"), "game");
    write(&root.join("content/content0/blob0.bundle"), "game");
    let s = Session::open(Some(tmp.path().join("data"))).unwrap();
    let d = s
        .add_manual_game(&root, "The Witcher 3", &inspect_folder(&root).exe, None)
        .unwrap();
    let game = d.def.id.clone();
    assert!(d.notes.iter().any(|n| n.key == "witcher3"));
    assert_eq!(d.def.setup_label(), umm_gamedef::BUILT_IN_MODS);

    // A wrapper folder, then the mod's own: only the wrapper goes.
    import(
        &s,
        &game,
        tmp.path(),
        "hd",
        &[
            "HD Reworked 12.0/modHDReworked/content/blob0.bundle",
            "HD Reworked 12.0/readme.txt",
        ],
    );
    import(
        &s,
        &game,
        tmp.path(),
        "laid-out",
        &[
            "mods/modMap/content/scripts/map.ws",
            "dlc/dlcMap/content/x.bundle",
        ],
    );
    import(
        &s,
        &game,
        tmp.path(),
        "dlc",
        &["dlcArmor/content/armor.bundle"],
    );

    s.deploy(&game, DEFAULT_PROFILE, &mut Faults::none())
        .unwrap();
    for rel in [
        "mods/modHDReworked/content/blob0.bundle",
        "mods/modMap/content/scripts/map.ws",
        "dlc/dlcMap/content/x.bundle",
        "dlc/dlcArmor/content/armor.bundle",
    ] {
        assert!(root.join(rel).is_file(), "{rel}");
    }
    // The game's own content is untouched.
    assert!(!root.join("content/blob0.bundle").exists());
    s.revert(&game, false, &mut Faults::none()).unwrap();
}
