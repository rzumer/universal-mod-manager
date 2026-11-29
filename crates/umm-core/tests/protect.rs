//! Protected game paths: a game file matching them is never replaced, but a mod may add a
//! new file that only matches the pattern (a script extender's loader `.exe`). A mod allowed
//! to replace one (a patch with a rebuilt exe) does, until that is taken back, and an update
//! of the mod keeps the permission.

use umm_core::{Faults, ImportOptions, Session, DEFAULT_PROFILE};

mod common;
use common::write;

#[test]
fn a_new_exe_deploys_but_the_games_own_is_kept() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("game");
    write(&root.join("Fallout3.exe"), b"game");
    let s = Session::open(Some(tmp.path().join("data"))).unwrap();
    write(
        &s.data().game("fo3").def_path(),
        b"schema = 1\nname = \"Fallout 3\"\nprotect = [\"*.exe\"]\n[detect]\nmarker = \"Fallout3.exe\"\n\
          [[install]]\nmatch = \"**\"\ntarget = \"\"\n",
    );
    s.set_install_path("fo3", &root).unwrap();
    let src = tmp.path().join("fose");
    write(&src.join("fose_loader.exe"), b"loader");
    write(&src.join("Fallout3.exe"), b"patched");
    s.import(
        "fo3",
        &src,
        ImportOptions {
            id: Some("fose".into()),
            ..Default::default()
        },
        DEFAULT_PROFILE,
    )
    .unwrap();
    let plan = s.plan("fo3", DEFAULT_PROFILE).unwrap();
    let targets: Vec<String> = plan.files.iter().map(|f| f.target.to_string()).collect();
    assert_eq!(targets, ["fose_loader.exe"]);
    assert!(plan
        .skipped
        .iter()
        .any(|k| k.file == "Fallout3.exe" && k.reason.contains("protected")));

    // The placement dialog shows it left out...
    let exe_in_view = |s: &Session| {
        s.placement_view("fo3", "fose", None)
            .unwrap()
            .files
            .into_iter()
            .find(|f| f.file == "Fallout3.exe")
            .unwrap()
    };
    let shown = exe_in_view(&s);
    assert!(shown.target.is_none() && shown.note.is_some(), "{shown:?}");

    // Allowed: it replaces the game's exe while deployed, and the original comes back.
    s.allow_replace("fo3", "fose", "Fallout3.exe", true)
        .unwrap();
    // ...and placed once allowed.
    let shown = exe_in_view(&s);
    assert_eq!(
        (shown.target.as_deref(), shown.note),
        (Some("Fallout3.exe"), None)
    );
    let plan = s.plan("fo3", DEFAULT_PROFILE).unwrap();
    let targets: Vec<String> = plan.files.iter().map(|f| f.target.to_string()).collect();
    assert_eq!(targets, ["Fallout3.exe", "fose_loader.exe"]);
    assert!(plan.skipped.is_empty(), "{:?}", plan.skipped);
    assert!(plan
        .protected
        .iter()
        .any(|p| p.allowed && p.target.as_str() == "Fallout3.exe"));
    s.deploy("fo3", DEFAULT_PROFILE, &mut Faults::none())
        .unwrap();
    assert_eq!(
        std::fs::read(root.join("Fallout3.exe")).unwrap(),
        b"patched"
    );
    s.revert("fo3", false, &mut Faults::none()).unwrap();
    assert_eq!(std::fs::read(root.join("Fallout3.exe")).unwrap(), b"game");

    // An update of the mod keeps it.
    write(&src.join("Fallout3.exe"), b"patched 2");
    let meta = s
        .import(
            "fo3",
            &src,
            ImportOptions {
                id: Some("fose".into()),
                replace: true,
                ..Default::default()
            },
            DEFAULT_PROFILE,
        )
        .unwrap();
    assert_eq!(meta.replaces, ["Fallout3.exe"]);

    // Taken back: protected again.
    s.allow_replace("fo3", "fose", "fallout3.exe", false)
        .unwrap();
    let plan = s.plan("fo3", DEFAULT_PROFILE).unwrap();
    assert!(!plan
        .files
        .iter()
        .any(|f| f.target.as_str() == "Fallout3.exe"));
}
