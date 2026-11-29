//! Elden Ring with me3: the game added from its folder is set up for me3, mods go to the
//! profile's runtime folder (loose files to its package, DLLs to a folder each), and the
//! profile UMM writes there names them. The game folder is left alone.

use std::path::Path;
use umm_core::{Faults, ImportOptions, LoaderSetup, Session, DEFAULT_PROFILE};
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
fn me3_runs_the_profiles_mods_from_its_runtime_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("ELDEN RING");
    write(&root.join("Game/eldenring.exe"), "game");
    write(&root.join("Game/start_protected_game.exe"), "eac");
    write(&root.join("Game/regulation.bin"), "game's");
    let s = Session::open(Some(tmp.path().join("data"))).unwrap();
    let found = inspect_folder(&root);
    let d = s
        .add_manual_game(&root, "Elden Ring", &found.exe, None)
        .unwrap();
    assert_eq!(d.def.launch.as_ref().unwrap().exe, "Game/eldenring.exe");
    assert!(d.notes.iter().any(|n| n.key == "me3"));
    let game = d.def.id.clone();
    let def = s.game_def(&game).unwrap();
    assert_eq!(def.loader.as_ref().map(|l| l.kind.as_str()), Some("me3"));
    assert_eq!(def.setup(), Some(LoaderSetup::Generic));
    assert_eq!(def.setup_label(), "me3");

    // A mod made for Mod Engine 2, which came with it.
    import(
        &s,
        &game,
        tmp.path(),
        "overhaul",
        &[
            "Overhaul v2/mod/regulation.bin",
            "Overhaul v2/mod/parts/wp_a_0100.partsbnd.dcx",
            "Overhaul v2/modengine2_launcher.exe",
            "Overhaul v2/config_eldenring.toml",
            "Overhaul v2/modengine2/bin/modengine2.dll",
        ],
    );
    // Loose files laid out as the game's data.
    import(
        &s,
        &game,
        tmp.path(),
        "texture",
        &["Better Map/menu/02_200_worldmap.tpf.dcx"],
    );
    // A DLL mod, with its settings.
    import(
        &s,
        &game,
        tmp.path(),
        "fps",
        &["Unlock FPS/UnlockFPS.dll", "Unlock FPS/UnlockFPS.ini"],
    );

    // Without me3, nothing is deployed.
    std::env::set_var("UMM_ME3", tmp.path().join("none/me3.exe"));
    let err = s
        .deploy(&game, DEFAULT_PROFILE, &mut Faults::none())
        .unwrap_err();
    assert!(err.to_string().contains("me3 is not installed"), "{err}");

    write(&tmp.path().join("me3/me3.exe"), "me3");
    std::env::set_var("UMM_ME3", tmp.path().join("me3/me3.exe"));
    s.deploy(&game, DEFAULT_PROFILE, &mut Faults::none())
        .unwrap();
    // The game folder as it was.
    let mut in_game: Vec<_> = walk(&root);
    in_game.sort();
    assert_eq!(
        in_game,
        [
            "Game/eldenring.exe",
            "Game/regulation.bin",
            "Game/start_protected_game.exe"
        ]
    );
    let rt = s.game_dir(&game).runtime_dir(DEFAULT_PROFILE);
    for there in [
        "mod/regulation.bin",
        "mod/parts/wp_a_0100.partsbnd.dcx",
        "mod/menu/02_200_worldmap.tpf.dcx",
        "natives/fps/UnlockFPS.dll",
        "natives/fps/UnlockFPS.ini",
    ] {
        assert!(rt.join(there).is_file(), "{there}: {:?}", walk(&rt));
    }
    let profile: toml::Table = std::fs::read_to_string(rt.join("umm.me3"))
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(profile["profileVersion"].as_str(), Some("v1"));
    assert_eq!(profile["supports"][0]["game"].as_str(), Some("eldenring"));
    assert_eq!(profile["packages"][0]["path"].as_str(), Some("mod"));
    // Mod Engine 2's own DLL left out.
    let natives: Vec<_> = profile["natives"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["path"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(natives, ["natives/fps/UnlockFPS.dll"]);

    s.revert(&game, false, &mut Faults::none()).unwrap();
}

fn walk(dir: &Path) -> Vec<String> {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .map(|e| {
            e.path()
                .strip_prefix(dir)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect()
}
