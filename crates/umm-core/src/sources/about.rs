//! What the Mods tab's details panel shows of an installed mod from where it came from: its
//! description, and the mods it needs where that site lists them. A Thunderstore package's
//! are stored with it (see [`Session::ts_dependency_graph`], which also gives the rest of its
//! tree); a Steam Workshop item's come with the game's list of items and its required items.

use crate::{Result, Session};

/// How a description is written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TextFormat {
    #[default]
    Plain,
    /// BBCode, with HTML line breaks (Nexus Mods).
    BbCode,
}

/// A mod's description and requirements, as its site gives them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModAbout {
    pub description: Option<String>,
    pub format: TextFormat,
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

impl Session {
    /// What `mod_id`'s site says about it. A site that cannot be reached leaves `problem`
    /// set, and what UMM stored still shows.
    pub fn mod_about(&self, id: &str, mod_id: &str) -> Result<ModAbout> {
        let game = self.data.game(id);
        let meta = umm_store::load_mod(&game, mod_id)?;
        let mut about = ModAbout::default();
        if let Some(t) = meta.thunderstore {
            about.description = text(t.description);
        } else if let Some(n) = &meta.nexus {
            about.format = TextFormat::BbCode;
            let read = self.nexus_game_id(n).and_then(|gid| {
                let description = self.graph().mod_description(gid, n.mod_id)?;
                Ok((gid, description))
            });
            match read {
                Ok((gid, description)) => {
                    about.description = text(description);
                    match self.nexus_requirements(id, &n.domain, gid, n.mod_id) {
                        Ok(reqs) => {
                            self.keep_requirements(
                                id,
                                &meta,
                                &super::requires::from_nexus(reqs.clone()),
                            );
                            let mods = umm_store::list_mods(&game)?;
                            // A mod with several files installed: the first of them.
                            let installed = |m: u64| {
                                mods.iter()
                                    .find(|x| {
                                        x.nexus
                                            .as_ref()
                                            .is_some_and(|x| x.domain == n.domain && x.mod_id == m)
                                    })
                                    .map(|x| x.id.clone())
                            };
                            about.requires = Some(
                                reqs.into_iter()
                                    .map(|r| Requirement {
                                        mod_id: r.mod_id.and_then(installed),
                                        name: r.name,
                                        url: r.url,
                                        notes: r.notes,
                                    })
                                    .collect(),
                            );
                        }
                        Err(e) => about.problem = Some(e.to_string()),
                    }
                }
                Err(e) => about.problem = Some(e.to_string()),
            }
        } else if let Some(g) = &meta.gamebanana {
            match self.gamebanana().mod_details(g.mod_id) {
                Ok(d) => {
                    about.description = text(Some(d.text));
                    let reqs = super::requires::from_gamebanana(g.mod_id, d.requires);
                    self.keep_requirements(id, &meta, &reqs);
                    let mods = umm_store::list_mods(&game)?;
                    about.requires = Some(
                        reqs.into_iter()
                            .map(|r| Requirement {
                                mod_id: r.mod_id.and_then(|m| {
                                    mods.iter()
                                        .find(|x| {
                                            x.gamebanana.as_ref().is_some_and(|x| x.mod_id == m)
                                        })
                                        .map(|x| x.id.clone())
                                }),
                                name: r.name,
                                url: r.url,
                                notes: None,
                            })
                            .collect(),
                    );
                }
                Err(e) => about.problem = Some(e.to_string()),
            }
        } else if let Some(d) = self.modio_details_of(&meta) {
            match d {
                Ok(d) => {
                    about.description = text(Some(d.text));
                    self.keep_requirements(
                        id,
                        &meta,
                        &super::requires::from_modio(d.dependencies.clone()),
                    );
                    let mods = umm_store::list_mods(&game)?;
                    about.requires = Some(
                        d.dependencies
                            .into_iter()
                            .map(|r| Requirement {
                                mod_id: mods
                                    .iter()
                                    .find(|x| {
                                        x.modio.as_ref().is_some_and(|x| x.mod_id == r.mod_id)
                                    })
                                    .map(|x| x.id.clone()),
                                name: r.name,
                                url: Some(r.url).filter(|u| !u.is_empty()),
                                notes: None,
                            })
                            .collect(),
                    );
                }
                Err(e) => about.problem = Some(e.to_string()),
            }
        }
        Ok(about)
    }
}
