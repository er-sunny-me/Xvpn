#![windows_subsystem = "windows"]

use client_core::{
    VpnConfig, VpnHandle, connect, elevate_self, is_elevated, load_saved_psk_hex,
    load_saved_server, parse_key_hex, save_psk_hex, save_server, validate_server_input,
};
use std::sync::{Arc, Mutex};
use tauri::{Manager, State, Window};

#[derive(Default)]
struct AppState {
    vpn: Arc<Mutex<Option<VpnHandle>>>,
}

fn log_ui(window: &Window, msg: &str) {
    let _ = window.emit("vpn-log", msg);
}

fn stop_active_vpn(vpn_state: &Arc<Mutex<Option<VpnHandle>>>) {
    let handle = {
        let mut guard = vpn_state.lock().unwrap_or_else(|e| e.into_inner());
        guard.take()
    };
    if let Some(mut h) = handle {
        h.stop();
    }
}

#[tauri::command]
fn get_saved_ip() -> String {
    load_saved_server().unwrap_or_default()
}

#[tauri::command]
fn get_saved_psk() -> String {
    load_saved_psk_hex().unwrap_or_default()
}

#[tauri::command]
async fn connect_vpn(
    window: Window,
    state: State<'_, AppState>,
    ip: String,
    psk: String,
) -> Result<(), String> {
    let server = validate_server_input(&ip)?;
    let key = parse_key_hex(&psk).map_err(|e| e.to_string())?;
    let _ = save_server(&server);
    let _ = save_psk_hex(&psk);

    let vpn_arc = Arc::clone(&state.vpn);

    tauri::async_runtime::spawn_blocking(move || {
        stop_active_vpn(&vpn_arc);
        let config = VpnConfig::with_server_and_psk(server, key);
        let handle = connect(&config, |msg| log_ui(&window, msg))?;

        let mut guard = vpn_arc.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some(handle);
        Ok(())
    })
    .await
    .map_err(|e| format!("Internal worker error: {}", e))?
}

#[tauri::command]
async fn disconnect_vpn(state: State<'_, AppState>) -> Result<(), String> {
    let vpn_arc = Arc::clone(&state.vpn);
    tauri::async_runtime::spawn_blocking(move || {
        stop_active_vpn(&vpn_arc);
        Ok(())
    })
    .await
    .map_err(|e| format!("Internal worker error: {}", e))?
}

fn main() {
    if !is_elevated() {
        if elevate_self().is_ok() {
            return;
        }
        std::process::exit(1);
    }

    tauri::Builder::default()
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            get_saved_ip,
            get_saved_psk,
            connect_vpn,
            disconnect_vpn
        ])
        .on_window_event(|event| {
            if let tauri::WindowEvent::CloseRequested { .. } = event.event() {
                if let Some(state) = event.window().try_state::<AppState>() {
                    stop_active_vpn(&state.vpn);
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
