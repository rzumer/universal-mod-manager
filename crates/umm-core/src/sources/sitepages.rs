//! A game's pages on the mod sites UMM has a tab for (Nexus Mods, GameBanana, mod.io): set
//! in its `game.toml`, by hand or by [`Session::match_site_pages`], which looks a game up by
//! its name once per site. A game no site has a page for is not asked about again: the user
//! adds a site's tab and picks the game there.

use crate::{Result, Session};
use std::fs;

/// The game's sites UMM has looked it up on, one per line, beside its `game.toml`.
const LOOKED_UP_FILE: &str = "site-lookups";

/// The sites, by the names the interface uses.
pub const SITES: [&str; 3] = ["nexus", "gamebanana", "modio"];

impl Session {
    /// The sites the game has a page set for.
    pub fn site_pages(&self, id: &str) -> Result<Vec<&'static str>> {
        let def = self.game_def(id)?;
        Ok(SITES
            .into_iter()
            .filter(|s| match *s {
                "nexus" => def.nexus.is_some(),
                "gamebanana" => def.gamebanana.is_some(),
                _ => def.modio.is_some(),
            })
            .collect())
    }

    /// Looks the game up by its name on each site it has no page set for and was not looked
    /// up on before, saving a page found as one picked by hand. A site not reached (or
    /// mod.io without an API key) is asked again next time. Returns the sites the game has a
    /// page for.
    pub fn match_site_pages(&self, id: &str) -> Result<Vec<&'static str>> {
        let game = self.data.game(id);
        let file = game.root().join(LOOKED_UP_FILE);
        let text = fs::read_to_string(&file).unwrap_or_default();
        let mut done: Vec<String> = text.lines().map(str::to_string).collect();
        let have = self.site_pages(id)?;
        let name = self.game_def(id)?.name;
        let before = done.len();
        for site in SITES {
            if have.contains(&site) || done.iter().any(|d| d == site) {
                continue;
            }
            let found = match site {
                "nexus" => self
                    .nexus_game_named(&name)
                    .map(|d| d.map(|d| self.set_nexus_domain(id, Some(&d)))),
                "gamebanana" => self
                    .gamebanana_game_named(&name)
                    .map(|g| g.map(|g| self.set_gamebanana_game(id, Some(g)))),
                _ if self.modio_key().is_none() => continue,
                _ => self
                    .modio_game_named(&name)
                    .map(|g| g.map(|g| self.set_modio_game(id, Some(g)))),
            };
            match found {
                Ok(saved) => {
                    if let Some(saved) = saved {
                        saved?;
                    }
                    done.push(site.to_string());
                }
                // Not reached: asked again next time.
                Err(_) => continue,
            }
        }
        if done.len() != before {
            game.ensure()?;
            let _ = fs::write(&file, done.join("\n") + "\n");
        }
        self.site_pages(id)
    }
}
