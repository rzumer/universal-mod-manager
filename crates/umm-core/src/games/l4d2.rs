//! Left 4 Dead and Left 4 Dead 2: each mod is a `.vpk` in the game's `addons/` folder
//! (`left4dead/` or `left4dead2/`), turned on or off by its line in `addonlist.txt` beside it
//! (see [`crate::games::plugins`]), and named by the title in its `addoninfo.txt`.
//!
//! Left 4 Dead 2 downloads its Steam Workshop items itself, into `addons/workshop/` (Steam's
//! older Workshop), and lists each as `workshop\<id>.vpk`: a profile turns them on or off
//! there, so none is unsubscribed from. Left 4 Dead has no Workshop.

use crate::games::plugins::{ModList, PluginEntry};
use crate::games::GameIntegration;
use crate::workshop::WorkshopDetails;
use crate::{Result, Session};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use umm_deploy::{Plan, PlannedFile, Skipped};
use umm_gamedef::{CompiledDef, GameDef, PluginListFormat, RelPath};
use umm_store::Profile;

/// One of the two games.
pub(crate) struct L4d {
    key: &'static str,
    name: &'static str,
    /// Its folder in the game folder, with `addons/` and `addonlist.txt` in it.
    dir: &'static str,
    /// Its exe, at the top of the game folder.
    exe: &'static str,
    /// It has a Steam Workshop (which it downloads from itself).
    workshop: bool,
}

pub(crate) static L4D: L4d = L4d {
    key: "l4d",
    name: "Left 4 Dead",
    dir: "left4dead",
    exe: "left4dead.exe",
    workshop: false,
};

pub(crate) static L4D2: L4d = L4d {
    key: "l4d2",
    name: "Left 4 Dead 2",
    dir: "left4dead2",
    exe: "left4dead2.exe",
    workshop: true,
};

impl L4d {
    /// Its folder of addons, as drafted.
    fn addons(&self) -> String {
        format!("{}/addons", self.dir)
    }

    /// Its folder of addons, as the definition has it.
    fn addons_of(&self, def: &GameDef) -> String {
        def.plugins
            .as_ref()
            .map_or_else(|| self.addons(), |p| p.folder.clone())
    }
}

/// The folder in `addons` the game downloads its Workshop items into.
const WORKSHOP: &str = "workshop";
const EXT: &str = ".vpk";

/// A Workshop item's entry in the list.
fn workshop_entry(item: &str) -> String {
    format!("{WORKSHOP}\\{item}{EXT}")
}

/// The `.vpk` file name at the end of `target`, when it is one.
fn vpk_name(target: &str) -> Option<&str> {
    let name = target.rsplit('/').next()?;
    (name.len() > EXT.len() && name.to_lowercase().ends_with(EXT)).then_some(name)
}

impl GameIntegration for L4d {
    /// With a Workshop, a profile turns its items on or off in the list.
    fn workshop(&self) -> crate::workshop::WorkshopControl {
        if self.workshop {
            crate::workshop::WorkshopControl::Profile
        } else {
            crate::workshop::WorkshopControl::Steam
        }
    }

    fn plan(
        &self,
        _s: &Session,
        def: &CompiledDef,
        _profile: &Profile,
        plan: &mut Plan,
    ) -> Result<()> {
        let addons = self.addons_of(&def.def);
        plan_addons(&addons, plan)?;
        plan_thumbnails(&addons, plan)
    }

    fn mod_title(&self, files: &Path) -> Option<(String, Option<String>)> {
        mod_title(files)
    }

    fn workshop_downloads(&self, s: &Session, def: &CompiledDef) -> Option<PathBuf> {
        if !self.workshop {
            return None;
        }
        let (root, _) = s.install_path(&def.def).ok()??;
        Some(
            root.join(self.addons_of(&def.def).trim_matches('/'))
                .join(WORKSHOP),
        )
    }

    /// The items downloaded into `folder`, a `<id>.vpk` each.
    fn workshop_downloaded(
        &self,
        folder: &Path,
        _items: &BTreeMap<String, WorkshopDetails>,
    ) -> BTreeMap<String, String> {
        downloaded(folder)
            .into_iter()
            .map(|id| {
                let entry = workshop_entry(&id);
                (id, entry)
            })
            .collect()
    }
}

/// Puts every `.vpk` a deploy places under the addons folder (`folder`) at its top, where the
/// game reads them; a second one of the same name is left out.
fn plan_addons(folder: &str, plan: &mut Plan) -> Result<()> {
    let folder = folder.trim_matches('/');
    let prefix = format!("{}/", folder.to_lowercase());
    let mut seen = std::collections::HashSet::new();
    let mut keep = Vec::new();
    for mut f in std::mem::take(&mut plan.files) {
        let target = f.target.as_str().to_string();
        match vpk_name(&target).filter(|_| target.to_lowercase().starts_with(&prefix)) {
            Some(name) => {
                if !seen.insert(name.to_lowercase()) {
                    plan.skipped.push(Skipped {
                        owner: f.owner,
                        file: target,
                        reason: "another mod already has an addon of this name".into(),
                    });
                    continue;
                }
                f.target = RelPath::parse(&format!("{folder}/{name}"))?;
                keep.push(f);
            }
            None => keep.push(f),
        }
    }
    plan.files = keep;
    Ok(())
}

/// The folder the game takes each addon's thumbnail out into when it starts, beside its
/// `addons/` folder: `materials/vgui/addons/<addon>.vpk/`. Seen with Left 4 Dead; Left 4 Dead
/// 2 has not been seen to, and a folder it never makes is ignored.
fn plan_thumbnails(folder: &str, plan: &mut Plan) -> Result<()> {
    let folder = folder.trim_matches('/');
    let prefix = format!("{}/", folder.to_lowercase());
    let game = folder.rsplit_once('/').map_or("", |(g, _)| g);
    let mut derived = Vec::new();
    for f in &plan.files {
        let target = f.target.as_str();
        if let Some(name) = vpk_name(target).filter(|_| target.to_lowercase().starts_with(&prefix))
        {
            derived.push(RelPath::parse(&format!(
                "{game}/materials/vgui/addons/{name}"
            ))?);
        }
    }
    plan.derived.extend(derived);
    Ok(())
}

/// The title in a mod's `.vpk`'s `addoninfo.txt`, for a mod of one addon (its stored
/// `files`): the name the game's Add-ons menu shows.
fn mod_title(files: &Path) -> Option<(String, Option<String>)> {
    let vpks: Vec<PathBuf> = walkdir::WalkDir::new(files)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .map(|e| e.into_path())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| vpk_name(&n.to_string_lossy()).is_some())
        })
        .collect();
    match &vpks[..] {
        [one] => addon_title(one),
        _ => None,
    }
}

/// A file in a VPK, from its single-file archive: `addoninfo.txt` at its top, by default.
/// Reads its header and its directory tree, then the file. `None` for anything else (a
/// multi-part `_dir.vpk`, the file not there, a damaged archive).
pub fn vpk_file(path: &Path, dir: &str, name: &str, ext: &str) -> Option<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    const SIGNATURE: u32 = 0x55aa_1234;
    /// The data is in this file, after the tree, not in a numbered part.
    const HERE: u16 = 0x7fff;
    const MAX_TREE: u32 = 64 << 20;
    const MAX_FILE: u32 = 1 << 20;
    let mut f = fs::File::open(path).ok()?;
    let u32_at = |f: &mut fs::File| -> Option<u32> {
        let mut b = [0; 4];
        f.read_exact(&mut b).ok()?;
        Some(u32::from_le_bytes(b))
    };
    if u32_at(&mut f)? != SIGNATURE {
        return None;
    }
    let header = match u32_at(&mut f)? {
        1 => 12,
        2 => 28,
        _ => return None,
    };
    let tree_size = u32_at(&mut f)?;
    if tree_size > MAX_TREE {
        return None;
    }
    f.seek(SeekFrom::Start(header)).ok()?;
    let mut tree = vec![0; tree_size as usize];
    f.read_exact(&mut tree).ok()?;
    // Extensions, each with paths (` ` for the top), each with file names; each list ends with
    // an empty string, and each file with its entry and the bytes kept in the tree.
    let mut at = 0usize;
    let cstr = |at: &mut usize| -> Option<String> {
        let end = tree.get(*at..)?.iter().position(|&b| b == 0)? + *at;
        let s = String::from_utf8_lossy(&tree[*at..end]).into_owned();
        *at = end + 1;
        Some(s)
    };
    let int = |tree: &[u8], at: usize, n: usize| -> Option<u64> {
        let b = tree.get(at..at + n)?;
        Some(b.iter().rev().fold(0u64, |v, &x| (v << 8) | u64::from(x)))
    };
    let top = |d: &str| d.trim().is_empty();
    loop {
        let e = cstr(&mut at)?;
        if e.is_empty() {
            return None;
        }
        loop {
            let d = cstr(&mut at)?;
            if d.is_empty() {
                break;
            }
            loop {
                let n = cstr(&mut at)?;
                if n.is_empty() {
                    break;
                }
                // CRC (4), preload size (2), archive (2), offset (4), length (4), 0xffff (2).
                let preload = int(&tree, at + 4, 2)? as usize;
                let archive = int(&tree, at + 6, 2)? as u16;
                let offset = int(&tree, at + 8, 4)?;
                let length = int(&tree, at + 12, 4)? as u32;
                let data_at = at + 18;
                at = data_at + preload;
                let wanted = e.eq_ignore_ascii_case(ext)
                    && n.eq_ignore_ascii_case(name)
                    && (if dir.is_empty() {
                        top(&d)
                    } else {
                        d.eq_ignore_ascii_case(dir)
                    });
                if !wanted {
                    continue;
                }
                if archive != HERE || length > MAX_FILE {
                    return None;
                }
                let mut out = tree.get(data_at..at)?.to_vec();
                if length > 0 {
                    f.seek(SeekFrom::Start(header + u64::from(tree_size) + offset))
                        .ok()?;
                    let mut rest = vec![0; length as usize];
                    f.read_exact(&mut rest).ok()?;
                    out.extend(rest);
                }
                return Some(out);
            }
        }
    }
}

/// The value of `key` in a KeyValues text (an addon's `addoninfo.txt`), in any case, quoted
/// or not; `None` when missing or empty.
fn keyvalue(text: &str, key: &str) -> Option<String> {
    let mut tokens = Vec::new();
    for line in text.lines() {
        let mut rest = line;
        loop {
            rest = rest.trim_start();
            if rest.is_empty() || rest.starts_with("//") {
                break;
            }
            if let Some(q) = rest.strip_prefix('"') {
                let end = q.find('"').unwrap_or(q.len());
                tokens.push(&q[..end]);
                rest = q.get(end + 1..).unwrap_or("");
            } else if rest.starts_with(['{', '}']) {
                tokens.push(&rest[..1]);
                rest = &rest[1..];
            } else {
                let end = rest
                    .find(|c: char| c.is_whitespace() || c == '"' || c == '{' || c == '}')
                    .unwrap_or(rest.len());
                tokens.push(&rest[..end]);
                rest = &rest[end..];
            }
        }
    }
    tokens
        .windows(2)
        .find(|w| w[0].eq_ignore_ascii_case(key) && !matches!(w[1], "{" | "}"))
        .map(|w| w[1].trim().to_string())
        .filter(|v| !v.is_empty())
}

/// An addon's title and version, from the `addoninfo.txt` in its VPK.
pub fn addon_title(vpk: &Path) -> Option<(String, Option<String>)> {
    let bytes = vpk_file(vpk, "", "addoninfo", "txt")?;
    let text = String::from_utf8_lossy(&bytes);
    let title = keyvalue(&text, "addontitle")?;
    Some((title, keyvalue(&text, "addonversion")))
}

/// The ids of the Workshop items downloaded into `folder`.
fn downloaded(folder: &Path) -> Vec<String> {
    let Ok(rd) = fs::read_dir(folder) else {
        return Vec::new();
    };
    rd.flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let id = name.strip_suffix(EXT)?;
            (!id.is_empty() && id.chars().all(|c| c.is_ascii_digit())).then(|| id.to_string())
        })
        .collect()
}

/// The quoted strings on a line of the list.
fn quoted(line: &str) -> Vec<&str> {
    line.split('"').skip(1).step_by(2).collect()
}

/// A line of the list, as the game writes it.
fn line(name: &str, enabled: bool) -> String {
    format!("\t\"{name}\"\t\t\"{}\"", if enabled { 1 } else { 0 })
}

impl ModList for L4d {
    fn kind(&self) -> &'static str {
        "mods"
    }

    /// The `"<file>" "<0 or 1>"` pairs in the `AddonList` block.
    fn read(&self, text: &str) -> Vec<PluginEntry> {
        let mut depth = 0;
        let mut out = Vec::new();
        for l in text.lines() {
            let t = l.trim();
            if t.starts_with("//") {
                continue;
            }
            if t.starts_with('{') {
                depth += 1;
                continue;
            }
            if t.starts_with('}') {
                depth -= 1;
                continue;
            }
            if depth == 1 {
                if let [name, value] = quoted(t)[..] {
                    out.push(PluginEntry {
                        name: name.to_string(),
                        enabled: value.trim() != "0",
                        owner: None,
                    });
                }
            }
        }
        out
    }

    /// The `AddonList` block with these entries, in the line endings the file has (the game
    /// writes `\n`).
    fn render(&self, original: &str, entries: &[PluginEntry]) -> String {
        let nl = if original.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let mut out = format!("\"AddonList\"{nl}{{{nl}");
        for e in entries {
            out.push_str(&line(&e.name, e.enabled));
            out.push_str(nl);
        }
        out.push('}');
        if original.is_empty() || original.ends_with('\n') {
            out.push_str(nl);
        }
        out
    }

    /// A `.vpk` each, at the top of the addons folder.
    fn entries<'a>(&self, files: &'a [PlannedFile], folder: &RelPath) -> Vec<(&'a str, String)> {
        let prefix = format!("{}/", folder.as_str().to_lowercase());
        files
            .iter()
            .filter(|f| f.target.as_str().to_lowercase().starts_with(&prefix))
            .filter_map(|f| Some((f.owner.as_str(), vpk_name(f.target.as_str())?.to_string())))
            .collect()
    }

    fn workshop_toggle(&self, item: &str) -> Option<String> {
        Some(workshop_entry(item))
    }

    /// The game adds an addon it finds turned on, so an item the profile turns off is listed
    /// off before the game sees it.
    fn workshop_toggle_adds(&self) -> bool {
        true
    }

    /// The game rewrites the list as it starts and stops: dropping what is gone, and adding,
    /// turned on, the addons it finds (Workshop items it downloads among them).
    fn tolerated(&self, rendered: &str, _entries: &[PluginEntry], data: &Path) -> Vec<String> {
        let mut t: Vec<String> = rendered.lines().map(|l| l.trim().to_lowercase()).collect();
        let found = |dir: &Path| -> Vec<String> {
            fs::read_dir(dir)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| vpk_name(n).is_some())
                .collect()
        };
        for name in found(data) {
            t.push(line(&name, true).trim().to_lowercase());
        }
        for id in downloaded(&data.join(WORKSHOP)) {
            t.push(line(&workshop_entry(&id), true).trim().to_lowercase());
        }
        t.sort();
        t.dedup();
        t
    }
}

impl umm_gamedef::GameKind for L4d {
    fn key(&self) -> &'static str {
        self.key
    }

    fn recognise(&self, _root: &Path, exes: &[String]) -> Option<umm_gamedef::Recognised> {
        umm_gamedef::kind::has_top_exe(exes, self.exe)
            .then(|| self.recognised(None, Some(self.exe.to_string())))
    }

    fn shape(
        &self,
        _root: &Path,
        _found: &umm_gamedef::steam::Inspection,
        _exe: &str,
        _setup: umm_gamedef::LoaderSetup,
    ) -> umm_gamedef::Shape {
        let addons = self.addons();
        let list = format!("{}/addonlist.txt", self.dir);
        umm_gamedef::Shape {
            notes: vec![umm_gamedef::steam::Note::new(
                "plugins",
                format!(
                    "{}: .vpk addons{} go to {addons}/, turned on in {list} while deployed",
                    self.name,
                    if self.workshop {
                        " and Workshop items"
                    } else {
                        ""
                    }
                ),
            )],
            install: rules(&addons),
            plugins: Some(umm_gamedef::Plugins {
                list,
                format: PluginListFormat::AddonList,
                folder: addons,
                in_game_folder_when: None,
            }),
            ..Default::default()
        }
    }

    /// By the exe it starts (the two games' lists are alike), else by where its list is.
    fn applies(&self, def: &GameDef) -> bool {
        // Another game's list.
        if def
            .plugins
            .as_ref()
            .is_some_and(|p| p.format != PluginListFormat::AddonList)
        {
            return false;
        }
        match &def.launch {
            Some(l) => l
                .exe
                .rsplit(['/', '\\'])
                .next()
                .is_some_and(|e| e.eq_ignore_ascii_case(self.exe)),
            None => def
                .plugins
                .as_ref()
                .is_some_and(|p| p.list.to_lowercase().starts_with(&format!("{}/", self.dir))),
        }
    }

    fn own_rules(&self, def: &GameDef) -> Vec<umm_gamedef::InstallRule> {
        rules(&self.addons_of(def))
    }
}

/// Every `.vpk`, wherever it is in the mod, to the addons folder (`folder`): UMM then puts it at
/// the top, where the game reads it. Nothing else in a mod is read.
fn rules(folder: &str) -> Vec<umm_gamedef::InstallRule> {
    vec![umm_gamedef::kind::rule(
        &format!("**/*{EXT}"),
        &format!("{}/", folder.trim_matches('/')),
    )]
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST_TEXT: &str = "\"AddonList\"\n{\n\t\"deadline2.vpk\"\t\t\"1\"\n\t\"workshop\\2279814689.vpk\"\t\t\"0\"\n}\n";

    #[test]
    fn reads_and_writes_the_list_as_the_game_does() {
        let entries = L4D2.read(LIST_TEXT);
        assert_eq!(
            entries
                .iter()
                .map(|e| (e.name.as_str(), e.enabled))
                .collect::<Vec<_>>(),
            [("deadline2.vpk", true), ("workshop\\2279814689.vpk", false)]
        );
        assert_eq!(L4D2.render(LIST_TEXT, &entries), LIST_TEXT);
        // CRLF kept, and no newline added where there was none.
        let crlf = LIST_TEXT.replace('\n', "\r\n");
        assert_eq!(L4D2.render(&crlf, &entries), crlf);
        assert_eq!(
            L4D2.render(LIST_TEXT.trim_end(), &entries),
            LIST_TEXT.trim_end()
        );
        assert!(L4D2.read("garbage").is_empty());
    }

    #[test]
    fn names_only_vpks() {
        assert_eq!(vpk_name("left4dead2/addons/Tank.VPK"), Some("Tank.VPK"));
        assert_eq!(vpk_name("left4dead2/addons/readme.txt"), None);
        assert_eq!(vpk_name(".vpk"), None);
        assert_eq!(workshop_entry("12"), "workshop\\12.vpk");
    }
}
