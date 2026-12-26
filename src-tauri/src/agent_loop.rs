use crate::app_bridge::{
    close_window_by_query, focus_window_by_query, focus_window_hwnd, list_open_windows,
    open_pdf_viewer, run_blender_script, save_screenshot_png, set_window_state, snap_window,
};
use crate::executor::{
    execute_chord, execute_click, execute_fast_command, execute_script, execute_scroll,
    execute_type, hide_reticle, needs_approval, open_target, show_companion_cursor, AgentStep,
};
use crate::fast_lane::parse_fast_commands;
use crate::providers::query_next_action;
use crate::screen::{capture_primary_screen, frame_diff, grid_point};
use crate::state::{now_ms, AppState, ExecutionMode, LogEntry, LogStatus, PendingApproval};
use crate::task_session::{TaskSession, TaskStatus, Turn};
use std::sync::{atomic::Ordering, Arc};
use tauri::{AppHandle, Emitter};
use tokio::sync::oneshot;
use uuid::Uuid;

fn emit_log(app: &AppHandle, status: LogStatus, title: impl Into<String>, detail: impl Into<String>) {
    let _ = app.emit(
        "agent-log",
        LogEntry {
            id: Uuid::new_v4().to_string(),
            status,
            title: title.into(),
            detail: detail.into(),
            timestamp_ms: now_ms(),
        },
    );
}

fn emit_phase(app: &AppHandle, phase: &str, message: &str) {
    let _ = app.emit(
        "agent-phase",
        serde_json::json!({ "phase": phase, "message": message }),
    );
}

fn append_trace(line: &str) {
    if let Some(base) = dirs::config_dir() {
        let dir = base.join("opensky-island");
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("agent.log");
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
            use std::io::Write;
            let _ = writeln!(f, "[{}] {}", now_ms(), line);
        }
    }
}

/// Freefall's exact atomic `Observe -> Think -> Act -> Settle & Verify` loop
/// with strict `TaskSession` isolation, frame reuse, and millisecond tracing.
pub async fn run_task_session(app: AppHandle, state: Arc<AppState>, goal: String) {
    let trimmed = goal.trim().to_string();
    if trimmed.is_empty() {
        return;
    }

    // HARD RESET RULE: abort any previous TaskSession before creating a fresh one.
    state.request_cancel();
    if state.running.swap(true, Ordering::SeqCst) {
        tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    }
    state.cancel_flag.store(false, Ordering::SeqCst);

    // Jiwa-style Context Memory quick commands ("last command", "previous app", "resume task")
    let low_cmd = trimmed.to_lowercase();
    let trimmed = if matches!(low_cmd.as_str(), "resume task" | "resume plan" | "baaki kaam karo" | "continue task") {
        let mem = state.memory.lock().unwrap();
        if let Some(goal) = mem.incomplete_goal.clone() {
            let rem = mem.incomplete_remaining.clone().unwrap_or_default();
            if rem.is_empty() {
                goal
            } else {
                format!("Resume and finish: {} (Still remaining: {})", goal, rem)
            }
        } else {
            trimmed
        }
    } else if matches!(low_cmd.as_str(), "last command" | "what did i ask" | "pichli command") {
        let msg = state.memory.lock().unwrap().last_command.clone()
            .map(|c| format!("Last command: \"{}\"", c))
            .unwrap_or_else(|| "No previous command remembered yet.".to_string());
        emit_log(&app, LogStatus::Done, "Memory", msg.clone());
        emit_phase(&app, "done", &msg);
        state.running.store(false, Ordering::SeqCst);
        return;
    } else if matches!(low_cmd.as_str(), "previous app" | "open previous app" | "wahi app kholo") {
        if let Some(app_name) = state.memory.lock().unwrap().last_app.clone() {
            format!("focus {}", app_name)
        } else {
            trimmed
        }
    } else {
        trimmed
    };
    state.memory.lock().unwrap().record_command(&trimmed);

    // Fresh isolated TaskSession with milestone & remaining-goal tracking
    let mut session = TaskSession::new(trimmed.clone());
    let settings = state.settings.lock().unwrap().clone();

    emit_log(
        &app,
        LogStatus::Info,
        format!("New Task · {}", &session.task_id.to_string()[..8]),
        trimmed.clone(),
    );

    // Tier 1 Deterministic Fast-Lane ONLY for instant single/chained control commands
    // (scroll, volume, media, close/switch window). Multi-step app actions like
    // "open whatsapp and call Mom" go through the visible AI Companion Cursor loop!
    let low = trimmed.to_lowercase();
    let is_multi_step = low.contains(" and ")
        && (low.contains("call")
            || low.contains("message")
            || low.contains("send")
            || low.contains("play")
            || low.contains("create")
            || low.contains("make")
            || low.contains("edit")
            || low.contains("search")
            || low.contains("open ")
            || low.contains("go to")
            || low.contains("type "));
    let fast_cmds = if is_multi_step {
        Vec::new()
    } else {
        parse_fast_commands(&trimmed)
    };
    if !fast_cmds.is_empty() {
        if settings.dry_run {
            emit_log(&app, LogStatus::Info, "Dry-Run", format!("Would run: {:?}", fast_cmds));
            emit_phase(&app, "done", "Dry-Run preview complete.");
        } else {
            let t0 = std::time::Instant::now();
            let mut msgs = Vec::new();
            let mut failed = None;
            for fc in &fast_cmds {
                match execute_fast_command(fc) {
                    Ok(msg) => msgs.push(msg),
                    Err(e) => {
                        failed = Some(e.to_string());
                        break;
                    }
                }
            }
            if let Some(err) = failed {
                emit_log(&app, LogStatus::Error, "Fast Lane Failed", err.clone());
                emit_phase(&app, "error", &err);
            } else {
                let summary = msgs.join(" · ");
                emit_log(&app, LogStatus::FastLane, format!("Fast Lane · {}ms", t0.elapsed().as_millis()), summary.clone());
                emit_phase(&app, "done", &summary);
            }
        }
        session.status = TaskStatus::Completed;
        state.running.store(false, Ordering::SeqCst);
        return;
    }

    // Background Window Mode (Freefall)
    if let Some(hwnd) = settings.background_hwnd {
        if !settings.dry_run {
            focus_window_hwnd(hwnd);
        }
    }

    let need_ollama_frame = settings.execution_mode != ExecutionMode::Online;
    let mut cached_frame: Option<crate::screen::ScreenFrame> = None;
    const MAX_STEPS: u8 = 30;
    for step_num in 1..=MAX_STEPS {
        if state.is_cancelled() {
            session.status = TaskStatus::Aborted;
            emit_phase(&app, "idle", "Paused");
            break;
        }
        session.step_count = step_num;

        // 1. OBSERVE IN PARALLEL (`tokio::join!`): reuse verified post-action frame when available!
        emit_phase(&app, "thinking", &format!("Observing (step {}/{})…", step_num, MAX_STEPS));
        let t_obs = std::time::Instant::now();
        let (frame, open_windows) = if let Some(prev) = cached_frame.take() {
            let wins = tokio::task::spawn_blocking(list_open_windows)
                .await
                .unwrap_or_default();
            (prev, wins)
        } else {
            let (frame_res, open_windows) = tokio::join!(
                capture_primary_screen(&app, true, need_ollama_frame),
                tokio::task::spawn_blocking(list_open_windows)
            );
            let f = match frame_res {
                Ok(f) => f,
                Err(e) => {
                    session.status = TaskStatus::Failed;
                    emit_log(&app, LogStatus::Error, "Capture Failed", e.to_string());
                    emit_phase(&app, "error", &e.to_string());
                    break;
                }
            };
            (f, open_windows.unwrap_or_default())
        };
        let obs_ms = t_obs.elapsed().as_millis();
        let open_windows_json = serde_json::to_string(&open_windows).unwrap_or_default();
        let prev_win_count = open_windows.len();
        let prev_fg_title = frame.active_window_title.clone();

        // 2. THINK: ONLY this TaskSession's goal + live window list + last 3 turns + fresh screenshot
        let recent = session.recent_turns_text();
        let t_llm = std::time::Instant::now();
        let (act, used_model) = match query_next_action(
            &state,
            &settings,
            &session.goal,
            &frame.active_window_title,
            &open_windows_json,
            &recent,
            &frame.jpeg_base64,
            &frame.ollama_jpeg_base64,
            &frame.data_url,
        )
        .await
        {
            Ok(p) => p,
            Err(e) => {
                session.status = TaskStatus::Failed;
                append_trace(&format!("step={} FAIL {}", step_num, e));
                emit_log(&app, LogStatus::Error, "Model Error", e.to_string());
                emit_phase(&app, "error", &e.to_string());
                break;
            }
        };
        let llm_ms = t_llm.elapsed().as_millis();
        append_trace(&format!(
            "task={} step={} obs={}ms llm={}ms model=\"{}\" act={} xy=({:?},{:?})",
            &session.task_id.to_string()[..8],
            step_num,
            obs_ms,
            llm_ms,
            used_model,
            act.action,
            act.x,
            act.y
        ));
        *state.last_model_used.lock().unwrap() = used_model.clone();

        if state.is_cancelled() {
            session.status = TaskStatus::Aborted;
            break;
        }

        // Emit thought + remaining milestone + failover badge for Dynamic Island
        session.update_remaining(act.remaining.as_deref());
        let thought = if act.thought.trim().is_empty() {
            act.action.clone()
        } else {
            act.thought.trim().to_string()
        };
        if used_model.starts_with("Switched to Local Ollama") {
            emit_phase(&app, "thinking", &used_model);
        }
        emit_log(
            &app,
            LogStatus::Thinking,
            format!("Step {} · {}", step_num, used_model),
            if !session.remaining_goal.is_empty() && session.remaining_goal != session.goal && act.action != "done" {
                format!("{} · Next: {}", thought, session.remaining_goal)
            } else {
                thought.clone()
            },
        );

        // Done?
        if act.action == "done" {
            let reply = act.text.clone().unwrap_or_else(|| "Done.".to_string());
            session.status = TaskStatus::Completed;
            state.memory.lock().unwrap().clear_incomplete();
            emit_log(&app, LogStatus::Done, "Completed", reply.clone());
            emit_phase(&app, "done", &reply);
            break;
        }

        // Smart loop guard: ONLY aborts after repeated identical NO-OP actions (or 5 unchanged screens).
        // Legitimate long workflows, repeated scrolls, aim refinements (>8px), and UI-changing clicks continue!
        if session.should_abort_loop(&act.action, act.x, act.y, act.text.as_deref()) {
            session.status = TaskStatus::Aborted;
            emit_log(
                &app,
                LogStatus::Info,
                "Repeat Guard",
                "Paused after repeated actions caused no screen change.",
            );
            emit_phase(&app, "done", "Paused — action had no effect after retries.");
            break;
        }
        let is_noop_retry = session.is_noop_retry(&act.action, act.x, act.y, act.text.as_deref());

        let screen_pos = match (act.x, act.y) {
            (Some(nx), Some(ny)) => Some(grid_point(
                frame.origin_x,
                frame.origin_y,
                frame.width,
                frame.height,
                nx,
                ny,
            )),
            _ => None,
        };

        // Dry-Run Preview Mode (Freefall)
        if settings.dry_run {
            if let Some((sx, sy)) = screen_pos {
                if settings.companion_cursor {
                    show_companion_cursor(
                        &app,
                        sx,
                        sy,
                        &format!("Dry-Run · {}", thought),
                        &settings.cursor_color,
                        true,
                        true,
                    )
                    .await;
                }
            }
            emit_log(&app, LogStatus::Info, "Dry-Run", format!("Would execute {}", act.action));
            emit_phase(&app, "done", "Dry-Run preview complete.");
            session.status = TaskStatus::Completed;
            break;
        }

        // Safety Gate
        let step_view = AgentStep {
            action: if act.action == "hotkey" { "press".to_string() } else if act.action == "blender_bpy" || act.action == "create_pdf" { "run_script".to_string() } else { act.action.clone() },
            x: act.x,
            y: act.y,
            dy: act.dy,
            text: act.text.clone(),
            effect: Some(thought.clone()),
        };
        if let Some(reason) = needs_approval(&step_view, settings.review_mode) {
            let approval_id = Uuid::new_v4().to_string();
            let (tx, rx) = oneshot::channel::<bool>();
            state.pending_approvals.lock().unwrap().insert(approval_id.clone(), tx);

            emit_log(&app, LogStatus::Approval, "Approval Required", thought.clone());
            emit_phase(&app, "approval", &thought);
            let _ = app.emit(
                "approval-request",
                PendingApproval {
                    id: approval_id,
                    action: act.action.clone(),
                    summary: thought.clone(),
                    risk_reason: reason,
                    x: screen_pos.map(|p| p.0),
                    y: screen_pos.map(|p| p.1),
                },
            );
            let approved = rx.await.unwrap_or(false);
            if !approved || state.is_cancelled() {
                session.status = TaskStatus::Aborted;
                emit_log(&app, LogStatus::Info, "Denied", "Action skipped by user.");
                emit_phase(&app, "idle", "Action denied");
                break;
            }
        }

        // 3. ACT: Show AI Companion Cursor on EVERY interactive step & execute single action
        emit_phase(&app, "acting", &thought);
        let default_cursor = (
            frame.origin_x + (frame.width as i32) / 2,
            frame.origin_y + (frame.height as i32) / 2,
        );
        let exec_res: anyhow::Result<String> = match act.action.as_str() {
            "focus_window" => {
                let q = act.text.as_deref().unwrap_or("");
                if settings.companion_cursor {
                    show_companion_cursor(
                        &app,
                        default_cursor.0,
                        default_cursor.1,
                        &format!("Switching to {}", q),
                        &settings.cursor_color,
                        false,
                        false,
                    )
                    .await;
                }
                let r = focus_window_by_query(q);
                if r.is_ok() {
                    state.memory.lock().unwrap().record_app(q);
                }
                r
            }
            "close_window" => close_window_by_query(act.text.as_deref().unwrap_or("")),
            "snap_left" => snap_window(act.text.as_deref().unwrap_or("active"), "left"),
            "snap_right" => snap_window(act.text.as_deref().unwrap_or("active"), "right"),
            "minimize_window" => set_window_state(act.text.as_deref().unwrap_or("active"), false),
            "maximize_window" => set_window_state(act.text.as_deref().unwrap_or("active"), true),
            "save_screenshot" => save_screenshot_png(),
            "click" | "double_click" | "right_click" => {
                let (sx, sy) = screen_pos.unwrap_or(default_cursor);
                if settings.companion_cursor {
                    show_companion_cursor(&app, sx, sy, &thought, &settings.cursor_color, false, true).await;
                }
                let btn = if act.action == "right_click" { "right" } else { "left" };
                execute_click(sx, sy, btn, act.action == "double_click")
                    .map(|_| format!("{} at ({}, {})", act.action, sx, sy))
            }
            "type" => {
                let txt = act.text.as_deref().unwrap_or("");
                if settings.companion_cursor {
                    let (sx, sy) = screen_pos.unwrap_or((
                        frame.origin_x + (frame.width as i32) / 2,
                        frame.origin_y + (frame.height as i32) / 2 + 80,
                    ));
                    show_companion_cursor(
                        &app,
                        sx,
                        sy,
                        &format!("Typing \"{}\"", txt.chars().take(28).collect::<String>()),
                        &settings.cursor_color,
                        false,
                        false,
                    )
                    .await;
                }
                let r = execute_type(txt);
                if r.is_ok() {
                    if let Some(key) = act.then_press.as_deref().filter(|s| !s.trim().is_empty()) {
                        std::thread::sleep(std::time::Duration::from_millis(80));
                        let _ = execute_chord(key);
                        Ok(format!("Typed {} chars + pressed {}", txt.len(), key))
                    } else {
                        Ok(format!("Typed {} chars", txt.len()))
                    }
                } else {
                    r.map(|_| String::new())
                }
            }
            "hotkey" | "press" => {
                let chord = act.text.as_deref().unwrap_or("");
                if settings.companion_cursor {
                    let (sx, sy) = if chord.eq_ignore_ascii_case("win") {
                        (frame.origin_x + (frame.width as i32) / 2, frame.origin_y + frame.height as i32 - 36)
                    } else {
                        default_cursor
                    };
                    show_companion_cursor(
                        &app,
                        sx,
                        sy,
                        &format!("Key: {}", chord),
                        &settings.cursor_color,
                        false,
                        chord.eq_ignore_ascii_case("win"),
                    )
                    .await;
                }
                execute_chord(chord).map(|_| format!("Pressed {}", chord))
            }
            "scroll" => {
                let dy = act.dy.unwrap_or(480);
                if settings.companion_cursor {
                    show_companion_cursor(
                        &app,
                        default_cursor.0,
                        default_cursor.1,
                        if dy > 0 { "Scrolling down" } else { "Scrolling up" },
                        &settings.cursor_color,
                        false,
                        false,
                    )
                    .await;
                }
                execute_scroll(dy).map(|_| format!("Scrolled {}", dy))
            }
            "launch_app" | "open" => {
                let target = act.text.as_deref().unwrap_or("");
                if settings.companion_cursor {
                    show_companion_cursor(
                        &app,
                        default_cursor.0,
                        default_cursor.1,
                        &format!("Opening {}", target),
                        &settings.cursor_color,
                        false,
                        false,
                    )
                    .await;
                }
                let res = open_target(target).map(|_| format!("Opened {}", target));
                if res.is_ok() {
                    tokio::time::sleep(std::time::Duration::from_millis(650)).await;
                }
                res
            }
            "blender_bpy" => {
                if !settings.app_tools_enabled {
                    Err(anyhow::anyhow!("App Tool Integrations disabled in Settings."))
                } else {
                    run_blender_script(act.text.as_deref().unwrap_or(""))
                }
            }
            "create_pdf" => {
                if !settings.app_tools_enabled {
                    Err(anyhow::anyhow!("App Tool Integrations disabled in Settings."))
                } else {
                    let code = act.text.as_deref().unwrap_or("");
                    match execute_script(&format!("python:{}", code)) {
                        Ok(out) => {
                            if let Some(pdf_line) = out.lines().rev().find(|l| l.trim().to_lowercase().ends_with(".pdf")) {
                                let _ = open_pdf_viewer(pdf_line.trim());
                            }
                            Ok(out)
                        }
                        Err(e) => Err(e),
                    }
                }
            }
            "wait" => {
                tokio::time::sleep(std::time::Duration::from_millis(600)).await;
                Ok("Waited 600ms".to_string())
            }
            other => Err(anyhow::anyhow!("Unknown action: {}", other)),
        };

        let mut feedback = match exec_res {
            Ok(detail) => {
                emit_log(&app, LogStatus::Acting, act.action.clone(), detail.clone());
                detail
            }
            Err(e) => {
                emit_log(&app, LogStatus::Error, "Action Error", e.to_string());
                format!("ERROR: {}", e)
            }
        };

        // 4. SETTLE & REAL VERIFY (allow Electron/UWP apps like WhatsApp/Acrobat/Chrome time to paint)
        let settle_ms = match act.action.as_str() {
            "hotkey" if act.text.as_deref().map(|k| k.eq_ignore_ascii_case("win")).unwrap_or(false) => 480,
            "type" if act.then_press.is_some() => 480,
            "click" | "double_click" | "right_click" => 320,
            "scroll" => 260,
            _ => 220,
        };
        tokio::time::sleep(std::time::Duration::from_millis(settle_ms)).await;
        let mut screen_changed = true;
        if act.action == "focus_window" || act.action == "close_window" {
            let after_wins = tokio::task::spawn_blocking(list_open_windows)
                .await
                .unwrap_or_default();
            let fg_now = after_wins
                .iter()
                .find(|w| w.is_foreground)
                .map(|w| w.title.clone())
                .unwrap_or_default();
            screen_changed = after_wins.len() != prev_win_count || fg_now != prev_fg_title;
            emit_log(
                &app,
                LogStatus::Verified,
                if screen_changed { "Verified (Win32)" } else { "No Window Change" },
                format!("Foreground: {} · Open: {}", fg_now, after_wins.len()),
            );
        } else if act.action.contains("click") || act.action == "scroll" {
            if let Ok(after) = capture_primary_screen(&app, true, need_ollama_frame).await {
                let diff = frame_diff(&frame.thumb, &after.thumb);
                if diff < 1.2 {
                    screen_changed = false;
                    feedback = if is_noop_retry {
                        format!(
                            "STOP: Your previous {} at ({}, {}) produced NO UI change twice. Do NOT repeat ({}, {}) again — try double_click, a keyboard shortcut, scrolling, or a different control.",
                            act.action,
                            act.x.unwrap_or(0),
                            act.y.unwrap_or(0),
                            act.x.unwrap_or(0),
                            act.y.unwrap_or(0)
                        )
                    } else {
                        format!(
                            "Previous {} at ({}, {}) produced no UI change (delta {:.1}) — re-evaluate target or try double_click.",
                            act.action,
                            act.x.unwrap_or(0),
                            act.y.unwrap_or(0),
                            diff
                        )
                    };
                    emit_log(&app, LogStatus::Verified, "No UI Change", feedback.clone());
                } else {
                    screen_changed = true;
                    emit_log(&app, LogStatus::Verified, "Verified", format!("Screen delta: {:.1}", diff));
                }
                // Reuse this verified frame as the NEXT turn's observation (saves ~95ms!)
                cached_frame = Some(after);
            }
        }

        session.record_turn(Turn {
            step: step_num,
            thought,
            action: act.action,
            x: act.x,
            y: act.y,
            text: act.text,
            feedback,
            screen_changed,
        });
    }

    // Save incomplete task for Jiwa-style "resume task" / "baaki kaam karo"
    if !matches!(session.status, TaskStatus::Completed) && !session.remaining_goal.trim().is_empty() {
        state.memory.lock().unwrap().record_incomplete(&session.goal, &session.remaining_goal);
    }

    // HARD CLEANUP: destroy session state & hide companion cursor
    drop(session);
    tokio::time::sleep(std::time::Duration::from_millis(180)).await;
    hide_reticle(&app);
    state.running.store(false, Ordering::SeqCst);
}
