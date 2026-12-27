//! What the Mods tab's details panel shows of an installed mod from where it came from: its
//! description, and the mods it needs where that site lists them. A Thunderstore package's
//! are stored with it (see [`Session::ts_dependency_graph`], which also gives the rest of its
//! tree); a Steam Workshop item's come with the game's list of items and its required items.
//! A site's tab shows the same of a mod not installed (see [`Session::site_mod_about`]).

use crate::{Result, Session};
use serde::Serialize;
use umm_store::ModMeta;

/// How a description is written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TextFormat {
    #[default]
    Plain,
    /// BBCode, with HTML line breaks (Nexus Mods).
    BbCode,
}

/// When something changed, as its site writes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum SiteTime {
    /// Seconds since 1970.
    Unix(u64),
    /// ISO 8601.
    Iso(String),
}

impl SiteTime {
    /// `None` for 0: the site did not say.
    fn unix(t: u64) -> Option<Self> {
        (t > 0).then_some(SiteTime::Unix(t))
    }
}

/// A mod's description and requirements, as its site gives them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModAbout {
    pub description: Option<String>,
    pub format: TextFormat,
    /// When the mod was last updated on its site.
    pub updated: Option<SiteTime>,
    /// Marked obsolete by its author (GameBanana).
    pub obsolete: bool,
    /// The mods it needs, when its site lists them (Nexus Mods, GameBanana, mod.io); `None` when it does not say
    /// or could not be asked.
    pub requires: Option<Vec<Requirement>>,
    /// Why some of it could not be read (offline, say).
    pub problem: Option<String>,
}

/// A mod a mod needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Requirement {
    pub name: String,
    /// The installed mod it is, by its id in UMM.
    pub mod_id: Option<String>,
    /// Its page, on the site or elsewhere.
    pub url: Option<String>,
    /// What its author says about it ("only for the Steam version").
    pub notes: Option<String>,
}

fn text(s: Option<String>) -> Option<String> {
    s.filter(|t| !t.trim().is_empty())
}

/// A mod on a site, by its number there: one shown in a site's tab, installed or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SiteMod {
    Nexus(u64),
    GameBanana(u64),
    ModIo(u64),
}

/// What a site lists as needed, each with the installed mod it is (`installed`: by its number
/// on the site).
fn requirements(
    reqs: Vec<umm_store::Requirement>,
    installed: impl Fn(u64) -> Option<String>,
) -> Vec<Requirement> {
    reqs.into_iter()
        .map(|r| Requirement {
            mod_id: r.mod_id.and_then(&installed),
            name: r.name,
            url: r.url,
            notes: r.notes,
        })
        .collect()
}

impl Session {
    /// What `mod_id`'s site says about it. A site that cannot be reached leaves `problem`
    /// set, and what UMM stored still shows.
    pub fn mod_about(&self, id: &str, mod_id: &str) -> Result<ModAbout> {
        let meta = umm_store::load_mod(&self.data.game(id), mod_id)?;
        if let Some(t) = &meta.thunderstore {
            return Ok(ModAbout {
                description: text(t.description.clone()),
                ..ModAbout::default()
            });
        }
        if let Some(n) = &meta.nexus {
            let gid = self.nexus_game_id(n);
            return self.nexus_about(id, &n.domain, gid, n.mod_id, Some(&meta));
        }
        if let Some(g) = &meta.gamebanana {
            return self.gamebanana_about(id, g.mod_id, Some(&meta));
        }
        if let Some(d) = self.modio_details_of(&meta) {
            return self.modio_about(id, d, Some(&meta));
        }
        Ok(ModAbout::default())
    }

    /// What a site says about one of its mods, installed or not (one shown in its tab).
    pub fn site_mod_about(&self, id: &str, m: SiteMod) -> Result<ModAbout> {
        match m {
            SiteMod::Nexus(mod_id) => {
                let (domain, gid) = self.require_nexus_game(id)?;
                self.nexus_about(id, &domain, Ok(gid), mod_id, None)
            }
            SiteMod::GameBanana(mod_id) => self.gamebanana_about(id, mod_id, None),
            SiteMod::ModIo(mod_id) => {
                let d = self.modio_files(id, mod_id).map(|f| f.details);
                self.modio_about(id, d, None)
            }
        }
    }

    /// A Nexus mod's description and requirements. `meta`: the installed mod, whose
    /// requirements are kept.
    fn nexus_about(
        &self,
        id: &str,
        domain: &str,
        game_id: Result<u64>,
        mod_id: u64,
        meta: Option<&ModMeta>,
    ) -> Result<ModAbout> {
        let mut about = ModAbout {
            format: TextFormat::BbCode,
            ..ModAbout::default()
        };
        let read = game_id.and_then(|gid| {
            let page = self.graph().mod_page(gid, mod_id)?;
            Ok((gid, page))
        });
        let (gid, page) = match read {
            Ok(r) => r,
            Err(e) => {
                about.problem = Some(e.to_string());
                return Ok(about);
            }
        };
        about.description = text(page.description);
        about.updated = text(page.updated_at).map(SiteTime::Iso);
        match self.nexus_requirements(id, domain, gid, mod_id) {
            Ok(reqs) => {
                let reqs = super::requires::from_nexus(reqs);
                if let Some(meta) = meta {
                    self.keep_requirements(id, meta, &reqs);
                }
                let mods = umm_store::list_mods(&self.data.game(id))?;
                // A mod with several files installed: the first of them.
                about.requires = Some(requirements(reqs, |m| {
                    mods.iter()
                        .find(|x| {
                            x.nexus
                                .as_ref()
                                .is_some_and(|x| x.domain == domain && x.mod_id == m)
                        })
                        .map(|x| x.id.clone())
                }));
            }
            Err(e) => about.problem = Some(e.to_string()),
        }
        Ok(about)
    }

    fn gamebanana_about(&self, id: &str, mod_id: u64, meta: Option<&ModMeta>) -> Result<ModAbout> {
        let d = match self.gamebanana().mod_details(mod_id) {
            Ok(d) => d,
            Err(e) => {
                return Ok(ModAbout {
                    problem: Some(e.to_string()),
                    ..ModAbout::default()
                })
            }
        };
        let reqs = super::requires::from_gamebanana(mod_id, d.requires);
        if let Some(meta) = meta {
            self.keep_requirements(id, meta, &reqs);
        }
        let mods = umm_store::list_mods(&self.data.game(id))?;
        Ok(ModAbout {
            description: text(Some(d.text)),
            updated: SiteTime::unix(d.summary.updated),
            obsolete: d.summary.obsolete,
            requires: Some(requirements(reqs, |m| {
                mods.iter()
                    .find(|x| x.gamebanana.as_ref().is_some_and(|x| x.mod_id == m))
                    .map(|x| x.id.clone())
            })),
            ..ModAbout::default()
        })
    }

    fn modio_about(
        &self,
        id: &str,
        details: Result<umm_sources::modio::ModDetails>,
        meta: Option<&ModMeta>,
    ) -> Result<ModAbout> {
        let d = match details {
            Ok(d) => d,
            Err(e) => {
                return Ok(ModAbout {
                    problem: Some(e.to_string()),
                    ..ModAbout::default()
                })
            }
        };
        let reqs = super::requires::from_modio(d.dependencies);
        if let Some(meta) = meta {
            self.keep_requirements(id, meta, &reqs);
        }
        let mods = umm_store::list_mods(&self.data.game(id))?;
        Ok(ModAbout {
            description: text(Some(d.text)),
            updated: SiteTime::unix(d.summary.updated),
            requires: Some(requirements(reqs, |m| {
                mods.iter()
                    .find(|x| x.modio.as_ref().is_some_and(|x| x.mod_id == m))
                    .map(|x| x.id.clone())
            })),
            ..ModAbout::default()
        })
    }
}
