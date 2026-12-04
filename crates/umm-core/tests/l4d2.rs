//! Left 4 Dead 2: each mod's `.vpk` goes in `left4dead2/addons/` and is turned on in
//! `left4dead2/addonlist.txt`, with the profile's Workshop items on or off there; the user's
//! list comes back afterwards, also when the game rewrote it meanwhile.

use std::fs;
use umm_core::subscriptions::DownloadEnd;
use umm_core::{Faults, ImportOptions, ProfileEntry, Session, DEFAULT_PROFILE};

mod common;
use common::{no_machine_steam, write};

const GAME: &str = "l4d2";

/// As the game writes it: an addon of the user's, and two Workshop items, one turned off.
const ORIGINAL: &str = "\"AddonList\"\n{\n\t\"theirs.vpk\"\t\t\"1\"\n\t\"workshop\\100.vpk\"\t\t\"0\"\n\t\"workshop\\200.vpk\"\t\t\"1\"\n}\n";

fn game(tmp: &std::path::Path) -> (Session, std::path::PathBuf) {
    no_machine_steam();
    let root = tmp.join("game");
    write(&root.join("left4dead2.exe"), b"exe");
    write(&root.join("left4dead2/addonlist.txt"), ORIGINAL.as_bytes());
    write(&root.join("left4dead2/addons/theirs.vpk"), b"theirs");
    write(&root.join("left4dead2/addons/workshop/100.vpk"), b"100");
    write(&root.join("left4dead2/addons/workshop/200.vpk"), b"200");
    let s = Session::open(Some(tmp.join("data"))).unwrap();
    write(
        &s.data().game(GAME).def_path(),
        b"schema = 1\nname = \"Left 4 Dead 2\"\n[detect]\nsteam_app_id = 550\nmarker = \"left4dead2.exe\"\n\
          [launch]\nexe = \"left4dead2.exe\"\n\
          [[install]]\nmatch = \"**/*.vpk\"\ntarget = \"left4dead2/addons/\"\n\
          [mod_list]\nlist = \"left4dead2/addonlist.txt\"\nformat = \"addon_list\"\nfolder = \"left4dead2/addons\"\n",
    );
    s.set_install_path(GAME, &root).unwrap();
    (s, root)
}

/// A single-file VPK (`version` 1 or 2) holding `files`: (extension, folder, name, bytes),
/// each with its first `preload` bytes kept in the directory tree, as Valve's tools may.
fn vpk(version: u32, preload: usize, files: &[(&str, &str, &str, &[u8])]) -> Vec<u8> {
    let mut tree: Vec<u8> = Vec::new();
    let mut data: Vec<u8> = Vec::new();
    let cstr = |t: &mut Vec<u8>, s: &str| {
        t.extend(s.as_bytes());
        t.push(0);
    };
    for (ext, dir, name, bytes) in files {
        cstr(&mut tree, ext);
        cstr(&mut tree, dir);
        cstr(&mut tree, name);
        let pre = preload.min(bytes.len());
        tree.extend(0u32.to_le_bytes()); // CRC, not checked
        tree.extend((pre as u16).to_le_bytes());
        tree.extend(0x7fffu16.to_le_bytes());
        tree.extend((data.len() as u32).to_le_bytes());
        tree.extend(((bytes.len() - pre) as u32).to_le_bytes());
        tree.extend(0xffffu16.to_le_bytes());
        tree.extend(&bytes[..pre]);
        data.extend(&bytes[pre..]);
        tree.extend([0, 0]); // no more names, no more folders
    }
    tree.push(0); // no more extensions
    let mut out = Vec::new();
    out.extend(0x55aa_1234u32.to_le_bytes());
    out.extend(version.to_le_bytes());
    out.extend((tree.len() as u32).to_le_bytes());
    if version == 2 {
        out.extend([0u8; 16]);
    }
    out.extend(tree);
    out.extend(data);
    out
}

/// A mod of one addon is named as the game's Add-ons menu shows it: by the title (and
/// version) in its VPK's `addoninfo.txt`, unless a site named it.
#[test]
fn an_addon_is_named_by_the_title_in_its_vpk() {
    let tmp = tempfile::tempdir().unwrap();
    let (s, _) = game(tmp.path());
    let info = b"\"AddonInfo\"\n{\n\t// The menu's name\n\taddonSteamAppID 550\n\t\"addontitle\"\t\"Dead Line 2 \"\n\taddonversion 1.2\n\t\"addonauthor\" \"Someone\"\n}\n";
    let import = |id: &str, file: &str, bytes: Vec<u8>, name: Option<&str>| {
        let src = tmp.path().join("src").join(id);
        write(&src.join(file), &bytes);
        s.import(
            GAME,
            &src,
            ImportOptions {
                id: Some(id.into()),
                name: name.map(String::from),
                ..Default::default()
            },
            DEFAULT_PROFILE,
        )
        .unwrap()
    };
    let other: &[u8] = b"model";
    for (version, preload) in [(1, 0), (2, 0), (1, 8)] {
        let id = format!("dl2-v{version}-{preload}");
        let m = import(
            &id,
            "deadline2.vpk",
            vpk(
                version,
                preload,
                &[
                    ("mdl", "models/x", "tank", other),
                    ("txt", " ", "addoninfo", info),
                ],
            ),
            None,
        );
        assert_eq!(
            (m.name.as_str(), m.version.as_deref()),
            ("Dead Line 2", Some("1.2")),
            "{id}"
        );
        // Kept as it was named.
        assert_eq!(
            s.mods(GAME)
                .unwrap()
                .iter()
                .find(|x| x.id == id)
                .unwrap()
                .name,
            "Dead Line 2"
        );
    }
    // A site's name wins.
    let m = import(
        "named",
        "deadline2.vpk",
        vpk(1, 0, &[("txt", " ", "addoninfo", info)]),
        Some("From Nexus"),
    );
    assert_eq!(m.name, "From Nexus");
    // No addoninfo.txt, or not a VPK: named as before.
    let m = import(
        "plain",
        "plain.vpk",
        vpk(1, 0, &[("mdl", "m", "x", other)]),
        None,
    );
    assert_ne!(m.name, "Dead Line 2");
    let m = import("junk", "junk.vpk", b"not a vpk".to_vec(), None);
    assert_ne!(m.name, "Dead Line 2");
}

/// A real addon's title: `UMM_TEST_VPK=<path to a .vpk> cargo test -- --ignored real_vpk`.
/// The file is only read.
#[test]
#[ignore]
fn real_vpk_title() {
    let Ok(path) = std::env::var("UMM_TEST_VPK") else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let (s, _) = game(tmp.path());
    let src = tmp.path().join("src");
    let file = std::path::Path::new(&path);
    fs::create_dir_all(&src).unwrap();
    fs::copy(file, src.join(file.file_name().unwrap())).unwrap();
    let m = s
        .import(GAME, &src, ImportOptions::default(), DEFAULT_PROFILE)
        .unwrap();
    println!("title: {:?}, version: {:?}", m.name, m.version);
}

#[test]
fn addons_go_to_the_top_of_addons_and_the_profile_turns_workshop_items_on_and_off() {
    let tmp = tempfile::tempdir().unwrap();
    let (s, root) = game(tmp.path());
    let import = |id: &str, files: &[(&str, &[u8])]| {
        let src = tmp.path().join("src").join(id);
        for (f, b) in files {
            write(&src.join(f), b);
        }
        s.import(
            GAME,
            &src,
            ImportOptions {
                id: Some(id.into()),
                ..Default::default()
            },
            DEFAULT_PROFILE,
        )
        .unwrap();
    };
    // As archives come: the game's folders inside, or the addon alone, with a readme.
    import(
        "tank",
        &[
            ("left4dead2/addons/Tank Skin.vpk", b"vpk"),
            ("readme.txt", b"read me"),
        ],
    );
    import("hud", &[("hud.vpk", b"vpk")]);
    let mut p = s.profile(GAME, DEFAULT_PROFILE).unwrap();
    p.mods.extend([
        // Off in the user's list, on in the profile.
        ProfileEntry::new("workshop:100", true),
        // On in the user's list, off in the profile.
        ProfileEntry::new("workshop:200", false),
        // Not downloaded yet: listed before the game adds them turned on.
        ProfileEntry::new("workshop:300", false),
        ProfileEntry::new("workshop:400", true),
    ]);
    s.save_profile(GAME, &p).unwrap();
    assert_eq!(
        s.wait_for_downloads(GAME, &["400".into()], &|| false, &mut |_, _| {})
            .unwrap(),
        DownloadEnd::GameDownloads
    );

    s.deploy(GAME, DEFAULT_PROFILE, &mut Faults::none())
        .unwrap();
    let list = root.join("left4dead2/addonlist.txt");
    assert!(root.join("left4dead2/addons/Tank Skin.vpk").is_file());
    assert!(root.join("left4dead2/addons/hud.vpk").is_file());
    assert!(!root.join("left4dead2/addons/left4dead2").exists());
    assert!(!root.join("readme.txt").exists());
    assert_eq!(
        fs::read_to_string(&list).unwrap(),
        "\"AddonList\"\n{\n\t\"theirs.vpk\"\t\t\"1\"\n\t\"workshop\\100.vpk\"\t\t\"1\"\n\t\"workshop\\200.vpk\"\t\t\"0\"\n\
         \t\"workshop\\300.vpk\"\t\t\"0\"\n\t\"workshop\\400.vpk\"\t\t\"1\"\n\
         \t\"Tank Skin.vpk\"\t\t\"1\"\n\t\"hud.vpk\"\t\t\"1\"\n}\n"
    );

    // The game rewrote the list while it ran: an item it downloaded added, turned on, one
    // whose file was gone dropped, the rest in an order of its own.
    write(&root.join("left4dead2/addons/workshop/400.vpk"), b"400");
    write(
        &list,
        "\"AddonList\"\n{\n\t\"hud.vpk\"\t\t\"1\"\n\t\"Tank Skin.vpk\"\t\t\"1\"\n\t\"theirs.vpk\"\t\t\"1\"\n\
         \t\"workshop\\100.vpk\"\t\t\"1\"\n\t\"workshop\\200.vpk\"\t\t\"0\"\n\t\"workshop\\400.vpk\"\t\t\"1\"\n}\n"
            .as_bytes(),
    );
    let report = s.revert(GAME, false, &mut Faults::none()).unwrap().unwrap();
    assert!(report.quarantined.is_empty(), "{:?}", report.quarantined);
    assert!(!root.join("left4dead2/addons/hud.vpk").exists());
    assert!(root.join("left4dead2/addons/theirs.vpk").is_file());
    assert_eq!(fs::read_to_string(&list).unwrap(), ORIGINAL);
}

#[test]
fn a_change_of_the_users_to_the_list_while_deployed_is_set_aside() {
    let tmp = tempfile::tempdir().unwrap();
    let (s, root) = game(tmp.path());
    let mut p = s.profile(GAME, DEFAULT_PROFILE).unwrap();
    p.mods.push(ProfileEntry::new("workshop:100", true));
    s.save_profile(GAME, &p).unwrap();
    s.deploy(GAME, DEFAULT_PROFILE, &mut Faults::none())
        .unwrap();
    let list = root.join("left4dead2/addonlist.txt");
    // Turned off in the game's menu: not something the game does by itself.
    let changed = fs::read_to_string(&list)
        .unwrap()
        .replace("\"theirs.vpk\"\t\t\"1\"", "\"theirs.vpk\"\t\t\"0\"");
    write(&list, changed.as_bytes());
    let report = s.revert(GAME, false, &mut Faults::none()).unwrap().unwrap();
    assert_eq!(report.quarantined.len(), 1);
    assert_eq!(fs::read_to_string(&list).unwrap(), ORIGINAL);
}

/// The thumbnail the game takes out of an addon it starts with, in
/// `materials/vgui/addons/<addon>.vpk/`, is the profile's, as the addon is.
#[test]
fn an_addons_thumbnail_is_kept_with_the_profile() {
    let tmp = tempfile::tempdir().unwrap();
    let (s, root) = game(tmp.path());
    let src = tmp.path().join("src/hud");
    write(&src.join("hud.vpk"), b"vpk");
    s.import(
        GAME,
        &src,
        ImportOptions {
            id: Some("hud".into()),
            ..Default::default()
        },
        DEFAULT_PROFILE,
    )
    .unwrap();
    let thumbs = root.join("left4dead2/materials/vgui/addons");

    s.deploy(GAME, DEFAULT_PROFILE, &mut Faults::none())
        .unwrap();
    // The game starts: a thumbnail for the mod's addon, and one for the user's own.
    write(&thumbs.join("hud.vpk/addonimage.vtf"), b"hud image");
    write(&thumbs.join("theirs.vpk/addonimage.vtf"), b"their image");
    let report = s.revert(GAME, false, &mut Faults::none()).unwrap().unwrap();
    assert_eq!(
        report.kept_aside,
        ["left4dead2/materials/vgui/addons/hud.vpk/addonimage.vtf"]
    );
    assert!(!thumbs.join("hud.vpk").exists());
    assert!(thumbs.join("theirs.vpk/addonimage.vtf").is_file());

    // Without the user's: the folders the game made for it go too.
    fs::remove_dir_all(root.join("left4dead2/materials")).unwrap();
    s.deploy(GAME, DEFAULT_PROFILE, &mut Faults::none())
        .unwrap();
    assert_eq!(
        fs::read(thumbs.join("hud.vpk/addonimage.vtf")).unwrap(),
        b"hud image"
    );
    s.revert(GAME, false, &mut Faults::none()).unwrap().unwrap();
    assert!(!root.join("left4dead2/materials").exists());
    assert_eq!(
        fs::read(
            s.data()
                .game(GAME)
                .kept_dir(DEFAULT_PROFILE)
                .join("left4dead2/materials/vgui/addons/hud.vpk/addonimage.vtf")
        )
        .unwrap(),
        b"hud image"
    );
}
