//! Steam Workshop subscriptions changed for a session and undone after it, through a fake
//! Steam client: what changes, in what order, how Steam slowing UMM down and a missing sign-in
//! are handled, and that nothing is forgotten.

use std::collections::VecDeque;
use std::path::Path;
use std::time::Duration;
use umm_core::subscriptions::{DownloadEnd, DownloadWait, Outcome, Pacing, SteamClient};
use umm_core::{Profile, ProfileEntry, Session, DEFAULT_PROFILE};

mod common;
use common::{no_machine_steam, write};

/// Steam's record of the game's items: 111, 222 and 444 subscribed to.
const RECORD: &str = r#""AppWorkshop"
{
	"appid"		"4242"
	"WorkshopItemsInstalled"
	{
		"111" { "size" "1" "timeupdated" "1" "manifest" "1" }
		"222" { "size" "1" "timeupdated" "1" "manifest" "2" }
		"444" { "size" "1" "timeupdated" "1" "manifest" "4" }
	}
	"WorkshopItemDetails"
	{
		"111" { "manifest" "1" "timeupdated" "1" "subscribedby" "99" }
		"222" { "manifest" "2" "timeupdated" "1" "subscribedby" "99" }
		"444" { "manifest" "4" "timeupdated" "1" "subscribedby" "99" }
	}
}"#;

/// Answers as told, then `Done`; and keeps what it was asked, and on which app's Workshop.
#[derive(Default)]
struct FakeSteam {
    answers: VecDeque<Outcome>,
    asked: Vec<(String, bool)>,
    apps: Vec<u32>,
}

impl SteamClient for FakeSteam {
    fn set(&mut self, app: u32, item: &str, subscribe: bool) -> Outcome {
        self.apps.push(app);
        self.asked.push((item.to_string(), subscribe));
        self.answers.pop_front().unwrap_or(Outcome::Done)
    }
}

fn steam(answers: impl IntoIterator<Item = Outcome>) -> FakeSteam {
    FakeSteam {
        answers: answers.into_iter().collect(),
        ..Default::default()
    }
}

fn asked(s: &FakeSteam) -> Vec<(&str, bool)> {
    s.asked.iter().map(|(i, on)| (i.as_str(), *on)).collect()
}

/// A Steam game (app 4242) with `extra` in its definition, Steam's record of its items, 444
/// gone from the Workshop, and a profile with these Workshop items on or off.
fn setup(tmp: &Path, extra: &str, items: &[(&str, bool)]) -> Session {
    no_machine_steam();
    let steamapps = tmp.join("lib/steamapps");
    let root = steamapps.join("common/Game");
    write(&root.join("Game.exe"), "exe");
    write(&steamapps.join("workshop/appworkshop_4242.acf"), RECORD);
    let s = Session::open(Some(tmp.join("data")))
        .unwrap()
        .with_pacing(Pacing {
            gap: Duration::ZERO,
            first_wait: Duration::ZERO,
            max_wait: Duration::ZERO,
            tries: 3,
        });
    write(
        &s.data().root().join("steam/workshop/4242.json"),
        r#"{"fetched_unix": 0, "items": {}, "gone": ["444"]}"#,
    );
    write(
        &s.data().game("g").def_path(),
        format!(
            "schema = 1\nname = \"G\"\n[detect]\nsteam_app_id = 4242\nmarker = \"Game.exe\"\n\
             [[install]]\nmatch = \"**\"\ntarget = \"\"\n{extra}"
        ),
    );
    s.set_install_path("g", &root).unwrap();
    let mut p = Profile::new(DEFAULT_PROFILE);
    p.mods = items
        .iter()
        .map(|(i, on)| ProfileEntry::new(format!("workshop:{i}"), *on))
        .collect();
    s.save_profile("g", &p).unwrap();
    s
}

/// An item of the Workshop of the game a mod loader app runs (Terraria's, for tModLoader) is
/// subscribed to there for a session, and unsubscribed from there after.
#[test]
fn an_item_of_the_base_games_workshop_is_subscribed_to_on_its_workshop() {
    let tmp = tempfile::tempdir().unwrap();
    let s = setup(tmp.path(), "", &[("333", true)]);
    let def = s.data().game("g").def_path();
    let text = std::fs::read_to_string(&def).unwrap().replace(
        "steam_app_id = 4242\n",
        "steam_app_id = 4242\nbase_app_id = 105600\n",
    );
    write(&def, text);
    let mut p = s.profile("g", DEFAULT_PROFILE).unwrap();
    p.mods.push(ProfileEntry {
        app: Some(105600),
        ..ProfileEntry::new("workshop:555", true)
    });
    s.save_profile("g", &p).unwrap();

    let mut st = steam([]);
    s.apply_subscriptions("g", DEFAULT_PROFILE, Some(&mut st))
        .unwrap()
        .unwrap();
    assert_eq!(asked(&st), [("333", true), ("555", true)]);
    assert_eq!(st.apps, [4242, 105600]);
    let mut st = steam([]);
    s.restore_subscriptions("g", Some(&mut st))
        .unwrap()
        .unwrap();
    assert_eq!(asked(&st), [("555", false), ("333", false)]);
    assert_eq!(st.apps, [105600, 4242]);
}

#[test]
fn a_session_changes_only_what_the_profile_needs_and_undoes_it() {
    let tmp = tempfile::tempdir().unwrap();
    // 111 subscribed and off: unsubscribed from. 222 subscribed and on: left. 333 not
    // subscribed and on: subscribed to. 444 subscribed and off, but gone from the Workshop:
    // left, as it could not come back.
    let s = setup(
        tmp.path(),
        "",
        &[("111", false), ("222", true), ("333", true), ("444", false)],
    );
    assert_eq!(
        s.plan_subscriptions("g", DEFAULT_PROFILE).unwrap(),
        [("111".to_string(), false), ("333".to_string(), true)]
    );

    let mut st = steam([]);
    let r = s
        .apply_subscriptions("g", DEFAULT_PROFILE, Some(&mut st))
        .unwrap()
        .unwrap();
    assert_eq!(r.subscribed, ["333"]);
    assert_eq!(r.unsubscribed, ["111"]);
    assert!(r.failed.is_empty());
    assert_eq!(asked(&st), [("111", false), ("333", true)]);
    assert_eq!(st.apps, [4242, 4242]);
    assert!(s.subscriptions_pending("g"));
    assert_eq!(s.games_with_pending_subscriptions(), ["g"]);
    // Another session waits for this one's to be undone.
    assert!(s
        .apply_subscriptions("g", DEFAULT_PROFILE, Some(&mut steam([])))
        .is_err());

    // Undone the other way round, each by the opposite request.
    let mut st = steam([]);
    let r = s
        .restore_subscriptions("g", Some(&mut st))
        .unwrap()
        .unwrap();
    assert_eq!(asked(&st), [("333", false), ("111", true)]);
    assert_eq!(r.subscribed, ["111"]);
    assert_eq!(r.unsubscribed, ["333"]);
    assert!(!s.subscriptions_pending("g"));
    assert!(s
        .restore_subscriptions("g", Some(&mut st))
        .unwrap()
        .is_none());
}

#[test]
fn nothing_to_change_needs_no_steam() {
    let tmp = tempfile::tempdir().unwrap();
    let s = setup(tmp.path(), "", &[("111", true), ("222", true)]);
    assert!(s
        .plan_subscriptions("g", DEFAULT_PROFILE)
        .unwrap()
        .is_empty());
    assert!(s
        .apply_subscriptions("g", DEFAULT_PROFILE, None)
        .unwrap()
        .is_none());
    assert!(!s.subscriptions_pending("g"));
}

#[test]
fn without_a_steam_client_a_session_that_needs_changes_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let s = setup(tmp.path(), "", &[("333", true)]);
    let e = s
        .apply_subscriptions("g", DEFAULT_PROFILE, None)
        .unwrap_err();
    assert!(e.to_string().contains("UMM's app"), "{e}");
    assert!(!s.subscriptions_pending("g"));
}

#[test]
fn a_game_with_its_own_list_never_has_a_subscription_turned_off() {
    let tmp = tempfile::tempdir().unwrap();
    // tModLoader turns Workshop items on and off in its own list (`enabled.json`).
    let list = tmp.path().join("save/Mods/enabled.json");
    let extra = format!(
        "[mod_list]\nlist = '{}'\nformat = \"tmodloader_json\"\nfolder = \"Mods\"\n",
        list.display().to_string().replace('\\', "/")
    );
    let s = setup(tmp.path(), &extra, &[("111", false), ("333", true)]);
    assert_eq!(
        s.plan_subscriptions("g", DEFAULT_PROFILE).unwrap(),
        [("333".to_string(), true)]
    );
}

#[test]
fn steam_asking_umm_to_slow_down_is_waited_out() {
    let tmp = tempfile::tempdir().unwrap();
    let s = setup(tmp.path(), "", &[("111", false), ("333", true)]);
    // Twice too many, then done: tried again (three tries in all).
    let mut st = steam([Outcome::RateLimited, Outcome::RateLimited]);
    let r = s
        .apply_subscriptions("g", DEFAULT_PROFILE, Some(&mut st))
        .unwrap()
        .unwrap();
    assert_eq!(
        asked(&st),
        [
            ("111", false),
            ("111", false),
            ("111", false),
            ("333", true)
        ]
    );
    assert!(r.failed.is_empty());
    s.restore_subscriptions("g", Some(&mut steam([]))).unwrap();

    // Still too many after every try: that change and the ones after it are not made, and as
    // none was, nothing is left to undo.
    let mut st = steam(std::iter::repeat_n(Outcome::RateLimited, 3));
    let r = s
        .apply_subscriptions("g", DEFAULT_PROFILE, Some(&mut st))
        .unwrap()
        .unwrap();
    assert_eq!(st.asked.len(), 3);
    assert_eq!(
        r.failed.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(),
        ["111", "333"]
    );
    assert!(!s.subscriptions_pending("g"));
}

#[test]
fn a_refused_change_is_reported_and_the_rest_go_on() {
    let tmp = tempfile::tempdir().unwrap();
    let s = setup(tmp.path(), "", &[("111", false), ("333", true)]);
    let mut st = steam([Outcome::Failed("Steam result 9".into())]);
    let r = s
        .apply_subscriptions("g", DEFAULT_PROFILE, Some(&mut st))
        .unwrap()
        .unwrap();
    assert_eq!(
        r.failed,
        [("111".to_string(), "Steam result 9".to_string())]
    );
    assert_eq!(r.subscribed, ["333"]);
    // Only what was made is undone.
    let mut st = steam([]);
    s.restore_subscriptions("g", Some(&mut st)).unwrap();
    assert_eq!(asked(&st), [("333", false)]);
}

/// Steam's record once it has also downloaded 333.
fn with_333(steamapps: &Path) {
    write(&steamapps.join("workshop/content/4242/333/mod.txt"), "333");
    write(
        &steamapps.join("workshop/appworkshop_4242.acf"),
        RECORD.replace(
            "\"444\" { \"size\" \"1\" \"timeupdated\" \"1\" \"manifest\" \"4\" }",
            "\"444\" { \"size\" \"1\" \"timeupdated\" \"1\" \"manifest\" \"4\" }\n\t\t\"333\" { \"size\" \"1\" \"timeupdated\" \"1\" \"manifest\" \"3\" }",
        ),
    );
}

/// Steam's record without these items: the user no longer subscribes to them.
fn record_without(tmp: &Path, items: &[&str]) {
    let text: Vec<&str> = RECORD
        .lines()
        .filter(|l| !items.iter().any(|i| l.contains(&format!("\"{i}\""))))
        .collect();
    write(
        &tmp.join("lib/steamapps/workshop/appworkshop_4242.acf"),
        text.join("\n"),
    );
}

/// In a game that loads every subscribed item, profiles have the user's subscriptions on
/// without naming them. One the user unsubscribes from stays on in each profile that had it
/// on, to be subscribed to while it is played; a session's own changes are not taken for the
/// user's, also while Steam's files have not caught up with them being undone.
#[test]
fn a_subscription_the_user_drops_stays_on_in_the_profiles_that_had_it_on() {
    let tmp = tempfile::tempdir().unwrap();
    let s = setup(tmp.path(), "", &[("111", false)]);
    s.save_profile("g", &Profile::new("Other")).unwrap();
    let names = |p: &str| -> Vec<(String, bool)> {
        s.profile("g", p)
            .unwrap()
            .mods
            .iter()
            .map(|e| (e.id.clone(), e.enabled))
            .collect()
    };
    // What UMM first sees is where it starts from.
    assert!(!s.keep_unsubscribed("g").unwrap());

    // A session unsubscribes from 111, which Default has off.
    let mut st = steam([]);
    s.apply_subscriptions("g", DEFAULT_PROFILE, Some(&mut st))
        .unwrap();
    record_without(tmp.path(), &["111"]);
    assert!(!s.keep_unsubscribed("g").unwrap());
    // Undone; Steam's files still say unsubscribed for a moment.
    s.restore_subscriptions("g", Some(&mut st)).unwrap();
    assert!(!s.keep_unsubscribed("g").unwrap());
    assert_eq!(names("Other"), []);

    // Steam caught up, and the user unsubscribes from 222 (on Steam).
    record_without(tmp.path(), &["222"]);
    assert!(s.keep_unsubscribed("g").unwrap());
    assert_eq!(
        names(DEFAULT_PROFILE),
        [
            ("workshop:111".to_string(), false),
            ("workshop:222".to_string(), true)
        ]
    );
    assert_eq!(names("Other"), [("workshop:222".to_string(), true)]);
    // Once only.
    assert!(!s.keep_unsubscribed("g").unwrap());
    // So the next session subscribes to it.
    assert_eq!(
        s.plan_subscriptions("g", "Other").unwrap(),
        [("222".to_string(), true)]
    );
}

/// Items the user subscribes to while playing, in the game's own Workshop menu: left
/// subscribed when the session's changes are undone, and, in a game whose own list a profile
/// writes, added to the profile played, on.
#[test]
fn subscriptions_made_while_playing_are_kept_and_added_to_the_profile() {
    let tmp = tempfile::tempdir().unwrap();
    // Kenshi's list: a profile turns items on or off, so 333 is subscribed to for the session.
    let s = setup(
        tmp.path(),
        "[mod_list]\nlist = \"data/mods.cfg\"\nformat = \"kenshi_cfg\"\nfolder = \"mods\"\n",
        &[("333", true)],
    );
    s.begin_session_subscriptions("g", DEFAULT_PROFILE).unwrap();
    let mut st = steam([]);
    s.apply_subscriptions("g", DEFAULT_PROFILE, Some(&mut st))
        .unwrap();
    // Steam's record during the session: 333 (UMM's), and 555 the user subscribed to in game.
    let with = |items: &[&str]| {
        let lines: String = items
            .iter()
            .map(|i| format!("\n\t\t\"{i}\" {{ \"manifest\" \"9\" \"timeupdated\" \"1\" \"subscribedby\" \"99\" }}"))
            .collect();
        let last = "\"444\" { \"manifest\" \"4\" \"timeupdated\" \"1\" \"subscribedby\" \"99\" }";
        write(
            &tmp.path()
                .join("lib/steamapps/workshop/appworkshop_4242.acf"),
            RECORD.replace(last, &format!("{last}{lines}")),
        );
    };
    with(&["333", "555"]);
    s.restore_subscriptions("g", Some(&mut st)).unwrap();
    // Only UMM's change undone; Steam's files still show 333 a moment.
    assert_eq!(asked(&st), [("333", true), ("333", false)]);
    assert_eq!(s.end_session_subscriptions("g").unwrap(), ["555"]);
    let names: Vec<(String, bool)> = s
        .profile("g", DEFAULT_PROFILE)
        .unwrap()
        .mods
        .iter()
        .map(|e| (e.id.clone(), e.enabled))
        .collect();
    assert_eq!(
        names,
        [
            ("workshop:333".to_string(), true),
            ("workshop:555".to_string(), true)
        ]
    );
    // Once only.
    assert!(s.end_session_subscriptions("g").unwrap().is_empty());
}

/// The sidebar's count: the mods a profile has on. Subscriptions count where the profile has
/// them on: in a game that loads every subscribed item, those it does not turn off; in one
/// whose own list it writes, only those it names.
#[test]
fn a_profile_counts_the_mods_it_has_on() {
    let counts = |extra: &str| {
        let tmp = tempfile::tempdir().unwrap();
        // 111 off, 333 on (not subscribed), and a mod not installed.
        let s = setup(tmp.path(), extra, &[("111", false), ("333", true)]);
        let mut p = s.profile("g", DEFAULT_PROFILE).unwrap();
        p.mods.push(ProfileEntry::new("not-installed", true));
        s.save_profile("g", &p).unwrap();
        s.save_profile("g", &Profile::new("Other")).unwrap();
        let g = s
            .status()
            .unwrap()
            .into_iter()
            .find(|g| g.def.id == "g")
            .unwrap();
        (g.mod_count, g.profile_mod_counts)
    };
    // Loads every subscribed item (111, 222, 444): 333, and 222 and 444 not named.
    let (default, by) = counts("");
    assert_eq!(default, 3);
    assert_eq!(by.get("Other"), Some(&3));
    // Kenshi's list: only what a profile names.
    let (default, by) = counts(
        "[mod_list]\nlist = \"data/mods.cfg\"\nformat = \"kenshi_cfg\"\nfolder = \"mods\"\n",
    );
    assert_eq!(default, 1);
    assert_eq!(by.get("Other"), Some(&0));
}

fn quick(s: Session) -> Session {
    s.with_download_wait(DownloadWait {
        poll: Duration::from_millis(20),
        start: Duration::from_millis(800),
        stall: Duration::from_millis(2000),
    })
}

/// While Steam downloads slowly (past the time it has to start), the wait goes on as long as
/// its files move, and ends once they stop.
#[test]
fn a_launch_waits_while_steams_download_moves() {
    let tmp = tempfile::tempdir().unwrap();
    let s = quick(setup(tmp.path(), "", &[("333", true)]));
    let steamapps = tmp.path().join("lib/steamapps");
    let staging = steamapps.join("workshop/downloads/4242/333/part.bin");
    let later = std::thread::spawn({
        let steamapps = steamapps.clone();
        move || {
            // A chunk every 300 ms for a second and a half, then the item is in.
            for n in 1..=5 {
                std::thread::sleep(Duration::from_millis(300));
                write(&staging, "x".repeat(n));
            }
            with_333(&steamapps);
        }
    });
    let started = std::time::Instant::now();
    let end = s
        .wait_for_downloads("g", &["333".into()], &|| false, &mut |_, _| {})
        .unwrap();
    later.join().unwrap();
    assert_eq!(end, DownloadEnd::Done);
    assert!(started.elapsed() >= Duration::from_millis(1500));

    // Queued in Steam's record but never moving: given up on once it has stalled.
    let tmp = tempfile::tempdir().unwrap();
    let s = quick(setup(tmp.path(), "", &[("333", true)]));
    let acf = tmp
        .path()
        .join("lib/steamapps/workshop/appworkshop_4242.acf");
    let text = std::fs::read_to_string(&acf).unwrap();
    write(
        &acf,
        text.replacen("{", "{\n\t\"NeedsDownload\"\t\t\"1\"", 1),
    );
    let started = std::time::Instant::now();
    let end = s
        .wait_for_downloads("g", &["333".into()], &|| false, &mut |_, _| {})
        .unwrap();
    assert_eq!(end, DownloadEnd::Stalled);
    assert!(started.elapsed() >= Duration::from_millis(2000));
}

#[test]
fn a_launch_waits_until_steam_has_downloaded_the_items() {
    let tmp = tempfile::tempdir().unwrap();
    let s = quick(setup(tmp.path(), "", &[("333", true)]));
    let steamapps = tmp.path().join("lib/steamapps");
    // Steam downloads it a moment later.
    let later = std::thread::spawn({
        let steamapps = steamapps.clone();
        move || {
            std::thread::sleep(Duration::from_millis(150));
            with_333(&steamapps);
        }
    });
    let mut seen = Vec::new();
    let end = s
        .wait_for_downloads("g", &["333".into()], &|| false, &mut |done, total| {
            seen.push((done, total))
        })
        .unwrap();
    later.join().unwrap();
    assert_eq!(end, DownloadEnd::Done);
    assert_eq!(seen.first(), Some(&(0, 1)));
    assert_eq!(seen.last(), Some(&(1, 1)));
}

#[test]
fn a_launch_goes_on_when_steam_downloads_nothing_or_when_told_to() {
    let tmp = tempfile::tempdir().unwrap();
    let s = quick(setup(tmp.path(), "", &[("333", true)]));
    // Steam never starts on it: given up on once it has had time to.
    let started = std::time::Instant::now();
    let end = s
        .wait_for_downloads("g", &["333".into()], &|| false, &mut |_, _| {})
        .unwrap();
    assert_eq!(end, DownloadEnd::Stalled);
    let took = started.elapsed();
    assert!(
        took >= Duration::from_millis(800) && took < Duration::from_millis(2000),
        "{took:?}"
    );
    // Launched anyway.
    let end = s
        .wait_for_downloads("g", &["333".into()], &|| true, &mut |_, _| {})
        .unwrap();
    assert_eq!(end, DownloadEnd::Skipped);
}

#[test]
fn signed_out_stops_and_keeps_what_was_made_to_undo() {
    let tmp = tempfile::tempdir().unwrap();
    let s = setup(tmp.path(), "", &[("111", false), ("333", true)]);
    let mut st = steam([Outcome::Done, Outcome::SignIn]);
    let e = s
        .apply_subscriptions("g", DEFAULT_PROFILE, Some(&mut st))
        .unwrap_err();
    assert!(e.to_string().contains("sign in"), "{e}");
    assert_eq!(
        s.pending_subscription_changes("g").unwrap(),
        [("111".to_string(), false)]
    );

    // Still signed out: kept. Without a client: kept, and said why.
    assert!(s
        .restore_subscriptions("g", Some(&mut steam([Outcome::SignIn])))
        .is_err());
    assert!(s.restore_subscriptions("g", None).is_err());
    assert!(s.subscriptions_pending("g"));

    // A restore Steam refuses for now stays to try again; then it goes.
    let r = s
        .restore_subscriptions(
            "g",
            Some(&mut steam(std::iter::repeat_n(Outcome::RateLimited, 3))),
        )
        .unwrap()
        .unwrap();
    assert_eq!(r.failed.len(), 1);
    assert!(s.subscriptions_pending("g"));
    let mut st = steam([]);
    s.restore_subscriptions("g", Some(&mut st)).unwrap();
    assert_eq!(asked(&st), [("111", true)]);
    assert!(!s.subscriptions_pending("g"));
}
