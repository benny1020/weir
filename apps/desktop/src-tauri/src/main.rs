//! The Mac app: a window around `weir-core`. Started with a command
//! (`Weir.app/Contents/MacOS/weir-desktop ext new …`) it is the `weir` command instead.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, RunEvent, State, WindowEvent};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_notification::NotificationExt;
use weir_core::engine::{Core, Options};
use weir_core::secrets::Keychain;

/// Everything the window can ask for. See `Core::call`.
#[tauri::command]
async fn call(core: State<'_, Arc<Core>>, method: String, params: Value) -> Result<Value, String> {
    core.call(&method, params).await.map_err(|e| format!("{e:#}"))
}

/// What happens while the window is open.
#[tauri::command]
fn listen(core: State<'_, Arc<Core>>, channel: Channel<Value>) {
    let mut news = core.bus.subscribe();
    tauri::async_runtime::spawn(async move {
        use tokio::sync::broadcast::error::RecvError;
        loop {
            let one = match news.recv().await {
                Ok(v) => v,
                Err(RecvError::Lagged(_)) => json!({"type": "all"}),
                Err(RecvError::Closed) => return,
            };
            if channel.send(one).is_err() {
                return;
            }
        }
    });
}

/// Writes a text to the file the person picks. The window never names a path itself.
#[tauri::command]
async fn save_text(app: AppHandle, name: String, text: String) -> Result<bool, String> {
    let (tell, told) = tokio::sync::oneshot::channel();
    app.dialog().file().set_file_name(name).save_file(move |p| {
        let _ = tell.send(p);
    });
    let Some(path) = told.await.ok().flatten() else { return Ok(false) };
    std::fs::write(path.into_path().map_err(|e| e.to_string())?, text).map_err(|e| e.to_string())?;
    Ok(true)
}

/// The window shows this app and nothing else, whatever is dropped on it or pressed in it.
fn stay<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri::plugin::Builder::new("stay")
        .on_navigation(|_, url| {
            let own =
                matches!((url.scheme(), url.host_str()), ("tauri", Some("localhost")) | (_, Some("tauri.localhost")));
            own || (cfg!(debug_assertions) && url.host_str() == Some("localhost"))
        })
        .build()
}

fn open() -> anyhow::Result<Arc<Core>> {
    let home = std::path::PathBuf::from(std::env::var_os("HOME").ok_or_else(|| anyhow::anyhow!("HOME is not set"))?);
    let at = |var: &str, usual: &str| std::env::var_os(var).map_or_else(|| home.join(usual), Into::into);
    let data = at("WEIR_DATA", weir_core::engine::DATA.trim_start_matches("~/"));
    Core::open(Options {
        home: at("WEIR_HOME", "Weir"),
        secrets: Arc::new(Keychain { index: data.join("secrets.json") }),
        data,
        demo: Value::Null,
        tick: Duration::from_millis(500),
    })
}

/// Messages on the desktop and the number on the Dock icon, also while the window is hidden.
async fn tell_people(app: AppHandle, core: Arc<Core>) {
    let mut news = core.bus.subscribe();
    let mut shown = -1;
    loop {
        let waiting = core.call("overview", json!({})).await.ok().and_then(|o| o["waiting"].as_i64()).unwrap_or(0);
        if waiting != shown {
            shown = waiting;
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.set_badge_count((waiting > 0).then_some(waiting));
            }
        }
        let Ok(n) = news.recv().await else { continue };
        if n["type"] != "notify"
            || n["desktop"] == false
            || app.get_webview_window("main").is_some_and(|w| w.is_focused().unwrap_or(false))
        {
            continue;
        }
        let ko = core.ws.settings().map_or(true, |s| s.language != "en");
        let body = match (n["kind"].as_str().unwrap_or(""), ko) {
            ("waiting", true) => "결정을 기다립니다",
            ("waiting", _) => "Waiting for you",
            ("trigger", true) => "새 일을 가져오지 못하고 있습니다",
            ("trigger", _) => "New work cannot be fetched",
            ("failed", true) => "실패했습니다",
            ("failed", _) => "Failed",
            (_, true) => "끝났습니다",
            _ => "Finished",
        };
        let _ = app.notification().builder().title(n["title"].as_str().unwrap_or("Weir")).body(body).show();
    }
}

fn main() {
    if std::env::args().nth(1).is_some_and(|a| weir_cli::COMMANDS.contains(&a.as_str())) {
        let code = tokio::runtime::Runtime::new().expect("a runtime").block_on(weir_cli::main());
        std::process::exit(code);
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(stay())
        .setup(|app| {
            let core = tauri::async_runtime::block_on(async { open() })?;
            app.manage(core.clone());
            tauri::async_runtime::spawn(tell_people(app.handle().clone(), core));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![call, listen, save_text])
        // Closing the window leaves the pipelines running, as on the Mac.
        // Quitting ends them, and the next start goes on.
        .on_window_event(|w, e| {
            if let (true, WindowEvent::CloseRequested { api, .. }) = (cfg!(target_os = "macos"), e) {
                api.prevent_close();
                let _ = w.hide();
            }
        })
        .build(tauri::generate_context!())
        .expect("Weir could not start")
        .run(|app, e| {
            #[cfg(target_os = "macos")]
            if let RunEvent::Reopen { .. } = e
                && let Some(w) = app.get_webview_window("main")
            {
                let _ = w.show();
                let _ = w.set_focus();
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (app, e, RunEvent::Ready);
        });
}
