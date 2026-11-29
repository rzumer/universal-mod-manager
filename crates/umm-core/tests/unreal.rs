//! Unreal games without a mod loader of UMM's: paks, Blueprint mods (`LogicMods/`) and the
//! loaders imported as mods (UE4SS 3 or 2, Interpose) where each is read, UE4SS's mods
//! turned on with an `enabled.txt`, and a warning with both loaders on. The game is laid out
//! as Escape the Backrooms, whose mods use either loader.

use std::path::Path;
use umm_core::{Faults, ImportOptions, Level, Session, DEFAULT_PROFILE};

mod common;
use common::write;

const GAME: &str = "escape-the-backrooms";
const BIN: &str = "EscapeTheBackrooms/Binaries/Win64";
const PAKS: &str = "EscapeTheBackrooms/Content/Paks";

/// The game's folder as Steam installs it, added to UMM from there.
fn game(tmp: &Path) -> (Session, std::path::PathBuf) {
    let root = tmp.join("game");
    write(&root.join("Backrooms.exe"), "bootstrap");
    write(&root.join("Engine/Binaries/ThirdParty/x.dll"), "x");
    write(
        &root.join(format!("{BIN}/Backrooms-Win64-Shipping.exe")),
        "game",
    );
    write(
        &root.join(format!("{PAKS}/Backrooms-WindowsNoEditor.pak")),
        "game",
    );
    let s = Session::open(Some(tmp.join("data"))).unwrap();
    let draft = s
        .add_manual_game(&root, "Escape the Backrooms", "Backrooms.exe", None)
        .unwrap();
    assert_eq!(draft.def.id, GAME);
    assert!(draft.notes.iter().any(|n| n.key == "unreal"));
    (s, root)
}

fn import(s: &Session, tmp: &Path, id: &str, files: &[(&str, &str)]) {
    let src = tmp.join("src").join(id);
    for (rel, body) in files {
        write(&src.join(rel), body);
    }
    s.import(
        GAME,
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

fn deployed(root: &Path, rel: &str) -> bool {
    root.join(rel).is_file()
}

#[test]
fn interpose_ue4ss_and_their_mods_go_where_each_reads_them() {
    let tmp = tempfile::tempdir().unwrap();
    let (s, root) = game(tmp.path());

    import(
        &s,
        tmp.path(),
        "interpose",
        &[("Interpose_P.pak", "interpose")],
    );
    import(
        &s,
        tmp.path(),
        "bigger",
        &[("BiggerBackrooms_P.pak", "bigger")],
    );
    import(
        &s,
        tmp.path(),
        "logic",
        &[("Thing/LogicMods/Thing.pak", "bp")],
    );
    // UE4SS 3: its proxy beside the exe, the rest in `ue4ss/`, with the mods it comes with.
    import(
        &s,
        tmp.path(),
        "ue4ss",
        &[
            ("dwmapi.dll", "proxy"),
            ("ue4ss/UE4SS.dll", "ue4ss"),
            ("ue4ss/UE4SS-settings.ini", "[General]"),
            ("ue4ss/Mods/mods.txt", "BPModLoaderMod : 1"),
            ("ue4ss/Mods/BPModLoaderMod/Scripts/main.lua", "--"),
        ],
    );
    import(
        &s,
        tmp.path(),
        "lua",
        &[("Lua Mod/Scripts/main.lua", "-- lua")],
    );

    // Both loaders on, with a Blueprint mod: it may load twice.
    let findings = s.doctor(GAME, umm_core::Verify::Sizes).unwrap();
    assert!(
        findings
            .iter()
            .any(|f| f.level == Level::Warn && f.message.contains("UE4SS and Interpose both on")),
        "{findings:?}"
    );

    s.deploy(GAME, DEFAULT_PROFILE, &mut Faults::none())
        .unwrap();
    for rel in [
        format!("{PAKS}/interpose_mods/Interpose_P.pak"),
        format!("{PAKS}/~mods/BiggerBackrooms_P.pak"),
        format!("{PAKS}/LogicMods/Thing.pak"),
        format!("{BIN}/dwmapi.dll"),
        format!("{BIN}/ue4ss/UE4SS.dll"),
        format!("{BIN}/ue4ss/Mods/mods.txt"),
        format!("{BIN}/ue4ss/Mods/BPModLoaderMod/Scripts/main.lua"),
        format!("{BIN}/ue4ss/Mods/lua/Scripts/main.lua"),
        // Turned on by UMM; UE4SS's own mods are left to its mods.txt.
        format!("{BIN}/ue4ss/Mods/lua/enabled.txt"),
    ] {
        assert!(deployed(&root, &rel), "{rel}");
    }
    assert!(!deployed(&root, &format!("{PAKS}/~mods/Interpose_P.pak")));
    assert!(!deployed(
        &root,
        &format!("{BIN}/ue4ss/Mods/BPModLoaderMod/enabled.txt")
    ));

    s.revert(GAME, false, &mut Faults::none()).unwrap();
    assert!(!deployed(
        &root,
        &format!("{BIN}/ue4ss/Mods/lua/enabled.txt")
    ));
    assert!(!deployed(&root, &format!("{BIN}/dwmapi.dll")));
}

#[test]
fn an_older_ue4ss_beside_the_exe_gets_its_mods_there() {
    let tmp = tempfile::tempdir().unwrap();
    let (s, root) = game(tmp.path());
    // UE4SS 2: everything beside the exe, `Mods/` too.
    import(
        &s,
        tmp.path(),
        "ue4ss",
        &[
            ("dwmapi.dll", "proxy"),
            ("UE4SS.dll", "ue4ss"),
            ("UE4SS-settings.ini", "[General]"),
            ("Mods/mods.txt", "Keybinds : 1"),
        ],
    );
    import(
        &s,
        tmp.path(),
        "lua",
        &[("Scripts/main.lua", "-- lua"), ("enabled.txt", "")],
    );
    let findings = s.doctor(GAME, umm_core::Verify::Sizes).unwrap();
    assert!(!findings.iter().any(|f| f.message.contains("Interpose")));

    s.deploy(GAME, DEFAULT_PROFILE, &mut Faults::none())
        .unwrap();
    for rel in [
        format!("{BIN}/UE4SS.dll"),
        format!("{BIN}/Mods/mods.txt"),
        format!("{BIN}/Mods/lua/Scripts/main.lua"),
        // Its own.
        format!("{BIN}/Mods/lua/enabled.txt"),
    ] {
        assert!(deployed(&root, &rel), "{rel}");
    }
    assert!(!root.join(format!("{BIN}/ue4ss")).exists());
    s.revert(GAME, false, &mut Faults::none()).unwrap();
}
