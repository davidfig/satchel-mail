//! System notifications for the UI: new mail, and calendar alerts on hosts
//! that don't schedule them with the OS. In a macOS app bundle everything
//! goes through the User Notifications framework (`mac_alerts`); elsewhere
//! (other platforms, a bare dev binary) through the notification plugin.

use tauri::{Emitter, Manager};
use tauri_plugin_notification::{NotificationExt, PermissionState};

/// Sends clicks on the plugin's notifications to the UI, as the macOS path
/// does (`satchel://notification-click` with the UI's id). Call once, during
/// setup: the plugin only reports clicks on notifications shown after a
/// handler exists. Windows reports a click only while the toast is on screen,
/// not from the Action Center.
pub fn listen_for_clicks(app: &tauri::AppHandle) {
    let app = app.clone();
    let _ = app.clone().notification().on_action(move |a| {
        let Some(id) = a.notification().map(|n| n.id()).filter(|&id| id > 0) else { return };
        if a.action_id() != "tap" {
            return;
        }
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
        }
        let _ = app.emit_to("main", "satchel://notification-click", id.to_string());
    });
}

/// Whether calendar alerts are scheduled with the OS here, so the UI
/// doesn't show its own notifications for them (0057).
#[tauri::command]
pub fn os_alerts() -> bool {
    #[cfg(target_os = "macos")]
    return crate::mac_alerts::available();
    #[cfg(not(target_os = "macos"))]
    false
}

/// Whether notifications may show; `ask` asks the user if they haven't said.
#[tauri::command]
pub async fn can_notify(app: tauri::AppHandle, ask: bool) -> bool {
    #[cfg(target_os = "macos")]
    if crate::mac_alerts::available() {
        return if ask { crate::mac_alerts::ask_permission().await } else { crate::mac_alerts::allowed().await };
    }
    let n = app.notification();
    match n.permission_state() {
        Ok(PermissionState::Granted) => true,
        Ok(PermissionState::Denied) => false,
        _ if ask => matches!(n.request_permission(), Ok(PermissionState::Granted)),
        _ => false,
    }
}

/// Shows a notification now. Clicking it sends `id` back to the UI as
/// `satchel://notification-click`, so it can show what it was about.
#[tauri::command]
pub fn notify(app: tauri::AppHandle, title: String, body: String, id: Option<String>) {
    #[cfg(target_os = "macos")]
    if crate::mac_alerts::available() {
        return crate::mac_alerts::notify(&title, &body, id.as_deref());
    }
    let mut builder = app.notification().builder().title(title).body(body);
    // The plugin numbers notifications; the UI's ids are counters, so they fit.
    if let Some(id) = id.and_then(|id| id.parse::<i32>().ok()) {
        builder = builder.id(id);
    }
    if let Err(e) = builder.show() {
        tracing::warn!("notification: {e}");
    }
}

/// The event a clicked alert asked to open before the UI was listening.
#[tauri::command]
pub fn take_open_request() -> Option<serde_json::Value> {
    #[cfg(target_os = "macos")]
    return crate::mac_alerts::take_open_request();
    #[cfg(not(target_os = "macos"))]
    None
}
