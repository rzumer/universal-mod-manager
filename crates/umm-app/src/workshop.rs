//! The Steam Workshop in a window of UMM's: Steam's community site, where the user signs in
//! with Steam's own sign-in page, browses, and subscribes. Steam's client downloads what is
//! subscribed to; UMM watches Steam's record of the game's items meanwhile and tells the main
//! window when it changes.
//!
//! The site has no access to UMM: only the main window may call its commands. Pages of other
//! sites a Workshop page links to open in the default browser, and `steam://` links in the
//! Steam client.
//!
//! Also the Workshop's commands: its items, searching it, and its collections.

use crate::commands::{blocking, open_url, Res};
use crate::dto::*;
use crate::AppState;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use tauri::{AppHandle, Emitter, Runtime, State};

const WINDOW: &str = "steam-workshop";

/// How often Steam's record is checked while the window is open.
const EVERY: Duration = Duration::from_secs(3);

/// How long Steam's record is still watched after the window closes: Steam may finish a
/// download after the last subscription.
const AFTER: Duration = Duration::from_secs(120);

/// How long it is watched after subscribing or unsubscribing from UMM's own tab, with no
/// window: Steam notes the change when it next looks, and downloads meanwhile.
const AFTER_ACTION: Duration = Duration::from_secs(15 * 60);

/// Hosts the window shows itself: Steam's community site, store and sign-in pages, and what
/// they are served from. Anything else opens in the default browser.
fn is_steam(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    [
        "steamcommunity.com",
        "steampowered.com",
        "steamstatic.com",
        "steamusercontent.com",
        "steamcontent.com",
    ]
    .iter()
    .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

/// What the window does with an address: show it, or hand it to the system.
fn route(url: &tauri::Url) -> bool {
    match url.scheme() {
        "https" if url.host_str().is_some_and(is_steam) => true,
        "about" | "blob" | "data" => true,
        "https" | "http" | "steam" => {
            let _ = open_url(url.as_str());
            false
        }
        _ => false,
    }
}

/// Opens the game's Workshop (or one item's page) in UMM's Steam Workshop window, and
/// watches Steam's record of the game's items, emitting `workshop-changed` (with the game's
/// id) when it changes.
#[tauri::command]
pub async fn open_workshop_window<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    game: String,
    item: Option<String>,
    base: Option<bool>,
) -> Res<()> {
    let base = base.unwrap_or(false);
    let (url, record) = {
        let game = game.clone();
        blocking(&state, move |s| {
            Ok((
                s.workshop_web_page(&game, item.as_deref(), base)?,
                s.workshop_record_files(&game, base)?,
            ))
        })
        .await?
    };
    open_window(&app, &url)?;
    watch(app, game, record, AFTER);
    Ok(())
}

/// Opens Steam's sign-in page in UMM's Steam Workshop window, going on to the game's
/// Workshop once signed in. The user types into Steam's page; UMM never sees it.
#[tauri::command]
pub async fn open_steam_sign_in<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    game: String,
) -> Res<()> {
    let (app_id, record) = {
        let game = game.clone();
        blocking(&state, move |s| {
            let def = s.def(&game)?.def;
            let app_id = def.detect.steam_app_id.ok_or_else(|| {
                umm_core::CoreError::Invalid(format!("{} is not a Steam game", def.name))
            })?;
            Ok((app_id, s.workshop_record_files(&game, false)?))
        })
        .await?
    };
    open_window(
        &app,
        &format!("https://steamcommunity.com/login/home/?goto=app%2F{app_id}%2Fworkshop%2F"),
    )?;
    watch(app, game, record, AFTER);
    Ok(())
}

fn open_window<R: Runtime>(app: &AppHandle<R>, url: &str) -> Res<()> {
    use tauri::webview::NewWindowResponse;
    use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
    let parsed: tauri::Url = url.parse().map_err(|e| format!("{url}: {e}"))?;
    if let Some(w) = app.get_webview_window(WINDOW) {
        w.navigate(parsed).map_err(|e| e.to_string())?;
        let _ = w.unminimize();
        let _ = w.set_focus();
        return Ok(());
    }
    let opener = app.clone();
    WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::External(parsed))
        .title("Steam Workshop – UMM")
        .inner_size(1180.0, 860.0)
        .min_inner_size(640.0, 480.0)
        .on_navigation(route)
        // Each page shown, so the main window can see whether a sign-in it asked for is done.
        .on_page_load(|w, payload| {
            if payload.event() == tauri::webview::PageLoadEvent::Finished {
                let _ = w.emit("steam-window-page", ());
            }
        })
        // Links that open a new window: Steam's in this one, others in the browser.
        .on_new_window(move |u, _| {
            if u.scheme() == "https" && u.host_str().is_some_and(is_steam) {
                if let Some(w) = opener.get_webview_window(WINDOW) {
                    let _ = w.navigate(u);
                }
            } else {
                route(&u);
            }
            NewWindowResponse::Deny
        })
        .build()
        .map_err(|e| format!("opening the Steam Workshop window: {e}"))?;
    Ok(())
}

/// One watch at a time: a new one (another game, or the window opened again) ends the last.
static WATCH: std::sync::Mutex<Option<Arc<AtomicBool>>> = std::sync::Mutex::new(None);

/// Watches Steam's record of the game's items while the window is open, and for `after`
/// once it is not.
fn watch<R: Runtime>(app: AppHandle<R>, game: String, record: Vec<PathBuf>, after: Duration) {
    use tauri::Manager;
    let stop = Arc::new(AtomicBool::new(false));
    if let Ok(mut w) = WATCH.lock() {
        if let Some(old) = w.replace(Arc::clone(&stop)) {
            old.store(true, Ordering::Relaxed);
        }
    }
    std::thread::spawn(move || {
        let stamp = |files: &[PathBuf]| -> Vec<Option<SystemTime>> {
            files
                .iter()
                .map(|f| std::fs::metadata(f).ok()?.modified().ok())
                .collect()
        };
        let mut last = stamp(&record);
        let mut closed_at: Option<Instant> = None;
        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(EVERY);
            let now = stamp(&record);
            if now != last {
                last = now;
                let _ = app.emit("workshop-changed", &game);
            }
            match (app.get_webview_window(WINDOW), closed_at) {
                (Some(_), _) => closed_at = None,
                (None, None) => closed_at = Some(Instant::now()),
                (None, Some(t)) if t.elapsed() > after => break,
                _ => {}
            }
        }
    });
}

/// A hidden window on Steam's Workshop site, which subscribes and unsubscribes for the user
/// with their Steam session (signed in to in the Steam Workshop window, whose cookies it
/// shares). Its pages have no access to UMM; it reports by going to an address UMM stops
/// (`/umm-result?...`), which `workshop-action` relays to the main window.
const SESSION: &str = "steam-session";

/// The address the session window's script reports to.
const RESULT_PATH: &str = "/umm-result";

/// What the session window does once its page has loaded.
#[derive(Clone)]
struct Action {
    game: String,
    app_id: u32,
    /// `subscribe`, `unsubscribe`, or `status` (whether the user is signed in).
    kind: &'static str,
    item: Option<String>,
}

static PENDING: std::sync::Mutex<Option<Action>> = std::sync::Mutex::new(None);

/// The script that does an action on Steam's page and reports how it went: `ok`, `login`
/// (not signed in) or `error`, with Steam's reason (`why`) when it gives one.
///
/// It runs on the item's own page (or, to check the sign-in, the Workshop's), and subscribes
/// as that page's Subscribe button does: `/sharedfiles/subscribe` with the page's session id.
fn script(a: &Action) -> String {
    let meta = serde_json::json!({
        "game": a.game,
        "action": a.kind,
        "item": a.item.clone().unwrap_or_default(),
    });
    format!(
        r#"(async () => {{
  const meta = {meta};
  const report = (r, why = "") => location.replace("https://steamcommunity.com{RESULT_PATH}?" + new URLSearchParams({{ ...meta, r, why }}));
  try {{
    // Steam's newer pages, like the Workshop's, keep the user in `UserConfig`; its older ones,
    // like an item's page, set `g_steamID` (false when signed out).
    const user = window.UserConfig;
    const signedIn = user ? !!user.logged_in : typeof window.g_steamID !== "undefined" ? !!window.g_steamID : null;
    if (signedIn === null) return report("error", "not a page UMM knows");
    if (!signedIn) return report("login");
    if (meta.action === "status") return report("ok");
    const sid = window.g_sessionID || (document.cookie.match(/(?:^|; )sessionid=([^;]+)/) || [])[1] || "";
    if (!sid) return report("error", "no session id on Steam's page");
    const params = {{ id: meta.item, appid: "{app}", sessionid: sid }};
    if (meta.action === "subscribe") params.include_dependencies = "false";
    const res = await fetch("/sharedfiles/" + meta.action, {{
      method: "POST",
      credentials: "same-origin",
      headers: {{ "Content-Type": "application/x-www-form-urlencoded; charset=UTF-8" }},
      body: new URLSearchParams(params),
    }});
    const j = await res.json().catch(() => null);
    if (j && j.success === 1) return report("ok");
    report("error", j ? "Steam result " + j.success : "HTTP " + res.status);
  }} catch (e) {{
    report("error", String(e));
  }}
}})();"#,
        app = a.app_id
    )
}

/// Subscribes to a Workshop item (`subscribe`), unsubscribes (`unsubscribe`), or checks that
/// the user is signed in to Steam (`status`, no item), through the hidden session window.
/// The answer comes as a `workshop-action` event: `{ game, action, item, result }`, with
/// `result` one of `ok`, `login` or `error`.
#[tauri::command]
pub async fn workshop_action<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    game: String,
    action: String,
    item: Option<String>,
    base: Option<bool>,
) -> Res<()> {
    let base = base.unwrap_or(false);
    if SESSION_BUSY.load(Ordering::SeqCst) {
        return Err(
            "UMM is changing the game's Workshop subscriptions for a session; try again in a moment"
                .into(),
        );
    }
    let kind = match action.as_str() {
        "subscribe" => "subscribe",
        "unsubscribe" => "unsubscribe",
        "status" => "status",
        _ => return Err(format!("unknown Workshop action `{action}`")),
    };
    if kind != "status"
        && !item
            .as_deref()
            .is_some_and(|i| !i.is_empty() && i.chars().all(|c| c.is_ascii_digit()))
    {
        return Err("a Workshop item id is needed".into());
    }
    let (app_id, page, record) = {
        let game = game.clone();
        blocking(&state, move |s| {
            let def = s.def(&game)?.def;
            let app_id = umm_core::workshop::workshop_app(&def, base)?;
            Ok((
                app_id,
                umm_core::workshop::browse_url(app_id, &Default::default()),
                s.workshop_record_files(&game, base)?,
            ))
        })
        .await?
    };
    // Steam notes a change in its record of the game's items a while after: the main window
    // hears of it then.
    if kind != "status" {
        watch(app.clone(), game.clone(), record, AFTER_ACTION);
    }
    // An item's own page, whose Subscribe button the script does the work of.
    let page = match &item {
        Some(id) if kind != "status" => {
            format!("https://steamcommunity.com/sharedfiles/filedetails/?id={id}")
        }
        _ => page,
    };
    if let Ok(mut p) = PENDING.lock() {
        *p = Some(Action {
            game,
            app_id,
            kind,
            item,
        });
    }
    // The page is loaded afresh each time, so it sees a sign-in made since.
    open_session(&app, &page)
}

/// A session's subscription change waiting for Steam's answer, which the session window's
/// relay hands it.
static WAITER: std::sync::Mutex<Option<std::sync::mpsc::Sender<Answer>>> =
    std::sync::Mutex::new(None);

/// Set while a session's changes are being made, one at a time: the Workshop tab's own
/// requests wait until they are done.
static SESSION_BUSY: AtomicBool = AtomicBool::new(false);

/// How long one request may take, its page loading included.
const ANSWER_WITHIN: Duration = Duration::from_secs(45);

/// Steam's answer to one request, as the session window reports it.
#[derive(Debug, Clone)]
struct Answer {
    action: String,
    item: String,
    result: String,
    why: String,
}

/// What Steam's answer means for UMM: its result 84, or HTTP 429, is Steam asking it to slow
/// down.
fn outcome(result: &str, why: &str) -> umm_core::subscriptions::Outcome {
    use umm_core::subscriptions::Outcome;
    match result {
        "ok" => Outcome::Done,
        "login" => Outcome::SignIn,
        _ if why == "Steam result 84" || why == "HTTP 429" => Outcome::RateLimited,
        _ => Outcome::Failed(if why.is_empty() {
            "Steam turned the request down".into()
        } else {
            why.to_string()
        }),
    }
}

/// Subscribes and unsubscribes as the user for a game session, through the hidden session
/// window (signed in to Steam in UMM's Steam Workshop window, whose cookies it shares): each
/// request on the item's own page, waiting for Steam's answer.
pub struct WebClient<R: Runtime> {
    app: AppHandle<R>,
}

impl<R: Runtime> WebClient<R> {
    pub fn new(app: AppHandle<R>) -> Self {
        WebClient { app }
    }
}

/// Clears the busy flag and the waiter however a request ends.
struct Busy;

impl Drop for Busy {
    fn drop(&mut self) {
        if let Ok(mut w) = WAITER.lock() {
            *w = None;
        }
        SESSION_BUSY.store(false, Ordering::SeqCst);
    }
}

impl<R: Runtime> umm_core::subscriptions::SteamClient for WebClient<R> {
    fn set(
        &mut self,
        app_id: u32,
        item: &str,
        subscribe: bool,
    ) -> umm_core::subscriptions::Outcome {
        use umm_core::subscriptions::Outcome;
        let kind = if subscribe {
            "subscribe"
        } else {
            "unsubscribe"
        };
        SESSION_BUSY.store(true, Ordering::SeqCst);
        let _busy = Busy;
        let (tx, rx) = std::sync::mpsc::channel();
        if let Ok(mut w) = WAITER.lock() {
            *w = Some(tx);
        }
        if let Ok(mut p) = PENDING.lock() {
            *p = Some(Action {
                // No game: the main window has nothing to show for it.
                game: String::new(),
                app_id,
                kind,
                item: Some(item.to_string()),
            });
        }
        let page = format!("https://steamcommunity.com/sharedfiles/filedetails/?id={item}");
        if let Err(e) = open_session(&self.app, &page) {
            return Outcome::Failed(format!("opening Steam's page: {e}"));
        }
        let until = Instant::now() + ANSWER_WITHIN;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match rx.recv_timeout(left) {
                // An answer to an earlier request that timed out: not this one's.
                Ok(a) if a.item != item || a.action != kind => continue,
                Ok(a) => return outcome(&a.result, &a.why),
                Err(_) => return Outcome::Failed("Steam did not answer in time".into()),
            }
        }
    }
}

fn open_session<R: Runtime>(app: &AppHandle<R>, url: &str) -> Res<()> {
    use tauri::webview::PageLoadEvent;
    use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
    let parsed: tauri::Url = url.parse().map_err(|e| format!("{url}: {e}"))?;
    if let Some(w) = app.get_webview_window(SESSION) {
        return w.navigate(parsed).map_err(|e| e.to_string());
    }
    let relay = app.clone();
    WebviewWindowBuilder::new(app, SESSION, WebviewUrl::External(parsed))
        .title("Steam – UMM")
        .visible(false)
        .skip_taskbar(true)
        .on_navigation(move |u| {
            if u.host_str() == Some("steamcommunity.com") && u.path() == RESULT_PATH {
                let get = |k: &str| {
                    u.query_pairs()
                        .find(|(key, _)| key == k)
                        .map(|(_, v)| v.into_owned())
                        .unwrap_or_default()
                };
                let _ = relay.emit(
                    "workshop-action",
                    serde_json::json!({
                        "game": get("game"),
                        "action": get("action"),
                        "item": get("item"),
                        "result": get("r"),
                        "why": get("why"),
                    }),
                );
                // A session's change waits for its answer here.
                if let Some(w) = WAITER.lock().ok().and_then(|w| w.clone()) {
                    let _ = w.send(Answer {
                        action: get("action"),
                        item: get("item"),
                        result: get("r"),
                        why: get("why"),
                    });
                }
                return false;
            }
            u.scheme() == "https" && u.host_str().is_some_and(is_steam)
        })
        .on_page_load(|w, payload| {
            if payload.event() != PageLoadEvent::Finished
                || payload.url().host_str() != Some("steamcommunity.com")
            {
                return;
            }
            let action = PENDING.lock().ok().and_then(|mut p| p.take());
            if let Some(a) = action {
                let _ = w.eval(script(&a));
            }
        })
        .build()
        .map_err(|e| format!("opening Steam's page: {e}"))?;
    Ok(())
}

/// A search of a game's Steam Workshop: `sort` is `trend`, `subscribers`, `rating`, `recent`
/// or `updated`; `text` searches; `collections` searches collections rather than items.
#[derive(serde::Deserialize)]
pub struct WorkshopSearch {
    text: String,
    sort: String,
    tag: Option<String>,
    page: u32,
    #[serde(default)]
    collections: bool,
}

/// A Workshop collection (its id or link), checked against the profile.
#[tauri::command]
pub async fn workshop_collection(
    state: State<'_, AppState>,
    game: String,
    profile: String,
    collection: String,
) -> Res<crate::dto::WorkshopCollectionDto> {
    blocking(&state, move |s| {
        Ok(s.workshop_collection(&game, &profile, &collection)?.into())
    })
    .await
}

/// The items Workshop items require (and those require in turn), checked against the
/// profile. Reads the items' pages on Steam that were not read for their current version.
#[tauri::command]
pub async fn workshop_requirements(
    state: State<'_, AppState>,
    game: String,
    profile: String,
    items: Vec<String>,
) -> Res<crate::dto::WorkshopRequirementsDto> {
    blocking(&state, move |s| {
        Ok(s.workshop_requirements(&game, &profile, &items)?.into())
    })
    .await
}

/// Adds a Workshop collection's items to the profile.
#[tauri::command]
pub async fn add_workshop_collection(
    state: State<'_, AppState>,
    game: String,
    profile: String,
    collection: String,
) -> Res<crate::dto::CollectionAddedDto> {
    blocking(&state, move |s| {
        Ok(s.add_workshop_collection(&game, &profile, &collection)?
            .into())
    })
    .await
}

/// A new profile with a Workshop collection's items.
#[tauri::command]
pub async fn new_profile_from_collection(
    state: State<'_, AppState>,
    game: String,
    name: String,
    collection: String,
) -> Res<crate::dto::CollectionAddedDto> {
    blocking(&state, move |s| {
        Ok(s.new_profile_from_collection(&game, &name, &collection)?
            .into())
    })
    .await
}

/// Removes from the profile the items a collection no longer holds: how many.
#[tauri::command]
pub async fn remove_collection_dropped(
    state: State<'_, AppState>,
    game: String,
    profile: String,
    collection: String,
) -> Res<usize> {
    blocking(&state, move |s| {
        s.remove_collection_dropped(&game, &profile, &collection)
    })
    .await
}

/// A Steam game's subscribed and downloaded Workshop items (`refresh` asks Steam for their
/// details again; `base`: those of the game its mod loader app runs).
#[tauri::command]
pub async fn workshop_items(
    state: State<'_, AppState>,
    game: String,
    refresh: bool,
    base: Option<bool>,
) -> Res<WorkshopListDto> {
    blocking(&state, move |s| {
        Ok(s.workshop_items(&game, refresh, base.unwrap_or(false))?
            .into())
    })
    .await
}

/// Whether a Steam game has a Workshop (`null` when Steam could not be asked).
#[tauri::command]
pub async fn workshop_available(state: State<'_, AppState>, game: String) -> Res<Option<bool>> {
    blocking(&state, move |s| s.workshop_available(&game)).await
}

/// A page of the game's Steam Workshop (`base`: the Workshop of the game its mod loader app
/// runs).
#[tauri::command]
pub async fn workshop_browse(
    state: State<'_, AppState>,
    game: String,
    q: WorkshopSearch,
    base: Option<bool>,
) -> Res<WorkshopPageDto> {
    use umm_core::workshop::{WorkshopQuery, WorkshopSort};
    let WorkshopSearch {
        text,
        sort,
        tag,
        page,
        collections,
    } = q;
    let sort = match sort.as_str() {
        "subscribers" => WorkshopSort::MostSubscribed,
        "rating" => WorkshopSort::TopRated,
        "recent" => WorkshopSort::Recent,
        "updated" => WorkshopSort::Updated,
        _ => WorkshopSort::Trend,
    };
    let q = WorkshopQuery {
        text,
        sort,
        tag: tag.filter(|t| !t.is_empty()),
        page: page.max(1),
        collections,
    };
    blocking(&state, move |s| {
        Ok(s.workshop_browse(&game, &q, base.unwrap_or(false))?.into())
    })
    .await
}

/// Opens a Workshop item's page (`item`), or the game's Workshop (`base`: that of the game
/// its mod loader app runs), in the Steam client. The address is built here from numbers only.
#[tauri::command]
pub async fn open_workshop_page(
    state: State<'_, AppState>,
    game: String,
    item: Option<String>,
    base: Option<bool>,
) -> Res<()> {
    let url = blocking(&state, move |s| {
        let def = s.def(&game)?.def;
        let app = umm_core::workshop::workshop_app(&def, base.unwrap_or(false))?;
        match item {
            Some(i) if !i.is_empty() && i.chars().all(|c| c.is_ascii_digit()) => {
                Ok(umm_core::workshop::item_page(&i))
            }
            Some(i) => Err(umm_core::CoreError::Invalid(format!(
                "`{i}` is not a Workshop item id"
            ))),
            None => Ok(umm_core::workshop::workshop_page(app)),
        }
    })
    .await?;
    open_url(&url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_session_script_carries_its_action_as_data() {
        let s = script(&Action {
            game: "odd\"game</script>".into(),
            app_id: 2212330,
            kind: "subscribe",
            item: Some("42".into()),
        });
        // The game id is JSON in the script, never code.
        assert!(s.contains(r#""game":"odd\"game</script>""#), "{s}");
        assert!(s.contains(r#""action":"subscribe""#) && s.contains(r#""item":"42""#));
        assert!(s.contains(r#"appid: "2212330""#));
        assert!(s.contains(&format!("https://steamcommunity.com{RESULT_PATH}?")));
        assert!(s.contains(r#"fetch("/sharedfiles/" + meta.action"#));
        // Read from where Steam's pages leave it once started.
        assert!(s.contains("const user = window.UserConfig;"));
        assert!(s.contains("window.g_sessionID"));
    }

    #[test]
    fn only_steams_own_pages_open_in_the_window() {
        assert!(is_steam("steamcommunity.com"));
        assert!(is_steam("store.steampowered.com"));
        assert!(is_steam("login.steampowered.com"));
        assert!(is_steam("Community.Akamai.SteamStatic.com"));
        assert!(!is_steam("steamcommunity.com.example.net"));
        assert!(!is_steam("notsteamcommunity.com"));
        assert!(!is_steam("github.com"));
    }
}
