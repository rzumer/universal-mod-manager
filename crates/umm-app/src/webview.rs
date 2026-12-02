//! The main window's WebView2, kept alive. When one of its processes dies (the system out of
//! memory, a crash), the window shows nothing and answers nothing, while UMM itself goes on:
//! a page that died is loaded again, and finds the game being played (see `startup`). When
//! the browser process itself dies, nothing can load it again: the window is then let close
//! without asking the page first ([`crate::AppState::window_lost`]).

use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tauri::WebviewWindow;

/// Watches the window's WebView2 processes; `lost` is set when its browser process dies.
#[cfg(windows)]
pub fn watch(w: &WebviewWindow, lost: Arc<AtomicBool>) {
    use std::sync::atomic::Ordering;
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::ProcessFailedEventHandler;
    let _ = w.with_webview(move |wv| {
        let handler = ProcessFailedEventHandler::create(Box::new(move |sender, args| {
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            if let Some(args) = &args {
                // SAFETY: a COM call on the event's own arguments, during the event.
                unsafe { args.ProcessFailedKind(&mut kind)? };
            }
            crate::log::line(format_args!(
                "the window's WebView2 process failed (kind {})",
                kind.0
            ));
            if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED {
                lost.store(true, Ordering::SeqCst);
            } else if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE
            {
                if let Some(webview) = sender {
                    // SAFETY: a COM call on the webview that sent the event.
                    unsafe { webview.Reload()? };
                }
            }
            Ok(())
        }));
        let mut token = 0i64;
        // SAFETY: COM calls on the window's own WebView2, on its thread (`with_webview`).
        unsafe {
            if let Ok(core) = wv.controller().CoreWebView2() {
                let _ = core.add_ProcessFailed(&handler, &mut token);
            }
        }
    });
}

/// Elsewhere, the system's webview is left as it is.
#[cfg(not(windows))]
pub fn watch(_w: &WebviewWindow, _lost: Arc<AtomicBool>) {}
