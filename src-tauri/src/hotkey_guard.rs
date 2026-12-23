use crate::executor::hide_reticle;
use crate::state::AppState;
use std::sync::{atomic::Ordering, Arc};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};

/// Background monitor implementing Freefall & Opensky's Emergency Kill Switch:
/// - Single `Esc` press while working: cancels current task cleanly.
/// - Double `Esc` tap within 800ms: HARD emergency stop — aborts everything,
///   hides AI Companion Cursor, and collapses the Dynamic Island.
pub fn start_esc_kill_switch(app: AppHandle, state: Arc<AppState>) {
    #[cfg(target_os = "windows")]
    std::thread::spawn(move || {
        let mut was_down = false;
        let mut last_tap: Option<Instant> = None;

        loop {
            let down = unsafe { (GetAsyncKeyState(VK_ESCAPE as i32) as u16 & 0x8000) != 0 };
            if down && !was_down {
                let now = Instant::now();
                let is_double = last_tap
                    .map(|prev| now.duration_since(prev) <= Duration::from_millis(800))
                    .unwrap_or(false);

                if is_double {
                    last_tap = None;
                    state.request_cancel();
                    state.running.store(false, Ordering::SeqCst);
                    hide_reticle(&app);
                    let _ = app.emit("emergency-stop", ());
                    let _ = app.emit(
                        "agent-phase",
                        serde_json::json!({
                            "phase": "idle",
                            "message": "Emergency stop (Esc × 2)"
                        }),
                    );
                } else {
                    last_tap = Some(now);
                    if state.running.load(Ordering::SeqCst) {
                        state.request_cancel();
                        hide_reticle(&app);
                        let _ = app.emit(
                            "agent-phase",
                            serde_json::json!({
                                "phase": "idle",
                                "message": "Paused (Esc)"
                            }),
                        );
                    }
                }
            }
            was_down = down;
            std::thread::sleep(Duration::from_millis(28));
        }
    });
}
