//! The Workshop items an item requires, which a collection can leave out and adding an item by
//! hand does not bring. Steam's keyless APIs do not say; the item's page lists them under
//! "Required items". Each page is read once per version of its item: what it says is kept in
//! the game's Workshop cache with the time the item was last updated.

use super::workshop::{read_cache, workshop_app, Required};
use super::workshop_collections::{ItemState, Standing};
use crate::{Result, Session};
use std::collections::{BTreeMap, BTreeSet};
use umm_sources::workshop::{fetch_details, fetch_required_items, WorkshopDetails};

/// Pages read in one check at most: a large collection is checked over several, each picking
/// up where the last stopped (what was read is kept).
const MAX_PAGES: usize = 150;

/// An item that items asked about require, directly or through another.
#[derive(Debug, Clone)]
pub struct RequiredItem {
    pub id: String,
    pub details: Option<WorkshopDetails>,
    /// Where it stands for the profile.
    pub state: ItemState,
    /// The titles of the items that require it.
    pub by: Vec<String>,
    /// The app whose Workshop it is on, when it is the game's a mod loader app runs (see
    /// [`umm_store::ProfileEntry::app`]).
    pub app: Option<u32>,
}

/// What items require, beyond themselves.
#[derive(Debug, Clone, Default)]
pub struct Requirements {
    /// In the order found, each once; none of the items asked about.
    pub items: Vec<RequiredItem>,
    /// Some items' pages could not be read (offline, too many requests, too many to read at
    /// once): they may require more.
    pub partial: bool,
}

impl Session {
    /// The items `items` (Workshop item ids) require, and those these require in turn, each
    /// checked against the profile as a collection's items are.
    pub fn workshop_requirements(
        &self,
        id: &str,
        profile: &str,
        items: &[String],
    ) -> Result<Requirements> {
        let def = self.def(id)?.def;
        let app = workshop_app(&def, false)?;
        let cache_file = self.workshop_cache(app);
        let mut cache = read_cache(&cache_file);
        let mut details: BTreeMap<String, WorkshopDetails> = BTreeMap::new();
        let mut gone = BTreeSet::new();
        let mut seen: BTreeSet<String> = items.iter().cloned().collect();
        let mut by: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut found: Vec<String> = Vec::new();
        let (mut pages, mut partial, mut changed) = (0usize, false, false);
        let mut level: Vec<String> = items.to_vec();
        while !level.is_empty() {
            // Their details: titles, and when each was last updated.
            let ask: Vec<&str> = level
                .iter()
                .filter(|i| !details.contains_key(*i))
                .map(String::as_str)
                .collect();
            let (d, g, complete) = fetch_details(self.http(), &ask);
            partial |= !complete;
            details.extend(d);
            gone.extend(g);
            let mut next = Vec::new();
            for item in &level {
                let Some(d) = details.get(item) else {
                    continue;
                };
                let kept = cache
                    .requires
                    .get(item)
                    .filter(|r| d.time_updated != 0 && r.time_updated == d.time_updated);
                let required = match kept {
                    Some(r) => r.items.clone(),
                    None if pages >= MAX_PAGES => {
                        partial = true;
                        continue;
                    }
                    None => {
                        pages += 1;
                        let Some(read) = fetch_required_items(self.http(), item) else {
                            partial = true;
                            continue;
                        };
                        cache.requires.insert(
                            item.clone(),
                            Required {
                                time_updated: d.time_updated,
                                items: read.clone(),
                            },
                        );
                        changed = true;
                        read
                    }
                };
                let title = Some(d.title.clone())
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| format!("item {item}"));
                for r in required {
                    let list = by.entry(r.clone()).or_default();
                    if !list.contains(&title) {
                        list.push(title.clone());
                    }
                    if seen.insert(r.clone()) {
                        found.push(r.clone());
                        next.push(r);
                    }
                }
            }
            level = next;
        }
        if changed {
            let _ = umm_store::fsutil::write_atomic(
                &cache_file,
                &serde_json::to_vec(&cache).unwrap_or_default(),
            );
        }
        let prof = umm_store::load_profile(&self.data.game(id), profile)?;
        let standing = Standing::new(self, &def, &prof);
        let base = def.detect.base_app_id;
        Ok(Requirements {
            items: found
                .into_iter()
                .map(|r| {
                    let d = details.get(&r).cloned();
                    RequiredItem {
                        state: standing.state(&r, d.as_ref(), &gone),
                        app: d.as_ref().map(|d| d.app_id).filter(|a| Some(*a) == base),
                        details: d,
                        by: by.remove(&r).unwrap_or_default(),
                        id: r,
                    }
                })
                .collect(),
            partial,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::Arc;
    use umm_sources::net::FakeHttp;
    use umm_sources::workshop::{item_web_page, DETAILS_URL};

    const GAME: &str = "l4d2";

    fn details(items: &[(&str, &str, u64)]) -> String {
        let list: Vec<serde_json::Value> = items
            .iter()
            .map(|(id, title, updated)| {
                serde_json::json!({"publishedfileid": id, "result": 1, "title": title,
                    "consumer_app_id": 550, "time_updated": updated})
            })
            .collect();
        serde_json::json!({"response": {"result": 1, "publishedfiledetails": list}}).to_string()
    }

    fn page(title: &str, requires: &[&str]) -> String {
        let links: String = requires
            .iter()
            .map(|r| {
                format!(
                    r#"<a href="https://steamcommunity.com/workshop/filedetails/?id={r}"><div class="requiredItem">x</div></a>"#
                )
            })
            .collect();
        format!(
            r#"<div class="workshopItemTitle">{title}</div><div class="requiredItemsContainer" id="RequiredItems">{links}</div>"#
        )
    }

    fn session(dir: &std::path::Path, http: Arc<FakeHttp>) -> Session {
        let s = Session::open_with(Some(dir.to_path_buf()), http).unwrap();
        let game = s.data().game(GAME);
        fs::create_dir_all(game.root()).unwrap();
        fs::write(
            game.def_path(),
            "schema = 1\nname = \"Left 4 Dead 2\"\n[detect]\nsteam_app_id = 550\n",
        )
        .unwrap();
        game.ensure().unwrap();
        s
    }

    /// A requires B, which requires C; the profile has C. Each page is read once for each
    /// version of its item.
    #[test]
    fn finds_what_items_require_in_turn_and_reads_each_page_once() {
        let tmp = tempfile::tempdir().unwrap();
        let http = FakeHttp::default()
            .with_post(
                DETAILS_URL,
                "itemcount=1&publishedfileids%5B0%5D=1",
                details(&[("1", "A", 10)]),
            )
            .with_post(
                DETAILS_URL,
                "itemcount=1&publishedfileids%5B0%5D=2",
                details(&[("2", "B", 20)]),
            )
            .with_post(
                DETAILS_URL,
                "itemcount=1&publishedfileids%5B0%5D=3",
                details(&[("3", "C", 30)]),
            )
            .with(&item_web_page("1"), page("A", &["2"]))
            .with(&item_web_page("2"), page("B", &["3", "1"]))
            .with(&item_web_page("3"), page("C", &[]));
        let http = Arc::new(http);
        let s = session(tmp.path(), http.clone());
        let mut p = s.profile(GAME, umm_store::DEFAULT_PROFILE).unwrap();
        p.mods
            .push(umm_store::ProfileEntry::new("workshop:3", true));
        s.save_profile(GAME, &p).unwrap();

        let r = s
            .workshop_requirements(GAME, umm_store::DEFAULT_PROFILE, &["1".into()])
            .unwrap();
        assert!(!r.partial);
        let got: Vec<(&str, ItemState, &[String])> = r
            .items
            .iter()
            .map(|i| (i.id.as_str(), i.state, i.by.as_slice()))
            .collect();
        assert_eq!(
            got,
            [
                ("2", ItemState::Missing, &["A".to_string()][..]),
                ("3", ItemState::On, &["B".to_string()][..]),
            ]
        );
        assert_eq!(r.items[0].details.as_ref().unwrap().title, "B");

        // Asked again: the pages are not read again.
        s.workshop_requirements(GAME, umm_store::DEFAULT_PROFILE, &["1".into()])
            .unwrap();
        let reads = http
            .requests
            .lock()
            .unwrap()
            .iter()
            .filter(|u| u.contains("filedetails"))
            .count();
        assert_eq!(reads, 3);

        // What was read for an older version of A is not used: its page is read again.
        let cache = s
            .data()
            .root()
            .join("steam")
            .join("workshop")
            .join("550.json");
        let mut v: serde_json::Value = serde_json::from_slice(&fs::read(&cache).unwrap()).unwrap();
        v["requires"]["1"]["time_updated"] = 9.into();
        fs::write(&cache, v.to_string()).unwrap();
        s.workshop_requirements(GAME, umm_store::DEFAULT_PROFILE, &["1".into()])
            .unwrap();
        let reads = http
            .requests
            .lock()
            .unwrap()
            .iter()
            .filter(|u| u.contains("filedetails"))
            .count();
        assert_eq!(reads, 4);
    }
}
