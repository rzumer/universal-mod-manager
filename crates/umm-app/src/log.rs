//! UMM's log: `logs/umm.log` in the data folder, a line for each start, each error a command
//! returned and each step of a game session, so a problem can be reported with what led to
//! it. Started over past 1 MB, keeping the one before as `umm.1.log`.

use std::fmt::Display;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX: u64 = 1 << 20;

struct Log {
    path: PathBuf,
    file: Mutex<Option<File>>,
}

static LOG: OnceLock<Log> = OnceLock::new();

/// Opens the log in `data`'s `logs` folder. Without one (it cannot be written), lines are
/// dropped: the log never stops UMM.
pub fn init(data: &Path) {
    let dir = data.join("logs");
    let path = dir.join("umm.log");
    let _ = fs::create_dir_all(&dir);
    if fs::metadata(&path).is_ok_and(|m| m.len() > MAX) {
        let _ = fs::rename(&path, dir.join("umm.1.log"));
    }
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .ok();
    let _ = LOG.set(Log {
        path,
        file: Mutex::new(file),
    });
}

/// Adds a line, with the time (UTC).
pub fn line(text: impl Display) {
    let Some(log) = LOG.get() else { return };
    let Ok(mut f) = log.file.lock() else { return };
    if let Some(f) = f.as_mut() {
        let _ = writeln!(f, "{} {text}", timestamp(SystemTime::now()));
    }
}

/// The log's last `n` lines.
pub fn tail(n: usize) -> String {
    let Some(text) = LOG.get().and_then(|l| fs::read_to_string(&l.path).ok()) else {
        return String::new();
    };
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// `2026-11-29 14:03:07`, in UTC.
fn timestamp(t: SystemTime) -> String {
    let secs = t
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (days, rem) = (secs / 86_400, secs % 86_400);
    // Days to a civil date (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn timestamps_are_dates() {
        let at = |s| timestamp(UNIX_EPOCH + Duration::from_secs(s));
        assert_eq!(at(0), "1970-01-01 00:00:00");
        assert_eq!(at(951_782_400), "2000-02-29 00:00:00");
        assert_eq!(at(1_795_954_987), "2026-11-29 12:23:07");
    }
}
