//! Steam Workshop collections: a list of a game's Workshop items (and of other collections)
//! someone put together, like a Nexus Mods collection. UMM lists one as a checklist against
//! a profile, and adds its items to the profile, where each is subscribed to only while the
//! profile is played, as any Workshop item added in UMM. The profile notes the collection as
//! it was, so that opening it again shows what its author added or dropped since.
//!
//! Steam's public `GetCollectionDetails` says what a collection holds, and
//! `GetPublishedFileDetails` what each item is; neither needs a key. Steam does not say there
//! which items an item requires: [`super::workshop_requirements`] finds them.

use super::workshop::workshop_app;
use crate::{CoreError, Result, Session};
use std::collections::{BTreeMap, BTreeSet};
use umm_sources::workshop::{fetch_collections, fetch_details, CollectionChild, WorkshopDetails};
use umm_store::{CollectionRecord, Profile, ProfileEntry, WORKSHOP_PREFIX};

pub use umm_sources::workshop::parse_item_id;

/// How deep collections inside collections are followed.
const MAX_DEPTH: usize = 4;

/// Where an item of a collection stands for a profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemState {
    /// In the profile, turned on.
    On,
    /// In the profile, turned off.
    Off,
    /// Subscribed to on Steam, not in the profile.
    Subscribed,
    /// Neither: adding it subscribes to it while the profile is played.
    Missing,
    /// Steam no longer shows it (removed from the Workshop, or private).
    Gone,
    /// An item of another game's Workshop.
    OtherGame,
}

impl ItemState {
    /// Whether adding the collection adds it (or turns it on).
    pub fn addable(self) -> bool {
        matches!(
            self,
            ItemState::Off | ItemState::Subscribed | ItemState::Missing
        )
    }
}

/// An item of a collection, for a profile.
#[derive(Debug, Clone)]
pub struct CollectionItem {
    pub id: String,
    pub details: Option<WorkshopDetails>,
    pub state: ItemState,
    /// Added to the collection since the profile last added it.
    pub new: bool,
}

/// A collection, checked against a profile.
#[derive(Debug, Clone)]
pub struct CollectionCheck {
    pub id: String,
    pub details: WorkshopDetails,
    /// Its items in its order, those of the collections in it included, each once.
    pub items: Vec<CollectionItem>,
    /// Items the profile got from it that it no longer holds, still in the profile.
    pub dropped: Vec<CollectionItem>,
    /// The profile added it before.
    pub added_before: bool,
    /// Steam answered only in part: some items may lack their details.
    pub partial: bool,
}

/// What adding a collection to a profile did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CollectionAdded {
    /// Items added to the profile.
    pub added: usize,
    /// Items it had turned off, turned on.
    pub turned_on: usize,
    /// Items left out: removed from the Workshop, private, or another game's.
    pub skipped: usize,
}

/// Where Workshop items stand for a profile: what it has of them, what the user subscribes
/// to, and the game's Workshops (`apps`: its own, and the one of the game a mod loader app
/// runs).
pub(super) struct Standing {
    in_profile: BTreeMap<String, bool>,
    subscribed: BTreeSet<String>,
    apps: Vec<u32>,
}

impl Standing {
    pub(super) fn new(s: &Session, def: &umm_gamedef::GameDef, prof: &Profile) -> Self {
        Standing {
            in_profile: prof.workshop().map(|(i, on)| (i.to_string(), on)).collect(),
            subscribed: s
                .workshop_subscribed_ids(def)
                .unwrap_or_default()
                .into_iter()
                .collect(),
            apps: Session::workshop_apps(def),
        }
    }

    /// Where `item` stands, with its details if Steam gave them, and the items Steam no
    /// longer shows (`gone`).
    pub(super) fn state(
        &self,
        item: &str,
        details: Option<&WorkshopDetails>,
        gone: &BTreeSet<String>,
    ) -> ItemState {
        match self.in_profile.get(item) {
            Some(true) => ItemState::On,
            Some(false) => ItemState::Off,
            None if gone.contains(item) => ItemState::Gone,
            None if details.is_some_and(|d| d.app_id != 0 && !self.apps.contains(&d.app_id)) => {
                ItemState::OtherGame
            }
            None if self.subscribed.contains(item) => ItemState::Subscribed,
            None => ItemState::Missing,
        }
    }
}

/// A collection's items in its order: the collections it holds expanded where they stand,
/// each item once.
fn flatten(
    root: &str,
    held: &BTreeMap<String, Vec<CollectionChild>>,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<String>,
) {
    if !seen.insert(root.to_string()) {
        return;
    }
    for c in held.get(root).into_iter().flatten() {
        if c.collection {
            flatten(&c.id, held, seen, out);
        } else if seen.insert(c.id.clone()) {
            out.push(c.id.clone());
        }
    }
}

impl Session {
    /// A Workshop collection (its id, or a link to it), with each of its items checked against
    /// the profile and Steam's record. Refused for another game's collection, and for an id
    /// that is an item, not a collection.
    pub fn workshop_collection(
        &self,
        id: &str,
        profile: &str,
        collection: &str,
    ) -> Result<CollectionCheck> {
        let def = self.def(id)?.def;
        let app = workshop_app(&def, false)?;
        let cid = parse_item_id(collection).ok_or_else(|| {
            CoreError::Invalid(format!(
                "\"{collection}\" is not a Workshop collection's link or id"
            ))
        })?;
        // What it holds, and what the collections in it hold, a level at a time.
        let unreachable = || CoreError::Invalid("Steam's Workshop could not be reached".into());
        let mut held = fetch_collections(self.http(), &[cid.as_str()]).ok_or_else(unreachable)?;
        if !held.contains_key(&cid) {
            return Err(CoreError::Invalid(format!(
                "Workshop item {cid} is not a collection (or is no longer shown)"
            )));
        }
        let mut level: Vec<String> = vec![cid.clone()];
        for _ in 0..MAX_DEPTH {
            let next: Vec<String> = level
                .iter()
                .flat_map(|c| held.get(c).into_iter().flatten())
                .filter(|c| c.collection && !held.contains_key(&c.id))
                .map(|c| c.id.clone())
                .collect();
            if next.is_empty() {
                break;
            }
            let ids: Vec<&str> = next.iter().map(String::as_str).collect();
            held.extend(fetch_collections(self.http(), &ids).ok_or_else(unreachable)?);
            level = next;
        }
        let mut items = Vec::new();
        flatten(&cid, &held, &mut BTreeSet::new(), &mut items);

        let prof = umm_store::load_profile(&self.data.game(id), profile)?;
        let record = prof.collections.iter().find(|r| r.id == cid);
        let in_profile: BTreeMap<&str, bool> = prof.workshop().collect();
        let dropped_ids: Vec<String> = record
            .map(|r| {
                r.items
                    .iter()
                    .filter(|i| !items.contains(i) && in_profile.contains_key(i.as_str()))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();

        // Their details, the collection's own too.
        let ask: Vec<&str> = std::iter::once(cid.as_str())
            .chain(items.iter().map(String::as_str))
            .chain(dropped_ids.iter().map(String::as_str))
            .collect();
        let (details, gone, complete) = fetch_details(self.http(), &ask);
        let own = details.get(&cid).cloned().unwrap_or_default();
        if own.app_id != 0 && own.app_id != app {
            return Err(CoreError::Invalid(format!(
                "this collection is for another game's Workshop (Steam app {}), not {}'s",
                own.app_id, def.name
            )));
        }
        let standing = Standing::new(self, &def, &prof);
        let item = |i: &String| {
            let d = details.get(i).cloned();
            let state = standing.state(i, d.as_ref(), &gone);
            CollectionItem {
                id: i.clone(),
                details: d,
                state,
                new: record.is_some_and(|r| !r.items.contains(i)),
            }
        };
        Ok(CollectionCheck {
            items: items.iter().map(item).collect(),
            dropped: dropped_ids.iter().map(item).collect(),
            id: cid,
            details: own,
            added_before: record.is_some(),
            partial: !complete,
        })
    }

    /// Adds a collection's items to the profile, in its order and turned on (turning on those
    /// it had turned off), and notes the collection in the profile. Removed, private and other
    /// games' items are left out. Nothing is downloaded now: each item is subscribed to while
    /// the profile is played.
    pub fn add_workshop_collection(
        &self,
        id: &str,
        profile: &str,
        collection: &str,
    ) -> Result<CollectionAdded> {
        let check = self.workshop_collection(id, profile, collection)?;
        let mut prof = umm_store::load_profile(&self.data.game(id), profile)?;
        let done = add_to(&mut prof, &check);
        self.save_profile(id, &prof)?;
        Ok(done)
    }

    /// A new profile with the collection's items, and nothing else.
    pub fn new_profile_from_collection(
        &self,
        id: &str,
        name: &str,
        collection: &str,
    ) -> Result<CollectionAdded> {
        if self
            .profiles(id)
            .iter()
            .any(|p| p.eq_ignore_ascii_case(name))
        {
            return Err(CoreError::Invalid(format!(
                "a profile named \"{name}\" already exists"
            )));
        }
        // Checked before the profile exists, so a collection that cannot be listed leaves none.
        let check = self.workshop_collection(id, &self.main_profile(id), collection)?;
        let mut prof = self.create_profile(id, name, None)?;
        let fresh = CollectionCheck {
            items: check
                .items
                .into_iter()
                .map(|mut i| {
                    if i.state.addable() || matches!(i.state, ItemState::On) {
                        i.state = ItemState::Missing;
                    }
                    i.new = false;
                    i
                })
                .collect(),
            dropped: Vec::new(),
            added_before: false,
            ..check
        };
        let done = add_to(&mut prof, &fresh);
        self.save_profile(id, &prof)?;
        Ok(done)
    }

    /// Removes from the profile the items it got from the collection that the collection no
    /// longer holds. Returns how many.
    pub fn remove_collection_dropped(
        &self,
        id: &str,
        profile: &str,
        collection: &str,
    ) -> Result<usize> {
        let check = self.workshop_collection(id, profile, collection)?;
        let mut prof = umm_store::load_profile(&self.data.game(id), profile)?;
        let drop: BTreeSet<String> = check
            .dropped
            .iter()
            .map(|i| format!("{WORKSHOP_PREFIX}{}", i.id))
            .collect();
        let before = prof.mods.len();
        prof.mods.retain(|e| !drop.contains(&e.id));
        let n = before - prof.mods.len();
        if let Some(r) = prof.collections.iter_mut().find(|r| r.id == check.id) {
            r.items = check.items.iter().map(|i| i.id.clone()).collect();
        }
        self.save_profile(id, &prof)?;
        Ok(n)
    }
}

/// Adds the checked collection's items to `prof`, and notes the collection as it is now.
fn add_to(prof: &mut Profile, check: &CollectionCheck) -> CollectionAdded {
    let mut done = CollectionAdded::default();
    for i in &check.items {
        let entry = format!("{WORKSHOP_PREFIX}{}", i.id);
        match i.state {
            ItemState::On => {}
            ItemState::Off => {
                if let Some(e) = prof.mods.iter_mut().find(|e| e.id == entry) {
                    e.enabled = true;
                    done.turned_on += 1;
                }
            }
            ItemState::Subscribed | ItemState::Missing => {
                prof.mods.push(ProfileEntry::new(entry, true));
                done.added += 1;
            }
            ItemState::Gone | ItemState::OtherGame => done.skipped += 1,
        }
    }
    let record = CollectionRecord {
        id: check.id.clone(),
        title: check.details.title.clone(),
        items: check.items.iter().map(|i| i.id.clone()).collect(),
    };
    match prof.collections.iter_mut().find(|r| r.id == check.id) {
        Some(r) => *r = record,
        None => prof.collections.push(record),
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::Arc;
    use umm_sources::net::FakeHttp;
    use umm_sources::workshop::{COLLECTION_URL, DETAILS_URL};

    const GAME: &str = "l4d2";

    fn collections(list: &[(&str, &[(&str, bool)])]) -> Vec<u8> {
        let details: Vec<serde_json::Value> = list
            .iter()
            .map(|(id, children)| {
                serde_json::json!({
                    "publishedfileid": id, "result": 1,
                    "children": children.iter().enumerate().map(|(n, (c, coll))| serde_json::json!({
                        "publishedfileid": c, "sortorder": n, "filetype": if *coll { 2 } else { 0 }
                    })).collect::<Vec<_>>()
                })
            })
            .collect();
        serde_json::json!({"response": {"result": 1, "collectiondetails": details}})
            .to_string()
            .into_bytes()
    }

    fn details(list: &[(&str, u32)], gone: &[&str]) -> Vec<u8> {
        let mut d: Vec<serde_json::Value> = list
            .iter()
            .map(|(id, app)| {
                serde_json::json!({
                    "publishedfileid": id, "result": 1, "title": format!("Item {id}"),
                    "consumer_app_id": app
                })
            })
            .collect();
        d.extend(
            gone.iter()
                .map(|id| serde_json::json!({"publishedfileid": id, "result": 9})),
        );
        serde_json::json!({"response": {"publishedfiledetails": d}})
            .to_string()
            .into_bytes()
    }

    fn session(http: Arc<FakeHttp>) -> (tempfile::TempDir, Session) {
        let tmp = tempfile::tempdir().unwrap();
        let s = Session::open_with(Some(tmp.path().join("data")), http).unwrap();
        let path = s.data.game(GAME).def_path();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            "schema = 1\nname = \"L4D2\"\n[detect]\nsteam_app_id = 550\n\
             [[install]]\nmatch = \"**\"\ntarget = \"\"\n",
        )
        .unwrap();
        (tmp, s)
    }

    #[test]
    fn a_collection_is_listed_against_a_profile_and_added() {
        // Collection 100: item 1, collection 200 (items 3 and 1 again), items 2 and 4
        // (removed), and item 5, another game's.
        let http = Arc::new(
            FakeHttp::default()
                .with_post(
                    COLLECTION_URL,
                    "publishedfileids%5B0%5D=100",
                    collections(&[(
                        "100",
                        &[
                            ("1", false),
                            ("200", true),
                            ("2", false),
                            ("4", false),
                            ("5", false),
                        ],
                    )]),
                )
                .with_post(
                    COLLECTION_URL,
                    "publishedfileids%5B0%5D=200",
                    collections(&[("200", &[("3", false), ("1", false)])]),
                )
                .with_post(
                    DETAILS_URL,
                    "itemcount",
                    details(
                        &[("100", 550), ("1", 550), ("3", 550), ("2", 550), ("5", 620)],
                        &["4"],
                    ),
                )
                .with_error(
                    "https://steamcommunity.com/sharedfiles/filedetails/?id=4",
                    500,
                    "",
                ),
        );
        let (_tmp, s) = session(http.clone());
        let mut p = s.profile(GAME, "Default").unwrap();
        p.mods.push(ProfileEntry::new("workshop:2", false));
        s.save_profile(GAME, &p).unwrap();

        let link = "https://steamcommunity.com/sharedfiles/filedetails/?id=100";
        let c = s.workshop_collection(GAME, "Default", link).unwrap();
        assert_eq!(c.details.title, "Item 100");
        let got: Vec<(&str, ItemState)> =
            c.items.iter().map(|i| (i.id.as_str(), i.state)).collect();
        assert_eq!(
            got,
            [
                ("1", ItemState::Missing),
                ("3", ItemState::Missing),
                ("2", ItemState::Off),
                ("4", ItemState::Gone),
                ("5", ItemState::OtherGame),
            ]
        );
        assert!(!c.added_before);

        let done = s.add_workshop_collection(GAME, "Default", "100").unwrap();
        assert_eq!(
            done,
            CollectionAdded {
                added: 2,
                turned_on: 1,
                skipped: 2
            }
        );
        let p = s.profile(GAME, "Default").unwrap();
        let entries: Vec<(&str, bool)> = p.workshop().collect();
        assert_eq!(entries, [("2", true), ("1", true), ("3", true)]);
        assert_eq!(p.collections[0].items, ["1", "3", "2", "4", "5"]);

        // The author drops item 3 and adds item 6: shown as such, and the profile keeps 3
        // until asked to remove it.
        let http2 = FakeHttp::default()
            .with_post(
                COLLECTION_URL,
                "publishedfileids%5B0%5D=100",
                collections(&[("100", &[("1", false), ("2", false), ("6", false)])]),
            )
            .with_post(
                DETAILS_URL,
                "itemcount",
                details(
                    &[("100", 550), ("1", 550), ("2", 550), ("6", 550), ("3", 550)],
                    &[],
                ),
            );
        let s2 = Session::open_with(Some(s.data.root().to_path_buf()), Arc::new(http2)).unwrap();
        let c = s2.workshop_collection(GAME, "Default", "100").unwrap();
        assert!(c.added_before);
        let new: Vec<&str> = c
            .items
            .iter()
            .filter(|i| i.new)
            .map(|i| i.id.as_str())
            .collect();
        assert_eq!(new, ["6"]);
        let dropped: Vec<&str> = c.dropped.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(dropped, ["3"]);
        assert_eq!(
            s2.remove_collection_dropped(GAME, "Default", "100")
                .unwrap(),
            1
        );
        let p = s2.profile(GAME, "Default").unwrap();
        assert!(!p.mods.iter().any(|e| e.id == "workshop:3"));

        // A new profile from it has only its items, all on.
        let done = s2
            .new_profile_from_collection(GAME, "Collection", "100")
            .unwrap();
        assert_eq!(done.added, 3);
        let p = s2.profile(GAME, "Collection").unwrap();
        let entries: Vec<(&str, bool)> = p.workshop().collect();
        assert_eq!(entries, [("1", true), ("2", true), ("6", true)]);
        assert!(s2
            .new_profile_from_collection(GAME, "collection", "100")
            .is_err());
    }

    #[test]
    fn an_item_or_another_games_collection_is_refused() {
        let http = Arc::new(
            FakeHttp::default()
                .with_post(
                    COLLECTION_URL,
                    "publishedfileids%5B0%5D=7",
                    br#"{"response":{"result":1,"collectiondetails":[{"publishedfileid":"7","result":9}]}}"#.to_vec(),
                )
                .with_post(
                    COLLECTION_URL,
                    "publishedfileids%5B0%5D=8",
                    collections(&[("8", &[("1", false)])]),
                )
                .with_post(DETAILS_URL, "itemcount", details(&[("8", 620), ("1", 620)], &[])),
        );
        let (_tmp, s) = session(http);
        let err = s.workshop_collection(GAME, "Default", "7").unwrap_err();
        assert!(err.to_string().contains("not a collection"), "{err}");
        let err = s.workshop_collection(GAME, "Default", "8").unwrap_err();
        assert!(err.to_string().contains("another game"), "{err}");
        assert!(s
            .workshop_collection(GAME, "Default", "left 4 dead")
            .is_err());
    }
}
