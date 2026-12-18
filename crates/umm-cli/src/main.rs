// clap's generated parser for this many commands has a large stack frame in unoptimised
// (debug) builds only; release builds are unaffected. The lint is nightly Clippy's: stable's
// does not know its name, hence `unknown_lints`.
#![allow(unknown_lints, clippy::large_unopt_stack_frames)]

mod error;
mod gamebanana;
mod nexus;

use crate::error::{bail, Context, Result};
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use umm_core::{
    DeployOp, Faults, HelperStart, ImportOptions, LaunchEvent, Level, LoaderSetup, RevertReport,
    Session, TsInstallReport, TsQuery, TsSort, DEFAULT_PROFILE,
};

/// What installing a file from a mod site did; `site_game` names the game's game there, said
/// when the install set it.
fn print_site_install(r: &umm_core::SiteInstallReport, site_game: Option<String>) {
    let what = if r.replaced { "updated" } else { "installed" };
    let version = r
        .meta
        .version
        .as_deref()
        .map(|v| format!(" {v}"))
        .unwrap_or_default();
    println!("{what} {} ({}){version}", r.meta.name, r.meta.id);
    if let Some(g) = site_game.filter(|_| r.game_set) {
        println!("this game is now set to {g}");
    }
}

fn print_install(r: &TsInstallReport) {
    if r.installed.is_empty() {
        println!("nothing to install: everything needed is already there");
    }
    for (name, version, replaced) in &r.installed {
        match replaced {
            Some(old) => println!("updated {name} {old} -> {version}"),
            None => println!("installed {name} {version}"),
        }
    }
    for m in &r.missing {
        eprintln!("warning: dependency {m} is no longer on Thunderstore; skipped");
    }
    for w in &r.warnings {
        eprintln!("warning: {w}");
    }
    for n in &r.notes {
        println!("{n}");
    }
}

fn ts(s: &Session, cmd: TsCmd) -> Result<()> {
    let progress = &mut |m: &str| eprintln!("{m}");
    match cmd {
        TsCmd::Search {
            game,
            query,
            category,
            sort,
            all,
            limit,
        } => {
            let sort = match sort.as_str() {
                "rating" => TsSort::Rating,
                "downloads" => TsSort::Downloads,
                "updated" => TsSort::Updated,
                "name" => TsSort::Name,
                other => bail!("unknown sort `{other}` (rating, downloads, updated, name)"),
            };
            let page = s.ts_search(
                &game,
                &TsQuery {
                    text: query.join(" "),
                    category,
                    sort,
                    include_deprecated: all,
                    include_nsfw: all,
                    limit,
                    ..Default::default()
                },
            )?;
            if page.stale {
                eprintln!(
                    "note: Thunderstore could not be reached; this is an older copy of the list"
                );
            }
            for i in &page.items {
                let p = &i.package;
                let state = match (&i.installed, i.update) {
                    (Some(v), true) => format!("installed {v}, update available"),
                    (Some(v), false) => format!("installed {v}"),
                    (None, _) => String::new(),
                };
                println!(
                    "{:<40} {:<10} {:>9} dl  {state}",
                    p.full_name,
                    p.latest().map(|v| v.version.as_str()).unwrap_or("?"),
                    p.downloads
                );
            }
            println!("{} of {} packages", page.items.len(), page.total);
        }
        TsCmd::Install {
            game,
            packages,
            profile,
            unlisted,
            pins,
        } => {
            let choice = pins.choice();
            let wanted: Vec<(String, Option<String>)> = packages
                .iter()
                .map(|p| match p.split_once('@') {
                    Some((n, v)) => (n.to_string(), Some(v.to_string())),
                    None => (p.clone(), None),
                })
                .collect();
            let mut listed = Vec::new();
            let mut outside = Vec::new();
            for (name, version) in wanted {
                let found = s.ts_lookup(&game, &name)?;
                if found.listed {
                    listed.push((name, version));
                    continue;
                }
                let why = match found.review_status.as_deref() {
                    Some(st) => format!("its listing for this game is {st}"),
                    None => "it is not listed for this game".to_string(),
                };
                if !unlisted {
                    bail!("{name} is on Thunderstore, but {why}; rerun with --unlisted to install it anyway");
                }
                eprintln!("note: installing {name} although {why}");
                outside.push((found.package.full_name, version));
            }
            if !listed.is_empty() {
                print_install(&s.ts_install(&game, &listed, &profile, choice, progress)?);
            }
            for (name, version) in outside {
                print_install(
                    &s.ts_install_unlisted(&game, &name, version, &profile, choice, progress)?,
                );
            }
        }
        TsCmd::Pin {
            game,
            package,
            profile,
            pins,
        } => {
            let Some((name, version)) = package.split_once('@') else {
                bail!("name the version to pin: Owner-Name@1.2.3");
            };
            print_install(&s.ts_install_version(
                &game,
                name,
                version,
                &profile,
                pins.choice(),
                progress,
            )?);
            println!("`{profile}` is pinned to {name} {version}");
        }
        TsCmd::Unpin {
            game,
            package,
            all,
            profile,
        } => match package {
            Some(package) => {
                s.ts_unpin(&game, &package, &profile)?;
                println!("`{profile}` follows the latest installed version of {package}");
            }
            None if all => {
                let n = s.ts_unpin_all(&game, &profile)?;
                println!("`{profile}` follows the latest installed versions; {n} pin(s) lifted");
            }
            None => bail!("name a package (Owner-Name), or pass --all"),
        },
        TsCmd::Update {
            game,
            packages,
            profile,
            pins,
        } => {
            let r = s.ts_update(&game, &packages, &profile, pins.choice(), progress)?;
            if r.installed.is_empty() {
                println!("everything is up to date");
            } else {
                print_install(&r);
            }
        }
        TsCmd::Refresh { game } => {
            let (p, stale) = s.ts_packages(&game, true)?;
            if stale {
                bail!("Thunderstore could not be reached; kept the older copy");
            }
            println!("{} packages", p.len());
        }
    }
    Ok(())
}

fn launch(s: &Session, game: &str, profile: &str) -> Result<()> {
    use std::cell::Cell;
    use std::sync::atomic::Ordering;
    // First Ctrl+C: keep waiting so the revert still happens. Second: stop waiting and leave
    // the mods deployed; `umm recover` (or the next launch) reverts after the game exits.
    let interrupts = umm_core::catch_interrupts();
    let warned = Cell::new(false);
    let stop = || {
        let n = interrupts.load(Ordering::SeqCst);
        if n == 1 && !warned.replace(true) {
            eprintln!(
                "\nThe game is still running. UMM will restore the game folder when it exits.\n\
                 Press Ctrl+C again to stop waiting and leave the mods in place \
                 (then run `umm recover` after closing the game)."
            );
        }
        n >= 2
    };
    let outcome = s.launch(game, profile, &stop, &mut |e| match e {
        LaunchEvent::Recovered(r) => {
            println!("reverted a deployment left over from an earlier session");
            print_report(&r);
        }
        LaunchEvent::Preparing(m) => eprintln!("{m}"),
        LaunchEvent::Deployed {
            game_files,
            runtime,
        } => {
            println!("deployed {game_files} file(s) to the game folder");
            if let Some(r) = runtime {
                println!(
                    "runtime folder: {} placed, {} unchanged, {} removed",
                    r.placed, r.unchanged, r.removed
                );
                for k in r.kept_edited {
                    println!("  kept your edited {k}");
                }
            }
        }
        LaunchEvent::Frosty { pack } => {
            println!("Frosty Mod Manager applies the Frosty mods (its pack `{pack}`) and starts the game")
        }
        LaunchEvent::Helper { name, start } => match start {
            HelperStart::Started => println!("started {name}"),
            HelperStart::AlreadyRunning => println!("{name} is already running"),
            HelperStart::Failed(why) => eprintln!("warning: could not start {name}: {why}"),
        },
        LaunchEvent::Started { pid } => {
            println!("started (pid {pid}); waiting for the game to exit")
        }
        LaunchEvent::Patched { files } => {
            println!("patched game files for the session: {}", files.join(", "))
        }
        LaunchEvent::ExtenderLoader {
            loader,
            started_steam,
        } => {
            if started_steam {
                println!("started Steam first");
            }
            println!("starting the game with {loader}, so that its script extender loads")
        }
        LaunchEvent::Proton { notes } => {
            println!("starting the game through Steam, with Proton");
            for n in notes {
                println!("  note: {n}");
            }
        }
        LaunchEvent::WaitingForGame => {
            println!("launched through Steam; waiting for the game to start")
        }
        LaunchEvent::GameDetected => println!("game is running"),
        LaunchEvent::AwaitingRelaunch => {
            println!(
                "game closed soon after starting; waiting in case its launcher starts it again"
            )
        }
        LaunchEvent::Relaunched => println!("game started again"),
        LaunchEvent::Exited { code } => match code {
            Some(c) => println!("game exited (code {c})"),
            None => println!("game exited"),
        },
        LaunchEvent::Reverted(r) => print_report(&r),
        LaunchEvent::Subscriptions(r) | LaunchEvent::SubscriptionsRestored(r) => {
            if !r.subscribed.is_empty() {
                println!("subscribed to Workshop items: {}", r.subscribed.join(", "));
            }
            if !r.unsubscribed.is_empty() {
                println!(
                    "unsubscribed from Workshop items: {}",
                    r.unsubscribed.join(", ")
                );
            }
            for (item, why) in r.failed {
                println!("  Workshop item {item}: {why}");
            }
        }
        LaunchEvent::Downloading { done, total } => {
            println!("waiting for Steam to download Workshop items: {done} of {total}")
        }
        LaunchEvent::Downloads(end) => match end {
            umm_core::subscriptions::DownloadEnd::Done => {}
            umm_core::subscriptions::DownloadEnd::Stalled => {
                println!("Steam is not downloading the rest; starting the game anyway")
            }
            umm_core::subscriptions::DownloadEnd::Skipped => {
                println!("starting without waiting for the downloads")
            }
            umm_core::subscriptions::DownloadEnd::GameDownloads => {
                println!("the game downloads its Workshop items itself")
            }
        },
        LaunchEvent::SubscriptionsPending(why) => {
            println!("Workshop subscriptions not restored yet: {why}")
        }
        LaunchEvent::SubscriptionsAdded { profile, items } => println!(
            "subscribed to while playing, added to profile `{profile}`: {}",
            items.join(", ")
        ),
    })?;
    if outcome.abandoned {
        println!(
            "stopped waiting; mods are still deployed. Run `umm recover` after the game exits."
        );
    } else if !outcome.game_appeared {
        println!("the game never appeared; the game folder was restored");
    } else {
        println!(
            "played for {}s; game folder restored",
            outcome.played.as_secs()
        );
    }
    Ok(())
}

#[derive(Parser)]
#[command(
    name = "umm",
    version,
    about = "Universal Mod Manager: deploy mods into game folders and put them back"
)]
struct Cli {
    /// Data folder (default: UMM_DATA, else where `umm move-data` put it, else %APPDATA%\umm on
    /// Windows, ~/.local/share/umm on Linux)
    #[arg(long, global = true)]
    data: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// List game definitions and whether each game was found
    Games,
    /// List games installed by GOG Galaxy and the Epic Games Launcher (add one with
    /// `umm game add <folder>`)
    Stores,
    /// Check for a newer version of UMM; with --download, download its installer (checked
    /// against the release's checksum) and say where it is
    SelfUpdate {
        #[arg(long)]
        download: bool,
        /// Pre-releases count too
        #[arg(long)]
        pre: bool,
    },
    /// Manage a game's settings and data
    #[command(subcommand)]
    Game(GameCmd),
    /// Install a mod (folder or .zip) and add it to a profile
    Import {
        game: String,
        path: PathBuf,
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long = "mod-version")]
        version: Option<String>,
        /// Install every file as the archive lays it out, without a placement suggestion
        #[arg(long)]
        no_unwrap: bool,
        #[arg(short, long, default_value = DEFAULT_PROFILE)]
        profile: String,
    },
    /// List installed mods
    Mods { game: String },
    /// Show or choose a mod's FOMOD installer options. Without --save, shows what the choices
    /// (the saved ones, else the installer's defaults, then any --choose) would install.
    Fomod {
        game: String,
        id: String,
        /// "Step/Group=Option[,Option...]": the options chosen in a group; can be repeated.
        /// An empty list ("Step/Group=") chooses none.
        #[arg(long)]
        choose: Vec<String>,
        /// The game folder its files go under (default: the saved one, else UMM's suggestion)
        #[arg(long)]
        target: Option<String>,
        /// Save these choices
        #[arg(long)]
        save: bool,
    },
    /// Show or change where a mod's files go in the game folder
    Place {
        game: String,
        id: String,
        /// Folder inside the mod to install from ("" for the whole mod)
        #[arg(long)]
        root: Option<String>,
        /// Game folder its contents go into ("" for the game folder itself)
        #[arg(long)]
        target: Option<String>,
        /// Leave a file out (its path inside the mod); can be repeated
        #[arg(long)]
        skip: Vec<String>,
        /// Install a file that was left out; can be repeated
        #[arg(long)]
        include: Vec<String>,
        /// Go back to UMM's suggestion
        #[arg(long, conflicts_with_all = ["root", "target", "skip", "include"])]
        suggested: bool,
    },
    /// Delete a mod from UMM and all profiles
    RemoveMod {
        game: String,
        id: String,
        #[arg(long)]
        yes: bool,
    },
    /// Show or edit a profile
    #[command(subcommand)]
    Profile(ProfileCmd),
    /// Let a mod replace a game file the game definition protects (its exe, for a patch that
    /// ships a rebuilt one); put back like any other file afterwards
    AllowReplace {
        game: String,
        id: String,
        /// The file's path in the game folder, as `umm plan` shows it
        file: String,
        /// Take the permission back
        #[arg(long)]
        undo: bool,
    },
    /// Show what a deploy would do, without changing anything
    Plan {
        game: String,
        #[arg(short, long, default_value = DEFAULT_PROFILE)]
        profile: String,
    },
    /// Place the profile's mods in the game folder (run `umm revert` when done playing)
    Deploy {
        game: String,
        #[arg(short, long, default_value = DEFAULT_PROFILE)]
        profile: String,
    },
    /// Deploy, start the game, wait for it to exit, then revert
    Launch {
        game: String,
        #[arg(short, long, default_value = DEFAULT_PROFILE)]
        profile: String,
    },
    /// Put the game folder back exactly as it was
    Revert {
        game: String,
        /// If the game folder is gone, drop the deployment record instead of failing
        #[arg(long)]
        discard_if_missing: bool,
    },
    /// Revert every interrupted deployment (run at startup)
    Recover {
        #[arg(long)]
        discard_if_missing: bool,
    },
    /// Move UMM's data folder (mods, profiles, backups) to another folder, for good
    MoveData {
        /// Where to: the data goes in it, or in a `umm` folder inside it if it has files
        folder: PathBuf,
    },
    /// Show or set where Frosty Mod Manager is: it applies Frosty mods (.fbmod) for
    /// Frostbite games and starts the game with them
    Frosty {
        /// Its FrostyModManager.exe
        exe: Option<PathBuf>,
    },
    /// Download a third-party program UMM uses (`weidu`, `me3` or `frosty`), checked against its
    /// pinned checksum
    DownloadTool { tool: String },
    /// Check a game's install, deployment state and installed mods
    Doctor {
        game: String,
        /// Check installed mods' files by size only, without reading them all
        #[arg(long)]
        quick: bool,
    },
    /// Add game definitions for games installed through Steam
    #[command(subcommand)]
    Steam(SteamCmd),
    /// Thunderstore packages, for games set up with a mod loader from Thunderstore
    #[command(subcommand)]
    Ts(TsCmd),
    /// Mods from Nexus Mods: sign in, install from links, updates
    #[command(subcommand)]
    Nexus(nexus::NexusCmd),
    /// Mods from GameBanana: search, install, updates
    #[command(subcommand, alias = "gb")]
    Gamebanana(gamebanana::GbCmd),
    /// List a Steam game's subscribed and downloaded Workshop items
    Workshop {
        game: String,
        /// Ask Steam for the items' details again
        #[arg(long)]
        refresh: bool,
        /// Browse the game's Workshop instead (most popular first)
        #[arg(long)]
        browse: bool,
        /// Search the game's Workshop for these words
        #[arg(long)]
        search: Option<String>,
        /// The page of results, from 1
        #[arg(long, default_value_t = 1)]
        page: u32,
        /// Browse or search collections rather than items
        #[arg(long)]
        collections: bool,
        /// List a collection (its link or id) against the profile
        #[arg(long)]
        collection: Option<String>,
        /// With --collection: add its items to the profile
        #[arg(long, requires = "collection")]
        add: bool,
        /// With --collection: make a new profile with its items, of this name
        #[arg(long, requires = "collection", conflicts_with = "add")]
        new_profile: Option<String>,
        /// With --collection: remove the items it no longer holds from the profile
        #[arg(long, requires = "collection")]
        remove_dropped: bool,
        /// The profile, for --collection
        #[arg(long, default_value = DEFAULT_PROFILE)]
        profile: String,
    },
}

#[derive(Subcommand)]
enum TsCmd {
    /// Search the game's Thunderstore packages
    Search {
        game: String,
        /// Words to look for in names, owners and descriptions
        query: Vec<String>,
        #[arg(long)]
        category: Option<String>,
        /// rating, downloads, updated or name
        #[arg(long, default_value = "rating")]
        sort: String,
        /// Include deprecated and NSFW packages
        #[arg(long)]
        all: bool,
        #[arg(long, default_value_t = 25)]
        limit: usize,
    },
    /// Install packages (`Owner-Name` or `Owner-Name@1.2.3`) with their dependencies
    Install {
        game: String,
        #[arg(required = true)]
        packages: Vec<String>,
        #[arg(short, long, default_value = DEFAULT_PROFILE)]
        profile: String,
        /// Also install packages the game's Thunderstore community does not list (not
        /// submitted there, unreviewed, or rejected by its moderators)
        #[arg(long)]
        unlisted: bool,
        #[command(flatten)]
        pins: PinArgs,
    },
    /// Update installed packages (all of them if none are named). Packages named follow
    /// their latest version in the profile from then on; updating all keeps its pins.
    Update {
        game: String,
        packages: Vec<String>,
        #[arg(short, long, default_value = DEFAULT_PROFILE)]
        profile: String,
        #[command(flatten)]
        pins: PinArgs,
    },
    /// Pin the profile to a version of a package (`Owner-Name@1.2.3`), older or newer; other
    /// profiles keep theirs
    Pin {
        game: String,
        package: String,
        #[arg(short, long, default_value = DEFAULT_PROFILE)]
        profile: String,
        #[command(flatten)]
        pins: PinArgs,
    },
    /// Remove the profile's pin on a package (`Owner-Name`), or on every package with --all:
    /// it follows the latest installed version
    Unpin {
        game: String,
        #[arg(required_unless_present = "all")]
        package: Option<String>,
        /// Every package the profile is pinned to
        #[arg(long, conflicts_with = "package")]
        all: bool,
        #[arg(short, long, default_value = DEFAULT_PROFILE)]
        profile: String,
    },
    /// Download the game's package list again
    Refresh { game: String },
}

/// What to do when a pinned package is older than another package of the profile needs;
/// without either, the command stops and says which.
#[derive(clap::Args)]
struct PinArgs {
    /// Move the packages needing a newer version to their newest version that works with
    /// the pin, pinned there
    #[arg(long, conflicts_with = "unpin")]
    downgrade: bool,
    /// Remove the pins in the way, so those packages follow their latest version
    #[arg(long)]
    unpin: bool,
}

impl PinArgs {
    fn choice(&self) -> umm_core::PinConflictChoice {
        if self.downgrade {
            umm_core::PinConflictChoice::Downgrade
        } else if self.unpin {
            umm_core::PinConflictChoice::Unpin
        } else {
            umm_core::PinConflictChoice::Ask
        }
    }
}

#[derive(Subcommand)]
enum SteamCmd {
    /// List installed Steam games and whether UMM already has each one
    List,
    /// Draft a game definition for installed Steam games (by app id, or --all)
    Add {
        app_ids: Vec<u32>,
        /// Every installed game UMM does not have yet
        #[arg(long)]
        all: bool,
        /// Mod loader setup instead of each game's default
        #[arg(long, value_enum)]
        loader: Option<SetupArg>,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum SetupArg {
    /// The game's mod loader on Thunderstore (its pack from there, unless you import your
    /// own), else BepInEx with a pack you import as the mod `bepinex`
    #[value(alias = "thunderstore", alias = "bepinex")]
    Loader,
    /// No mod loader: files are copied as they are
    Generic,
    /// The game's mod loader app on Steam (tModLoader, for Terraria)
    LoaderApp,
    /// Whatever the game definition file says
    Default,
}

impl SetupArg {
    fn setup(self) -> Option<LoaderSetup> {
        match self {
            SetupArg::Loader => Some(LoaderSetup::Loader),
            SetupArg::Generic => Some(LoaderSetup::Generic),
            SetupArg::LoaderApp => Some(LoaderSetup::LoaderApp),
            SetupArg::Default => None,
        }
    }
}

fn setup_label(
    s: Option<LoaderSetup>,
    ts_loader: Option<&str>,
    own: Option<&str>,
    app: Option<&str>,
) -> String {
    s.map(|s| s.label(ts_loader, own, app))
        .unwrap_or_else(|| "loader from the definition".into())
}

#[derive(Subcommand)]
enum GameCmd {
    /// Set the install folder manually (overrides detection)
    SetPath { game: String, path: PathBuf },
    /// Add a game from its install folder; the rest is filled in from what is there
    Add {
        folder: PathBuf,
        /// Name to show (default: the folder's name)
        #[arg(long)]
        name: Option<String>,
        /// Exe to launch, relative to the folder (default: the likely game exe)
        #[arg(long)]
        exe: Option<String>,
        /// Mod loader setup instead of the default
        #[arg(long, value_enum)]
        loader: Option<SetupArg>,
    },
    /// Show or change the programs started with the game (a companion app, a trainer): each
    /// one not running is started just before the game, and left running after it
    Helpers {
        game: String,
        /// Add a program (its full path)
        #[arg(long)]
        add: Vec<PathBuf>,
        /// Stop starting a program (its full path or file name)
        #[arg(long)]
        remove: Vec<String>,
    },
    /// Show or change the mod loader setup (rewrites the loader sections of game.toml)
    Loader {
        game: String,
        #[arg(value_enum)]
        setup: Option<SetupArg>,
    },
    /// Remove a game from UMM: its definition, mods, profiles and settings
    #[command(name = "delete", alias = "delete-data")]
    DeleteData {
        game: String,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum ProfileCmd {
    Show {
        game: String,
        #[arg(short, long, default_value = DEFAULT_PROFILE)]
        profile: String,
    },
    /// Turn a mod on in a profile, or a Steam Workshop item (`workshop:<item id>`), added to it
    /// when it does not have it, with what the item requires that the profile does not have on
    Enable {
        game: String,
        id: String,
        #[arg(short, long, default_value = DEFAULT_PROFILE)]
        profile: String,
    },
    /// Turn a mod off in a profile, or a Steam Workshop item (`workshop:<item id>`)
    Disable {
        game: String,
        id: String,
        #[arg(short, long, default_value = DEFAULT_PROFILE)]
        profile: String,
    },
    /// Move a mod to a 1-based position; later positions win conflicts
    Move {
        game: String,
        id: String,
        position: usize,
        #[arg(short, long, default_value = DEFAULT_PROFILE)]
        profile: String,
    },
    /// Export the profile's Thunderstore packages and configs for r2modman: an .r2z file, or
    /// with --code, uploaded to Thunderstore as a profile code
    Export {
        game: String,
        #[arg(short, long, default_value = DEFAULT_PROFILE)]
        profile: String,
        /// Where to write the .r2z file
        #[arg(long, conflicts_with = "code")]
        file: Option<PathBuf>,
        /// Upload to Thunderstore and print the code (anyone with it can download the export)
        #[arg(long)]
        code: bool,
    },
    /// Import an r2modman profile code or .r2z file into a new profile
    Import { game: String, code_or_file: String },
    /// List the game's profiles
    List { game: String },
    /// Rename a profile, with its configs and copies of mods' settings files
    Rename {
        game: String,
        from: String,
        to: String,
    },
    /// Delete a profile, and the mods no other profile has (a game keeps at least one)
    Delete { game: String, profile: String },
}

fn main() {
    let cli = Cli::parse();
    if let Err(e) = run(cli) {
        eprintln!("error: {e}");
        // The engine's messages are the app's too, so they name no commands: the CLI adds the
        // one that fixes this.
        if e.to_string()
            .contains("or its folder was not found; set the game's folder")
        {
            eprintln!("hint: `umm game set-path <game> <folder>`");
        }
        // Commands use the Default profile unless told another, which a game may not have.
        if e.to_string().contains("profile \"Default\" not found") {
            eprintln!("hint: this game has no Default profile: name one with --profile (`umm profile list <game>`)");
        }
        std::process::exit(1);
    }
}

fn print_placement(p: &umm_core::Placement) {
    let root = if p.root.is_empty() {
        "the whole mod".to_string()
    } else {
        format!("`{}`", p.root)
    };
    let target = if p.target.is_empty() {
        "the game folder".to_string()
    } else {
        format!("`{}`", p.target)
    };
    let left = match p.skip.len() {
        0 => String::new(),
        n => format!(", leaving out {n} file(s)"),
    };
    let how = if p.chosen {
        " (your choice)"
    } else if p.guessed {
        " (a guess)"
    } else {
        ""
    };
    println!("installs {root} into {target}{left}{how}");
}

fn print_report(r: &RevertReport) {
    println!(
        "restored {} original file(s), removed {} mod file(s)",
        r.restored, r.removed
    );
    for p in &r.quarantined {
        println!("  quarantined (changed while deployed): {p}");
    }
    for p in &r.kept_game_versions {
        println!("  kept the game's newer version: {p}");
    }
    for p in &r.dirs_left {
        println!("  left folder with new files in it: {p}");
    }
    for p in &r.saved_settings {
        println!("  kept the game's changes to {p} for this profile");
    }
    for p in &r.kept_aside {
        println!("  kept {p}, which the game made, for this profile");
    }
}

fn run(cli: Cli) -> Result<()> {
    let s = Session::open(cli.data).context("opening the data folder")?;
    if let Some(u) = s.data().upgraded() {
        eprintln!(
            "upgraded the data folder from format {} to {} ({}); its records from before are in {}",
            u.from,
            u.to,
            u.changes.join("; "),
            u.backup.display()
        );
    }
    match cli.cmd {
        Cmd::Stores => {
            let games = s.store_games();
            if games.is_empty() {
                println!("no games installed by GOG Galaxy or the Epic Games Launcher");
            }
            for c in games {
                let added = c
                    .defined_as
                    .map(|id| format!(" [added as {id}]"))
                    .unwrap_or_default();
                println!(
                    "{} ({}, {}): {}{added}",
                    c.game.name,
                    c.game.store.label(),
                    c.engine.label(),
                    c.game.path.display()
                );
            }
        }
        Cmd::SelfUpdate { download, pre } => {
            let current = umm_core::update::CURRENT_VERSION;
            // The app's usual installer, not the one that brings WebView2 too: which build of
            // the app is installed is the app's to know.
            let Some(r) = s.check_update(pre, false)? else {
                println!("UMM {current} is the latest version");
                return Ok(());
            };
            println!(
                "UMM {} is available (you have {current}): {}",
                r.version, r.page
            );
            for n in r.notes.iter().filter(|n| !n.text.trim().is_empty()) {
                println!("\n## {}\n\n{}", n.version, n.text.trim());
            }
            println!();
            match (&r.installer, download) {
                (Some(i), true) => {
                    let path = s.download_update(i, &mut |_, _| {})?;
                    println!("downloaded and checked: {}", path.display());
                    println!("close UMM and run it to install");
                }
                (None, true) => {
                    println!("no installer for this system; download it from the page above")
                }
                (_, false) => {}
            }
        }
        Cmd::Games => {
            let (_, errors) = s.defs();
            for e in errors {
                eprintln!("warning: {e}");
            }
            let games = s.status()?;
            if games.is_empty() {
                println!(
                    "no games in {} (add one with `umm steam add`)",
                    s.data().games_dir().display()
                );
            }
            for g in games {
                let place = match (&g.install, g.found_via) {
                    (Some(p), Some(via)) => format!("{} ({via})", p.display()),
                    _ => "not found".into(),
                };
                let state = if g.deployed { " [DEPLOYED]" } else { "" };
                println!(
                    "{:<24} {:<28} {} mod(s)  {place}{state}",
                    g.def.id, g.def.name, g.mod_count
                );
            }
        }
        Cmd::Game(GameCmd::Helpers { game, add, remove }) => {
            let mut list = s
                .def(&game)?
                .def
                .launch
                .map(|l| l.helpers)
                .unwrap_or_default();
            if !add.is_empty() || !remove.is_empty() {
                list.retain(|h| {
                    !remove.iter().any(|r| {
                        h.eq_ignore_ascii_case(r)
                            || Path::new(h)
                                .file_name()
                                .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(r))
                    })
                });
                for p in add {
                    let p = std::path::absolute(&p).unwrap_or(p);
                    list.push(p.display().to_string());
                }
                list = s
                    .set_helpers(&game, &list)?
                    .launch
                    .map(|l| l.helpers)
                    .unwrap_or_default();
            }
            if list.is_empty() {
                println!("{game}: no programs start with the game");
            }
            for h in list {
                println!("{h}");
            }
        }
        Cmd::Game(GameCmd::SetPath { game, path }) => {
            s.set_install_path(&game, &path)?;
            println!("{game}: install folder set to {}", path.display());
        }
        Cmd::Ts(cmd) => ts(&s, cmd)?,
        Cmd::Nexus(cmd) => nexus::run(&s, cmd)?,
        Cmd::Gamebanana(cmd) => gamebanana::run(&s, cmd)?,
        Cmd::Workshop {
            game,
            collection: Some(collection),
            add,
            new_profile,
            remove_dropped,
            profile,
            ..
        } => {
            if let Some(name) = new_profile {
                let a = s.new_profile_from_collection(&game, &name, &collection)?;
                println!(
                    "new profile `{name}`: {} item(s) added, {} left out",
                    a.added, a.skipped
                );
                return Ok(());
            }
            if add {
                let a = s.add_workshop_collection(&game, &profile, &collection)?;
                println!(
                    "`{profile}`: {} item(s) added, {} turned on, {} left out",
                    a.added, a.turned_on, a.skipped
                );
            }
            if remove_dropped {
                let n = s.remove_collection_dropped(&game, &profile, &collection)?;
                println!("`{profile}`: {n} item(s) the collection no longer holds removed");
            }
            let c = s.workshop_collection(&game, &profile, &collection)?;
            println!("{} ({}): {} item(s)", c.details.title, c.id, c.items.len());
            if c.partial {
                eprintln!("note: Steam answered only in part; some titles may be missing");
            }
            use umm_core::workshop::ItemState;
            let show = |i: &umm_core::workshop::CollectionItem| {
                let state = match i.state {
                    ItemState::On => "in profile",
                    ItemState::Off => "in profile, off",
                    ItemState::Subscribed => "subscribed, not in profile",
                    ItemState::Missing => "not here",
                    ItemState::Gone => "removed or private",
                    ItemState::OtherGame => "another game's",
                };
                let title = i
                    .details
                    .as_ref()
                    .map_or("(no details)", |d| d.title.as_str());
                let new = if i.new { ", new" } else { "" };
                println!("{:<12} {title}  [{state}{new}]", i.id);
            };
            c.items.iter().for_each(show);
            if !c.dropped.is_empty() {
                println!("no longer in the collection, still in `{profile}`:");
                c.dropped.iter().for_each(show);
            }
        }
        Cmd::Workshop {
            game,
            browse,
            search,
            page,
            collections,
            ..
        } if browse || collections || search.is_some() => {
            let q = umm_core::workshop::WorkshopQuery {
                text: search.unwrap_or_default(),
                page,
                collections,
                ..Default::default()
            };
            let p = s.workshop_browse(&game, &q, false)?;
            for i in &p.items {
                println!(
                    "{:<12} {}{}  [{}{} subscribers{}]",
                    i.id,
                    i.title,
                    i.author
                        .as_deref()
                        .map(|a| format!(" by {a}"))
                        .unwrap_or_default(),
                    if collections {
                        format!("{} items, ", i.children)
                    } else {
                        String::new()
                    },
                    i.subscriptions,
                    if i.subscribed { ", subscribed" } else { "" }
                );
            }
            println!(
                "page {} of {} ({} items); tags: {}",
                p.page,
                p.total_pages,
                p.total,
                p.tags.join(", ")
            );
        }
        Cmd::Workshop { game, refresh, .. } => {
            let w = s.workshop_items(&game, refresh)?;
            if w.stale {
                eprintln!("note: Steam could not be reached; details may be missing or old");
            }
            for i in &w.items {
                let title = i
                    .details
                    .as_ref()
                    .map_or("(no details)", |d| d.title.as_str());
                let state = match (i.subscribed, i.folder.is_some()) {
                    (true, true) => "subscribed",
                    (true, false) => "subscribed, not downloaded",
                    (false, true) => "downloaded, not subscribed",
                    (false, false) => "",
                };
                let pending = if i.update_pending() {
                    ", update pending"
                } else {
                    ""
                };
                // On the Workshop of the game a mod loader app runs (Terraria's, for tModLoader).
                let base = if i.base { ", base game's Workshop" } else { "" };
                println!("{:<12} {title}  [{state}{pending}{base}]", i.id);
            }
            match &w.content_dir {
                Some(d) => println!("{} item(s), in {}", w.items.len(), d.display()),
                None => println!("{} item(s)", w.items.len()),
            }
        }
        Cmd::Game(GameCmd::Add {
            folder,
            name,
            exe,
            loader,
        }) => {
            let info = s.inspect_game_folder(&folder)?;
            if let Some((app, n)) = &info.steam_app {
                eprintln!("note: this is {n} from Steam; `umm steam add {app}` sets it up with its Steam details");
            }
            let name = name.unwrap_or(info.name.clone());
            let exe = exe.or(info.exes.first().cloned()).unwrap_or_default();
            let d = s.add_manual_game(&folder, &name, &exe, loader.and_then(SetupArg::setup))?;
            println!(
                "added `{}` ({}, {}) -> {}",
                d.def.id,
                d.engine.label(),
                d.def.setup_label(),
                s.data().game(&d.def.id).def_path().display()
            );
            for n in d.notes {
                println!("  note: {n}");
            }
        }
        Cmd::Game(GameCmd::Loader { game, setup }) => {
            let c = match setup {
                Some(arg) => match arg.setup() {
                    Some(st) => s.set_loader(&game, st)?,
                    None => bail!("pick thunderstore, bepinex, generic or loader-app"),
                },
                None => s.loader_choice(&game)?,
            };
            let ts = c.ts_loader.as_deref();
            println!(
                "{game}: {}",
                setup_label(c.current, ts, c.own_mods, c.loader_app)
            );
            if let Some(e) = c.engine {
                println!("  engine: {}", e.label());
            }
            if let Some(cm) = &c.community {
                println!("  Thunderstore community: {cm}");
            }
            if let Some(l) = &c.other_loader {
                println!("  on Thunderstore it uses {l}, which UMM does not support yet");
            }
            let others: Vec<String> = c
                .available
                .iter()
                .map(|a| a.label(ts, c.own_mods, c.loader_app))
                .collect();
            println!("  available: {}", others.join(", "));
        }
        Cmd::Game(GameCmd::DeleteData { game, yes }) => {
            if !yes {
                bail!("this removes `{game}` from UMM and permanently deletes its definition and every mod, profile and setting stored for it; rerun with --yes");
            }
            s.delete_game_data(&game)?;
            println!("removed {game} and all its UMM data (the game's own folder is untouched)");
        }
        Cmd::Import {
            game,
            path,
            id,
            name,
            version,
            no_unwrap,
            profile,
        } => {
            let opts = ImportOptions {
                id,
                name,
                version,
                unwrap: !no_unwrap,
                ..Default::default()
            };
            let m = s.import(&game, &path, opts, &profile)?;
            println!(
                "imported `{}` ({} file(s)) and added it to profile `{profile}`",
                m.id,
                m.files.len()
            );
            if let Some(p) = &m.placement {
                print_placement(p);
                if p.guessed {
                    println!(
                        "UMM could not tell where its files go; check with `umm place {game} {}`",
                        m.id
                    );
                }
            }
        }
        Cmd::Fomod {
            game,
            id,
            choose,
            target,
            save,
        } => {
            // Start from what is in effect, and change the groups named.
            let mut choices = s.fomod_view(&game, &id, None, target.clone())?.choices;
            for c in &choose {
                let (place, picks) = c
                    .split_once('=')
                    .with_context(|| format!("`{c}`: expected Step/Group=Option,..."))?;
                let (step, group) = place
                    .split_once('/')
                    .with_context(|| format!("`{c}`: expected Step/Group=Option,..."))?;
                let plugins: Vec<String> = picks
                    .split(',')
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
                    .map(String::from)
                    .collect();
                choices.retain(|x| {
                    !(x.step.eq_ignore_ascii_case(step.trim())
                        && x.group.eq_ignore_ascii_case(group.trim()))
                });
                choices.push(umm_core::FomodChoice {
                    step: step.trim().into(),
                    group: group.trim().into(),
                    plugins,
                });
            }
            let v = s.fomod_view(&game, &id, Some(choices.clone()), target.clone())?;
            for step in v.steps.iter().filter(|s| s.visible) {
                println!("{}", step.name);
                for g in &step.groups {
                    let problem = g
                        .problem
                        .as_deref()
                        .map(|p| format!("  <- {p}"))
                        .unwrap_or_default();
                    println!("  {}/{}{problem}", step.name, g.name);
                    for o in &g.options {
                        let mark = if o.selected { "[x]" } else { "[ ]" };
                        let kind = match o.kind {
                            umm_core::FomodOptionKind::Required => " (required)",
                            umm_core::FomodOptionKind::Recommended => " (recommended)",
                            umm_core::FomodOptionKind::NotUsable => " (not usable)",
                            _ => "",
                        };
                        println!("    {mark} {}{kind}", o.name);
                    }
                }
            }
            println!(
                "{} file(s) into {}",
                v.files.len(),
                if v.target.is_empty() {
                    "the game folder"
                } else {
                    &v.target
                }
            );
            for m in &v.missing {
                println!("  missing from the archive: {m}");
            }
            if save {
                let t = target.unwrap_or(v.target.clone());
                s.fomod_apply(&game, &id, v.choices, t)?;
                println!("saved");
            } else if !v.complete {
                println!("some groups need a choice (see above); use --choose");
            }
        }
        Cmd::Place {
            game,
            id,
            root,
            target,
            skip,
            include,
            suggested,
        } => {
            let changing = suggested
                || root.is_some()
                || target.is_some()
                || !skip.is_empty()
                || !include.is_empty();
            if suggested {
                s.set_placement(&game, &id, None)?;
            } else if changing {
                let mut p = s.placement_view(&game, &id, None)?.placement;
                p.root = root.unwrap_or(p.root);
                p.target = target.unwrap_or(p.target);
                p.skip
                    .retain(|f| !include.iter().any(|i| i.eq_ignore_ascii_case(f)));
                p.skip.extend(skip);
                s.set_placement(&game, &id, Some(p))?;
            }
            let v = s.placement_view(&game, &id, None)?;
            print_placement(&v.placement);
            if v.placement != v.suggested {
                print!("UMM suggests: ");
                print_placement(&v.suggested);
            }
            for f in &v.files {
                match (&f.target, &f.note) {
                    (Some(t), _) => println!("  {:<50} -> {t}", f.file),
                    (None, Some(n)) => println!("  {:<50}    ({n})", f.file),
                    (None, None) => println!("  {}", f.file),
                }
            }
        }
        Cmd::Mods { game } => {
            for m in s.mods(&game)? {
                let v = m.version.as_deref().unwrap_or("-");
                println!(
                    "{:<32} {:<10} {} file(s)  {}",
                    m.id,
                    v,
                    m.files.len(),
                    m.name
                );
            }
        }
        Cmd::RemoveMod { game, id, yes } => {
            if !yes {
                bail!("this permanently deletes `{id}` from UMM; rerun with --yes");
            }
            s.remove_mod(&game, &id)?;
            println!("removed `{id}`");
        }
        Cmd::Profile(cmd) => profile_cmd(&s, cmd)?,
        Cmd::AllowReplace {
            game,
            id,
            file,
            undo,
        } => {
            s.allow_replace(&game, &id, &file, !undo)?;
            if undo {
                println!("{id} no longer replaces {file}");
            } else {
                println!("{id} may replace {file}; the game's own comes back after each launch");
            }
        }
        Cmd::Plan { game, profile } => {
            let plan = s.plan(&game, &profile)?;
            println!(
                "{} file(s) to deploy for profile `{profile}`",
                plan.files.len()
            );
            for f in &plan.files {
                let w = if f.writable { " (copy)" } else { "" };
                println!("  {:<60} <- {}{w}", f.target.to_string(), f.owner);
            }
            if !plan.conflicts.is_empty() {
                println!("conflicts (last wins):");
                for c in &plan.conflicts {
                    println!(
                        "  {}: {} over {}",
                        c.target,
                        c.winner,
                        c.overridden.join(", ")
                    );
                }
            }
            if !plan.skipped.is_empty() {
                println!("skipped:");
                for k in &plan.skipped {
                    println!("  {}:{} ({})", k.owner, k.file, k.reason);
                    if let Some(p) = plan
                        .protected
                        .iter()
                        .find(|p| !p.allowed && p.owner == k.owner && p.file == k.file)
                    {
                        println!(
                            "    allow it with `umm allow-replace {game} {} {}`",
                            p.owner, p.target
                        );
                    }
                }
            }
            let allowed: Vec<_> = plan.protected.iter().filter(|p| p.allowed).collect();
            if !allowed.is_empty() {
                println!("protected game files replaced (allowed):");
                for p in allowed {
                    println!("  {} by {}", p.target, p.owner);
                }
            }
            for i in s.ini_preview(&game)? {
                let now = match (&i.current, i.exists) {
                    (_, false) if i.create => "file created while deployed".to_string(),
                    (_, false) => "file not written by the game yet: left alone".to_string(),
                    (Some(v), _) if *v == i.value => "already set".to_string(),
                    (Some(v), _) => format!("now {v}"),
                    (None, _) => "not set now".to_string(),
                };
                // A JSON file's key has no section.
                let section = if i.section.is_empty() {
                    String::new()
                } else {
                    format!("[{}] ", i.section)
                };
                println!(
                    "setting {} {section}{}={} while deployed ({now})",
                    i.path.display(),
                    i.key,
                    i.value
                );
            }
            if let Some(list) = s.plugin_list_preview(&game, &profile)? {
                println!("plugin list {} while deployed:", list.path.display());
                for e in &list.entries {
                    let on = if e.enabled { "[x]" } else { "[ ]" };
                    let from = e
                        .owner
                        .as_deref()
                        .map(|o| format!("  <- {o}"))
                        .unwrap_or_default();
                    println!("  {on} {}{from}", e.name);
                }
            }
        }
        Cmd::Deploy { game, profile } => {
            let j = s.deploy(&game, &profile, &mut Faults::none())?;
            let files = j
                .ops
                .iter()
                .filter(|o| !matches!(o, DeployOp::Mkdir { .. }))
                .count();
            println!("deployed {files} file(s) to {}", j.game_root.display());
            println!("run `umm revert {game}` when you are done playing");
        }
        Cmd::Launch { game, profile } => launch(&s, &game, &profile)?,
        Cmd::Revert {
            game,
            discard_if_missing,
        } => match s.revert(&game, discard_if_missing, &mut Faults::none())? {
            None => println!("{game}: nothing deployed"),
            Some(r) => print_report(&r),
        },
        Cmd::Recover { discard_if_missing } => {
            let results = s.recover_all(discard_if_missing);
            if results.is_empty() {
                println!("nothing to recover");
            }
            let mut failed = false;
            for (id, r) in results {
                match r {
                    Ok(Some(r)) => {
                        println!("{id}: recovered");
                        print_report(&r);
                    }
                    Ok(None) => {}
                    Err(e) => {
                        failed = true;
                        eprintln!("{id}: {e}");
                    }
                }
            }
            if failed {
                bail!("some games could not be recovered");
            }
        }
        Cmd::Steam(SteamCmd::List) => {
            let list = s.steam_games();
            if let Some(e) = &list.thunderstore_error {
                eprintln!("note: Thunderstore's game list is unavailable ({e}); every game shows as generic");
            }
            if list.games.is_empty() {
                println!("no installed Steam games found");
            }
            for g in list.games {
                let state = match &g.defined_as {
                    Some(id) => format!("added as `{id}`"),
                    None => format!(
                        "would be: {}",
                        g.default_setup
                            .label(g.ts_loader.as_deref(), g.own_mods, g.loader_app)
                    ),
                };
                println!(
                    "{:>8}  {:<40} {:<16} {state}",
                    g.app.app_id,
                    g.app.name,
                    g.engine.label()
                );
            }
        }
        Cmd::Steam(SteamCmd::Add {
            app_ids,
            all,
            loader,
        }) => {
            let ids: Vec<u32> = if all {
                s.steam_games()
                    .games
                    .into_iter()
                    .filter(|g| g.defined_as.is_none())
                    .map(|g| g.app.app_id)
                    .collect()
            } else {
                app_ids
            };
            if ids.is_empty() {
                bail!("give one or more app ids (see `umm steam list`), or --all");
            }
            let setup = loader.and_then(SetupArg::setup);
            let mut failed = false;
            for id in ids {
                match s.add_steam_game(id, setup) {
                    Ok(d) => {
                        println!(
                            "added `{}` ({}, {}) -> {}",
                            d.def.id,
                            d.engine.label(),
                            d.def.setup_label(),
                            s.data().game(&d.def.id).def_path().display()
                        );
                        for n in d.notes {
                            println!("  note: {n}");
                        }
                    }
                    Err(e) => {
                        failed = true;
                        eprintln!("{id}: {e}");
                    }
                }
            }
            if failed {
                bail!("some games were not added");
            }
        }
        Cmd::Frosty { exe } => {
            if let Some(exe) = exe {
                let exe = std::path::absolute(&exe).unwrap_or(exe);
                s.set_frosty_exe(&exe)?;
            }
            match s.frosty_exe() {
                Some(p) => println!("{}", p.display()),
                None => println!(
                    "Frosty Mod Manager is not here yet: UMM downloads it the first time a game \
                     is launched with Frosty mods (or now: `umm download-tool frosty`), or use \
                     your own: `umm frosty <path of {}>`",
                    umm_core::FROSTY_EXE
                ),
            }
        }
        Cmd::DownloadTool { tool } => {
            let t = umm_core::Tool::from_id(&tool).with_context(|| {
                format!("no tool `{tool}`: UMM downloads `weidu`, `me3` and `frosty`")
            })?;
            let offer = s
                .tool_offer(t)
                .with_context(|| format!("UMM cannot download {tool} for this system"))?;
            if !offer.installed {
                println!(
                    "Downloading {} {} ({} bytes, {}, from {})",
                    offer.name, offer.version, offer.size, offer.licence, offer.source
                );
            }
            let exe = s.download_tool(t, &mut |_| {})?;
            println!("{} is at {}", offer.name, exe.display());
        }
        Cmd::MoveData { folder } => {
            let folder = std::path::absolute(&folder).context("reading the folder's path")?;
            let to = s.move_data(&folder)?;
            println!("moved the data folder to {}", to.display());
        }
        Cmd::Doctor { game, quick } => {
            let mut worst = Level::Ok;
            let files = if quick {
                umm_core::Verify::Sizes
            } else {
                umm_core::Verify::Contents
            };
            for f in s.doctor(&game, files)? {
                let tag = match f.level {
                    Level::Ok => "ok   ",
                    Level::Info => "info ",
                    Level::Warn => "WARN ",
                    Level::Error => "ERROR",
                };
                println!("{tag} {}", f.message);
                let hint = match f.fix {
                    Some(umm_core::Fix::Revert) => format!("run `umm revert {game}`"),
                    Some(umm_core::Fix::SetGameFolder) => {
                        format!("set it with `umm game set-path {game} <folder>`")
                    }
                    Some(umm_core::Fix::ImportLoader(id)) => {
                        format!("import it with `umm import {game} <file or folder> --id {id}`")
                    }
                    Some(umm_core::Fix::DownloadTool(t)) if t.downloadable() => format!(
                        "download it with `umm download-tool {}`, or get it from {}",
                        t.id(),
                        t.releases_page()
                    ),
                    Some(umm_core::Fix::DownloadTool(t)) => {
                        format!("get it from {}", t.releases_page())
                    }
                    // The folder is in the message.
                    Some(umm_core::Fix::RestoreSubscriptions) => {
                        "UMM's app restores them, signed in to Steam".into()
                    }
                    Some(umm_core::Fix::OpenFolder(_)) | None => String::new(),
                };
                if !hint.is_empty() {
                    println!("      {hint}");
                }
                worst = worst.max(f.level);
            }
            if worst == Level::Error {
                std::process::exit(2);
            }
        }
    }
    Ok(())
}

fn profile_cmd(s: &Session, cmd: ProfileCmd) -> Result<()> {
    match cmd {
        ProfileCmd::Show { game, profile } => {
            let p = s.profile(&game, &profile)?;
            println!("profile `{}` (later entries win conflicts)", p.name);
            for (i, m) in p.mods.iter().enumerate() {
                println!(
                    "  {:>3}. [{}] {}{}",
                    i + 1,
                    if m.enabled { "x" } else { " " },
                    m.id,
                    m.version
                        .as_ref()
                        .map(|v| format!("  (pinned {v})"))
                        .unwrap_or_default()
                );
            }
            for i in s.ts_dependency_issues(&game, &profile)? {
                let why = match &i.problem {
                    umm_core::DepProblem::NotInstalled => "is not installed".to_string(),
                    umm_core::DepProblem::NotInProfile => "is not in the profile".to_string(),
                    umm_core::DepProblem::Disabled => "is disabled".to_string(),
                    umm_core::DepProblem::TooOld(v) => format!("is at {v} here"),
                };
                println!(
                    "warning: `{}` needs {} {} or later, which {why}",
                    i.mod_id, i.dependency, i.needs
                );
            }
        }
        ProfileCmd::Enable { game, id, profile } => set_enabled(s, &game, &id, &profile, true)?,
        ProfileCmd::Disable { game, id, profile } => set_enabled(s, &game, &id, &profile, false)?,
        ProfileCmd::Move {
            game,
            id,
            position,
            profile,
        } => {
            let mut p = s.profile(&game, &profile)?;
            let Some(i) = p.position(&id) else {
                bail!("`{id}` is not in profile `{profile}`")
            };
            let entry = p.mods.remove(i);
            let to = position.clamp(1, p.mods.len() + 1) - 1;
            p.mods.insert(to, entry);
            s.save_profile(&game, &p)?;
            println!("moved `{id}` to position {}", to + 1);
        }
        ProfileCmd::Export {
            game,
            profile,
            file,
            code,
        } => {
            let e = s.profile_export(&game, &profile)?;
            if !e.left_out.is_empty() {
                eprintln!(
                    "not included (not from Thunderstore): {}",
                    e.left_out.join(", ")
                );
            }
            println!("{} package(s), {} config file(s)", e.mods, e.files.len());
            if code {
                println!("code: {}", s.profile_export_code(&game, &profile)?);
            } else {
                let path = file.unwrap_or_else(|| PathBuf::from(format!("{profile}.r2z")));
                std::fs::write(&path, &e.r2z)
                    .with_context(|| format!("writing {}", path.display()))?;
                println!("saved {}", path.display());
            }
        }
        ProfileCmd::List { game } => {
            for p in s.profiles(&game) {
                println!("{p}");
            }
        }
        ProfileCmd::Rename { game, from, to } => {
            let p = s.rename_profile(&game, &from, &to)?;
            println!("renamed `{from}` to `{}`", p.name);
        }
        ProfileCmd::Delete { game, profile } => {
            let gone = s.delete_profile(&game, &profile)?;
            println!("deleted `{profile}`");
            if !gone.is_empty() {
                println!("deleted the mods only it had: {}", gone.join(", "));
            }
        }
        ProfileCmd::Import { game, code_or_file } => {
            let progress = &mut |m: &str| eprintln!("{m}");
            let path = PathBuf::from(&code_or_file);
            let r = if path.is_file() {
                s.profile_import_file(&game, &path, progress)?
            } else {
                s.profile_import_code(&game, &code_or_file, progress)?
            };
            println!("imported into the new profile `{}`", r.profile);
            print_install(&r.installed);
            println!("{} config file(s) copied", r.files);
            for n in r.notes {
                eprintln!("note: {n}");
            }
            if !r.skipped.is_empty() {
                eprintln!("skipped: {}", r.skipped.join(", "));
            }
        }
    }
    Ok(())
}

fn set_enabled(s: &Session, game: &str, id: &str, profile: &str, on: bool) -> Result<()> {
    if let Some(item) = id.strip_prefix(umm_core::WORKSHOP_PREFIX) {
        s.set_workshop_item(game, profile, item, on)?;
        println!(
            "{} Workshop item {item} in profile `{profile}`",
            if on { "enabled" } else { "disabled" }
        );
        if on {
            print_requirements(s, game, profile, item);
        }
        return Ok(());
    }
    if !s.mods(game)?.iter().any(|m| m.id == id) {
        bail!("mod `{id}` is not installed");
    }
    {
        let mut p = s.profile(game, profile)?;
        match p.position(id) {
            Some(i) => p.mods[i].enabled = on,
            None => p.mods.push(umm_core::ProfileEntry::new(id, on)),
        }
        s.save_profile(game, &p)?;
        println!(
            "{} `{id}` in profile `{profile}`",
            if on { "enabled" } else { "disabled" }
        );
    }
    Ok(())
}

/// What a Workshop item requires (and those require in turn) that the profile does not have
/// on, as the items' Workshop pages say.
fn print_requirements(s: &Session, game: &str, profile: &str, item: &str) {
    use umm_core::workshop::ItemState;
    let r = match s.workshop_requirements(game, profile, &[item.to_string()]) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("warning: could not read what it requires: {e}");
            return;
        }
    };
    for i in &r.items {
        let title = i
            .details
            .as_ref()
            .map(|d| d.title.as_str())
            .filter(|t| !t.is_empty())
            .unwrap_or("(no title)");
        let by = i.by.join(", ");
        match i.state {
            ItemState::On => {}
            ItemState::Gone => println!(
                "required by {by}: {} {title}, no longer on the Workshop",
                i.id
            ),
            ItemState::OtherGame => println!(
                "required by {by}: {} {title}, on another game's Workshop",
                i.id
            ),
            _ => println!(
                "required by {by}: {} {title}, not on in `{profile}` (umm profile enable {game} workshop:{} -p \"{profile}\")",
                i.id, i.id
            ),
        }
    }
    if r.partial {
        eprintln!("note: Steam did not say what every item requires; some may be missing");
    }
}
