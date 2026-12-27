//! What a deployment changed, in words, for diagnostics: the one in place, or the last one
//! restored. The game folder's files, and what UMM changes outside it (a game's mod list or
//! settings).

use crate::{Result, Session};
use std::path::Path;
use umm_deploy::{Journal, Op, RevertReport, Undone};

impl Session {
    /// The files the game's deployment changed, one a line, `max` at most: those of the one in
    /// place, else of the last one restored, with what restoring did other than put the files
    /// back. `None` when nothing was deployed since UMM keeps this.
    pub fn deployment_changes(&self, id: &str, max: usize) -> Result<Option<String>> {
        let game = self.data.game(id);
        if let Some(j) = Journal::load(&game.journal_path())? {
            let title = format!(
                "Files changed by the current deployment (profile \"{}\")",
                j.profile
            );
            return Ok(Some(describe(&title, &j, None, &game.mods_dir(), max)));
        }
        Ok(Undone::load(&game).map(|u| {
            let title = format!(
                "Files changed by the last deployment, since restored (profile \"{}\")",
                u.journal.profile
            );
            describe(&title, &u.journal, Some(&u.report), &game.mods_dir(), max)
        }))
    }
}

/// The mod a deployed file is from, by where it is stored.
fn owner(src: &Path, mods: &Path) -> String {
    src.strip_prefix(mods)
        .ok()
        .and_then(|p| p.components().next())
        .map(|id| format!(" (from {})", id.as_os_str().to_string_lossy()))
        .unwrap_or_default()
}

fn describe(
    title: &str,
    j: &Journal,
    report: Option<&RevertReport>,
    mods: &Path,
    max: usize,
) -> String {
    let mut lines: Vec<String> = j
        .ops
        .iter()
        .filter_map(|op| match op {
            // Folders show in their files' paths.
            Op::Mkdir { .. } => None,
            Op::Add { src, .. } => Some(format!("added {}{}", op.label(), owner(src, mods))),
            Op::Replace { src, .. } => Some(format!("replaced {}{}", op.label(), owner(src, mods))),
            Op::External { .. } => Some(format!("wrote {}", op.label())),
            Op::IniSet { .. } => Some(format!("set {}", op.label())),
            Op::ListAdd { .. } => Some(format!("added to {}", op.label())),
        })
        .collect();
    if let Some(r) = report {
        // What did not simply go back as it was.
        for (what, files) in [
            ("quarantined (changed while deployed)", &r.quarantined),
            ("kept as the game updated it", &r.kept_game_versions),
            ("moved to the profile (made by the game)", &r.kept_aside),
            ("saved to the profile (settings edited)", &r.saved_settings),
            ("folder left in place", &r.dirs_left),
        ] {
            lines.extend(files.iter().map(|f| format!("on restore, {what}: {f}")));
        }
    }
    let total = lines.len();
    let mut out = format!("{title}: {total}\n");
    for l in lines.iter().take(max) {
        out += &format!("- {l}\n");
    }
    if total > max {
        out += &format!("- ... and {} more\n", total - max);
    }
    out
}
