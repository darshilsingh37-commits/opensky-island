mod agent_loop;
mod app_bridge;
mod audio;
mod executor;
mod fast_lane;
mod gemini_live;
mod hotkey_guard;
mod providers;
mod screen;
mod state;
mod task_session;

use state::{AppSettings, AppState, OpenWindowInfo};
use std::sync::{atomic::Ordering, Arc};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, State,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

/// Positions the fixed 640x560 transparent overlay canvas centered at y = 8px.
/// We NEVER call set_size during morphs — zero Windows DWM resize lag!
fn anchor_fixed_island(app: &AppHandle) {
    let Some(win) = app.get_webview_window("island") else {
        return;
    };
    let width = 640.0;
    let height = 560.0;
    let _ = win.set_size(LogicalSize::new(width, height));
    if let Ok(Some(monitor)) = win.primary_monitor() {
        let scale = monitor.scale_factor();
        let screen_w = monitor.size().width as f64 / scale;
        let x = ((screen_w - width) / 2.0).max(0.0);
        let _ = win.set_position(LogicalPosition::new(x, 8.0));
    }
}

#[tauri::command]
fn set_interactive_bounds(state: State<'_, Arc<AppState>>, pill_w: f64, pill_h: f64, show_settings: bool) {
    let mut b = state.interactive_bounds.lock().unwrap();
    *b = (pill_w, pill_h, show_settings);
}

#[tauri::command]
fn set_click_through(app: AppHandle, ignore: bool) {
    if let Some(win) = app.get_webview_window("island") {
        let _ = win.set_ignore_cursor_events(ignore);
    }
}

#[tauri::command]
fn set_activatable(app: AppHandle, activatable: bool) {
    if let Some(win) = app.get_webview_window("island") {
        if let Ok(hwnd) = win.hwnd() {
            app_bridge::set_window_no_activate(hwnd.0 as isize, !activatable);
        }
        if activatable {
            let _ = win.set_ignore_cursor_events(false);
            let _ = win.set_focus();
        }
    }
}

#[tauri::command]
fn focus_island(app: AppHandle) {
    if let Some(win) = app.get_webview_window("island") {
        if let Ok(hwnd) = win.hwnd() {
            app_bridge::set_window_no_activate(hwnd.0 as isize, false);
        }
        let _ = win.set_ignore_cursor_events(false);
        let _ = win.set_focus();
    }
}

#[tauri::command]
fn get_settings(state: State<'_, Arc<AppState>>) -> AppSettings {
    state.settings.lock().unwrap().clone()
}

#[tauri::command]
fn save_settings(app: AppHandle, state: State<'_, Arc<AppState>>, settings: AppSettings) -> Result<(), String> {
    settings.save().map_err(|e| e.to_string())?;
    let prev_launch = {
        let mut guard = state.settings.lock().unwrap();
        let prev = guard.launch_on_startup;
        *guard = settings.clone();
        prev
    };
    if settings.launch_on_startup != prev_launch {
        let _ = app_bridge::set_launch_on_startup(settings.launch_on_startup);
    }
    let _ = app.emit("settings-updated", settings);
    Ok(())
}

#[tauri::command]
async fn test_connection(state: State<'_, Arc<AppState>>) -> Result<String, String> {
    let settings = state.settings.lock().unwrap().clone();
    Ok(providers::test_provider_connection(&state, &settings).await)
}

#[tauri::command]
fn list_open_windows() -> Vec<OpenWindowInfo> {
    app_bridge::list_open_windows()
}

#[tauri::command]
fn get_active_hotkey(state: State<'_, Arc<AppState>>) -> String {
    state.active_hotkey.lock().unwrap().clone()
}

#[tauri::command]
fn submit_command(app: AppHandle, state: State<'_, Arc<AppState>>, text: String) {
    let st = state.inner().clone();
    tauri::async_runtime::spawn(async move {
        agent_loop::run_task_session(app, st, text).await;
    });
}

#[tauri::command]
fn cancel_task(state: State<'_, Arc<AppState>>) {
    state.request_cancel();
}

#[tauri::command]
fn resolve_approval(state: State<'_, Arc<AppState>>, id: String, approved: bool) -> bool {
    state.resolve_approval(&id, approved)
}

#[tauri::command]
fn toggle_mic_paused(state: State<'_, Arc<AppState>>) -> bool {
    let next = !state.mic_paused.load(Ordering::SeqCst);
    state.mic_paused.store(next, Ordering::SeqCst);
    next
}

#[tauri::command]
fn list_mic_devices() -> Vec<String> {
    audio::list_input_devices()
}

#[tauri::command]
fn get_active_mic(state: State<'_, Arc<AppState>>) -> String {
    state.active_mic_name.lock().unwrap().clone()
}

#[tauri::command]
fn set_voice_listening(state: State<'_, Arc<AppState>>, active: bool) {
    state.voice_listening.store(active, Ordering::SeqCst);
}

#[tauri::command]
fn flush_voice_utterance(state: State<'_, Arc<AppState>>) {
    state.voice_force_flush.store(true, Ordering::SeqCst);
}

#[tauri::command]
fn open_settings_window(app: AppHandle) {
    let _ = app.emit("open-settings", ());
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt::try_init();
    let app_state = Arc::new(AppState::new());

    tauri::Builder::default()
        .manage(app_state.clone())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        let _ = app.emit("toggle-island", ());
                    }
                })
                .build(),
        )
        .setup(move |app| {
            let handle = app.handle().clone();

            // Fixed 640x560 transparent overlay canvas (ZERO resize jank)
            anchor_fixed_island(&handle);

            // Set WS_EX_NOACTIVATE + WDA_EXCLUDEFROMCAPTURE (zero focus steal, zero capture flicker!)
            if let Some(island) = app.get_webview_window("island") {
                if let Ok(hwnd) = island.hwnd() {
                    app_bridge::set_window_no_activate(hwnd.0 as isize, true);
                    app_bridge::exclude_window_from_capture(hwnd.0 as isize);
                }
            }

            // Full-screen click-through AI Companion Cursor overlay
            if let Some(reticle) = app.get_webview_window("reticle") {
                let _ = reticle.set_ignore_cursor_events(true);
                if let Ok(hwnd) = reticle.hwnd() {
                    app_bridge::exclude_window_from_capture(hwnd.0 as isize);
                }
                if let Ok(Some(monitor)) = reticle.primary_monitor() {
                    let scale = monitor.scale_factor();
                    let w = monitor.size().width as f64 / scale;
                    let h = monitor.size().height as f64 / scale;
                    let _ = reticle.set_size(LogicalSize::new(w, h));
                    let _ = reticle.set_position(LogicalPosition::new(0.0, 0.0));
                }
            }

            // Global Hotkey: Ctrl+Space with automatic Alt+Space fallback
            let ctrl_space = Shortcut::new(Some(Modifiers::CONTROL), Code::Space);
            let alt_space = Shortcut::new(Some(Modifiers::ALT), Code::Space);
            let mut active = "Unregistered".to_string();
            if handle.global_shortcut().register(ctrl_space).is_ok() {
                active = "Ctrl+Space".to_string();
            } else if handle.global_shortcut().register(alt_space).is_ok() {
                active = "Alt+Space".to_string();
            }
            *app_state.active_hotkey.lock().unwrap() = active;

            // System Tray Menu
            let toggle_i = MenuItem::with_id(app, "toggle", "Toggle Island", true, None::<&str>)?;
            let mic_i = MenuItem::with_id(app, "mic", "Pause / Resume Mic", true, None::<&str>)?;
            let settings_i = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&toggle_i, &mic_i, &settings_i, &quit_i])?;

            let st_for_tray = app_state.clone();
            let _tray = TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .menu(&menu)
                .tooltip("Opensky Island")
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "toggle" => {
                        let _ = app.emit("toggle-island", ());
                    }
                    "mic" => {
                        let paused = !st_for_tray.mic_paused.load(Ordering::SeqCst);
                        st_for_tray.mic_paused.store(paused, Ordering::SeqCst);
                        let _ = app.emit("mic-paused", paused);
                    }
                    "settings" => {
                        let _ = app.emit("open-settings", ());
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let _ = tray.app_handle().emit("toggle-island", ());
                    }
                })
                .build(app)?;

            // Start cpal live audio level & adaptive VAD monitor
            audio::start_audio_monitor(handle.clone(), app_state.clone());

            // Start Freefall Double-Esc Emergency Kill Switch
            hotkey_guard::start_esc_kill_switch(handle.clone(), app_state.clone());

            // Start 40ms per-pixel click-through hit-tester for the fixed 640x560 overlay
            #[cfg(target_os = "windows")]
            {
                let hit_app = handle.clone();
                let hit_state = app_state.clone();
                std::thread::spawn(move || {
                    use windows_sys::Win32::Foundation::POINT;
                    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
                    let mut last_ignore: Option<bool> = None;
                    loop {
                        if let Some(win) = hit_app.get_webview_window("island") {
                            let mut pt = POINT { x: 0, y: 0 };
                            let ok = unsafe { GetCursorPos(&mut pt) != 0 };
                            if ok {
                                if let (Ok(pos), Ok(scale)) = (win.outer_position(), win.scale_factor()) {
                                    let (pill_w, pill_h, show_settings) = *hit_state.interactive_bounds.lock().unwrap();
                                    let lx = (pt.x - pos.x) as f64 / scale;
                                    let ly = (pt.y - pos.y) as f64 / scale;
                                    let pad = 12.0;
                                    let center_x = 320.0;
                                    let in_pill = lx >= (center_x - pill_w / 2.0 - pad)
                                        && lx <= (center_x + pill_w / 2.0 + pad)
                                        && ly >= 0.0
                                        && ly <= (pill_h + pad + 4.0);
                                    let in_settings = show_settings
                                        && lx >= (center_x - 210.0 - pad)
                                        && lx <= (center_x + 210.0 + pad)
                                        && ly >= (pill_h + 4.0)
                                        && ly <= (pill_h + 464.0).min(560.0);
                                    let ignore = !(in_pill || in_settings);
                                    if last_ignore != Some(ignore) {
                                        last_ignore = Some(ignore);
                                        let _ = win.set_ignore_cursor_events(ignore);
                                    }
                                }
                            }
                        }
                        std::thread::sleep(std::time::Duration::from_millis(40));
                    }
                });
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            set_click_through,
            set_interactive_bounds,
            set_activatable,
            focus_island,
            get_settings,
            save_settings,
            test_connection,
            list_open_windows,
            get_active_hotkey,
            submit_command,
            cancel_task,
            resolve_approval,
            toggle_mic_paused,
            list_mic_devices,
            get_active_mic,
            set_voice_listening,
            flush_voice_utterance,
            open_settings_window,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Opensky Island");
}
