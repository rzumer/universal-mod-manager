//! A mod imported by hand: named and described as the user says, which an update by import
//! keeps; a mod from a site keeps the site's.

use std::fs;
use std::sync::Arc;
use umm_core::{ImportOptions, Session, DEFAULT_PROFILE};
use umm_sources::net::FakeHttp;
use umm_store::NexusMeta;

mod common;
use common::write;

const GAME: &str = "glow";

fn game(tmp: &std::path::Path) -> Session {
    let s = Session::open_with(Some(tmp.join("data")), Arc::new(FakeHttp::default())).unwrap();
    let root = tmp.join("game");
    fs::create_dir_all(&root).unwrap();
    let p = s.data().game(GAME).def_path();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(
        &p,
        "schema = 1\nname = \"Glow Valley\"\n[[install]]\nmatch = \"**\"\ntarget = \"\"\n",
    )
    .unwrap();
    s.set_install_path(GAME, &root).unwrap();
    s
}

fn import(s: &Session, src: &std::path::Path, opts: ImportOptions) -> umm_core::ModMeta {
    s.import(GAME, src, opts, DEFAULT_PROFILE).unwrap()
}

#[test]
fn a_hand_imported_mods_name_and_description_are_the_users() {
    let tmp = tempfile::tempdir().unwrap();
    let s = game(tmp.path());
    let src = tmp.path().join("lamps");
    write(&src.join("lamps.dll"), "v1");
    let opts = || ImportOptions {
        id: Some("lamps".into()),
        replace: true,
        ..Default::default()
    };
    let meta = import(&s, &src, opts());
    assert_eq!(
        (meta.name.as_str(), meta.description.as_deref()),
        ("lamps", None)
    );

    let meta = s
        .set_mod_info(
            GAME,
            "lamps",
            "  Brighter Lamps ",
            Some(" From a forum post.\nKeep at 2.0. "),
        )
        .unwrap();
    assert_eq!(meta.name, "Brighter Lamps");
    assert_eq!(
        meta.description.as_deref(),
        Some("From a forum post.\nKeep at 2.0.")
    );
    assert!(meta.renamed);
    let listed = s.mods(GAME).unwrap();
    assert_eq!(listed[0].name, "Brighter Lamps");

    // An update imported over it keeps both.
    write(&src.join("lamps.dll"), "v2");
    let meta = import(&s, &src, opts());
    assert_eq!(meta.name, "Brighter Lamps");
    assert_eq!(
        meta.description.as_deref(),
        Some("From a forum post.\nKeep at 2.0.")
    );

    // A blank description clears it; a name is needed.
    let meta = s
        .set_mod_info(GAME, "lamps", "Brighter Lamps", Some("  "))
        .unwrap();
    assert_eq!(meta.description, None);
    assert!(s.set_mod_info(GAME, "lamps", " ", None).is_err());
    assert_eq!(s.mods(GAME).unwrap()[0].name, "Brighter Lamps");

    // Only described, never renamed: an update names it as before.
    let src2 = tmp.path().join("fog");
    write(&src2.join("fog.dll"), "v1");
    let fog = || ImportOptions {
        id: Some("fog".into()),
        name: Some("Fog 1.0".into()),
        replace: true,
        ..Default::default()
    };
    import(&s, &src2, fog());
    let meta = s
        .set_mod_info(GAME, "fog", "Fog 1.0", Some("Thicker fog."))
        .unwrap();
    assert!(!meta.renamed);
    let meta = import(
        &s,
        &src2,
        ImportOptions {
            name: Some("Fog 2.0".into()),
            ..fog()
        },
    );
    assert_eq!(meta.name, "Fog 2.0");
    assert_eq!(meta.description.as_deref(), Some("Thicker fog."));
}

#[test]
fn a_mod_from_a_site_keeps_the_sites_name() {
    let tmp = tempfile::tempdir().unwrap();
    let s = game(tmp.path());
    let src = tmp.path().join("glow");
    write(&src.join("glow.dll"), "glow");
    import(
        &s,
        &src,
        ImportOptions {
            id: Some("glow".into()),
            name: Some("Glow".into()),
            nexus: Some(NexusMeta {
                domain: "glowvalley".into(),
                game_id: Some(1539),
                mod_id: 14,
                file_id: 507,
                file_name: "Glow 3.1".into(),
                version: None,
                category: None,
            }),
            ..Default::default()
        },
    );
    let err = s.set_mod_info(GAME, "glow", "My Glow", None).unwrap_err();
    assert!(err.to_string().contains("come from the site"), "{err}");
    assert_eq!(s.mods(GAME).unwrap()[0].name, "Glow");
}
