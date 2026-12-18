//! Terraria. Without a mod loader it loads resource packs: folders holding a `pack.json`, or
//! `.zip` files of one, in `ResourcePacks/` in its save folder (in Documents), turned on in the
//! `ResourcePacks` array of `config.json` there; and the ones subscribed to on its Steam
//! Workshop, which Steam keeps, turned on or off in the same array by their item id. UMM puts
//! each pack a mod has there, in a folder named after the mod, and adds it to that array, on,
//! while deployed, with the Workshop packs the profile has, each on or off as it says (in place
//! of the game's own entry for it, put back afterwards); only UMM's entries are taken out
//! afterwards, the rest of the file being the game's settings. Workshop packs subscribed to that
//! the profile does not have are off.
//!
//! Code mods need tModLoader, a game of its own on Steam that runs Terraria (see
//! [`crate::games::tmodloader`]), which loads resource packs the same way from its own save
//! folder. A Terraria definition is set up with one or the other
//! ([`umm_gamedef::LoaderSetup::LoaderApp`] for tModLoader).

use crate::{CoreError, Result};
use std::collections::HashMap;
use std::fs::File;
use std::path::Path;
use umm_deploy::{ListFormat, Plan, PlannedList, Skipped};
use umm_gamedef::steam::{Inspection, Note, USER_FOLDER};
use umm_gamedef::{
    CompiledDef, GameDef, GameKind, InstallRule, LoaderSetup, Recognised, RelPath, Shape, TML_PACK,
};

const EXE: &str = "Terraria.exe";
/// Terraria's save folder: players, worlds, `config.json` and `ResourcePacks/`.
const USER: &str = "%DOCUMENTS%/My Games/Terraria";
/// Its resource packs folder, ending in `/`.
const PACKS: &str = "@user/ResourcePacks/";
/// Its engine, which tModLoader shares.
pub(crate) const ENGINE: &str = "XNA / FNA";

/// The file holding the game's settings and its list of resource packs, in its save folder,
/// and that list's key.
pub const CONFIG: &str = "config.json";
pub const PACKS_KEY: &str = "ResourcePacks";

/// Whether a `.zip` file is a resource pack: a `pack.json` at its top.
fn zip_pack(path: &Path) -> bool {
    File::open(path)
        .ok()
        .and_then(|f| zip::ZipArchive::new(f).ok())
        .is_some_and(|z| {
            z.file_names()
                .any(|n| n.is_ok_and(|n| n.eq_ignore_ascii_case(TML_PACK)))
        })
}

/// A resource pack's entry in the game's list, on or off.
fn pack_entry(file_name: &str, enabled: bool, order: usize) -> String {
    serde_json::json!({"FileName": file_name, "Enabled": enabled, "SortingOrder": order})
        .to_string()
}

fn is_zip(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".zip")
}

/// Whether `path` is `root` or inside it (both lower-case, `root` empty for the top).
fn within(path: &str, root: &str) -> bool {
    root.is_empty() || path.starts_with(&format!("{root}/"))
}

/// The resource packs in each mod's folder in the packs folder (`prefix`, ending in `/`): its
/// folders holding a `pack.json` (one inside another is part of it), each moved to the top
/// (named after the mod, or after its own folder when the mod has several), and its `.zip`
/// packs; anything else is left out, for the reason `other`. Returns the packs' names in the
/// packs folder.
fn plan_packs(plan: &mut Plan, prefix: &str, other: &str) -> Result<Vec<String>> {
    let under = |t: &str| {
        t.get(..prefix.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(prefix))
    };
    let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut plan.files)
        .into_iter()
        .partition(|f| under(f.target.as_str()));
    plan.files = rest;
    // A target's mod folder and its path inside.
    let split = |t: &str| {
        let r = &t[prefix.len()..];
        r.split_once('/')
            .map(|(d, i)| (d.to_string(), i.to_string()))
    };
    // (owner, mod folder) → the folders inside holding a `pack.json`, as spelled.
    let mut roots: HashMap<(String, String), Vec<String>> = HashMap::new();
    for f in &mine {
        let Some((dir, inner)) = split(f.target.as_str()) else {
            continue;
        };
        let (parent, file) = inner.rsplit_once('/').unwrap_or(("", &inner));
        if file.eq_ignore_ascii_case(TML_PACK) {
            roots
                .entry((f.owner.clone(), dir.to_lowercase()))
                .or_default()
                .push(parent.to_string());
        }
    }
    for r in roots.values_mut() {
        let depth = |p: &String| {
            if p.is_empty() {
                0
            } else {
                p.matches('/').count() + 1
            }
        };
        r.sort_by_key(|p| (depth(p), p.clone()));
        let mut kept: Vec<String> = Vec::new();
        for p in r.drain(..) {
            if !kept
                .iter()
                .any(|k| within(&p.to_lowercase(), &k.to_lowercase()))
            {
                kept.push(p);
            }
        }
        *r = kept;
    }
    let mut owners: HashMap<String, String> = HashMap::new();
    let mut names: Vec<String> = Vec::new();
    let mut claim = |name: &str, owner: &str| -> Result<()> {
        if let Some(other) = owners.get(&name.to_lowercase()).filter(|o| *o != owner) {
            return Err(CoreError::Invalid(format!(
                "mods \"{other}\" and \"{owner}\" both have the resource pack \"{name}\": disable one"
            )));
        }
        owners.insert(name.to_lowercase(), owner.to_string());
        if !names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            names.push(name.to_string());
        }
        Ok(())
    };
    for mut f in mine {
        let target = f.target.as_str().to_string();
        let Some((dir, inner)) = split(&target) else {
            continue;
        };
        let packs = roots
            .get(&(f.owner.clone(), dir.to_lowercase()))
            .map(Vec::as_slice)
            .unwrap_or_default();
        let lower = inner.to_lowercase();
        let new = match packs.iter().find(|r| within(&lower, &r.to_lowercase())) {
            Some(r) => {
                let name = match r.rsplit('/').next() {
                    Some(own) if packs.len() > 1 && !own.is_empty() => {
                        // Its own folder's name, as the mod spells it.
                        let at = r.len() - own.len();
                        inner[at..r.len()].to_string()
                    }
                    _ => dir.clone(),
                };
                let inside = if r.is_empty() {
                    &inner[..]
                } else {
                    &inner[r.len() + 1..]
                };
                claim(&name, &f.owner)?;
                format!("{prefix}{name}/{inside}")
            }
            None if is_zip(&inner) && zip_pack(&f.source) => {
                let file = inner.rsplit('/').next().unwrap_or(&inner).to_string();
                claim(&file, &f.owner)?;
                format!("{prefix}{file}")
            }
            None => {
                plan.skipped.push(Skipped {
                    owner: f.owner.clone(),
                    file: inner.clone(),
                    reason: other.into(),
                });
                continue;
            }
        };
        f.target = RelPath::parse(&new)?;
        plan.files.push(f);
    }
    names.sort_by_key(|n| n.to_lowercase());
    Ok(names)
}

/// Terraria's Steam app, whose Workshop holds its resource packs (and worlds).
pub const TERRARIA_APP: u32 = 105600;

/// The items of Terraria's Workshop the profile has (on the game's own Workshop, or, for
/// tModLoader, on the one of the game it runs), in its order, each on or off: turned on or off
/// as a resource pack, which a world on the Workshop is not (the game passes over an entry it
/// cannot find, and lists the worlds subscribed to by itself).
pub(crate) fn workshop_packs(def: &GameDef, profile: &umm_store::Profile) -> Vec<(String, bool)> {
    let own = def.detect.steam_app_id;
    profile
        .mods
        .iter()
        .filter(|e| e.app.or(own) == Some(TERRARIA_APP))
        .filter_map(|e| Some((e.workshop_item()?.to_string(), e.enabled)))
        .collect()
}

/// Puts the resource packs among the plan's files that are in the packs folder (`prefix`,
/// `@<folder>/.../`, ending in `/`) where the game finds them, and turns them on in the
/// `config.json` of that folder (the game's save folder) while deployed, with the Workshop
/// packs `workshop` (by item id) on or off. Files there that are not part of a pack are left
/// out, for the reason `other`.
pub(crate) fn plan_resource_packs(
    plan: &mut Plan,
    prefix: &str,
    other: &str,
    workshop: &[(String, bool)],
) -> Result<()> {
    let mut packs: Vec<(String, bool)> = plan_packs(plan, prefix, other)?
        .into_iter()
        .map(|p| (p, true))
        .collect();
    packs.extend(workshop.iter().cloned());
    plan.files.sort_by_key(|f| f.target.key());
    let user = prefix
        .strip_prefix('@')
        .and_then(|p| p.split('/').next())
        .and_then(|name| plan.folders.get(name))
        .cloned();
    if let (Some(user), false) = (user, packs.is_empty()) {
        plan.lists.push(PlannedList {
            path: user.join(CONFIG),
            key: PACKS_KEY.into(),
            entries: packs
                .iter()
                .enumerate()
                .map(|(i, (p, on))| pack_entry(p, *on, i))
                .collect(),
            format: ListFormat::Json,
            // A pack the game's own list has on, which the profile turns off.
            replace: true,
        });
    }
    Ok(())
}

/// Install rules for Terraria without tModLoader: everything to a folder of the mod's own
/// among its resource packs (UMM then keeps only the packs in it).
fn rules() -> Vec<InstallRule> {
    vec![umm_gamedef::kind::rule("**", &format!("{PACKS}{{mod}}/"))]
}

pub(crate) struct Terraria;

impl GameKind for Terraria {
    fn key(&self) -> &'static str {
        "terraria"
    }

    fn recognise(&self, _root: &Path, exes: &[String]) -> Option<Recognised> {
        umm_gamedef::kind::has_top_exe(exes, EXE).then_some(self.recognised(Some(ENGINE), None))
    }

    fn shape(&self, _root: &Path, _found: &Inspection, exe: &str, _setup: LoaderSetup) -> Shape {
        if !exe.eq_ignore_ascii_case(EXE) {
            return Shape::default();
        }
        Shape {
            notes: vec![Note::new(
                "terraria",
                "Terraria: resource packs turned on in Documents\\My Games\\Terraria while \
                 deployed. Code mods need tModLoader (free on Steam): pick it as the mod loader \
                 in the Actions tab",
            )],
            user_folder: Some(USER.to_string()),
            install: rules(),
            ..Default::default()
        }
    }

    /// A definition drafted for Terraria without tModLoader: started by its own exe, with a
    /// save folder (which drafts made before UMM knew its resource packs do not have).
    fn applies(&self, def: &GameDef) -> bool {
        def.plugins.is_none()
            && def.folders.contains_key(USER_FOLDER)
            && def.launch.as_ref().is_some_and(|l| {
                let exe = l.exe.rsplit('/').next().unwrap_or(&l.exe);
                exe.eq_ignore_ascii_case(EXE)
            })
    }

    fn own_rules(&self, _def: &GameDef) -> Vec<InstallRule> {
        rules()
    }
}

impl crate::games::GameIntegration for Terraria {
    /// Its Workshop's resource packs are on only as its list says, which UMM writes.
    fn workshop(&self) -> crate::workshop::WorkshopControl {
        crate::workshop::WorkshopControl::Profile
    }

    fn plan(
        &self,
        _s: &crate::Session,
        def: &CompiledDef,
        profile: &umm_store::Profile,
        plan: &mut Plan,
    ) -> Result<()> {
        plan_resource_packs(
            plan,
            PACKS,
            "not part of a resource pack",
            &workshop_packs(&def.def, profile),
        )
    }
}
