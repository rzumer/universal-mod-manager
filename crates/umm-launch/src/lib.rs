//! Starting a game and knowing when it has really exited.
//!
//! * [`Tracking::Job`]: the launcher starts the exe itself, suspended, inside a Windows job
//!   object, then resumes it. Every process it spawns joins the job, so the session ends only
//!   when the whole tree has exited (launcher-to-game hops, crash reporters). Elsewhere the
//!   exe starts in a process group of its own, followed through `/proc` the same way.
//! * [`Tracking::Names`]: for launches handed to Steam (`steam.exe -applaunch`), where the
//!   game is not our child: wait for a matching process to appear, then until none has been
//!   alive for a grace period.

#[cfg(not(windows))]
mod tree;
#[cfg(windows)]
mod win;

use std::io;
use std::path::PathBuf;
#[cfg(not(windows))]
use std::process::Child;
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tracking {
    Job,
    Names {
        names: Vec<String>,
        appear_timeout: Duration,
        grace: Duration,
    },
}

impl Tracking {
    pub fn names(names: Vec<String>) -> Self {
        Tracking::Names {
            names,
            // Steam may have to start, update or ask about cloud saves first.
            appear_timeout: Duration::from_secs(180),
            grace: Duration::from_secs(5),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: Option<PathBuf>,
    pub tracking: Tracking,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Started {
        pid: u32,
    },
    WaitingForProcess,
    ProcessDetected,
    /// The game exited soon after starting: waiting in case its launcher starts it again.
    AwaitingRelaunch,
    /// It started again.
    Relaunched,
}

#[derive(Debug, Clone, Default)]
pub struct Outcome {
    /// Exit code of the process the launcher started, when it is the game itself.
    pub exit_code: Option<i32>,
    /// False when [`Tracking::Names`] never saw the game start.
    pub appeared: bool,
    /// True when the caller asked to stop waiting while the game was still running.
    pub abandoned: bool,
    pub duration: Duration,
    /// A publisher's launcher ran as part of the game ([`Tracking::Job`]): the game handed
    /// off to it, which then starts the game again.
    pub launcher_seen: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum LaunchError {
    #[error("starting {program}: {source}")]
    Spawn { program: PathBuf, source: io::Error },
    #[error("tracking the game's processes: {0}")]
    Track(io::Error),
}

const POLL: Duration = Duration::from_millis(250);

/// How often a game that runs is checked: as often as [`POLL`] for its first seconds (a
/// launcher handing off, a game that fails to start), then once a second, which takes less
/// from the game while it runs. Its exit is noticed a second later at most.
fn running_poll(since: Instant) -> Duration {
    if since.elapsed() < Duration::from_secs(10) {
        POLL
    } else {
        Duration::from_secs(1)
    }
}

/// How long following the game's processes may keep failing before the session gives up on
/// it: a system short of memory refuses to list processes for a while ("the paging file is
/// too small", os error 1455) while the game goes on running.
const TOLERATED: Duration = Duration::from_secs(120);

/// Answers from a check that may fail for a while: `None` (not known) while it does, and
/// its error only once failures have lasted their allowance.
struct Lenient {
    failing_since: Option<Instant>,
    tolerated: Duration,
}

impl Lenient {
    fn new(tolerated: Duration) -> Self {
        Lenient {
            failing_since: None,
            tolerated,
        }
    }

    fn check<T>(&mut self, r: io::Result<T>) -> io::Result<Option<T>> {
        match r {
            Ok(v) => {
                self.failing_since = None;
                Ok(Some(v))
            }
            Err(e) => {
                let since = *self.failing_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= self.tolerated {
                    Err(e)
                } else {
                    Ok(None)
                }
            }
        }
    }
}

/// Starts the game and blocks until it has exited. `stop` is polled while waiting; when it
/// returns true the call returns at once with `abandoned` set and the game left running.
pub fn run(
    spec: &LaunchSpec,
    stop: &dyn Fn() -> bool,
    on_event: &mut dyn FnMut(Event),
) -> Result<Outcome, LaunchError> {
    let started = Instant::now();
    let mut out = match &spec.tracking {
        Tracking::Job => run_job(spec, stop, on_event)?,
        Tracking::Names {
            names,
            appear_timeout,
            grace,
        } => {
            let mut child = command(spec).spawn().map_err(|source| LaunchError::Spawn {
                program: spec.program.clone(),
                source,
            })?;
            on_event(Event::Started { pid: child.id() });
            let out = wait_names(names, *appear_timeout, *grace, stop, on_event)
                .map_err(LaunchError::Track)?;
            // `steam -applaunch` hands off to a running Steam and exits; reap it if so.
            let _ = child.try_wait();
            out
        }
    };
    out.duration = started.elapsed();
    Ok(out)
}

fn command(spec: &LaunchSpec) -> Command {
    let mut c = Command::new(&spec.program);
    c.args(&spec.args);
    for (k, v) in &spec.env {
        c.env(k, v);
    }
    if let Some(cwd) = &spec.cwd {
        c.current_dir(cwd);
    }
    c
}

#[cfg(windows)]
fn run_job(
    spec: &LaunchSpec,
    stop: &dyn Fn() -> bool,
    on_event: &mut dyn FnMut(Event),
) -> Result<Outcome, LaunchError> {
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;

    let job = win::Job::new().map_err(LaunchError::Track)?;
    let mut cmd = command(spec);
    cmd.creation_flags(win::CREATE_SUSPENDED);
    let mut child = cmd.spawn().map_err(|source| LaunchError::Spawn {
        program: spec.program.clone(),
        source,
    })?;
    // Assign before resuming, so not even the first child process can escape the job.
    let setup = job
        .assign(child.as_raw_handle())
        .and_then(|()| win::resume_process(child.id()));
    if let Err(e) = setup {
        let _ = child.kill();
        return Err(LaunchError::Track(e));
    }
    on_event(Event::Started { pid: child.id() });

    let mut exit_code = None;
    let mut root_gone = false;
    let mut launcher_seen = false;
    // A listing refused for a while (the system short of memory) leaves it as it was.
    let (mut ids_ok, mut names_ok) = (Lenient::new(TOLERATED), Lenient::new(TOLERATED));
    let since = Instant::now();
    loop {
        if !root_gone {
            if let Ok(Some(status)) = child.try_wait() {
                exit_code = status.code();
                root_gone = true;
            }
        }
        if let Some(ids) = ids_ok
            .check(job.process_ids())
            .map_err(LaunchError::Track)?
        {
            if ids.is_empty() {
                break;
            }
            // What is left, by name. A publisher's launcher the game started (a redirect) is
            // in the job, and may stay in the tray long after the game has gone: once nothing
            // else is left, the session is over (the caller decides whether to wait for a
            // relaunch).
            if let Some(procs) = names_ok.check(processes()).map_err(LaunchError::Track)? {
                let left: Vec<String> = procs
                    .into_iter()
                    .filter(|(pid, _)| ids.contains(pid))
                    .map(|(_, n)| n)
                    .collect();
                let launchers = left.iter().filter(|n| is_launcher(n)).count();
                launcher_seen |= launchers > 0;
                // Every process named (one exiting meanwhile has no name), and the one UMM
                // started gone (a game's own exe may be called `Launcher.exe`).
                if root_gone && launchers == left.len() && left.len() == ids.len() {
                    break;
                }
            }
        }
        if stop() {
            return Ok(Outcome {
                exit_code,
                appeared: true,
                abandoned: true,
                launcher_seen,
                ..Default::default()
            });
        }
        sleep(running_poll(since));
    }
    if !root_gone {
        exit_code = child.wait().ok().and_then(|s| s.code());
    }
    Ok(Outcome {
        exit_code,
        appeared: true,
        launcher_seen,
        ..Default::default()
    })
}

/// Without job objects: the game starts in a process group of its own, and the session ends
/// once no process is left in it or below the game (see [`tree::Tree`]).
#[cfg(not(windows))]
fn run_job(
    spec: &LaunchSpec,
    stop: &dyn Fn() -> bool,
    on_event: &mut dyn FnMut(Event),
) -> Result<Outcome, LaunchError> {
    use std::os::unix::process::CommandExt;
    let mut child: Child =
        command(spec)
            .process_group(0)
            .spawn()
            .map_err(|source| LaunchError::Spawn {
                program: spec.program.clone(),
                source,
            })?;
    on_event(Event::Started { pid: child.id() });
    let mut tree = tree::Tree::new(child.id());
    let mut exit_code = None;
    let since = Instant::now();
    loop {
        if exit_code.is_none() {
            if let Some(status) = child.try_wait().map_err(LaunchError::Track)? {
                exit_code = Some(status.code());
            }
        }
        // The game has exited, and nothing it started is left.
        if let Some(code) = exit_code {
            if !tree.alive().map_err(LaunchError::Track)? {
                return Ok(Outcome {
                    exit_code: code,
                    appeared: true,
                    ..Default::default()
                });
            }
        } else {
            // Note its children while it runs, should they leave its group.
            tree.alive().map_err(LaunchError::Track)?;
        }
        if stop() {
            return Ok(Outcome {
                appeared: true,
                abandoned: true,
                ..Default::default()
            });
        }
        sleep(running_poll(since));
    }
}

fn wait_names(
    names: &[String],
    appear_timeout: Duration,
    grace: Duration,
    stop: &dyn Fn() -> bool,
    on_event: &mut dyn FnMut(Event),
) -> io::Result<Outcome> {
    wait_running(
        &mut || is_any_running(names),
        TOLERATED,
        appear_timeout,
        grace,
        stop,
        on_event,
    )
}

/// [`wait_names`], with `running` saying whether the game runs. A check that fails for less
/// than `tolerated` is taken as no news: before the game appears it has not; after, it still
/// runs.
fn wait_running(
    running: &mut dyn FnMut() -> io::Result<bool>,
    tolerated: Duration,
    appear_timeout: Duration,
    grace: Duration,
    stop: &dyn Fn() -> bool,
    on_event: &mut dyn FnMut(Event),
) -> io::Result<Outcome> {
    let mut ok = Lenient::new(tolerated);
    on_event(Event::WaitingForProcess);
    let t0 = Instant::now();
    while ok.check(running())? != Some(true) {
        if t0.elapsed() >= appear_timeout {
            return Ok(Outcome::default());
        }
        if stop() {
            return Ok(Outcome {
                abandoned: true,
                ..Default::default()
            });
        }
        sleep(POLL);
    }
    on_event(Event::ProcessDetected);
    let since = Instant::now();
    let mut last_seen = Instant::now();
    while last_seen.elapsed() < grace {
        if ok.check(running())? != Some(false) {
            last_seen = Instant::now();
        }
        if stop() {
            return Ok(Outcome {
                appeared: true,
                abandoned: true,
                ..Default::default()
            });
        }
        sleep(running_poll(since));
    }
    Ok(Outcome {
        appeared: true,
        ..Default::default()
    })
}

/// Publishers' launchers a game may hand off to, which then start it again (the Rockstar
/// Games Launcher, the EA app and Origin, Ubisoft Connect, 2K's, Epic's, Battle.net), for
/// games not started through Steam (see [wait_app] for those).
pub const PUBLISHER_LAUNCHERS: &[&str] = &[
    "Launcher.exe",
    "LauncherPatcher.exe",
    "RockstarService.exe",
    "SocialClubHelper.exe",
    "EADesktop.exe",
    "EALauncher.exe",
    "upc.exe",
    "UbisoftConnect.exe",
    "2KLauncher.exe",
    "EpicGamesLauncher.exe",
    "Battle.net.exe",
    "Origin.exe",
];

fn is_launcher(name: &str) -> bool {
    PUBLISHER_LAUNCHERS
        .iter()
        .any(|l| l.eq_ignore_ascii_case(name))
}

/// The publishers' launchers running now, by process id: taken before a launch, so that one
/// started by the launch (a redirect) can be told from one that was already open.
pub fn launcher_pids() -> io::Result<Vec<u32>> {
    Ok(processes()?
        .into_iter()
        .filter(|(_, n)| is_launcher(n))
        .map(|(pid, _)| pid)
        .collect())
}

/// How long to wait for a game that exited soon after starting to start again.
#[derive(Debug, Clone, Copy)]
pub struct Relaunch {
    /// A run shorter than this may have been a hand-off to a launcher.
    pub quick: Duration,
    /// How long a launcher may take to appear after the game exited (Steam starting it); with
    /// none, the game crashed or quit, and its folder is restored then.
    pub settle: Duration,
    /// How long the game may take to come back when a launcher was already open before the
    /// launch (signed in already: it starts the game again at once).
    pub already: Duration,
    /// How long it may take while a launcher the launch started runs (signing in, updating).
    pub max: Duration,
    /// Once back, how long no game process may run before it has exited.
    pub grace: Duration,
}

impl Default for Relaunch {
    fn default() -> Self {
        Relaunch {
            quick: Duration::from_secs(90),
            settle: Duration::from_secs(5),
            already: Duration::from_secs(15),
            max: Duration::from_secs(600),
            grace: Duration::from_secs(5),
        }
    }
}

/// After a game exited soon after starting (see [`Relaunch::quick`]): it may have handed off
/// to its publisher's launcher, which starts it again (L.A. Noire through the Rockstar Games
/// Launcher). A redirect, `redirected` (a launcher ran as part of the game, see
/// [`Outcome::launcher_seen`]) or a launcher started since the launch (not among `before`,
/// see [`launcher_pids`]), may take a while to come back: the wait lasts while a launcher
/// runs, signing in perhaps. A launcher merely open already gets [`Relaunch::already`]; with
/// none, the game crashed or quit, and the wait ends within [`Relaunch::settle`]. Waits for
/// one of `names` to start again, then until it has exited. `None` when it did not come back;
/// else the second run (`abandoned` set if `stop` ended the wait).
pub fn await_relaunch(
    names: &[String],
    before: &[u32],
    redirected: bool,
    relaunch: Relaunch,
    stop: &dyn Fn() -> bool,
    on_event: &mut dyn FnMut(Event),
) -> io::Result<Option<Outcome>> {
    if names.is_empty() {
        return Ok(None);
    }
    let is_game = |n: &str| names.iter().any(|g| g.eq_ignore_ascii_case(n));
    let t0 = Instant::now();
    let mut announced = false;
    let mut ok = Lenient::new(TOLERATED);
    loop {
        // Not listed for now (the system short of memory): asked again.
        let Some(procs) = ok.check(processes())? else {
            if stop() {
                return Ok(Some(Outcome {
                    abandoned: true,
                    ..Default::default()
                }));
            }
            sleep(POLL);
            continue;
        };
        if procs.iter().any(|(_, n)| is_game(n)) {
            break;
        }
        let launchers: Vec<u32> = procs
            .iter()
            .filter(|(_, n)| is_launcher(n))
            .map(|(pid, _)| *pid)
            .collect();
        let started_by_launch = redirected || launchers.iter().any(|pid| !before.contains(pid));
        let limit = if started_by_launch {
            relaunch.max
        } else if !launchers.is_empty() {
            relaunch.already
        } else {
            relaunch.settle
        };
        if !launchers.is_empty() && !announced {
            on_event(Event::AwaitingRelaunch);
            announced = true;
        }
        if t0.elapsed() >= limit {
            return Ok(None);
        }
        if stop() {
            return Ok(Some(Outcome {
                abandoned: true,
                ..Default::default()
            }));
        }
        sleep(POLL);
    }
    on_event(Event::Relaunched);
    let started = Instant::now();
    let mut last_seen = Instant::now();
    while last_seen.elapsed() < relaunch.grace {
        // Not known for now: still running.
        if ok.check(is_any_running(names))? != Some(false) {
            last_seen = Instant::now();
        }
        if stop() {
            return Ok(Some(Outcome {
                appeared: true,
                abandoned: true,
                duration: started.elapsed(),
                ..Default::default()
            }));
        }
        sleep(running_poll(started));
    }
    Ok(Some(Outcome {
        appeared: true,
        duration: started.elapsed(),
        ..Default::default()
    }))
}

/// After a Steam game's processes exited: Steam may still count the app as running (a
/// publisher's launcher it handed off to, signing in; a restart through Steam), and the
/// session goes on while it does, until the game starts again and exits, or Steam no longer
/// counts it. `app_running` says what Steam records (`None`: nothing, Steam not running).
/// `quick`: the game ran only briefly, so Steam gets [`Relaunch::settle`] to count a hand-off
/// still starting; otherwise the wait ends as soon as Steam does not count it. A Steam that
/// counts it with no game process for [`Relaunch::max`] ends it too. `None` when the game did
/// not start again; else its runs since (`abandoned` set if `stop` ended the wait).
pub fn await_app(
    names: &[String],
    app_running: &dyn Fn() -> Option<bool>,
    quick: bool,
    relaunch: Relaunch,
    stop: &dyn Fn() -> bool,
    on_event: &mut dyn FnMut(Event),
) -> io::Result<Option<Outcome>> {
    if names.is_empty() {
        return Ok(None);
    }
    // Steam takes a moment to count the app as gone after a normal exit: only a hold this
    // long is said to be a wait.
    const NOTICE: Duration = Duration::from_secs(2);
    let mut again: Option<Outcome> = None;
    let mut quick = quick;
    let mut ok = Lenient::new(TOLERATED);
    loop {
        let idle = Instant::now();
        let mut announced = false;
        loop {
            match ok.check(is_any_running(names))? {
                Some(true) => break,
                Some(false) => {}
                // Not known for now (the system short of memory): asked again.
                None => {
                    if stop() {
                        let mut o = again.unwrap_or_default();
                        o.abandoned = true;
                        return Ok(Some(o));
                    }
                    sleep(POLL);
                    continue;
                }
            }
            let held = app_running() == Some(true);
            let over = if held {
                idle.elapsed() >= relaunch.max
            } else {
                !quick || idle.elapsed() >= relaunch.settle
            };
            if over {
                return Ok(again);
            }
            if held && !announced && idle.elapsed() >= NOTICE {
                on_event(Event::AwaitingRelaunch);
                announced = true;
            }
            if stop() {
                let mut o = again.unwrap_or_default();
                o.abandoned = true;
                return Ok(Some(o));
            }
            sleep(POLL);
        }
        on_event(Event::Relaunched);
        let started = Instant::now();
        let mut last_seen = Instant::now();
        while last_seen.elapsed() < relaunch.grace {
            if ok.check(is_any_running(names))? != Some(false) {
                last_seen = Instant::now();
            }
            if stop() {
                let mut o = again.unwrap_or_default();
                o.appeared = true;
                o.abandoned = true;
                o.duration += started.elapsed();
                return Ok(Some(o));
            }
            sleep(running_poll(started));
        }
        let mut o = again.unwrap_or_default();
        o.appeared = true;
        o.duration += started.elapsed();
        again = Some(o);
        // A full run now: once Steam no longer counts it, the session is over.
        quick = false;
    }
}

/// Every running process: its id and executable name (e.g. `Game.exe`).
pub fn processes() -> io::Result<Vec<(u32, String)>> {
    #[cfg(windows)]
    {
        win::processes()
    }
    #[cfg(not(windows))]
    {
        let mut out = Vec::new();
        for e in std::fs::read_dir("/proc")?.filter_map(|e| e.ok()) {
            let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else {
                continue;
            };
            if let Ok(cmd) = std::fs::read(e.path().join("cmdline")) {
                if let Some(first) = cmd.split(|b| *b == 0).next() {
                    let s = String::from_utf8_lossy(first);
                    // Wine processes show Windows paths.
                    if let Some(name) = s.rsplit(['/', '\\']).next() {
                        if !name.is_empty() {
                            out.push((pid, name.to_string()));
                        }
                    }
                }
            }
        }
        Ok(out)
    }
}

/// Executable names of every running process (e.g. `Game.exe`).
pub fn running_processes() -> io::Result<Vec<String>> {
    Ok(processes()?.into_iter().map(|(_, n)| n).collect())
}
/// True if a process with one of these executable names is running (case-insensitive).
pub fn is_any_running(names: &[String]) -> io::Result<bool> {
    if names.is_empty() {
        return Ok(false);
    }
    Ok(running_processes()?
        .iter()
        .any(|p| names.iter().any(|n| n.eq_ignore_ascii_case(p))))
}

/// Makes Ctrl+C (and Ctrl+Break) increment a counter instead of killing the process, so a
/// launcher can keep waiting and still revert. Returns the counter. Windows only; elsewhere
/// the counter never moves and Ctrl+C keeps its default behaviour (recovery runs next time).
pub fn catch_interrupts() -> &'static std::sync::atomic::AtomicUsize {
    #[cfg(windows)]
    {
        win::catch_interrupts()
    }
    #[cfg(not(windows))]
    {
        static NEVER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        &NEVER
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    fn refused() -> io::Error {
        io::Error::other("The paging file is too small for this operation to complete")
    }

    #[test]
    fn a_check_failing_for_a_while_is_no_news() {
        let mut ok = Lenient::new(Duration::from_millis(200));
        assert_eq!(ok.check(Ok(1)).unwrap(), Some(1));
        assert_eq!(ok.check::<u8>(Err(refused())).unwrap(), None);
        // An answer in between starts the allowance again.
        assert_eq!(ok.check(Ok(2)).unwrap(), Some(2));
        assert_eq!(ok.check::<u8>(Err(refused())).unwrap(), None);
        sleep(Duration::from_millis(250));
        assert!(ok.check::<u8>(Err(refused())).is_err());
    }

    #[test]
    fn a_game_is_followed_through_listings_refused_for_a_while() {
        // Not yet, refused, running, refused twice (still running), then gone.
        let mut answers = vec![
            Ok(false),
            Err(refused()),
            Ok(true),
            Err(refused()),
            Err(refused()),
            Ok(false),
        ]
        .into_iter();
        let mut events = Vec::new();
        let out = wait_running(
            &mut || answers.next().unwrap_or(Ok(false)),
            Duration::from_secs(60),
            Duration::from_secs(60),
            Duration::from_millis(600),
            &|| false,
            &mut |e| events.push(e),
        )
        .unwrap();
        assert!(out.appeared && !out.abandoned);
        assert_eq!(events, [Event::WaitingForProcess, Event::ProcessDetected]);

        // Refused for longer than allowed: the session says so.
        let err = wait_running(
            &mut || Err(refused()),
            Duration::from_millis(100),
            Duration::from_secs(60),
            Duration::from_secs(1),
            &|| false,
            &mut |_| {},
        )
        .unwrap_err();
        assert!(err.to_string().contains("paging file"), "{err}");
    }

    /// Run by [`StandIn`]: a game process that runs for `UMM_STAND_IN_MS`, then exits.
    #[test]
    #[ignore = "a stand-in game, started by other tests"]
    fn stand_in_game() {
        // Started with another stand-in to start (a launcher), left running.
        if let Ok(other) = std::env::var("UMM_STAND_IN_SPAWN") {
            let ms = std::env::var("UMM_STAND_IN_SPAWN_MS").unwrap_or_default();
            // Not waited for: like a launcher in the tray, it outlives the game.
            #[allow(clippy::zombie_processes)]
            let _launcher = Command::new(other)
                .args(["--ignored", "--exact", "tests::stand_in_game"])
                .env_remove("UMM_STAND_IN_SPAWN")
                .env("UMM_STAND_IN_MS", ms)
                .spawn()
                .unwrap();
        }
        if let Some(ms) = std::env::var("UMM_STAND_IN_MS")
            .ok()
            .and_then(|v| v.parse().ok())
        {
            sleep(Duration::from_millis(ms));
        }
    }

    /// This test binary under a name of its own, to start as a game process the tests can
    /// look for.
    struct StandIn {
        dir: PathBuf,
        exe: PathBuf,
        name: String,
    }

    impl StandIn {
        fn new(test: &str) -> Self {
            Self::named(test, &format!("umm-{test}{}", std::env::consts::EXE_SUFFIX))
        }

        fn named(test: &str, name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("umm-{test}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let name = name.to_string();
            let exe = dir.join(&name);
            std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
            StandIn { dir, exe, name }
        }

        /// Runs it for `ms`, waiting for it to exit.
        fn run(&self, ms: u64) {
            Command::new(&self.exe)
                .args(["--ignored", "--exact", "tests::stand_in_game"])
                .env("UMM_STAND_IN_MS", ms.to_string())
                .output()
                .unwrap();
        }
    }

    impl Drop for StandIn {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn short(max: Duration) -> Relaunch {
        Relaunch {
            settle: Duration::from_millis(500),
            already: Duration::from_millis(500),
            max,
            grace: Duration::from_millis(300),
            ..Default::default()
        }
    }

    /// The game started through UMM, its own arguments and settings for a stand-in.
    #[cfg(windows)]
    fn job_spec(game: &StandIn, env: &[(&str, String)]) -> LaunchSpec {
        LaunchSpec {
            program: game.exe.clone(),
            args: ["--ignored", "--exact", "tests::stand_in_game"]
                .map(String::from)
                .to_vec(),
            env: env
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
            cwd: None,
            tracking: Tracking::Job,
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_launcher_left_after_the_game_does_not_hold_the_session() {
        // The game hands off to its publisher's launcher, which it starts (so it joins the
        // job) and which stays open in the tray: the session ends with the game.
        let game = StandIn::new("job-game");
        let launcher = StandIn::named("job-launcher", "Launcher.exe");
        let spec = job_spec(
            &game,
            &[
                ("UMM_STAND_IN_MS", "300".into()),
                ("UMM_STAND_IN_SPAWN", launcher.exe.display().to_string()),
                ("UMM_STAND_IN_SPAWN_MS", "4000".into()),
            ],
        );
        let t0 = Instant::now();
        let out = run(&spec, &|| false, &mut |_| {}).unwrap();
        let took = t0.elapsed();
        assert!(out.launcher_seen && !out.abandoned);
        assert!(took < Duration::from_secs(3), "{took:?}");
        // The stand-in launcher's own time, before its folder goes.
        sleep(Duration::from_secs(5).saturating_sub(took));
    }

    #[cfg(windows)]
    #[test]
    fn a_game_whose_own_exe_is_called_like_a_launcher_is_followed_to_its_end() {
        let game = StandIn::named("job-root", "Launcher.exe");
        let spec = job_spec(&game, &[("UMM_STAND_IN_MS", "1500".into())]);
        let t0 = Instant::now();
        let out = run(&spec, &|| false, &mut |_| {}).unwrap();
        assert!(
            t0.elapsed() >= Duration::from_millis(1500),
            "{:?}",
            t0.elapsed()
        );
        assert!(!out.abandoned);
    }

    #[test]
    fn steam_counting_the_app_running_keeps_the_session_until_the_game_is_back_and_gone() {
        // L.A. Noire: gone, while Steam counts it running (the Rockstar Games Launcher signing
        // in); then the launcher starts it again, and Steam stops counting it once it exits.
        let game = Arc::new(StandIn::new("steam-held"));
        let running = Arc::new(AtomicBool::new(true));
        let (g, r) = (Arc::clone(&game), Arc::clone(&running));
        let launcher = std::thread::spawn(move || {
            sleep(Duration::from_millis(1500));
            g.run(1000);
            r.store(false, Ordering::SeqCst);
        });
        let t0 = Instant::now();
        let mut events = Vec::new();
        let again = await_app(
            std::slice::from_ref(&game.name),
            &|| Some(running.load(Ordering::SeqCst)),
            true,
            short(Duration::from_secs(30)),
            &|| false,
            &mut |e| events.push(e),
        )
        .unwrap()
        .expect("the game started again");
        launcher.join().unwrap();
        assert!(again.appeared && !again.abandoned);
        assert!(
            t0.elapsed() >= Duration::from_millis(2500),
            "{:?}",
            t0.elapsed()
        );
        assert!(events.contains(&Event::Relaunched), "{events:?}");
    }

    #[test]
    fn without_steam_counting_the_app_the_wait_is_short() {
        let name = vec!["definitely-not-running-umm.exe".to_string()];
        // Each round lists the system's processes, which takes from milliseconds to most of
        // a second depending on the machine and its load: the limits allow for its slowest.
        let listing = (0..3)
            .map(|_| {
                let t = Instant::now();
                running_processes().unwrap();
                t.elapsed()
            })
            .max()
            .unwrap();
        let relaunch = short(Duration::from_secs(30));
        for (record, quick) in [(Some(false), true), (None, true), (Some(false), false)] {
            let t0 = Instant::now();
            let mut events = Vec::new();
            let again = await_app(&name, &|| record, quick, relaunch, &|| false, &mut |e| {
                events.push(e)
            })
            .unwrap();
            assert!(again.is_none());
            assert!(events.is_empty(), "{events:?}");
            // A crash: within the settle, and the round that notices it is over; a full run:
            // after one round. Far below the 30 seconds a relaunch could take.
            let limit = if quick {
                relaunch.settle + (listing + POLL) * 2
            } else {
                listing * 2
            } + Duration::from_millis(300);
            assert!(
                t0.elapsed() < limit,
                "{:?} (limit {limit:?}, listing {listing:?})",
                t0.elapsed()
            );
        }
        // Steam counting it with no game for too long ends it too.
        let again = await_app(
            &name,
            &|| Some(true),
            true,
            short(Duration::from_millis(600)),
            &|| false,
            &mut |_| {},
        )
        .unwrap();
        assert!(again.is_none());
    }

    #[test]
    fn a_game_that_does_not_come_back_ends_the_wait() {
        let short = Duration::from_millis(200);
        let relaunch = Relaunch {
            settle: short,
            already: short,
            max: short,
            ..Default::default()
        };
        let mut events = Vec::new();
        let gone = await_relaunch(
            &["definitely-not-running-umm.exe".into()],
            &launcher_pids().unwrap(),
            false,
            relaunch,
            &|| false,
            &mut |e| events.push(e),
        )
        .unwrap();
        assert!(gone.is_none());
        // Only said when a launcher runs (none was started by this test).
        assert!(events.len() <= 1, "{events:?}");
        // Nothing to wait for without names.
        assert!(
            await_relaunch(&[], &[], false, relaunch, &|| false, &mut |_| {})
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn sees_own_process() {
        let me = std::env::current_exe().unwrap();
        let name = me.file_name().unwrap().to_string_lossy().into_owned();
        assert!(is_any_running(&[name.to_uppercase()]).unwrap());
        assert!(!is_any_running(&["definitely-not-running-umm.exe".into()]).unwrap());
        assert!(!is_any_running(&[]).unwrap());
    }
}
