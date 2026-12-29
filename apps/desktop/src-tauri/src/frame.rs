//! La barre de titre dessinée par la page, pour Windows. Sur Mac, les boutons sont ceux du système.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use merja_client::panel::MAIN;
use serde::Deserialize;
use serde_json::json;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, WebviewWindow};

use crate::Listener;

/// Agrandie ou non, tel que la page le sait.
#[derive(Default)]
pub struct Maximized(AtomicBool);

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gesture {
    Minimize,
    Maximize,
    Close,
}

#[tauri::command]
pub fn window_gesture(window: WebviewWindow, gesture: Gesture) {
    let _ = match gesture {
        Gesture::Minimize => window.minimize(),
        Gesture::Maximize if window.is_maximized().unwrap_or(false) => window.unmaximize(),
        Gesture::Maximize => window.maximize(),
        // Passe par la demande de fermeture : la fenêtre se cache, l'icône reste.
        Gesture::Close => window.close(),
    };
}

fn event(maximized: bool) -> serde_json::Value {
    json!({ "type": "window", "maximized": maximized })
}

/// Une page qui arrive doit savoir comment est sa fenêtre.
pub fn greet(window: &WebviewWindow, events: &Channel<serde_json::Value>) {
    let _ = events.send(event(window.is_maximized().unwrap_or(false)));
}

/// Après chaque changement de taille : ne prévient la page que si l'état a changé.
pub fn resized(app: &AppHandle) {
    let Some(window) = app.get_webview_window(MAIN) else { return };
    let now = window.is_maximized().unwrap_or(false);
    if app.state::<Maximized>().0.swap(now, Ordering::Relaxed) != now {
        app.state::<Arc<Listener>>().send(&event(now));
    }
}
