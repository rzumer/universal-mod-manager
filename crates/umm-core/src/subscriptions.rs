//! Steam Workshop subscriptions changed for a game session, the way its files are: before the
//! game starts, UMM subscribes to the profile's Workshop items the user does not subscribe to,
//! and, for a game that loads every subscribed item (no list of its own to turn one off),
//! unsubscribes from those the profile turns off. When the session is over, each change is
//! undone, so the user's subscriptions are as they were.
//!
//! The changes are recorded before any is made (`subscriptions.json` in the game's folder in
//! UMM's data), and the record stays until every change is undone: a restore that cannot finish
//! (offline, or signed out of Steam) is tried again later, never forgotten. Undoing sends the
//! opposite request, which Steam takes as many times as it is sent (subscribing to an item
//! already subscribed to changes nothing), so a change UMM is unsure went through is undone too.
//!
//! An item Steam no longer shows (removed, or made private) is never unsubscribed from: it could
//! not be subscribed to again.
//!
//! Requests go to Steam as the user, through a [`SteamClient`] (UMM's app: its Steam window,
//! signed in), one at a time with a gap between them; when Steam says it is getting too many,
//! UMM waits, longer each time, and tries again.

use crate::workshop::{workshop_control, WorkshopControl};
use crate::{CoreError, Result, Session};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;
use umm_store::fsutil::{read_json, write_json};

/// Where a game's session changes are recorded, in its folder in UMM's data.
const FILE: &str = "subscriptions.json";
const VERSION: u32 = 1;
/// The user's subscriptions to the game's items as UMM last saw them (see
/// [`Session::keep_unsubscribed`]).
const SEEN_FILE: &str = "workshop-seen.json";

#[derive(Debug, Default, Serialize, Deserialize)]
struct Seen {
    version: u32,
    items: BTreeSet<String>,
    /// Items a session's change was just undone for: whether the user subscribes to them, and
    /// when it was undone. Taken as so until Steam's files say so too (they do a moment
    /// after), for [`EXPECT_SECS`] at most.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    expect: Expect,
    /// The session being played: its profile, and the user's subscriptions as it started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    playing: Option<Playing>,
}

type Expect = std::collections::BTreeMap<String, (bool, u64)>;

#[derive(Debug, Serialize, Deserialize)]
struct Playing {
    profile: String,
    before: BTreeSet<String>,
}

/// How long an undone change is taken as made while Steam's files do not show it.
const EXPECT_SECS: u64 = 10 * 60;

/// What Steam answered to one request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Done (or there was nothing to do: already so).
    Done,
    /// Steam is getting too many requests: try again later.
    RateLimited,
    /// The user is not signed in to Steam where the requests are sent from.
    SignIn,
    /// Steam refused, for this reason.
    Failed(String),
}

/// Sends subscription requests to Steam as the user. UMM's app does, through its Steam window;
/// the command-line tool cannot.
pub trait SteamClient {
    /// Subscribes to `item` on `app`'s Workshop (`subscribe`), or unsubscribes from it.
    fn set(&mut self, app: u32, item: &str, subscribe: bool) -> Outcome;
}

/// How requests are spaced: `gap` between two; when Steam asks UMM to slow down, `first_wait`
/// before trying again, doubled each time up to `max_wait`, for `tries` tries in all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pacing {
    pub gap: Duration,
    pub first_wait: Duration,
    pub max_wait: Duration,
    pub tries: u32,
}

impl Default for Pacing {
    fn default() -> Self {
        Pacing {
            gap: Duration::from_millis(500),
            first_wait: Duration::from_secs(5),
            max_wait: Duration::from_secs(60),
            tries: 6,
        }
    }
}

/// Where one change is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Not sent yet.
    Planned,
    /// Sent; whether Steam made it is not known yet (UMM stopped before its answer).
    Sent,
    /// Made: undone when the session is over.
    Applied,
    /// Steam refused it, or it was not sent (UMM stopped first): nothing to undo.
    Failed,
    /// Undone.
    Reverted,
}

/// One change to the user's subscriptions for a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub item: String,
    /// Subscribed to for the session (an item the profile has that the user does not subscribe
    /// to), or unsubscribed from (one of the user's that the profile turns off).
    pub subscribe: bool,
    pub state: State,
    /// Why it failed, or why undoing it has not worked yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// The app whose Workshop the item is on, when not the record's (the game a mod loader
    /// app runs: see [`umm_store::ProfileEntry::app`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<u32>,
}

impl Change {
    /// Whether it may have been made, so must be undone.
    fn made(&self) -> bool {
        matches!(self.state, State::Sent | State::Applied)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Record {
    version: u32,
    app_id: u32,
    profile: String,
    started_unix: u64,
    changes: Vec<Change>,
}

/// What a round of requests did: the items subscribed to and unsubscribed from, and those that
/// could not be, with why.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubReport {
    pub subscribed: Vec<String>,
    pub unsubscribed: Vec<String>,
    pub failed: Vec<(String, String)>,
}

impl SubReport {
    fn done(&mut self, item: &str, subscribe: bool) {
        if subscribe {
            self.subscribed.push(item.to_string());
        } else {
            self.unsubscribed.push(item.to_string());
        }
    }
}

/// The message for a session that needs subscriptions changed without a way to change them.
fn no_client(what: &str) -> CoreError {
    CoreError::Invalid(format!(
        "{what} needs Steam Workshop subscriptions changed, which UMM's app does (signed in to \
         Steam in its Workshop tab); the command-line tool cannot"
    ))
}

/// Why requests stopped: the user must sign in to Steam first.
pub(crate) fn sign_in() -> CoreError {
    CoreError::Invalid(
        "sign in to Steam in UMM's Workshop tab first: UMM changes the game's Workshop \
         subscriptions for the session as you"
            .into(),
    )
}

impl Session {
    fn subscriptions_file(&self, id: &str) -> PathBuf {
        self.data.game(id).root().join(FILE)
    }

    fn load_record(&self, id: &str) -> Result<Option<Record>> {
        let path = self.subscriptions_file(id);
        let bytes = match fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => {
                return Err(
                    umm_store::fsutil::io_err(e, format!("reading {}", path.display())).into(),
                )
            }
        };
        let r: Record = serde_json::from_slice(&bytes)
            .map_err(|e| CoreError::Invalid(format!("reading {}: {e}", path.display())))?;
        if r.version > VERSION {
            return Err(CoreError::Invalid(format!(
                "{} was written by a newer version of UMM; undo it with that version",
                path.display()
            )));
        }
        Ok(Some(r))
    }

    /// Keeps the record while a change may need undoing; removes it once none does.
    fn save_record(&self, id: &str, r: &Record) -> Result<()> {
        let path = self.subscriptions_file(id);
        if !r.changes.iter().any(Change::made) {
            return match fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    Err(umm_store::fsutil::io_err(e, format!("removing {}", path.display())).into())
                }
                _ => Ok(()),
            };
        }
        Ok(write_json(&path, r)?)
    }

    /// Whether the game has subscription changes from a session not undone yet.
    pub fn subscriptions_pending(&self, id: &str) -> bool {
        self.subscriptions_file(id).exists()
    }

    /// The games with subscription changes from a session not undone yet.
    pub fn games_with_pending_subscriptions(&self) -> Vec<String> {
        self.data
            .games_with_data()
            .into_iter()
            .filter(|g| self.subscriptions_pending(g))
            .collect()
    }

    /// For a game that loads every subscribed item, where a profile has the user's
    /// subscriptions on without naming them: an item the user unsubscribes from (in UMM or in
    /// Steam) stays on in each profile that had it on, named there from then on, so it is
    /// subscribed to while that profile is played. UMM keeps the subscriptions it last saw
    /// (`workshop-seen.json` in the game's folder in UMM's data) to tell. Changes a session made
    /// count as not made. Returns whether any profile changed.
    pub fn keep_unsubscribed(&self, id: &str) -> Result<bool> {
        let def = self.def(id)?.def;
        if def.detect.steam_app_id.is_none() {
            return Ok(false);
        }
        if workshop_control(&def) != WorkshopControl::Steam {
            return Ok(false);
        }
        let before = self.load_seen(id);
        let Some((now, expect)) = self.user_subscriptions(id, &def, before.as_ref())? else {
            return Ok(false);
        };
        let mut changed = false;
        if let Some(before) = &before {
            let gone = self.workshop_gone(&def);
            let left: Vec<&String> = before
                .items
                .iter()
                .filter(|i| !now.contains(*i) && !gone.contains(*i))
                .collect();
            if !left.is_empty() {
                let game = self.data.game(id);
                for name in umm_store::list_profiles(&game) {
                    let mut p = umm_store::load_profile(&game, &name)?;
                    let mut add: Vec<umm_store::ProfileEntry> = left
                        .iter()
                        .filter(|i| !p.mods.iter().any(|e| e.workshop_item() == Some(i.as_str())))
                        .map(|i| {
                            umm_store::ProfileEntry::new(
                                format!("{}{i}", umm_store::WORKSHOP_PREFIX),
                                true,
                            )
                        })
                        .collect();
                    if !add.is_empty() {
                        p.mods.append(&mut add);
                        umm_store::save_profile(&game, &p)?;
                        changed = true;
                    }
                }
            }
            if before.items == now && before.expect == expect {
                return Ok(changed);
            }
        }
        self.save_seen(
            id,
            &Seen {
                version: VERSION,
                items: now,
                expect,
                playing: before.and_then(|b| b.playing),
            },
        )?;
        Ok(changed)
    }

    /// The user's own subscriptions to the game's items, as they are outside a session (its
    /// changes not counted), with the undone changes Steam's files do not show yet (`seen`'s,
    /// less those they now show). `None` when Steam records nothing of the game's Workshop.
    fn user_subscriptions(
        &self,
        id: &str,
        def: &umm_gamedef::GameDef,
        seen: Option<&Seen>,
    ) -> Result<Option<(BTreeSet<String>, Expect)>> {
        let Some(mut now) = self.workshop_subscribed_ids(def) else {
            return Ok(None);
        };
        for (item, subscribe) in self.pending_subscription_changes(id)? {
            if subscribe {
                now.remove(&item);
            } else {
                now.insert(item);
            }
        }
        let mut expect = seen.map(|b| b.expect.clone()).unwrap_or_default();
        let unix = umm_store::fsutil::unix_now();
        expect.retain(|item, (subscribed, at)| {
            if now.contains(item) == *subscribed || unix.saturating_sub(*at) > EXPECT_SECS {
                return false;
            }
            if *subscribed {
                now.insert(item.clone());
            } else {
                now.remove(item);
            }
            true
        });
        Ok(Some((now, expect)))
    }

    /// Notes the user's subscriptions as a session with the profile starts, to tell those they
    /// make while playing (in a game's own Workshop menu): see
    /// [`Self::end_session_subscriptions`].
    pub fn begin_session_subscriptions(&self, id: &str, profile: &str) -> Result<()> {
        let def = self.def(id)?.def;
        if def.detect.steam_app_id.is_none() {
            return Ok(());
        }
        let seen = self.load_seen(id);
        let Some((now, expect)) = self.user_subscriptions(id, &def, seen.as_ref())? else {
            return Ok(());
        };
        let seen = seen.unwrap_or(Seen {
            version: VERSION,
            items: now.clone(),
            ..Default::default()
        });
        self.save_seen(
            id,
            &Seen {
                expect,
                playing: Some(Playing {
                    profile: profile.to_string(),
                    before: now,
                }),
                ..seen
            },
        )
    }

    /// Once a session is over (its changes undone): the items the user subscribed to while
    /// playing, which, for a game whose own list a profile writes, are added to the profile
    /// played, on. (A game that loads every subscribed item shows them in each profile, on,
    /// already.) Returns those added.
    pub fn end_session_subscriptions(&self, id: &str) -> Result<Vec<String>> {
        let def = self.def(id)?.def;
        let Some(mut seen) = self.load_seen(id) else {
            return Ok(Vec::new());
        };
        let Some(playing) = seen.playing.take() else {
            return Ok(Vec::new());
        };
        let mut added = Vec::new();
        if workshop_control(&def) == WorkshopControl::Profile {
            if let Some((now, expect)) = self.user_subscriptions(id, &def, Some(&seen))? {
                seen.expect = expect;
                let game = self.data.game(id);
                if let Ok(mut p) = umm_store::load_profile(&game, &playing.profile) {
                    for item in now.difference(&playing.before) {
                        if !p
                            .mods
                            .iter()
                            .any(|e| e.workshop_item() == Some(item.as_str()))
                        {
                            p.mods.push(umm_store::ProfileEntry::new(
                                format!("{}{item}", umm_store::WORKSHOP_PREFIX),
                                true,
                            ));
                            added.push(item.clone());
                        }
                    }
                    if !added.is_empty() {
                        umm_store::save_profile(&game, &p)?;
                    }
                }
            }
        }
        self.save_seen(id, &seen)?;
        Ok(added)
    }

    fn load_seen(&self, id: &str) -> Option<Seen> {
        read_json(&self.data.game(id).root().join(SEEN_FILE))
    }

    fn save_seen(&self, id: &str, seen: &Seen) -> Result<()> {
        Ok(write_json(
            &self.data.game(id).root().join(SEEN_FILE),
            seen,
        )?)
    }

    /// Notes that the user subscribes to `item` (`subscribed`) or not, as a session's change to
    /// it was just undone, until Steam's files show it (see [`Self::keep_unsubscribed`]).
    fn expect_subscription(&self, id: &str, item: &str, subscribed: bool) -> Result<()> {
        let mut seen = self.load_seen(id).unwrap_or(Seen {
            version: VERSION,
            ..Default::default()
        });
        seen.expect.insert(
            item.to_string(),
            (subscribed, umm_store::fsutil::unix_now()),
        );
        self.save_seen(id, &seen)
    }

    /// The subscription changes a session with the profile needs, as `(item, subscribe)`, by
    /// item: subscribing to the profile's enabled Workshop items the user does not subscribe
    /// to, and, for a game that loads every subscribed item, unsubscribing from the user's
    /// that the profile turns off. Items Steam no longer shows are left as they are. Empty for
    /// a game not on Steam.
    pub fn plan_subscriptions(&self, id: &str, profile_name: &str) -> Result<Vec<(String, bool)>> {
        let def = self.def(id)?.def;
        if def.detect.steam_app_id.is_none() {
            return Ok(Vec::new());
        }
        let profile = umm_store::load_profile(&self.data.game(id), profile_name)?;
        let subscribed = self.workshop_subscribed_ids(&def).unwrap_or_default();
        let gone = self.workshop_gone(&def);
        let all_load = workshop_control(&def) == WorkshopControl::Steam;
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for e in &profile.mods {
            let Some(item) = e.workshop_item() else {
                continue;
            };
            if gone.contains(item) || !seen.insert(item.to_string()) {
                continue;
            }
            let has = subscribed.contains(item);
            if e.enabled && !has {
                out.push((item.to_string(), true));
            } else if !e.enabled && has && all_load {
                out.push((item.to_string(), false));
            }
        }
        out.sort();
        Ok(out)
    }

    /// Sends one request, a gap after the one before (`first` for none), waiting and trying
    /// again while Steam asks UMM to slow down.
    fn send(
        &self,
        client: &mut dyn SteamClient,
        app: u32,
        item: &str,
        subscribe: bool,
        first: &mut bool,
    ) -> Outcome {
        let p = self.pacing;
        if !std::mem::replace(first, false) {
            std::thread::sleep(p.gap);
        }
        let mut wait = p.first_wait;
        for attempt in 1..=p.tries.max(1) {
            match client.set(app, item, subscribe) {
                Outcome::RateLimited if attempt < p.tries => {
                    std::thread::sleep(wait);
                    wait = (wait * 2).min(p.max_wait);
                }
                o => return o,
            }
        }
        Outcome::RateLimited
    }

    /// Changes the user's subscriptions for a session with the profile (see
    /// [`Self::plan_subscriptions`]), recorded first so the changes are undone however the
    /// session ends. `None` when there is nothing to change. Without a `client`, a profile that
    /// needs changes is refused. Stops at the first request Steam turns down for want of a
    /// sign-in (what was changed stays recorded, to undo); a change Steam refuses, or one left
    /// unsent while Steam keeps asking UMM to slow down, is reported and the rest go on.
    pub fn apply_subscriptions(
        &self,
        id: &str,
        profile_name: &str,
        client: Option<&mut dyn SteamClient>,
    ) -> Result<Option<SubReport>> {
        if self.subscriptions_pending(id) {
            return Err(CoreError::Invalid(format!(
                "\"{id}\" has Workshop subscriptions from an earlier session not restored yet; \
                 restore them first"
            )));
        }
        let plan = self.plan_subscriptions(id, profile_name)?;
        if plan.is_empty() {
            return Ok(None);
        }
        let def = self.def(id)?.def;
        let app = def.detect.steam_app_id.unwrap_or_default();
        let Some(client) = client else {
            return Err(no_client(&format!(
                "Playing {} with this profile",
                def.name
            )));
        };
        // Each item on the Workshop the profile names it on.
        let profile = umm_store::load_profile(&self.data.game(id), profile_name)?;
        let item_app = |item: &str| {
            profile
                .mods
                .iter()
                .find(|e| e.workshop_item() == Some(item))
                .and_then(|e| e.app)
                .filter(|a| *a != app)
        };
        let mut r = Record {
            version: VERSION,
            app_id: app,
            profile: profile_name.to_string(),
            started_unix: umm_store::fsutil::unix_now(),
            changes: plan
                .into_iter()
                .map(|(item, subscribe)| Change {
                    app: item_app(&item),
                    item,
                    subscribe,
                    state: State::Planned,
                    why: None,
                })
                .collect(),
        };
        let mut report = SubReport::default();
        let mut first = true;
        let mut halted: Option<String> = None;
        for i in 0..r.changes.len() {
            let (item, subscribe) = (r.changes[i].item.clone(), r.changes[i].subscribe);
            let on = r.changes[i].app.unwrap_or(app);
            if let Some(why) = &halted {
                r.changes[i].state = State::Failed;
                r.changes[i].why = Some(why.clone());
                report.failed.push((item, why.clone()));
                continue;
            }
            // Recorded as sent before it is: should UMM stop before Steam's answer, it is undone.
            r.changes[i].state = State::Sent;
            self.save_record(id, &r)?;
            match self.send(client, on, &item, subscribe, &mut first) {
                Outcome::Done => {
                    r.changes[i].state = State::Applied;
                    report.done(&item, subscribe);
                }
                Outcome::SignIn => {
                    // Not made: the rest are not sent. What was made stays recorded, to undo.
                    r.changes[i].state = State::Failed;
                    for c in r.changes.iter_mut().filter(|c| c.state == State::Planned) {
                        c.state = State::Failed;
                    }
                    self.save_record(id, &r)?;
                    return Err(sign_in());
                }
                Outcome::RateLimited => {
                    let why =
                        "Steam is getting too many requests; try again in a while".to_string();
                    r.changes[i].state = State::Failed;
                    r.changes[i].why = Some(why.clone());
                    report.failed.push((item, why.clone()));
                    halted = Some(why);
                }
                Outcome::Failed(why) => {
                    r.changes[i].state = State::Failed;
                    r.changes[i].why = Some(why.clone());
                    report.failed.push((item, why));
                }
            }
        }
        self.save_record(id, &r)?;
        Ok(Some(report))
    }

    /// Undoes the game's subscription changes from a session: `None` when there are none. A
    /// change that cannot be undone now stays recorded, to try again; without a `client`,
    /// nothing is tried. Stops at the first request Steam turns down for want of a sign-in.
    pub fn restore_subscriptions(
        &self,
        id: &str,
        client: Option<&mut dyn SteamClient>,
    ) -> Result<Option<SubReport>> {
        let Some(mut r) = self.load_record(id)? else {
            return Ok(None);
        };
        let Some(client) = client else {
            return Err(no_client("Restoring the game's Workshop subscriptions"));
        };
        let mut report = SubReport::default();
        let mut first = true;
        // Undone last first, as files are.
        for i in (0..r.changes.len()).rev() {
            if !r.changes[i].made() {
                continue;
            }
            let (item, undo) = (r.changes[i].item.clone(), !r.changes[i].subscribe);
            let on = r.changes[i].app.unwrap_or(r.app_id);
            match self.send(client, on, &item, undo, &mut first) {
                Outcome::Done => {
                    // Noted before the record forgets it: Steam's own files show it a moment
                    // later.
                    self.expect_subscription(id, &item, undo)?;
                    r.changes[i].state = State::Reverted;
                    r.changes[i].why = None;
                    report.done(&item, undo);
                }
                Outcome::SignIn => {
                    self.save_record(id, &r)?;
                    return Err(sign_in());
                }
                Outcome::RateLimited => {
                    let why =
                        "Steam is getting too many requests; UMM tries again later".to_string();
                    r.changes[i].why = Some(why.clone());
                    report.failed.push((item, why));
                }
                Outcome::Failed(why) => {
                    r.changes[i].why = Some(why.clone());
                    report.failed.push((item, why));
                }
            }
            self.save_record(id, &r)?;
        }
        self.save_record(id, &r)?;
        Ok(Some(report))
    }

    /// The subscription changes still to undo, by game: `(item, subscribed for the session)`.
    pub fn pending_subscription_changes(&self, id: &str) -> Result<Vec<(String, bool)>> {
        Ok(self
            .load_record(id)?
            .map(|r| {
                r.changes
                    .into_iter()
                    .filter(Change::made)
                    .map(|c| (c.item, c.subscribe))
                    .collect()
            })
            .unwrap_or_default())
    }
}

/// How UMM waits for Steam to download the items subscribed to for a session: it looks at
/// Steam's files every `poll`. Steam has `start` to show it is at work on them (a download
/// queued in its record, or files being downloaded); once it is, the wait goes on while the
/// download moves, and ends once nothing has for `stall`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DownloadWait {
    pub poll: Duration,
    pub start: Duration,
    pub stall: Duration,
}

impl Default for DownloadWait {
    fn default() -> Self {
        DownloadWait {
            poll: Duration::from_millis(500),
            start: Duration::from_secs(10),
            stall: Duration::from_secs(30),
        }
    }
}

/// How waiting for the downloads ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadEnd {
    /// Steam has every item.
    Done,
    /// Nothing changed for a while: the game starts without waiting longer.
    Stalled,
    /// The user chose to launch without waiting.
    Skipped,
    /// The game downloads its items itself when it starts (Steam's older Workshop).
    GameDownloads,
}

impl Session {
    /// Waits until Steam has downloaded these Workshop items of the game, telling `progress`
    /// how many of how many it has whenever that, or Steam's record, changes. Ends early when
    /// `skip` says so, or when nothing has changed for a while (see [`DownloadWait`]).
    pub fn wait_for_downloads(
        &self,
        id: &str,
        items: &[String],
        skip: &dyn Fn() -> bool,
        progress: &mut dyn FnMut(usize, usize),
    ) -> Result<DownloadEnd> {
        let def = self.def(id)?;
        if crate::games::integration(&def.def)
            .and_then(|g| g.workshop_downloads(self, &def))
            .is_some()
        {
            return Ok(DownloadEnd::GameDownloads);
        }
        let total = items.len();
        let begun = std::time::Instant::now();
        // Steam has shown it is at work on the items: from then on, waited for while it moves.
        let mut working = false;
        let mut first = None;
        let mut last = None;
        let mut moved = begun;
        loop {
            let have = self.workshop_folders(&def.def);
            let done = items
                .iter()
                .filter(|i| have.contains_key(i.as_str()))
                .count();
            let activity = self.workshop_activity(&def.def);
            working |= activity.working() || first.is_some_and(|f| done > f);
            first.get_or_insert(done);
            let now = (done, activity);
            if last.as_ref().map(|(d, _)| *d) != Some(done) {
                progress(done, total);
            }
            if last.as_ref() != Some(&now) {
                last = Some(now);
                moved = std::time::Instant::now();
            }
            if done == total {
                return Ok(DownloadEnd::Done);
            }
            if skip() {
                return Ok(DownloadEnd::Skipped);
            }
            let given_up = if working {
                moved.elapsed() >= self.download_wait.stall
            } else {
                begun.elapsed() >= self.download_wait.start
            };
            if given_up {
                return Ok(DownloadEnd::Stalled);
            }
            std::thread::sleep(self.download_wait.poll);
        }
    }
}
