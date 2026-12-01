//! Stardew Valley with SMAPI: the game added from its folder is set up for SMAPI, SMAPI's
//! installer imported as a mod puts SMAPI's files in the game folder while deployed, and mods
//! go to the profile's runtime folder, which SMAPI is pointed at.

use std::path::Path;
use umm_core::{Faults, ImportOptions, LoaderSetup, Session, DEFAULT_PROFILE};

mod common;
use common::{write, zip_of};

const GAME: &str = "stardew-valley";

fn import(s: &Session, tmp: &Path, id: &str, files: &[(&str, Vec<u8>)]) {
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

/// SMAPI's installer as downloaded: its scripts, and a bundle for each system.
fn installer() -> Vec<(&'static str, Vec<u8>)> {
    let bundle = |exe: &str| {
        zip_of::<&[u8]>(&[
            (exe, b"smapi"),
            ("StardewModdingAPI.dll", b"smapi dll"),
            ("smapi-internal/config.json", b"{}"),
            (
                "Mods/ConsoleCommands/manifest.json",
                b"{\"UniqueID\": \"SMAPI.ConsoleCommands\"}",
            ),
            ("unix-launcher.sh", b"#!/bin/sh"),
        ])
    };
    vec![
        (
            "SMAPI 4.1.10 installer/install on Windows.bat",
            b"@echo off".to_vec(),
        ),
        ("SMAPI 4.1.10 installer/README.txt", b"read me".to_vec()),
        (
            "SMAPI 4.1.10 installer/internal/windows/install.dat",
            bundle("StardewModdingAPI.exe"),
        ),
        (
            "SMAPI 4.1.10 installer/internal/linux/install.dat",
            bundle("StardewModdingAPI"),
        ),
    ]
}

#[test]
fn smapi_from_its_installer_runs_the_profiles_mods() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("game");
    write(&root.join("Stardew Valley.exe"), "game");
    write(&root.join("Stardew Valley.dll"), "game");
    write(&root.join("Stardew Valley.deps.json"), "{\"deps\": 1}");
    write(&root.join("Content/XACT/x.xwb"), "content");
    let s = Session::open(Some(tmp.path().join("data"))).unwrap();
    let draft = s
        .add_manual_game(&root, "Stardew Valley", "Stardew Valley.exe", None)
        .unwrap();
    assert_eq!(draft.def.id, GAME);
    assert!(draft.notes.iter().any(|n| n.key == "smapi"));
    let def = s.game_def(GAME).unwrap();
    assert_eq!(def.loader.as_ref().map(|l| l.kind.as_str()), Some("smapi"));
    assert_eq!(def.setup(), Some(LoaderSetup::Generic));
    assert_eq!(def.setup_label(), "SMAPI with your own pack");
    let help = s.loader_choice(GAME).unwrap().own_help.unwrap();
    assert!(help.starts_with("SMAPI loads the mods"), "{help}");

    // Without SMAPI, nothing is deployed.
    let err = s
        .deploy(GAME, DEFAULT_PROFILE, &mut Faults::none())
        .unwrap_err();
    assert!(err.to_string().contains("no SMAPI"), "{err}");

    import(&s, tmp.path(), "smapi", &installer());
    import(
        &s,
        tmp.path(),
        "content-patcher",
        &[
            (
                "ContentPatcher/manifest.json",
                b"{\"UniqueID\": \"Pathoschild.ContentPatcher\"}".to_vec(),
            ),
            ("ContentPatcher/ContentPatcher.dll", b"dll".to_vec()),
        ],
    );

    s.deploy(GAME, DEFAULT_PROFILE, &mut Faults::none())
        .unwrap();
    // SMAPI where its installer puts it, the game's deps copied as its own; its installer's
    // own files, and the launcher it swaps in on Linux, left out.
    assert_eq!(
        std::fs::read(root.join("StardewModdingAPI.exe")).unwrap(),
        b"smapi"
    );
    assert!(root.join("StardewModdingAPI.dll").is_file());
    assert!(root.join("smapi-internal/config.json").is_file());
    assert_eq!(
        std::fs::read(root.join("StardewModdingAPI.deps.json")).unwrap(),
        b"{\"deps\": 1}"
    );
    for gone in [
        "internal",
        "README.txt",
        "install on Windows.bat",
        "unix-launcher.sh",
        "Mods",
    ] {
        assert!(!root.join(gone).exists(), "{gone}");
    }
    // Mods, SMAPI's bundled ones too, in the runtime folder.
    let rt = s.game_dir(GAME).runtime_dir(DEFAULT_PROFILE);
    assert!(rt.join("Mods/ConsoleCommands/manifest.json").is_file());
    let cp = rt.join("Mods/content-patcher");
    assert!(
        cp.join("manifest.json").is_file() || cp.join("ContentPatcher/manifest.json").is_file(),
        "{:?}",
        std::fs::read_dir(&cp).map(|d| d.flatten().map(|e| e.file_name()).collect::<Vec<_>>())
    );

    s.revert(GAME, false, &mut Faults::none()).unwrap();
    for gone in [
        "StardewModdingAPI.exe",
        "StardewModdingAPI.deps.json",
        "smapi-internal",
    ] {
        assert!(!root.join(gone).exists(), "{gone}");
    }
    assert!(root.join("Stardew Valley.deps.json").is_file());
}

#[test]
fn smapi_imported_as_installed_files_works_too() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("game");
    write(&root.join("Stardew Valley.exe"), "game");
    write(&root.join("Stardew Valley.dll"), "game");
    let s = Session::open(Some(tmp.path().join("data"))).unwrap();
    s.add_manual_game(&root, "Stardew Valley", "Stardew Valley.exe", None)
        .unwrap();
    import(
        &s,
        tmp.path(),
        "smapi",
        &[
            ("StardewModdingAPI.exe", b"smapi".to_vec()),
            ("StardewModdingAPI.dll", b"dll".to_vec()),
            ("smapi-internal/config.json", b"{}".to_vec()),
        ],
    );
    s.deploy(GAME, DEFAULT_PROFILE, &mut Faults::none())
        .unwrap();
    assert!(root.join("StardewModdingAPI.exe").is_file());
    assert!(root.join("smapi-internal/config.json").is_file());
    s.revert(GAME, false, &mut Faults::none()).unwrap();
    assert!(!root.join("StardewModdingAPI.exe").exists());
}
