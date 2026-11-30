//! Terraria without tModLoader: resource packs go to its packs folder in its save folder, and
//! are turned on in its settings while deployed; the player's own come back afterwards.

use std::fs;
use std::path::Path;
use umm_core::{Faults, ImportOptions, Session, DEFAULT_PROFILE};

mod common;
use common::write;

const GAME: &str = "terraria";

/// The game's settings, with a pack of the player's own, as Terraria writes them.
const CONFIG: &str = "{\r\n  \"SmartCursorToggle\": true,\r\n  \"ResourcePacks\": [\r\n    {\r\n      \"FileName\": \"Theirs\",\r\n      \"Enabled\": true,\r\n      \"SortingOrder\": 0\r\n    }\r\n  ],\r\n  \"Language\": \"en-US\"\r\n}";

/// The game's definition as drafted, with its save folder in `save`.
fn define(s: &Session, root: &Path, save: &Path) {
    let save = save.display().to_string().replace('\\', "/");
    write(
        &s.data().game(GAME).def_path(),
        format!(
            "schema = 1\nname = \"Terraria\"\n\
             [launch]\nexe = \"Terraria.exe\"\n\
             [[install]]\nmatch = \"**\"\ntarget = \"@user/ResourcePacks/{{mod}}/\"\n\
             [folders]\nuser = '{save}'\n"
        )
        .as_bytes(),
    );
    s.set_install_path(GAME, root).unwrap();
}

#[test]
fn resource_packs_are_turned_on_in_its_settings_while_deployed() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("game");
    write(&root.join("Terraria.exe"), b"exe");
    let save = tmp.path().join("docs/Terraria");
    let packs = save.join("ResourcePacks");
    let config = save.join("config.json");
    write(&packs.join("Theirs/pack.json"), b"{}");
    write(&config, CONFIG.as_bytes());

    let s = Session::open(Some(tmp.path().join("data"))).unwrap();
    define(&s, &root, &save);
    assert_eq!(
        s.def(GAME).unwrap().def.setup_label(),
        "Built-in mod support"
    );
    let src = tmp.path().join("src/cool-pack");
    write(&src.join("Cool Pack/pack.json"), b"{\"Name\": \"Cool\"}");
    write(&src.join("Cool Pack/Content/Images/Item_1.png"), b"png");
    write(&src.join("README.txt"), b"read me");
    s.import(
        GAME,
        &src,
        ImportOptions {
            id: Some("cool-pack".into()),
            ..Default::default()
        },
        DEFAULT_PROFILE,
    )
    .unwrap();

    s.deploy(GAME, DEFAULT_PROFILE, &mut Faults::none())
        .unwrap();
    assert!(packs.join("cool-pack/pack.json").is_file());
    assert!(packs.join("cool-pack/Content/Images/Item_1.png").is_file());
    assert!(!packs.join("cool-pack/README.txt").exists());
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&config).unwrap()).unwrap();
    let names: Vec<&str> = v["ResourcePacks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["FileName"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Theirs", "cool-pack"]);

    s.revert(GAME, false, &mut Faults::none()).unwrap();
    let back: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&config).unwrap()).unwrap();
    let left: Vec<&str> = back["ResourcePacks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["FileName"].as_str().unwrap())
        .collect();
    assert_eq!(left, ["Theirs"]);
    assert!(!packs.join("cool-pack").exists());
    assert!(packs.join("Theirs/pack.json").is_file());
}
