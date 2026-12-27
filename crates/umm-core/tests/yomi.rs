//! Mods deployed as zips. Your Only Move Is HUSTLE, by default: each mod as a zip in the
//! game's `mods` folder, with its
//! mod folder at the top (a wrapper folder around it left out), a mod packed in a zip of its own going
//! in as that zip, and nothing loose in the game folder. The zip is made again only when the
//! mod's files change, and goes when mods are restored.

use std::fs;
use std::io::Read;
use std::path::Path;
use umm_core::{Faults, ImportOptions, Session, DEFAULT_PROFILE};

mod common;
use common::{write, zip_of};

const GAME: &str = "hustle";

fn entries(zip: &Path) -> Vec<String> {
    let mut z = zip::ZipArchive::new(fs::File::open(zip).unwrap()).unwrap();
    let mut names: Vec<String> = (0..z.len())
        .map(|i| z.by_index(i).unwrap().name().unwrap().to_string())
        .collect();
    names.sort();
    names
}

fn body(zip: &Path, name: &str) -> String {
    let mut z = zip::ZipArchive::new(fs::File::open(zip).unwrap()).unwrap();
    let mut s = String::new();
    z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

#[test]
fn hustle_mods_are_deployed_as_zips_in_its_mods_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("game");
    write(&root.join("YourOnlyMoveIsHUSTLE.exe"), "exe");
    fs::create_dir_all(root.join("mods")).unwrap();
    let s = Session::open(Some(tmp.path().join("data"))).unwrap();
    // As UMM drafts it from Steam: every file keeps its path.
    write(
        &s.data().game(GAME).def_path(),
        "schema = 1\nname = \"Your Only Move Is HUSTLE\"\nprotect = [\"*.exe\"]\n\
         [detect]\nmarker = \"YourOnlyMoveIsHUSTLE.exe\"\n\
         [launch]\nexe = \"YourOnlyMoveIsHUSTLE.exe\"\n\
         [[install]]\nmatch = \"**\"\ntarget = \"\"\n",
    );
    s.set_install_path(GAME, &root).unwrap();
    assert_eq!(s.zip_mods(GAME).unwrap().as_deref(), Some("mods"));

    // A character mod in a wrapper folder, with its imported assets beside its folder.
    let char_zip = tmp.path().join("chara.zip");
    fs::write(
        &char_zip,
        zip_of(&[
            ("Chara v1/_Chara/_metadata", &b"{\"name\": \"chara\"}"[..]),
            ("Chara v1/_Chara/ModMain.gd", b"extends Node"),
            ("Chara v1/.import/a.png-1.stex", b"stex"),
            ("Chara v1/.import/a.png-1.md5", b"md5"),
            ("Chara v1/README.txt", b"read me"),
        ]),
    )
    .unwrap();
    // A mod packed in a zip of its own.
    let inner = zip_of(&[
        ("_Packed/_metadata", &b"{}"[..]),
        ("_Packed/ModMain.gd", b"x"),
    ]);
    let packed_zip = tmp.path().join("packed.zip");
    fs::write(
        &packed_zip,
        zip_of(&[("Packed.zip", &inner[..]), ("readme.md", b"hi")]),
    )
    .unwrap();
    for (id, src) in [("chara", &char_zip), ("packed", &packed_zip)] {
        let m = s
            .import(
                GAME,
                src,
                ImportOptions {
                    id: Some(id.into()),
                    unwrap: true,
                    ..Default::default()
                },
                DEFAULT_PROFILE,
            )
            .unwrap();
        // Nothing to check about where its files go.
        assert!(m.placement.as_ref().is_none_or(|p| !p.guessed), "{id}");
    }
    // Where it goes: its zip, and each file's path in it.
    let v = s.placement_view(GAME, "chara", None).unwrap();
    assert_eq!(v.zip.as_deref(), Some("mods/chara.zip"));
    assert_eq!(v.placement.root, "Chara v1");
    let at = |f: &str| v.files.iter().find(|x| x.file == f).unwrap().target.clone();
    assert_eq!(
        at("Chara v1/_Chara/_metadata").as_deref(),
        Some("_Chara/_metadata")
    );

    s.deploy(GAME, DEFAULT_PROFILE, &mut Faults::none())
        .unwrap();
    let mods = root.join("mods");
    let mut there: Vec<String> = fs::read_dir(&mods)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    there.sort();
    assert_eq!(there, ["chara.zip", "packed-Packed.zip"]);
    // The mod's folder at the top, with what was beside it; the wrapper folder out.
    assert_eq!(
        entries(&mods.join("chara.zip")),
        [
            ".import/a.png-1.md5",
            ".import/a.png-1.stex",
            "README.txt",
            "_Chara/ModMain.gd",
            "_Chara/_metadata"
        ]
    );
    assert_eq!(
        body(&mods.join("chara.zip"), "_Chara/ModMain.gd"),
        "extends Node"
    );
    assert_eq!(fs::read(mods.join("packed-Packed.zip")).unwrap(), inner);
    // Nothing loose in the game folder.
    for loose in ["_Chara", "Chara v1", ".import", "Packed.zip", "README.txt"] {
        assert!(!root.join(loose).exists(), "{loose}");
    }

    // Deployed again unchanged: the same zip, not made again.
    let made = s.data().game(GAME).generated_dir().join("zipped-mods");
    let zips = || {
        let mut v: Vec<_> = fs::read_dir(&made)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".zip"))
            .collect();
        v.sort();
        v
    };
    let first = zips();
    assert_eq!(first.len(), 1);
    s.revert(GAME, false, &mut Faults::none()).unwrap().unwrap();
    assert!(!mods.join("chara.zip").exists());
    assert!(mods.is_dir(), "the game's own folder stays");
    s.deploy(GAME, DEFAULT_PROFILE, &mut Faults::none())
        .unwrap();
    assert_eq!(zips(), first);
    s.revert(GAME, false, &mut Faults::none()).unwrap().unwrap();
    assert!(fs::read_dir(&mods).unwrap().next().is_none());
}

/// Any game: its default (`zip_mods`, a folder) zips mods unless one is chosen otherwise in
/// its deployment window, where a mod can also be zipped for a game whose default is files.
/// The placement says what goes in the zip and where it goes.
#[test]
fn any_game_can_have_its_mods_deployed_as_zips() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("game");
    write(&root.join("Game.exe"), "exe");
    let s = Session::open(Some(tmp.path().join("data"))).unwrap();
    write(
        &s.data().game("g").def_path(),
        "schema = 1\nname = \"G\"\n[detect]\nmarker = \"Game.exe\"\n\
         [[install]]\nmatch = \"**\"\ntarget = \"\"\n",
    );
    s.set_install_path("g", &root).unwrap();
    assert_eq!(s.zip_mods("g").unwrap(), None);
    // As the user edits it in game.toml, the rest of the file as it is.
    let set_zip_mods = |folder: &str| {
        let path = s.data().game("g").def_path();
        let text = fs::read_to_string(&path).unwrap();
        let rest: Vec<&str> = text
            .lines()
            .filter(|l| !l.starts_with("zip_mods"))
            .collect();
        write(
            &path,
            format!("zip_mods = \"{folder}\"\n{}\n", rest.join("\n")),
        );
    };
    let src = tmp.path().join("src");
    write(&src.join("Wrap/pack/data.bin"), "data");
    write(&src.join("Wrap/readme.txt"), "read me");
    s.import(
        "g",
        &src,
        ImportOptions {
            id: Some("m".into()),
            unwrap: true,
            ..Default::default()
        },
        DEFAULT_PROFILE,
    )
    .unwrap();
    let deployed = |s: &Session| {
        s.deploy("g", DEFAULT_PROFILE, &mut Faults::none()).unwrap();
        let mut found: Vec<String> = walkdir::WalkDir::new(&root)
            .into_iter()
            .map(|e| e.unwrap())
            .filter(|e| e.file_type().is_file())
            .map(|e| {
                e.path()
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .filter(|f| f != "Game.exe")
            .collect();
        found.sort();
        s.revert("g", false, &mut Faults::none()).unwrap().unwrap();
        found
    };

    // The game's default, files: as UMM places them.
    let v = s.placement_view("g", "m", None).unwrap();
    assert_eq!((v.zip.as_deref(), v.zip_default), (None, false));
    let loose = deployed(&s);
    assert!(loose.iter().all(|f| !f.ends_with(".zip")), "{loose:?}");

    // Zips by default, in a folder: the whole mod, unless chosen otherwise.
    set_zip_mods("../out");
    assert!(s.plan("g", DEFAULT_PROFILE).is_err());
    set_zip_mods("Content/Paks");
    assert_eq!(s.zip_mods("g").unwrap().as_deref(), Some("Content/Paks"));
    let v = s.placement_view("g", "m", None).unwrap();
    assert_eq!(v.zip.as_deref(), Some("Content/Paks/m.zip"));
    assert_eq!(v.placement.root, "");
    assert_eq!(deployed(&s), ["Content/Paks/m.zip"]);

    // Chosen for this mod: from the wrapper, without the readme, into another folder.
    let mut p = v.placement;
    p.root = "Wrap".into();
    p.target = "Mods".into();
    p.skip = vec!["Wrap/readme.txt".into()];
    s.set_placement("g", "m", Some(p.clone())).unwrap();
    assert_eq!(deployed(&s), ["Mods/m.zip"]);
    s.deploy("g", DEFAULT_PROFILE, &mut Faults::none()).unwrap();
    assert_eq!(entries(&root.join("Mods/m.zip")), ["pack/data.bin"]);
    s.revert("g", false, &mut Faults::none()).unwrap().unwrap();

    // The game's default back to files: the mod's own choice stays.
    set_zip_mods("");
    assert_eq!(s.zip_mods("g").unwrap(), None);
    assert_eq!(deployed(&s), ["Mods/m.zip"]);

    // Unticked for the mod: its files, from the wrapper, into the game folder.
    p.zip = Some(false);
    p.target = String::new();
    s.set_placement("g", "m", Some(p)).unwrap();
    assert_eq!(deployed(&s), ["pack/data.bin"]);
}
