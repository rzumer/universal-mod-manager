//! Steam Workshop items of a Steam game: the ones subscribed to on this machine and the ones
//! downloaded, as Steam records them, with their titles and pictures from Steam's public
//! `GetPublishedFileDetails` (no key needed).
//!
//! Steam downloads each item into `steamapps/workshop/content/<app id>/<item id>/` in the
//! game's library, and lists them in `steamapps/workshop/appworkshop_<app id>.acf`. UMM only
//! reads these: subscribing and browsing happen in the Steam client, which UMM opens on the
//! item's or the game's Workshop page.

pub use super::workshop_collections::{
    parse_item_id, CollectionAdded, CollectionCheck, CollectionItem, ItemState,
};
pub use super::workshop_requirements::{RequiredItem, Requirements};
use crate::{CompiledDef, CoreError, Result, Session};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use umm_gamedef::GameDef;
pub use umm_sources::workshop::{
    browse_url, item_page, workshop_page, WorkshopDetails, WorkshopFound, WorkshopPage,
    WorkshopQuery, WorkshopSort, DETAILS_URL,
};
use umm_sources::workshop::{
    content_dir, fetch_details, read_browse, read_record, read_subscriptions, record_file,
    steamapps_of, subscriptions_file, with_subscriptions, Recorded,
};

/// Details older than this are asked for again.
const MAX_AGE_SECS: u64 = 6 * 3600;

/// A Workshop item for the game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkshopItem {
    /// Its id on the Workshop.
    pub id: String,
    /// Subscribed to by an account on this machine.
    pub subscribed: bool,
    /// Its downloaded files, if Steam has them.
    pub folder: Option<PathBuf>,
    /// Size on disk, as Steam records it.
    pub size: u64,
    /// When the downloaded version was published (Unix time); 0 if not downloaded.
    pub updated_unix: u64,
    /// When the newest version Steam knows of was published, as it records it.
    pub latest_unix: u64,
    /// Its details from Steam, when known.
    pub details: Option<WorkshopDetails>,
    /// Named by one of the game's profiles without being subscribed to: added in UMM, and
    /// subscribed to only while a session needs it.
    pub added: bool,
    /// Steam no longer shows it (removed from the Workshop, or made private), as UMM last heard.
    pub gone: bool,
    /// It is on the Workshop of the game a mod loader app runs (Terraria's, for tModLoader),
    /// not the game's own.
    pub base: bool,
}

impl WorkshopItem {
    /// When the item was last updated on the Workshop, as far as UMM knows (Unix time); 0 when
    /// nothing says.
    pub fn newest_unix(&self) -> u64 {
        let listed = self.details.as_ref().map_or(0, |d| d.time_updated);
        listed.max(self.latest_unix).max(self.updated_unix)
    }

    /// Steam has a newer version than the one downloaded (it downloads it on its own).
    pub fn update_pending(&self) -> bool {
        self.folder.is_some() && self.updated_unix > 0 && self.newest_unix() > self.updated_unix
    }
}

/// The game's Workshop items.
#[derive(Debug, Clone)]
pub struct WorkshopList {
    pub app_id: u32,
    /// Subscribed or downloaded items, by title (else id).
    pub items: Vec<WorkshopItem>,
    /// Steam's folder of downloaded items, if the game has one.
    pub content_dir: Option<PathBuf>,
    /// Steam could not be reached: details are an older copy, or missing.
    pub stale: bool,
    /// The game downloads its items itself when it starts, into its own folder, not Steam
    /// (Steam's older Workshop: Crusader Kings II).
    pub game_downloads: bool,
    /// Items the user unsubscribed from were added to the profiles that had them on (see
    /// [`Session::keep_unsubscribed`]): profiles shown should be read again.
    pub profiles_changed: bool,
}

/// Details kept between runs, by item id.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(super) struct Cache {
    fetched_unix: u64,
    items: BTreeMap<String, WorkshopDetails>,
    /// Items Steam does not show (removed, private): not asked about again until refreshed.
    #[serde(default)]
    gone: std::collections::BTreeSet<String>,
    /// When Steam last answered only in part (offline, too many requests): not asked again
    /// before [`RETRY_SECS`] after, unless refreshed.
    #[serde(default, skip_serializing_if = "is_zero")]
    partial_unix: u64,
    /// The items each item requires, as its page said (see [`super::workshop_requirements`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) requires: BTreeMap<String, Required>,
}

/// The items an item requires, as its page said for the version of it last updated at
/// `time_updated`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(super) struct Required {
    pub time_updated: u64,
    pub items: Vec<String>,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// How long after an answer in part Steam is asked again by itself.
const RETRY_SECS: u64 = 10 * 60;

/// A game's app id, its folder of downloaded items, and Steam's record of them.
type GameRecord = (u32, Option<PathBuf>, Vec<(String, Recorded)>);

impl Session {
    pub(super) fn workshop_cache(&self, app_id: u32) -> PathBuf {
        self.data
            .root()
            .join("steam")
            .join("workshop")
            .join(format!("{app_id}.json"))
    }

    /// Steam's record of the game's items, and its folder of downloaded ones: read from disk
    /// only. `base`: those of the game a mod loader app runs (Terraria's, for tModLoader).
    fn workshop_record(&self, def: &GameDef, base: bool) -> Result<GameRecord> {
        let app_id = workshop_app(def, base)?;
        let root = self.install_path(def)?.map(|(r, _)| r);
        let steamapps = steamapps_of(app_id, root.as_deref());
        let record = steamapps
            .as_ref()
            .and_then(|s| fs::read_to_string(record_file(s, app_id)).ok())
            .map(|t| read_record(&t))
            .unwrap_or_default();
        let subs = subscriptions_file(app_id)
            .and_then(|f| fs::read_to_string(f).ok())
            .and_then(|t| read_subscriptions(&t));
        let record = with_subscriptions(record, subs);
        let content_dir = steamapps.as_ref().map(|s| content_dir(s, app_id));
        Ok((app_id, content_dir, record))
    }

    /// What Steam shows of downloading the game's Workshop items, from disk: whether its record
    /// has a download queued, and the files it is downloading into (its `downloads` and `temp`
    /// folders for the game).
    pub(crate) fn workshop_activity(&self, def: &GameDef) -> DownloadActivity {
        let Ok(app_id) = workshop_app(def, false) else {
            return DownloadActivity::default();
        };
        let root = self.install_path(def).ok().flatten().map(|(r, _)| r);
        let Some(steamapps) = steamapps_of(app_id, root.as_deref()) else {
            return DownloadActivity::default();
        };
        let queued =
            fs::read_to_string(record_file(&steamapps, app_id)).is_ok_and(|t| needs_download(&t));
        let mut activity = DownloadActivity {
            queued,
            ..Default::default()
        };
        for stage in ["downloads", "temp"] {
            staged(
                &steamapps
                    .join("workshop")
                    .join(stage)
                    .join(app_id.to_string()),
                &mut activity,
            );
        }
        activity
    }

    /// Steam's records of the game's Workshops: its own, then the one of the game a mod loader
    /// app runs (see [`WorkshopItem::base`]), when it has one.
    fn workshop_records(&self, def: &GameDef) -> Vec<GameRecord> {
        let bases: &[bool] = if def.detect.base_app_id.is_some() {
            &[false, true]
        } else {
            &[false]
        };
        bases
            .iter()
            .filter_map(|b| self.workshop_record(def, *b).ok())
            .collect()
    }

    /// The folder of each downloaded Workshop item of the game, by item id: from disk only,
    /// for deploys. Empty for a game not on Steam.
    pub(crate) fn workshop_folders(&self, def: &GameDef) -> BTreeMap<String, PathBuf> {
        let mut out = BTreeMap::new();
        for (_, content, record) in self.workshop_records(def) {
            let Some(content) = content else {
                continue;
            };
            out.extend(
                record
                    .into_iter()
                    .filter(|(_, r)| r.downloaded)
                    .map(|(id, _)| (content.join(&id), id))
                    .filter(|(f, _)| f.is_dir())
                    .map(|(f, id)| (id, f)),
            );
        }
        out
    }

    /// Steam's files that change when one of the game's items is subscribed to, downloaded
    /// or removed: its Workshop record (`appworkshop_<app>.acf`, once Steam has one) and its
    /// user's list of subscriptions (which may not be there yet).
    pub fn workshop_record_files(&self, id: &str, base: bool) -> Result<Vec<PathBuf>> {
        let def = self.def(id)?.def;
        let app_id = workshop_app(&def, base)?;
        let root = self.install_path(&def)?.map(|(r, _)| r);
        Ok(steamapps_of(app_id, root.as_deref())
            .map(|s| record_file(&s, app_id))
            .into_iter()
            .chain(subscriptions_file(app_id))
            .collect())
    }

    /// The Workshop page on Steam's community site: an item's, or the game's Workshop.
    pub fn workshop_web_page(&self, id: &str, item: Option<&str>, base: bool) -> Result<String> {
        let def = self.def(id)?.def;
        let app_id = workshop_app(&def, base)?;
        match item {
            Some(i) if !i.is_empty() && i.chars().all(|c| c.is_ascii_digit()) => {
                Ok(umm_sources::workshop::item_web_page(i))
            }
            Some(i) => Err(CoreError::Invalid(format!(
                "\"{i}\" is not a Workshop item id"
            ))),
            None => Ok(umm_sources::workshop::workshop_web_page(app_id)),
        }
    }

    /// The ids of the game's items Steam records as subscribed to: from disk only. `None` when
    /// Steam records none of its items (not a Steam game, or nothing known of its Workshop).
    pub(crate) fn workshop_subscribed_ids(
        &self,
        def: &GameDef,
    ) -> Option<std::collections::BTreeSet<String>> {
        let records = self.workshop_records(def);
        if records.iter().all(|(_, _, r)| r.is_empty()) {
            return None;
        }
        Some(
            records
                .into_iter()
                .flat_map(|(_, _, r)| r)
                .filter(|(_, r)| r.subscribed)
                .map(|(id, _)| id)
                .collect(),
        )
    }

    /// How many of the game's Workshop items are subscribed to: from disk only. 0 for a game
    /// not on Steam.
    pub fn workshop_subscribed(&self, def: &GameDef) -> usize {
        self.workshop_record(def, false)
            .map(|(_, _, record)| record.iter().filter(|(_, r)| r.subscribed).count())
            .unwrap_or(0)
    }

    /// The game's subscribed and downloaded Workshop items, with their details (asked of
    /// Steam when missing, older than a few hours, or with `refresh`): those of its own
    /// Workshop, then those of the game a mod loader app runs (see [`WorkshopItem::base`]).
    /// Refused for a game not on Steam.
    pub fn workshop_items(&self, id: &str, refresh: bool) -> Result<WorkshopList> {
        let compiled = self.def(id)?;
        // Subscriptions the user dropped stay on in the profiles that had them on. Not worth
        // failing the list over.
        let profiles_changed = self.keep_unsubscribed(id).unwrap_or(false);
        // The items the game's profiles name, Steam's or not: those added in UMM are listed too.
        let named = self.profile_workshop_items(id);
        let mut list = self.workshop_items_of(&compiled, false, refresh, &named)?;
        if compiled.def.detect.base_app_id.is_some() {
            let base = self.workshop_items_of(&compiled, true, refresh, &named)?;
            list.items.extend(base.items);
            list.stale |= base.stale;
        }
        list.profiles_changed = profiles_changed;
        Ok(list)
    }

    /// The items of one of the game's Workshops (`base`: see [`WorkshopItem::base`]); `named`,
    /// the items the game's profiles name, by the Workshop each is on.
    fn workshop_items_of(
        &self,
        compiled: &CompiledDef,
        base: bool,
        refresh: bool,
        named: &BTreeMap<String, u32>,
    ) -> Result<WorkshopList> {
        let def = &compiled.def;
        let (app_id, content_dir, mut record) = self.workshop_record(def, base)?;
        let legacy = self.legacy_mod_folder(compiled).filter(|_| !base);
        let named: std::collections::BTreeSet<String> = named
            .iter()
            .filter(|(_, a)| **a == app_id)
            .map(|(i, _)| i.clone())
            .collect();
        for item in &named {
            if !record.iter().any(|(i, _)| i == item) {
                record.push((item.clone(), Recorded::default()));
            }
        }

        // Details: the cached copy, completed from Steam when needed.
        let cache_file = self.workshop_cache(app_id);
        let mut cache = read_cache(&cache_file);
        let now = umm_store::fsutil::unix_now();
        let ids: Vec<&str> = record.iter().map(|r| r.0.as_str()).collect();
        // On the older Workshop, the file each item is finds what the game downloaded.
        let missing = ids.iter().any(|i| match cache.items.get(*i) {
            // (Not one from its page, which does not say.)
            Some(d) => legacy.is_some() && d.filename.is_empty() && !d.from_page,
            None => !cache.gone.contains(*i),
        });
        let old = now.saturating_sub(cache.fetched_unix) > MAX_AGE_SECS;
        // Steam answered in part a moment ago (too many requests, likely): left alone a while,
        // rather than asked again at every look, which keeps it answering so.
        let resting = now.saturating_sub(cache.partial_unix) < RETRY_SECS;
        let mut stale = resting && (missing || old);
        if !ids.is_empty() && (refresh || ((missing || old) && !resting)) {
            let (fresh, gone, complete) = fetch_details(self.http(), &ids);
            stale = !complete;
            cache.partial_unix = if complete { 0 } else { now };
            if !complete {
                // What did come back is still news; an item without an answer stays as it was.
                for id in fresh.keys() {
                    cache.gone.remove(id);
                }
                for id in &gone {
                    cache.items.remove(id);
                }
                cache.items.extend(fresh);
                cache.gone.extend(gone);
            } else {
                cache.items = fresh;
                cache.gone = gone;
                cache.fetched_unix = now;
            }
            if let Some(dir) = cache_file.parent() {
                let _ = fs::create_dir_all(dir);
            }
            let _ = umm_store::fsutil::write_atomic(
                &cache_file,
                &serde_json::to_vec(&cache).unwrap_or_default(),
            );
        }

        let descriptors = legacy
            .as_deref()
            .map(|m| legacy_descriptors(def, m, &cache.items))
            .unwrap_or_default();
        let mut items: Vec<WorkshopItem> = record
            .into_iter()
            .map(|(item, r)| {
                let folder = content_dir
                    .as_ref()
                    .map(|c| c.join(&item))
                    .filter(|f| r.downloaded && f.is_dir())
                    .or_else(|| legacy.clone().filter(|_| descriptors.contains_key(&item)));
                WorkshopItem {
                    details: cache.items.get(&item).cloned(),
                    added: !r.subscribed && named.contains(&item),
                    gone: cache.gone.contains(&item),
                    base,
                    id: item,
                    subscribed: r.subscribed,
                    folder,
                    size: r.size,
                    updated_unix: r.updated,
                    latest_unix: r.latest,
                }
            })
            .collect();
        items.sort_by_key(|i| {
            (
                i.details
                    .as_ref()
                    .map_or(String::new(), |d| d.title.to_lowercase()),
                i.id.clone(),
            )
        });
        // Untitled ones last.
        items.sort_by_key(|i| i.details.is_none());
        Ok(WorkshopList {
            app_id,
            items,
            content_dir: content_dir.filter(|c| c.is_dir()),
            stale,
            game_downloads: legacy.is_some(),
            profiles_changed: false,
        })
    }

    /// The folder a game on Steam's older Workshop downloads its items into; `None` for any
    /// other game.
    fn legacy_mod_folder(&self, def: &CompiledDef) -> Option<PathBuf> {
        crate::games::integration(&def.def)?.workshop_downloads(self, def)
    }

    /// For a game on Steam's older Workshop: the descriptor it wrote for each item it
    /// downloaded, by item id, as its mod list names it (`mod/<name>.mod`). From disk only,
    /// with Steam's details as UMM last had them. Empty for any other game.
    pub(crate) fn workshop_descriptors(&self, def: &CompiledDef) -> BTreeMap<String, String> {
        let (Some(mods), Some(app_id)) = (self.legacy_mod_folder(def), def.def.detect.steam_app_id)
        else {
            return BTreeMap::new();
        };
        legacy_descriptors(
            &def.def,
            &mods,
            &read_cache(&self.workshop_cache(app_id)).items,
        )
    }

    /// The Workshop items any of the game's profiles names, on or off, with the app whose
    /// Workshop each is on.
    pub(crate) fn profile_workshop_items(&self, id: &str) -> BTreeMap<String, u32> {
        let game = self.data.game(id);
        let own = self
            .game_def(id)
            .ok()
            .and_then(|d| d.detect.steam_app_id)
            .unwrap_or_default();
        umm_store::list_profiles(&game)
            .into_iter()
            .filter_map(|p| umm_store::load_profile(&game, &p).ok())
            .flat_map(|p| p.mods)
            .filter_map(|e| Some((e.workshop_item()?.to_string(), e.app.unwrap_or(own))))
            .collect()
    }

    /// The profile as a deploy has it. For a game whose own list turns Workshop items on or off
    /// (see [`WorkshopControl::Profile`]), every item subscribed to on this machine that the
    /// profile does not have is in it, off, as on the Workshop it is on: the profile alone
    /// decides what is on. The profile saved is left as it is.
    pub(crate) fn deployed_profile(&self, def: &GameDef, name: &str) -> Result<umm_store::Profile> {
        let mut p = umm_store::load_profile(&self.data.game(&def.id), name)?;
        if workshop_control(def) != WorkshopControl::Profile {
            return Ok(p);
        }
        let own = def.detect.steam_app_id;
        let named: std::collections::BTreeSet<String> =
            p.workshop().map(|(i, _)| i.to_string()).collect();
        for (app, _, record) in self.workshop_records(def) {
            for (item, r) in record {
                if !r.subscribed || named.contains(&item) {
                    continue;
                }
                let mut e = umm_store::ProfileEntry::new(
                    format!("{}{item}", umm_store::WORKSHOP_PREFIX),
                    false,
                );
                e.app = Some(app).filter(|a| Some(*a) != own);
                p.mods.push(e);
            }
        }
        Ok(p)
    }

    /// Turns a Workshop item on or off in the profile, adding it when the profile does not have
    /// it, as on the Workshop it is on: the game's own, or that of the game a mod loader app
    /// runs (see [`umm_store::ProfileEntry::app`]), as Steam's records on this machine or its
    /// details say. Refused for another game's item.
    pub fn set_workshop_item(&self, id: &str, profile: &str, item: &str, on: bool) -> Result<()> {
        if item.is_empty() || !item.chars().all(|c| c.is_ascii_digit()) {
            return Err(CoreError::Invalid(format!(
                "\"{item}\" is not a Workshop item id"
            )));
        }
        let mut p = umm_store::load_profile(&self.data.game(id), profile)?;
        let entry = format!("{}{item}", umm_store::WORKSHOP_PREFIX);
        if let Some(e) = p.mods.iter_mut().find(|e| e.id == entry) {
            e.enabled = on;
        } else {
            let def = self.def(id)?.def;
            let mut e = umm_store::ProfileEntry::new(entry, on);
            e.app = self.workshop_item_base(&def, item)?;
            p.mods.push(e);
        }
        self.save_profile(id, &p)
    }

    /// The app of the game a mod loader app runs, when `item` is on its Workshop; `None` for
    /// the game's own.
    fn workshop_item_base(&self, def: &GameDef, item: &str) -> Result<Option<u32>> {
        let own = workshop_app(def, false)?;
        let Some(base) = def.detect.base_app_id else {
            return Ok(None);
        };
        let known = |base: bool, app: u32| {
            self.workshop_record(def, base)
                .is_ok_and(|(_, _, r)| r.iter().any(|(i, _)| i == item))
                || read_cache(&self.workshop_cache(app))
                    .items
                    .contains_key(item)
        };
        if known(true, base) {
            return Ok(Some(base));
        }
        if known(false, own) {
            return Ok(None);
        }
        let (details, _, _) = fetch_details(self.http(), &[item]);
        match details.get(item).map(|d| d.app_id) {
            Some(a) if a == base => Ok(Some(base)),
            Some(a) if a != 0 && a != own => Err(CoreError::Invalid(format!(
                "Workshop item {item} is on another game's Workshop (Steam app {a})"
            ))),
            _ => Ok(None),
        }
    }

    /// The Steam apps whose Workshop items the game uses: its own, and the game a mod loader
    /// app runs.
    pub(super) fn workshop_apps(def: &GameDef) -> Vec<u32> {
        def.detect
            .steam_app_id
            .into_iter()
            .chain(def.detect.base_app_id)
            .collect()
    }

    /// The titles of the game's Workshop items, as UMM last heard them from Steam: from disk
    /// only.
    pub(crate) fn workshop_titles(&self, def: &GameDef) -> BTreeMap<String, String> {
        Self::workshop_apps(def)
            .into_iter()
            .flat_map(|a| read_cache(&self.workshop_cache(a)).items)
            .filter(|(_, d)| !d.title.is_empty())
            .map(|(id, d)| (id, d.title))
            .collect()
    }

    /// The game's Workshop items that Steam no longer shows (removed, or made private), as UMM
    /// last heard: never unsubscribed from for a session, since they could not be subscribed
    /// to again.
    pub(crate) fn workshop_gone(&self, def: &GameDef) -> std::collections::BTreeSet<String> {
        Self::workshop_apps(def)
            .into_iter()
            .flat_map(|a| read_cache(&self.workshop_cache(a)).gone)
            .collect()
    }
}

/// See [`Session::workshop_activity`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct DownloadActivity {
    /// Steam's record says items are to be downloaded.
    pub queued: bool,
    /// The files being downloaded: their size, and the last time one changed.
    pub bytes: u64,
    pub newest: Option<std::time::SystemTime>,
}

impl DownloadActivity {
    /// Steam is at work on the game's items.
    pub fn working(&self) -> bool {
        self.queued || self.bytes > 0
    }
}

/// Whether `appworkshop_<app>.acf` has `"NeedsDownload" "1"` at its top level.
fn needs_download(text: &str) -> bool {
    text.lines().any(|l| {
        let q: Vec<&str> = l.split('"').skip(1).step_by(2).collect();
        matches!(q[..], [k, v] if k.eq_ignore_ascii_case("NeedsDownload") && v.trim() == "1")
    })
}

/// Adds the files under `dir` to `a`.
fn staged(dir: &Path, a: &mut DownloadActivity) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let Ok(m) = e.metadata() else { continue };
        if m.is_dir() {
            staged(&e.path(), a);
        } else {
            a.bytes += m.len();
        }
        if let Ok(t) = m.modified() {
            a.newest = a.newest.max(Some(t));
        }
    }
}

pub(super) fn read_cache(file: &Path) -> Cache {
    umm_store::fsutil::read_json(file).unwrap_or_default()
}

/// What a game on Steam's older Workshop has downloaded into `folder`, by item id.
fn legacy_descriptors(
    def: &GameDef,
    folder: &Path,
    items: &BTreeMap<String, WorkshopDetails>,
) -> BTreeMap<String, String> {
    crate::games::integration(def)
        .map(|g| g.workshop_downloaded(folder, items))
        .unwrap_or_default()
}

/// The Steam app whose Workshop is shown: the game's own, or with `base` the game a mod
/// loader app runs (Terraria's Workshop, for its resource packs, beside tModLoader's).
pub fn workshop_app(def: &GameDef, base: bool) -> Result<u32> {
    let app = if base {
        def.detect.base_app_id
    } else {
        def.detect.steam_app_id
    };
    app.ok_or_else(|| {
        CoreError::Invalid(if base {
            format!("{} runs no other game's Workshop", def.name)
        } else {
            format!("{} is not a Steam game (no steam_app_id)", def.name)
        })
    })
}

/// How far UMM controls whether the game loads a Workshop item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkshopControl {
    /// The game loads the items its mod list names, and UMM writes that list: each profile
    /// turns items on or off (RimWorld, Paradox games). Subscribed items a profile does not
    /// have are off while it is played (see [`Session::deployed_profile`]).
    Profile,
    /// The game loads every subscribed item through Steam (or decides by itself).
    Steam,
}

/// How far UMM controls the game's Workshop items.
pub fn workshop_control(def: &GameDef) -> WorkshopControl {
    crate::games::integration(def).map_or(WorkshopControl::Steam, |g| g.workshop())
}

impl Session {
    /// A page of the game's Workshop, as Steam's browse page lists it (no sign-in needed),
    /// with which items are subscribed to on this machine.
    pub fn workshop_browse(&self, id: &str, q: &WorkshopQuery, base: bool) -> Result<WorkshopPage> {
        let def = self.def(id)?.def;
        let (app_id, _, record) = self.workshop_record(&def, base)?;
        let mut page = umm_sources::workshop::browse(self.http(), app_id, q)?;
        for item in &mut page.items {
            item.subscribed = record.iter().any(|(i, r)| i == &item.id && r.subscribed);
        }
        Ok(page)
    }

    /// Whether the game has a Steam Workshop, as far as this machine says, without asking
    /// Steam's servers: `None` when it does not say (ask with [`Self::workshop_available`]).
    pub fn workshop_known(&self, def: &GameDef) -> Option<bool> {
        let app_id = def.detect.steam_app_id?;
        if workshop_control(def) != WorkshopControl::Steam {
            return Some(true);
        }
        if self
            .workshop_record(def, false)
            .is_ok_and(|r| !r.2.is_empty())
        {
            return Some(true);
        }
        if let Some(has) = umm_gamedef::appinfo::workshop_visible(app_id) {
            return Some(has);
        }
        let now = umm_store::fsutil::unix_now();
        read_available(&self.workshop_available_file())
            .get(&app_id.to_string())
            .filter(|(has, at)| *has || now.saturating_sub(*at) < 24 * 60 * 60)
            .map(|(has, _)| *has)
    }

    fn workshop_available_file(&self) -> PathBuf {
        self.data
            .root()
            .join("steam")
            .join("workshop")
            .join("available.json")
    }

    /// Whether the game has a Steam Workshop, `None` when that is not known (Steam could not
    /// be reached). Known when Steam has items for it or UMM manages its items, or from
    /// Steam's own record of the app on this machine; otherwise (Steam has no record of it)
    /// asked of Steam, whose Workshop page for a game without one goes to Steam's Workshop
    /// home instead, and remembered (an answer of no for a day, in case one opens).
    pub fn workshop_available(&self, id: &str) -> Result<Option<bool>> {
        let def = self.def(id)?.def;
        if let Some(has) = self.workshop_known(&def) {
            return Ok(Some(has));
        }
        let Some(app_id) = def.detect.steam_app_id else {
            return Ok(Some(false));
        };
        let file = self.workshop_available_file();
        let mut known = read_available(&file);
        let now = umm_store::fsutil::unix_now();
        let Ok(body) = self
            .http()
            .get(&browse_url(app_id, &WorkshopQuery::default()))
        else {
            return Ok(None);
        };
        // A Workshop with nothing in it is none to browse.
        let has = read_browse(&String::from_utf8_lossy(&body)).is_some_and(|p| p.total > 0);
        known.insert(app_id.to_string(), (has, now));
        if let Some(dir) = file.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let _ =
            umm_store::fsutil::write_atomic(&file, &serde_json::to_vec(&known).unwrap_or_default());
        Ok(Some(has))
    }
}

/// What Steam's servers said of games' Workshops: by app id, whether it has one and when.
fn read_available(file: &Path) -> BTreeMap<String, (bool, u64)> {
    umm_store::fsutil::read_json(file).unwrap_or_default()
}
