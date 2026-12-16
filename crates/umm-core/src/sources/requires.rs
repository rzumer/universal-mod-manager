//! The other mods a mod from Nexus Mods, GameBanana or mod.io needs, as its site lists them:
//! kept with the mod when it is installed (see [`umm_store::ModMeta::requires`]), and looked
//! up for mods installed before UMM kept them. Sites name a mod, never a version, so all
//! there is to check is whether a profile has the mod, on.

use crate::{Result, Session};
use umm_store::{ModMeta, Requirement};

/// Where a mod is on its site: which site, which of its games (Nexus's domain, mod.io's game;
/// GameBanana's mod numbers are its own), and its number there.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SiteMod {
    site: SiteKind,
    scope: String,
    mod_id: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SiteKind {
    Nexus,
    GameBanana,
    ModIo,
}

impl SiteKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SiteKind::Nexus => "nexus",
            SiteKind::GameBanana => "gamebanana",
            SiteKind::ModIo => "modio",
        }
    }
}

fn site_mod(m: &ModMeta) -> Option<SiteMod> {
    if let Some(n) = &m.nexus {
        return Some(SiteMod {
            site: SiteKind::Nexus,
            scope: n.domain.to_lowercase(),
            mod_id: n.mod_id,
        });
    }
    if let Some(g) = &m.gamebanana {
        return Some(SiteMod {
            site: SiteKind::GameBanana,
            scope: String::new(),
            mod_id: g.mod_id,
        });
    }
    m.modio.as_ref().map(|x| SiteMod {
        site: SiteKind::ModIo,
        scope: x.game_id.to_string(),
        mod_id: x.mod_id,
    })
}

/// The mod `r` names, as one on the same site as `of`.
fn wanted(of: &SiteMod, r: &Requirement) -> Option<SiteMod> {
    r.mod_id.map(|mod_id| SiteMod {
        mod_id,
        ..of.clone()
    })
}

/// A requirement of a mod on in a profile that the profile does not meet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequirementIssue {
    /// The mod needing it, by its id in UMM.
    pub mod_id: String,
    pub site: SiteKind,
    /// The mod needed, on the same site, and its page.
    pub site_mod_id: u64,
    pub name: String,
    pub url: Option<String>,
    /// The installed mod holding it, when there is one (for Nexus, the first of its files).
    pub installed: Option<String>,
    pub problem: super::ts::DepProblem,
}

/// The most mods [`Session::refresh_requirements`] asks about in one go: mod.io allows 60
/// requests a minute.
const REFRESH_AT_ONCE: usize = 20;

pub(crate) fn from_nexus(r: Vec<super::nexus::NexusRequirement>) -> Vec<Requirement> {
    r.into_iter()
        .map(|r| Requirement {
            name: r.name,
            mod_id: r.mod_id,
            url: r.url,
            notes: r.notes,
        })
        .collect()
}

pub(crate) fn from_gamebanana(
    own: u64,
    r: Vec<umm_sources::gamebanana::Requirement>,
) -> Vec<Requirement> {
    r.into_iter()
        .filter(|r| r.mod_id != Some(own))
        .map(|r| Requirement {
            name: r.name,
            mod_id: r.mod_id,
            url: r.url,
            notes: None,
        })
        .collect()
}

pub(crate) fn from_modio(r: Vec<umm_sources::modio::Dependency>) -> Vec<Requirement> {
    r.into_iter()
        .map(|r| Requirement {
            name: r.name,
            mod_id: Some(r.mod_id),
            url: Some(r.url).filter(|u| !u.is_empty()),
            notes: None,
        })
        .collect()
}

impl Session {
    /// What `meta`'s site says it needs now. `None` for a mod from no such site, or from
    /// mod.io without a key.
    pub(crate) fn site_requirements(
        &self,
        id: &str,
        meta: &ModMeta,
    ) -> Option<Result<Vec<Requirement>>> {
        if let Some(n) = &meta.nexus {
            return Some((|| {
                let gid = self.nexus_game_id(n)?;
                Ok(from_nexus(
                    self.nexus_requirements(id, &n.domain, gid, n.mod_id)?,
                ))
            })());
        }
        if let Some(g) = &meta.gamebanana {
            return Some(
                self.gamebanana()
                    .mod_details(g.mod_id)
                    .map(|d| from_gamebanana(g.mod_id, d.requires))
                    .map_err(Into::into),
            );
        }
        let x = meta.modio.as_ref()?;
        let key = self.modio_key()?;
        Some(
            umm_sources::modio::Api::new(self.http(), &key)
                .dependencies(x.game_id, x.mod_id)
                .map(from_modio)
                .map_err(Into::into),
        )
    }

    /// Keeps what a site just said a mod needs, when it differs from what is kept.
    pub(crate) fn keep_requirements(&self, id: &str, meta: &ModMeta, requires: &[Requirement]) {
        if meta.requires.as_deref() != Some(requires) {
            let _ = umm_store::set_requires(&self.data.game(id), &meta.id, Some(requires.to_vec()));
        }
    }

    /// Looks up what the game's mods from Nexus Mods, GameBanana and mod.io need, for those
    /// installed before UMM kept it: a few at a time, skipping any whose site cannot be asked.
    /// How many it filled in.
    pub fn refresh_requirements(&self, id: &str) -> Result<usize> {
        let mut filled = 0;
        let unknown = umm_store::list_mods(&self.data.game(id))?
            .into_iter()
            .filter(|m| m.requires.is_none() && site_mod(m).is_some());
        for m in unknown.take(REFRESH_AT_ONCE) {
            if let Some(Ok(r)) = self.site_requirements(id, &m) {
                umm_store::set_requires(&self.data.game(id), &m.id, Some(r))?;
                filled += 1;
            }
        }
        Ok(filled)
    }

    /// Whether some of the game's mods from these sites have requirements not known yet.
    pub fn requirements_unknown(&self, id: &str) -> Result<bool> {
        Ok(umm_store::list_mods(&self.data.game(id))?
            .iter()
            .any(|m| m.requires.is_none() && site_mod(m).is_some()))
    }

    /// The requirements of the profile's mods that are on and from Nexus Mods, GameBanana
    /// or mod.io, that the profile does not meet. Only those on the same site, for the same
    /// game: one hosted elsewhere cannot be checked. Only a warning: authors list mods only
    /// some setups need.
    pub fn requirement_issues(&self, id: &str, profile: &str) -> Result<Vec<RequirementIssue>> {
        let game = self.data.game(id);
        let mods = umm_store::list_mods(&game)?;
        let prof = umm_store::load_profile(&game, profile)?;
        let entry = |m: &str| prof.mods.iter().find(|e| e.id == m);
        let mut issues = Vec::new();
        for e in prof.mods.iter().filter(|e| e.enabled) {
            let Some(m) = mods.iter().find(|m| m.id == e.id) else {
                continue;
            };
            let (Some(own), Some(reqs)) = (site_mod(m), m.requires.as_ref()) else {
                continue;
            };
            for r in reqs {
                let Some(want) = wanted(&own, r) else {
                    continue;
                };
                // A Nexus mod can have several of its files installed: any one on will do.
                let holders: Vec<&ModMeta> = mods
                    .iter()
                    .filter(|x| site_mod(x).as_ref() == Some(&want))
                    .collect();
                let problem = if holders.is_empty() {
                    super::ts::DepProblem::NotInstalled
                } else if holders
                    .iter()
                    .any(|h| entry(&h.id).is_some_and(|e| e.enabled))
                {
                    continue;
                } else if holders.iter().any(|h| entry(&h.id).is_some()) {
                    super::ts::DepProblem::Disabled
                } else {
                    super::ts::DepProblem::NotInProfile
                };
                // The one to turn on: one the profile has, else the first.
                let installed = holders
                    .iter()
                    .find(|h| entry(&h.id).is_some())
                    .or(holders.first())
                    .map(|h| h.id.clone());
                issues.push(RequirementIssue {
                    mod_id: e.id.clone(),
                    site: own.site,
                    site_mod_id: want.mod_id,
                    name: r.name.clone(),
                    url: r.url.clone(),
                    installed,
                    problem,
                });
            }
        }
        Ok(issues)
    }

    /// The names of the game's installed mods whose site lists `mod_id` (one of its mods,
    /// from Nexus Mods, GameBanana or mod.io) as needed. Other files of the same Nexus mod
    /// still installed meet it, so they leave it out.
    pub fn required_by(&self, id: &str, mod_id: &str) -> Result<Vec<String>> {
        let mods = umm_store::list_mods(&self.data.game(id))?;
        let Some(target) = mods.iter().find(|m| m.id == mod_id).and_then(site_mod) else {
            return Ok(Vec::new());
        };
        if mods
            .iter()
            .any(|m| m.id != mod_id && site_mod(m).as_ref() == Some(&target))
        {
            return Ok(Vec::new());
        }
        Ok(mods
            .iter()
            .filter(|m| m.id != mod_id)
            .filter(|m| {
                site_mod(m).is_some_and(|own| {
                    m.requires
                        .iter()
                        .flatten()
                        .any(|r| wanted(&own, r).as_ref() == Some(&target))
                })
            })
            .map(|m| m.name.clone())
            .collect())
    }
}
