#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! The UMM desktop app: a thin layer over `umm_core::Session`. Every filesystem change goes
//! through the same engine as the CLI; the webview only calls the commands in `commands.rs`.

mod commands;
mod config;
mod dto;
mod fomod;
mod gamebanana;
mod games;
mod links;
mod log;
mod modio;
mod nexus;
mod patcher;
mod requires;
mod share;
#[cfg(test)]
mod tests;
mod thunderstore;
mod tools;
mod update;
mod webview;
mod window;
mod workshop;

/// Every command the webview may call. A macro so tests can build the same handler.
macro_rules! umm_handlers {
    () => {
        tauri::generate_handler![
            commands::startup,
            commands::list_games,
            commands::game_details,
            commands::get_profile,
            commands::save_profile,
            commands::create_profile,
            commands::delete_profile,
            commands::rename_profile,
            commands::preview_plan,
            commands::pick_path,
            commands::import_mod,
            commands::remove_mod,
            commands::remove_from_profile,
            commands::placement_view,
            commands::set_placement,
            commands::set_mod_info,
            commands::allow_replace,
            commands::set_install_path,
            commands::set_helpers,
            commands::set_zip_mods,
            commands::match_site_pages,
            commands::open_frosty,
            commands::launch,
            commands::stop_waiting,
            commands::skip_downloads,
            commands::restore_subscriptions,
            commands::revert,
            commands::recover_all,
            commands::doctor,
            commands::delete_game_data,
            commands::move_data_folder,
            commands::diagnostics,
            commands::open_folder,
            crate::thunderstore::open_package_page,
            crate::thunderstore::package_page_url,
            commands::quit_anyway,
            crate::games::steam_games,
            crate::games::steam_game_details,
            crate::games::add_steam_games,
            crate::games::loader_choice,
            crate::games::set_loader,
            crate::games::pick_game_folder,
            crate::games::add_manual_game,
            crate::thunderstore::ts_search,
            commands::game_icon,
            commands::game_art,
            commands::open_link,
            crate::thunderstore::ts_versions,
            crate::thunderstore::ts_install_version,
            crate::thunderstore::ts_unpin,
            crate::thunderstore::ts_unpin_all,
            crate::thunderstore::ts_dependency_issues,
            crate::thunderstore::ts_dependency_graph,
            crate::thunderstore::ts_package_deps,
            crate::thunderstore::ts_listings,
            commands::mod_about,
            commands::site_mod_about,
            crate::workshop::workshop_items,
            crate::workshop::open_workshop_page,
            crate::workshop::open_workshop_window,
            crate::workshop::workshop_page_url,
            crate::workshop::steam_sign_in_status,
            crate::workshop::open_steam_sign_in,
            crate::workshop::workshop_browse,
            crate::workshop::workshop_collection,
            crate::workshop::workshop_requirements,
            crate::workshop::add_workshop_collection,
            crate::workshop::new_profile_from_collection,
            crate::workshop::remove_collection_dropped,
            crate::workshop::workshop_available,
            commands::mod_icon,
            crate::thunderstore::ts_refresh,
            crate::thunderstore::ts_install,
            crate::thunderstore::ts_update,
            crate::thunderstore::ts_lookup,
            crate::thunderstore::ts_install_unlisted,
            crate::thunderstore::ts_dependents,
            crate::share::profile_export_preview,
            crate::share::profile_export_code,
            crate::share::profile_export_file,
            crate::share::profile_import_code,
            crate::share::profile_import_file,
            crate::links::link_handler,
            crate::links::set_link_handler,
            crate::links::take_pending_link,
            crate::links::resolve_link,
            crate::nexus::nexus_game,
            crate::nexus::nexus_find_games,
            crate::nexus::set_nexus_domain,
            crate::nexus::nexus_search,
            crate::nexus::nexus_files,
            crate::nexus::nexus_download_start,
            crate::nexus::nexus_download_poll,
            crate::nexus::nexus_download_cancel,
            crate::nexus::nexus_download_in_browser,
            crate::nexus::nexus_download_reopen,
            crate::nexus::nexus_download_install,
            crate::nexus::nexus_download_pass,
            crate::nexus::nexus_resolve_link,
            crate::nexus::nexus_updates,
            crate::nexus::nexus_collections,
            crate::nexus::nexus_collection,
            crate::nexus::nexus_collection_link,
            crate::gamebanana::gb_game,
            crate::gamebanana::gb_find_games,
            crate::gamebanana::set_gb_game,
            crate::gamebanana::gb_search,
            crate::gamebanana::gb_files,
            crate::gamebanana::gb_install,
            crate::gamebanana::gb_updates,
            crate::modio::modio_key,
            crate::modio::set_modio_key,
            crate::modio::modio_game,
            crate::modio::modio_find_games,
            crate::modio::set_modio_game,
            crate::modio::modio_search,
            crate::modio::modio_files,
            crate::modio::modio_install,
            crate::modio::modio_install_requirements,
            crate::requires::requirement_issues,
            crate::requires::refresh_requirements,
            crate::requires::required_by,
            crate::modio::modio_updates,
            crate::fomod::fomod_view,
            crate::config::config_files,
            crate::config::mod_configs,
            crate::config::read_config,
            crate::config::set_config_values,
            crate::config::set_config_text,
            crate::patcher::patcher_status,
            crate::patcher::run_patcher,
            crate::patcher::weidu_status,
            crate::patcher::run_weidu,
            crate::patcher::weidu_components,
            crate::patcher::set_weidu_choice,
            crate::tools::tool_offer,
            crate::tools::download_tool,
            crate::tools::set_tool_exe,
            crate::fomod::fomod_apply,
            crate::fomod::mod_image,
            crate::games::store_games,
            crate::games::store_game_details,
            crate::update::check_update,
            crate::update::app_version,
            crate::update::dev_build,
            crate::update::set_window_theme,
            crate::update::open_release_page,
            crate::update::install_update,
        ]
    };
}
// For the tests' mock app.
#[cfg(test)]
pub(crate) use umm_handlers;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager, WindowEvent};

pub struct AppState {
    pub session: Arc<umm_core::Session>,
    /// Game id of the launch in progress, if any. One at a time.
    pub active: Arc<Mutex<Option<String>>>,
    /// Set by "stop waiting"; read by the launch thread.
    pub stop: Arc<AtomicBool>,
    /// Set by "launch anyway" while a launch waits for Steam's Workshop downloads.
    pub skip_downloads: Arc<AtomicBool>,
    /// A `ror2mm://` or `nxm://` link UMM was started with, until the window asks for it.
    pub pending_link: Arc<Mutex<Option<String>>>,
    /// A Nexus Mods download the user is making on the website.
    pub nexus_download: Arc<Mutex<Option<nexus::PendingDownload>>>,
    /// The newer release of UMM last found, if any.
    pub update: Arc<Mutex<Option<umm_core::update::Release>>>,
    /// The main window's WebView2 died for good (see [`webview`]): it closes without asking
    /// the page, which cannot answer.
    pub window_lost: Arc<AtomicBool>,
    /// This build comes with its own WebView2 Runtime, and updates with the installer that
    /// brings it too.
    pub webview2: bool,
}

fn link_in(args: impl IntoIterator<Item = String>) -> Option<String> {
    args.into_iter().find(|a| {
        umm_core::LINK_SCHEMES.iter().any(|s| {
            a.get(..s.len() + 3)
                .is_some_and(|p| p.eq_ignore_ascii_case(&format!("{s}://")))
        })
    })
}

/// Says why UMM cannot start. In a message box: the release build has no console on Windows,
/// and an app started from a menu shows none anywhere, so the error would go nowhere.
fn cannot_start(error: &str) {
    let folder = umm_core::DataDir::default_root();
    eprintln!(
        "cannot open the UMM data folder {}: {error}",
        folder.display()
    );
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("Universal Mod Manager cannot start")
        .set_description(format!(
            "UMM cannot open its data folder, {}.\n\n{error}",
            folder.display()
        ))
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
}

fn main() {
    let session = match umm_core::Session::open(None) {
        Ok(s) => s,
        Err(e) => {
            cannot_start(&e.to_string());
            std::process::exit(1);
        }
    };
    log::init(session.data().root());
    log::line(format_args!(
        "UMM {} started on {} {}; data folder {}",
        umm_core::update::CURRENT_VERSION,
        std::env::consts::OS,
        std::env::consts::ARCH,
        session.data().root().display()
    ));
    let context = tauri::generate_context!();
    // This build comes with its own WebView2 Runtime (see `tauri.webview2.conf.json`).
    let webview2 = matches!(
        context.config().bundle.windows.webview_install_mode,
        tauri::utils::config::WebviewInstallMode::FixedRuntime { .. }
    );
    let state = AppState {
        session: Arc::new(session),
        active: Arc::new(Mutex::new(None)),
        stop: Arc::new(AtomicBool::new(false)),
        skip_downloads: Arc::new(AtomicBool::new(false)),
        pending_link: Arc::new(Mutex::new(link_in(std::env::args()))),
        nexus_download: Arc::new(Mutex::new(None)),
        update: Arc::new(Mutex::new(None)),
        window_lost: Arc::new(AtomicBool::new(false)),
        webview2,
    };
    let window_lost = Arc::clone(&state.window_lost);
    let data = state.session.data().root().to_path_buf();
    let kept = data.clone();

    let app = tauri::Builder::default()
        // A second start (say, from a link on a mod site) hands its link to the window
        // already open instead of opening another.
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
            if let Some(link) = link_in(argv) {
                let _ = app.emit("install-link", link);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .manage(state)
        .manage(window::Tracked::default())
        // The main window where it was last, then shown (it starts hidden for this).
        .setup(move |app| {
            if let Some(w) = app.get_webview_window("main") {
                window::restore(&w, &data);
                webview::watch(&w, Arc::clone(&window_lost));
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main"
                && matches!(event, WindowEvent::Moved(_) | WindowEvent::Resized(_))
            {
                window::track(window);
            }
            // UMM's other windows (Steam's, the hidden one included) end with the main one;
            // otherwise the hidden one would keep UMM running with no window to show.
            if let WindowEvent::Destroyed = event {
                if window.label() == "main" {
                    let app = window.app_handle();
                    for (label, w) in app.webview_windows() {
                        if label != "main" {
                            let _ = w.destroy();
                        }
                    }
                    app.exit(0);
                }
                return;
            }
            // Closing while a game runs would leave its mods deployed until the next start.
            // Ask first; the UI calls `quit_anyway` if the user confirms.
            if let WindowEvent::CloseRequested { api, .. } = event {
                let state = window.app_handle().state::<AppState>();
                let busy = state.active.lock().map(|a| a.is_some()).unwrap_or(false);
                // A window whose page is gone cannot ask: it closes, as "Close anyway" would.
                if busy && state.window_lost.load(Ordering::SeqCst) {
                    state.stop.store(true, Ordering::SeqCst);
                } else if busy && !state.stop.load(Ordering::SeqCst) {
                    api.prevent_close();
                    let _ = window.emit("close-blocked", ());
                }
            }
        })
        .invoke_handler(umm_handlers!())
        .build(context)
        .expect("error while building the UMM app");
    // However UMM ends (its window closed, or exiting for an update), the window's place is kept.
    app.run(move |app, event| {
        if let tauri::RunEvent::Exit = event {
            let place = app
                .try_state::<window::Tracked>()
                .and_then(|t| t.0.lock().ok().and_then(|p| *p));
            if let Some(place) = place {
                window::save(&kept, &place);
            }
        }
    });
}
