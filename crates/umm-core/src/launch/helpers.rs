//! Programs started with the game (`[launch] helpers`): a companion app, a trainer, a timer.
//! Each one not already running is started just before the game, from its own folder, and
//! left running after it.

use crate::{CoreError, Result, Session};
use std::path::Path;
use std::process::{Command, Stdio};
use umm_gamedef::GameDef;

/// How starting one of the game's helper programs went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelperStart {
    Started,
    /// It was running already, and was left as it is.
    AlreadyRunning,
    /// Why it could not be started.
    Failed(String),
}

/// The program's file name, as its process is named.
fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

/// Starts each of `helpers` that is not running, saying how each went.
pub(crate) fn start_helpers(helpers: &[String], on: &mut dyn FnMut(String, HelperStart)) {
    if helpers.is_empty() {
        return;
    }
    let running = umm_launch::running_processes().unwrap_or_default();
    for h in helpers {
        let name = file_name(h);
        let how = if running.iter().any(|p| p.eq_ignore_ascii_case(&name)) {
            HelperStart::AlreadyRunning
        } else {
            match start(Path::new(h)) {
                Ok(()) => HelperStart::Started,
                Err(why) => HelperStart::Failed(why),
            }
        };
        on(name, how);
    }
}

/// Windows' "The requested operation requires elevation".
const NEEDS_ELEVATION: i32 = 740;

fn start(path: &Path) -> std::result::Result<(), String> {
    if !path.is_file() {
        return Err(format!("{} is not there any more", path.display()));
    }
    crate::windows_program(path).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(path);
    if let Some(dir) = path.parent() {
        cmd.current_dir(dir);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    match cmd.spawn() {
        // Not waited for: it runs on its own, past the session.
        Ok(_) => Ok(()),
        Err(e) if e.raw_os_error() == Some(NEEDS_ELEVATION) => {
            Err("it asks to run as administrator, which UMM does not do: start it yourself".into())
        }
        Err(e) => Err(e.to_string()),
    }
}

impl Session {
    /// Sets the programs started with the game (full paths, in order; an empty list removes
    /// them). One added must be a file; one already there is kept even if it has gone (the
    /// launch says so). The same one twice is kept once.
    pub fn set_helpers(&self, id: &str, helpers: &[String]) -> Result<GameDef> {
        let before = self
            .def(id)?
            .def
            .launch
            .map(|l| l.helpers)
            .unwrap_or_default();
        let mut list: Vec<String> = Vec::new();
        for h in helpers {
            let path = Path::new(h.trim());
            let known = before.iter().any(|b| b.eq_ignore_ascii_case(h.trim()));
            if !known && (!path.is_absolute() || !path.is_file()) {
                return Err(CoreError::Invalid(format!(
                    "{} is not a program on this computer",
                    path.display()
                )));
            }
            let h = path.display().to_string();
            if !list.iter().any(|o| o.eq_ignore_ascii_case(&h)) {
                list.push(h);
            }
        }
        self.edit_game_file(id, |text, origin| {
            umm_gamedef::edit::set_helpers(text, origin, &list)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_helper_is_reported_not_started() {
        let mut seen = Vec::new();
        start_helpers(&["C:/nowhere/Helper.exe".into()], &mut |name, how| {
            seen.push((name, how))
        });
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0, "Helper.exe");
        assert!(matches!(&seen[0].1, HelperStart::Failed(w) if w.contains("not there")));
    }
}
