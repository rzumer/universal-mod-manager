//! mod.io: the user's API key checked and kept, a game found by its name, its mods listed and
//! marked as installed, a file downloaded, checked against its checksum and installed, a
//! newer live file offered as an update, and the mods a mod requires. Answers are shaped as
//! mod.io's API gives them.

use std::sync::Arc;
use umm_core::{
    DepProblem, ModIoRequiredOutcome, ModIoSearch, ModIoSort, ModIoUpdateState, Session,
    DEFAULT_PROFILE,
};
use umm_sources::net::FakeHttp;

mod common;
use common::zip_of;

const GAME: &str = "drg";
const API: &str = "https://api.mod.io/v1";
const KEY: &str = "0123456789abcdef0123456789abcdef";

fn md5(bytes: &[u8]) -> String {
    use md5::Digest;
    use std::fmt::Write;
    md5::Md5::digest(bytes)
        .iter()
        .fold(String::new(), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

/// Where UMM asks: a game's own address for its paths, `api.mod.io` for the list of games.
fn url(path: &str, query: &str) -> String {
    let q = if query.is_empty() {
        String::new()
    } else {
        format!("&{query}")
    };
    let base = match path.strip_prefix("games/") {
        Some(rest) => format!("https://g-{}.modapi.io/v1", rest.split('/').next().unwrap()),
        None => API.to_string(),
    };
    format!("{base}/{path}?api_key={KEY}{q}")
}

fn modfile(id: u64, name: &str, version: &str, added: u64, body: &[u8]) -> serde_json::Value {
    serde_json::json!({
        "id": id, "mod_id": 111, "date_added": added, "virus_status": 1, "virus_positive": 0,
        "filesize": body.len(), "filehash": {"md5": md5(body)}, "filename": name,
        "version": version, "changelog": "<p>Fixes</p>",
        "download": {"binary_url": format!("https://cdn.example/111/{id}.zip"), "date_expires": 1},
        "platforms": [{"platform": "windows", "status": 1}]
    })
}

fn mod_object(
    id: u64,
    name: &str,
    file: serde_json::Value,
    dependencies: bool,
) -> serde_json::Value {
    serde_json::json!({
        "id": id, "game_id": 2475, "name": name, "name_id": "mod-hub",
        "summary": "A hub for mods.", "description": "<p>A <b>hub</b></p>",
        "description_plaintext": "A hub",
        "profile_url": format!("https://mod.io/g/drg/m/m{id}"),
        "logo": {"thumb_320x180": format!("https://thumb.modcdn.io/{id}.png")},
        "submitted_by": {"username": "goldbl4d3", "display_name_portal": "GoldBl4d3"},
        "date_updated": 1700000000, "date_live": 1645000000, "maturity_option": 0,
        "tags": [{"name": "Framework"}],
        "stats": {"downloads_total": 3714663, "subscribers_total": 610096, "ratings_display_text": "Very Positive"},
        "modfile": file, "dependencies": dependencies
    })
}

#[test]
fn a_modio_mod_is_found_downloaded_checked_installed_and_updated() {
    let tmp = tempfile::tempdir().unwrap();
    let v1 = zip_of::<&[u8]>(&[("ModHub/ModHub.pak", b"v1")]);
    let v2 = zip_of::<&[u8]>(&[("ModHub/ModHub.pak", b"v2")]);
    let f1 = modfile(9001, "modhub-1.2.4.zip", "1.2.4", 1690000000, &v1);
    let hub = mod_object(111, "Mod Hub", f1.clone(), true);
    // What it requires: a loader, which requires nothing, and a mod gone from mod.io.
    let lz = zip_of::<&[u8]>(&[("Loader/Loader.pak", b"loader")]);
    let lf = modfile(9333, "loader-2.0.zip", "2.0", 1680000000, &lz);
    let loader = mod_object(333, "Mod Loader", lf.clone(), false);
    let http = Arc::new(
        FakeHttp::default()
            .with_error(
                &format!("{API}/games?api_key=ffffffffffffffffffffffffffffffff&_limit=1"),
                401,
                r#"{"error":{"code":401,"error_ref":11002,"message":"Invalid credentials."}}"#,
            )
            .with(&url("games", "_limit=1"), r#"{"data":[],"result_total":1}"#)
            .with(
                &url("games", "_q=Deep+Rock+Galactic&_limit=20"),
                serde_json::json!({"data": [
                    {"id": 9, "name": "Deep Rock Galactic: Survivor", "name_id": "drgs"},
                    {"id": 2475, "name": "Deep Rock Galactic", "name_id": "drg", "profile_url": "https://mod.io/g/drg"}
                ], "result_total": 2})
                .to_string(),
            )
            .with(
                &url("games/2475", ""),
                serde_json::json!({"id": 2475, "name": "Deep Rock Galactic", "name_id": "drg", "profile_url": "https://mod.io/g/drg"}).to_string(),
            )
            .with(
                &url("games/2475/mods", "_sort=-downloads_total&_limit=20&_offset=0"),
                serde_json::json!({"data": [hub.clone(), mod_object(222, "Brighter Objects", serde_json::Value::Null, false)], "result_total": 4120}).to_string(),
            )
            .with(&url("games/2475/mods/111", ""), hub.to_string())
            .with(
                &url("games/2475/mods/111/files", "_sort=-date_added&_limit=100"),
                serde_json::json!({"data": [f1.clone()], "result_total": 1}).to_string(),
            )
            .with(
                &url("games/2475/mods/111/dependencies", ""),
                serde_json::json!({"data": [
                    {"id": 333, "name": "Mod Loader", "profile_url": "https://mod.io/g/drg/m/loader"},
                    {"id": 444, "name": "Lost Library", "profile_url": "https://mod.io/g/drg/m/lost"}
                ]}).to_string(),
            )
            .with(&url("games/2475/mods/333", ""), loader.to_string())
            .with(&url("games/2475/mods/333/files/9333", ""), lf.to_string())
            .with("https://cdn.example/111/9333.zip", lz.clone())
            .with_error(
                &url("games/2475/mods/444", ""),
                404,
                r#"{"error":{"code":404,"error_ref":15022,"message":"The requested mod could not be found."}}"#,
            )
            .with(&url("games/2475/mods/111/files/9001", ""), f1.to_string())
            .with(
                &url("games/2475/mods", "id-in=111,333&_limit=100"),
                serde_json::json!({"data": [hub.clone(), loader.clone()], "result_total": 2}).to_string(),
            )
            .with("https://cdn.example/111/9001.zip", v1.clone()),
    );
    let s = Session::open_with(Some(tmp.path().join("data")), http.clone()).unwrap();
    let root = tmp.path().join("game");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("FSD.exe"), b"exe").unwrap();
    let def_path = s.data().game(GAME).def_path();
    std::fs::create_dir_all(def_path.parent().unwrap()).unwrap();
    std::fs::write(
        &def_path,
        "schema = 1\nname = \"Deep Rock Galactic\"\n[detect]\nmarker = \"FSD.exe\"\n\
         [[install]]\nmatch = \"**\"\ntarget = \"\"\n",
    )
    .unwrap();
    s.set_install_path(GAME, &root).unwrap();

    // No key yet: nothing to ask mod.io with.
    assert!(s.modio_key().is_none());
    assert!(s
        .modio_game(GAME)
        .unwrap_err()
        .to_string()
        .contains("API key"));
    // A key mod.io refuses is not kept; one it accepts is.
    let e = s
        .set_modio_key(Some("ffffffffffffffffffffffffffffffff"))
        .unwrap_err()
        .to_string();
    assert!(e.contains("did not accept the API key"), "{e}");
    assert!(s.set_modio_key(Some("not a key")).is_err());
    assert!(s.modio_key().is_none());
    s.set_modio_key(Some(&format!(" {KEY}\n"))).unwrap();
    assert_eq!(s.modio_key().as_deref(), Some(KEY));

    // Found by its exact name, not yet saved.
    let g = s.modio_game(GAME).unwrap().unwrap();
    assert_eq!((g.game_id, g.guessed), (2475, true));
    assert_eq!(g.url.as_deref(), Some("https://mod.io/g/drg"));

    let q = ModIoSearch {
        text: String::new(),
        sort: ModIoSort::Downloads,
        page: 1,
        per_page: 20,
    };
    let page = s.modio_search(GAME, &q, false).unwrap();
    assert_eq!((page.total, page.items.len()), (4120, 2));
    let first = &page.items[0].summary;
    assert_eq!(first.author.as_deref(), Some("GoldBl4d3"));
    assert_eq!(first.rating.as_deref(), Some("Very Positive"));
    assert_eq!(
        first.file.as_ref().unwrap().version.as_deref(),
        Some("1.2.4")
    );
    assert!(page.items[1].summary.file.is_none());

    let files = s.modio_files(GAME, 111).unwrap();
    assert_eq!(files.details.text, "A hub");
    assert_eq!(files.details.files[0].changelog, "Fixes");
    assert_eq!(files.details.files[0].clean, Some(true));
    assert_eq!(files.details.dependencies[0].name, "Mod Loader");
    assert_eq!(files.requires_installed, [None, None]);
    assert!(files.installed.is_none());

    // Installed after the mods it requires: the game's mod.io game is saved with it.
    let r = s
        .modio_install(GAME, 111, 9001, DEFAULT_PROFILE, &mut |_| {})
        .unwrap();
    let required: Vec<_> = r
        .required
        .iter()
        .map(|x| (x.name.as_str(), x.id.as_deref(), x.outcome.clone()))
        .collect();
    assert_eq!(
        required,
        [
            ("Lost Library", None, ModIoRequiredOutcome::Unavailable),
            (
                "Mod Loader",
                Some("mod-loader"),
                ModIoRequiredOutcome::Installed
            ),
        ]
    );
    let order: Vec<String> = s
        .profile(GAME, DEFAULT_PROFILE)
        .unwrap()
        .mods
        .into_iter()
        .map(|e| e.id)
        .collect();
    assert_eq!(order, ["mod-loader", "mod-hub"]);
    assert_eq!(
        s.modio_files(GAME, 111).unwrap().requires_installed,
        [Some("mod-loader".to_string()), None]
    );
    // What each needs, kept: the one gone from mod.io is missing, and what needs the loader
    // says so.
    let issues = s.requirement_issues(GAME, DEFAULT_PROFILE).unwrap();
    assert_eq!(
        issues
            .iter()
            .map(|i| (i.mod_id.as_str(), i.site_mod_id, i.problem.clone()))
            .collect::<Vec<_>>(),
        [("mod-hub", 444, DepProblem::NotInstalled)]
    );
    assert_eq!(s.required_by(GAME, "mod-loader").unwrap(), ["Mod Hub"]);
    assert!(s.required_by(GAME, "mod-hub").unwrap().is_empty());
    // Turned off: a problem, which installing its requirements fixes.
    let mut p = s.profile(GAME, DEFAULT_PROFILE).unwrap();
    p.mods[0].enabled = false;
    s.save_profile(GAME, &p).unwrap();
    let issues = s.requirement_issues(GAME, DEFAULT_PROFILE).unwrap();
    assert_eq!(issues[0].problem, DepProblem::Disabled);
    assert_eq!(issues[0].installed.as_deref(), Some("mod-loader"));
    let fixed = s
        .modio_install_requirements(GAME, "mod-hub", DEFAULT_PROFILE, &mut |_| {})
        .unwrap();
    assert_eq!(
        fixed.iter().map(|x| x.outcome.clone()).collect::<Vec<_>>(),
        [
            ModIoRequiredOutcome::Unavailable,
            ModIoRequiredOutcome::TurnedOn
        ]
    );
    assert_eq!(
        s.requirement_issues(GAME, DEFAULT_PROFILE).unwrap().len(),
        1
    );
    // Mods installed before UMM kept what they need: looked up.
    let hub_dir = s.data().game(GAME);
    umm_store::set_requires(&hub_dir, "mod-hub", None).unwrap();
    assert!(s.requirements_unknown(GAME).unwrap());
    assert_eq!(s.refresh_requirements(GAME).unwrap(), 1);
    assert!(!s.requirements_unknown(GAME).unwrap());

    let r = r.report;
    assert!(r.game_set && !r.replaced);
    assert_eq!(r.meta.id, "mod-hub");
    assert_eq!(r.meta.version.as_deref(), Some("1.2.4"));
    assert_eq!(
        r.meta.source.as_deref(),
        Some("https://mod.io/g/drg/m/m111")
    );
    assert!(r.meta.files.contains_key("ModHub/ModHub.pak"));
    assert_eq!(s.game_def(GAME).unwrap().modio.unwrap().game, 2475);
    assert!(!s.modio_game(GAME).unwrap().unwrap().guessed);
    assert_eq!(
        s.modio_files(GAME, 111).unwrap().installed,
        Some((9001, "mod-hub".to_string()))
    );
    // Only installed ones, looked up together.
    let mine = s.modio_search(GAME, &q, true).unwrap();
    assert_eq!(mine.items.len(), 2);
    assert_eq!(
        mine.items[0].installed,
        [("mod-hub".to_string(), Some("1.2.4".to_string()))]
    );
    assert_eq!(
        s.modio_updates(GAME).unwrap()[0].state,
        ModIoUpdateState::Current
    );

    // A newer live file: an update, which replaces the mod, and turns back on what it
    // requires.
    let mut p = s.profile(GAME, DEFAULT_PROFILE).unwrap();
    p.mods[0].enabled = false;
    s.save_profile(GAME, &p).unwrap();
    let f2 = modfile(9002, "modhub-1.2.5.zip", "1.2.5", 1700000000, &v2);
    let hub2 = mod_object(111, "Mod Hub", f2.clone(), true);
    http.set(
        &url("games/2475/mods", "id-in=111,333&_limit=100"),
        serde_json::json!({"data": [hub2.clone(), loader.clone()], "result_total": 2}).to_string(),
    );
    http.set(&url("games/2475/mods/111", ""), hub2.to_string());
    http.set(&url("games/2475/mods/111/files/9002", ""), f2.to_string());
    http.set("https://cdn.example/111/9002.zip", v2.clone());
    assert_eq!(
        s.modio_updates(GAME).unwrap()[0].state,
        ModIoUpdateState::Newer {
            file_id: 9002,
            version: "1.2.5".into()
        }
    );
    let r = s
        .modio_install(GAME, 111, 9002, DEFAULT_PROFILE, &mut |_| {})
        .unwrap();
    assert_eq!(r.required.len(), 2);
    assert_eq!(r.required[1].outcome, ModIoRequiredOutcome::TurnedOn);
    assert!(s.profile(GAME, DEFAULT_PROFILE).unwrap().mods[0].enabled);
    let r = r.report;
    assert!(r.replaced && !r.game_set);
    assert_eq!(r.meta.modio.as_ref().unwrap().file_id, 9002);
    assert_eq!(
        s.modio_updates(GAME).unwrap()[0].state,
        ModIoUpdateState::Current
    );

    // A download that does not match its checksum is refused.
    http.set("https://cdn.example/111/9001.zip", b"truncated".to_vec());
    let e = s
        .modio_install(GAME, 111, 9001, DEFAULT_PROFILE, &mut |_| {})
        .unwrap_err();
    assert!(e.to_string().contains("checksum"), "{e}");

    // Gone from mod.io.
    http.set(
        &url("games/2475/mods", "id-in=111,333&_limit=100"),
        r#"{"data":[],"result_total":0}"#,
    );
    assert!(s
        .modio_updates(GAME)
        .unwrap()
        .iter()
        .all(|u| u.state == ModIoUpdateState::Gone));

    // The key never shows in what UMM asked for but in the query it goes in.
    assert!(http
        .requests
        .lock()
        .unwrap()
        .iter()
        .filter(|u| u.contains(KEY))
        .all(|u| (u.starts_with(&format!("{API}/"))
            || u.starts_with("https://g-2475.modapi.io/v1/"))
            && u.contains(&format!("?api_key={KEY}"))));

    // Forgotten.
    s.set_modio_key(None).unwrap();
    assert!(s.modio_key().is_none());
}
