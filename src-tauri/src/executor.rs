use crate::app_bridge::{
    close_window_by_query, find_executable, focus_window_by_query, open_pdf_viewer,
    run_blender_script, save_screenshot_png, set_clipboard_text, set_window_state,
    shell_execute_open, snap_window,
};
use crate::fast_lane::FastCommand;
use crate::state::{ReticleEvent, ReviewMode};
use enigo::{
    Axis, Button, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings as EnigoSettings,
};
use serde::{Deserialize, Serialize};
use std::process::Command;
use tauri::{AppHandle, Emitter, Manager};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentStep {
    pub action: String,
    #[serde(default)]
    pub x: Option<i32>,
    #[serde(default)]
    pub y: Option<i32>,
    #[serde(default)]
    pub dy: Option<i32>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub effect: Option<String>,
}

/// Multi-layer safety gate matching Opensky & Freefall risk classification.
pub fn needs_approval(step: &AgentStep, mode: ReviewMode) -> Option<String> {
    if mode == ReviewMode::Never {
        return None;
    }
    if mode == ReviewMode::All {
        if matches!(step.action.as_str(), "wait" | "scroll") {
            return None;
        }
        return Some(format!("Confirm action: {}", step.action));
    }

    if step.action == "run_script" {
        return Some("Execute AI-generated script (Blender / Python / PowerShell)".to_string());
    }

    let effect = step.effect.as_deref().unwrap_or("").to_lowercase();
    let text = step.text.as_deref().unwrap_or("").to_lowercase();

    for keyword in [
        "send", "delete", "remove", "trash", "purchase", "buy", "pay", "checkout", "transfer",
        "rm ", "del ", "format", "shutdown", "uninstall", "post", "publish", "submit", "remove-item",
    ] {
        if effect.contains(keyword) || text.contains(keyword) {
            return Some(format!("Sensitive action detected ('{}')", keyword.trim()));
        }
    }

    if step.action == "press" {
        let lower = text.trim();
        let safe_chords = [
            "tab", "shift+tab", "escape", "left", "right", "up", "down", "home", "end",
            "pageup", "pagedown", "win", "meta", "enter", "backspace", "space",
            "ctrl+l", "ctrl+f", "ctrl+t", "ctrl+a", "ctrl+c", "ctrl+v", "ctrl+r",
            "ctrl+w", "ctrl+z", "ctrl+s", "ctrl+n", "ctrl+o", "ctrl+p", "ctrl+k",
            "ctrl+shift+t", "ctrl+shift+n", "alt+left", "alt+right", "meta+d",
        ];
        if !safe_chords.contains(&lower) {
            return Some(format!("Non-whitelisted shortcut: {}", lower));
        }
    }

    None
}

/// Smoothly glides the animated AI Companion Cursor to `(x, y)` with a floating intent pill.
pub async fn show_companion_cursor(
    app: &AppHandle,
    x: i32,
    y: i32,
    label: &str,
    color: &str,
    dry_run: bool,
    click_pulse: bool,
) {
    if let Some(win) = app.get_webview_window("reticle") {
        let _ = win.set_ignore_cursor_events(true);
        let _ = win.show();
    }
    let _ = app.emit(
        "show-reticle",
        ReticleEvent {
            x,
            y,
            label: label.to_string(),
            color: color.to_string(),
            dry_run,
            click_pulse,
            box_w: if click_pulse { Some(64) } else { None },
            box_h: if click_pulse { Some(34) } else { None },
            id: Uuid::new_v4().to_string(),
        },
    );
    tokio::time::sleep(std::time::Duration::from_millis(if dry_run { 600 } else { 90 })).await;
}

pub fn hide_reticle(app: &AppHandle) {
    let _ = app.emit("hide-reticle", ());
}

fn parse_key(token: &str) -> Option<Key> {
    match token.trim().to_lowercase().as_str() {
        "ctrl" | "control" | "primary" => Some(Key::Control),
        "alt" | "option" => Some(Key::Alt),
        "shift" => Some(Key::Shift),
        "meta" | "win" | "windows" | "super" => Some(Key::Meta),
        "enter" | "return" => Some(Key::Return),
        "escape" | "esc" => Some(Key::Escape),
        "tab" => Some(Key::Tab),
        "space" | "spacebar" => Some(Key::Space),
        "backspace" => Some(Key::Backspace),
        "delete" | "del" => Some(Key::Delete),
        "home" => Some(Key::Home),
        "end" => Some(Key::End),
        "up" => Some(Key::UpArrow),
        "down" => Some(Key::DownArrow),
        "left" => Some(Key::LeftArrow),
        "right" => Some(Key::RightArrow),
        "pageup" => Some(Key::PageUp),
        "pagedown" => Some(Key::PageDown),
        "volumeup" => Some(Key::VolumeUp),
        "volumedown" => Some(Key::VolumeDown),
        "volumemute" => Some(Key::VolumeMute),
        "mediaplaypause" | "playpause" => Some(Key::MediaPlayPause),
        "medianext" | "nexttrack" => Some(Key::MediaNextTrack),
        "mediaprev" | "prevtrack" => Some(Key::MediaPrevTrack),
        s if s.len() == 1 => s.chars().next().map(Key::Unicode),
        _ => None,
    }
}

pub fn execute_chord(chord: &str) -> anyhow::Result<()> {
    let lower = chord.trim().to_lowercase();
    // Explicitly kill fake Alt+Tab / Alt+F4 simulations — use Win32 APIs instead.
    if lower == "alt+tab" || lower == "alt+f4" {
        anyhow::bail!("Blocked simulated '{}' — use native focus_window / close_window Win32 APIs.", lower);
    }
    let mut enigo = Enigo::new(&EnigoSettings::default())?;
    let parts: Vec<&str> = chord.split('+').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        return Ok(());
    }
    let mut modifiers = Vec::new();
    let main_token = parts[parts.len() - 1];
    for m in &parts[..parts.len() - 1] {
        if let Some(key) = parse_key(m) {
            enigo.key(key, Direction::Press)?;
            modifiers.push(key);
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(15));
    if let Some(main_key) = parse_key(main_token) {
        enigo.key(main_key, Direction::Click)?;
    }
    std::thread::sleep(std::time::Duration::from_millis(15));
    for m in modifiers.into_iter().rev() {
        let _ = enigo.key(m, Direction::Release);
    }
    Ok(())
}

/// Fast clipboard paste via `arboard` + `Ctrl+V` with 15ms key delays.
pub fn execute_type(text: &str) -> anyhow::Result<()> {
    if set_clipboard_text(text).is_ok() {
        std::thread::sleep(std::time::Duration::from_millis(15));
        return execute_chord("ctrl+v");
    }
    let mut enigo = Enigo::new(&EnigoSettings::default())?;
    enigo.text(text)?;
    Ok(())
}

pub fn execute_scroll(dy: i32) -> anyhow::Result<()> {
    let mut enigo = Enigo::new(&EnigoSettings::default())?;
    let notches = (dy / 120).clamp(-12, 12);
    let notches = if notches == 0 { dy.signum() * 3 } else { notches };
    enigo.scroll(notches, Axis::Vertical)?;
    Ok(())
}

pub fn execute_click(x: i32, y: i32, button: &str, double: bool) -> anyhow::Result<()> {
    let mut enigo = Enigo::new(&EnigoSettings::default())?;
    enigo.move_mouse(x, y, Coordinate::Abs)?;
    std::thread::sleep(std::time::Duration::from_millis(18));
    let btn = match button {
        "right" => Button::Right,
        "middle" => Button::Middle,
        _ => Button::Left,
    };
    enigo.button(btn, Direction::Click)?;
    if double {
        std::thread::sleep(std::time::Duration::from_millis(55));
        enigo.button(btn, Direction::Click)?;
    }
    Ok(())
}

pub fn open_target(target: &str) -> anyhow::Result<()> {
    let clean = target.trim().to_lowercase();
    if let Some(exe) = find_executable(&clean) {
        Command::new(exe).spawn()?;
        return Ok(());
    }
    if clean.ends_with(".pdf") {
        let _ = open_pdf_viewer(target.trim())?;
        return Ok(());
    }

    let launch_uri = match clean.as_str() {
        "calculator" => "calc.exe".to_string(),
        "notes" | "notepad" => "notepad.exe".to_string(),
        "files" => "explorer.exe".to_string(),
        "browser" | "google" => "https://www.google.com".to_string(),
        "youtube" => "https://www.youtube.com".to_string(),
        "github" => "https://github.com".to_string(),
        "settings" => "ms-settings:".to_string(),
        "calendar" => "outlookcal:".to_string(),
        "mail" => "mailto:".to_string(),
        "camera" => "microsoft.windows.camera:".to_string(),
        "spotify" | "music" => "spotify:".to_string(),
        "chrome" => "chrome".to_string(),
        "edge" => "msedge".to_string(),
        "vscode" => "code".to_string(),
        "terminal" => "wt.exe".to_string(),
        "blender" => "blender".to_string(),
        "slack" => "slack:".to_string(),
        "discord" => "discord:".to_string(),
        "whatsapp" => "whatsapp:".to_string(),
        "desktop" => dirs::desktop_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| "explorer.exe".to_string()),
        "downloads" => dirs::download_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| "explorer.exe".to_string()),
        "documents" => dirs::document_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| "explorer.exe".to_string()),
        "pictures" => dirs::picture_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| "explorer.exe".to_string()),
        "videos" => dirs::video_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| "explorer.exe".to_string()),
        other => other.to_string(),
    };

    shell_execute_open(&launch_uri)?;
    Ok(())
}

/// Runs AI-generated scripts with dedicated Blender live bridge & PDF/Python/PowerShell support.
pub fn execute_script(raw: &str) -> anyhow::Result<String> {
    let trimmed = raw.trim();
    if let Some(code) = trimmed.strip_prefix("blender:") {
        return run_blender_script(code.trim());
    }
    if trimmed.contains("import bpy") {
        return run_blender_script(trimmed);
    }

    let (is_python, code) = if let Some(rest) = trimmed.strip_prefix("python:") {
        (true, rest.trim())
    } else if let Some(rest) = trimmed.strip_prefix("powershell:") {
        (false, rest.trim())
    } else if trimmed.contains("import reportlab") || trimmed.contains("from fpdf") {
        (true, trimmed)
    } else {
        (false, trimmed)
    };

    let tmp_dir = std::env::temp_dir().join("opensky-island");
    let _ = std::fs::create_dir_all(&tmp_dir);
    let id = Uuid::new_v4().to_string();

    #[cfg(target_os = "windows")]
    use std::os::windows::process::CommandExt;
    #[cfg(target_os = "windows")]
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let output = if is_python {
        let script_path = tmp_dir.join(format!("task-{}.py", id));
        std::fs::write(&script_path, code)?;
        let mut cmd = Command::new("python");
        #[cfg(target_os = "windows")]
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.arg(&script_path).output()?
    } else {
        let script_path = tmp_dir.join(format!("task-{}.ps1", id));
        std::fs::write(&script_path, code)?;
        let mut cmd = Command::new("powershell");
        #[cfg(target_os = "windows")]
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                &script_path.to_string_lossy(),
            ])
            .output()?
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if output.status.success() {
        let summary = stdout.trim();
        if summary.is_empty() {
            Ok("Script executed successfully.".to_string())
        } else {
            Ok(summary.chars().take(240).collect())
        }
    } else {
        anyhow::bail!(
            "Script failed: {}",
            stderr.trim().chars().take(240).collect::<String>()
        )
    }
}

pub fn execute_fast_command(cmd: &FastCommand) -> anyhow::Result<String> {
    match cmd {
        FastCommand::Open { target } => {
            open_target(target)?;
            Ok(format!("Opened {}", target))
        }
        FastCommand::FocusWindow { query } => focus_window_by_query(query),
        FastCommand::CloseWindow { query } => close_window_by_query(query),
        FastCommand::SnapWindow { query, side } => snap_window(query, side),
        FastCommand::MinimizeWindow { query } => set_window_state(query, false),
        FastCommand::MaximizeWindow { query } => set_window_state(query, true),
        FastCommand::SaveScreenshot => save_screenshot_png(),
        FastCommand::Scroll { dy } => {
            execute_scroll(*dy)?;
            Ok(if *dy > 0 {
                "Scrolled down".to_string()
            } else {
                "Scrolled up".to_string()
            })
        }
        FastCommand::Volume { direction } => match direction.as_str() {
            "up" => {
                for _ in 0..3 {
                    execute_chord("volumeup")?;
                }
                Ok("Volume turned up".to_string())
            }
            "down" => {
                for _ in 0..3 {
                    execute_chord("volumedown")?;
                }
                Ok("Volume turned down".to_string())
            }
            _ => {
                execute_chord("volumemute")?;
                Ok("Toggled mute".to_string())
            }
        },
        FastCommand::Press { chord } => {
            execute_chord(chord)?;
            Ok(format!("Pressed {}", chord))
        }
        FastCommand::Type { text } => {
            execute_type(text)?;
            Ok(format!("Typed \"{}\"", text))
        }
        FastCommand::Window { action } => match action.as_str() {
            "minimize" => {
                execute_chord("meta+down")?;
                Ok("Minimized active window".to_string())
            }
            "maximize" => {
                execute_chord("meta+up")?;
                Ok("Maximized active window".to_string())
            }
            _ => Ok(format!("Window action: {}", action)),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smart_safety_allows_win_but_blocks_sensitive_actions() {
        let win_step = AgentStep {
            action: "press".to_string(),
            x: None,
            y: None,
            dy: None,
            text: Some("win".to_string()),
            effect: Some("Open Start Menu visually".to_string()),
        };
        assert!(needs_approval(&win_step, ReviewMode::Matters).is_none());

        let del_step = AgentStep {
            action: "click".to_string(),
            x: Some(500),
            y: Some(500),
            dy: None,
            text: None,
            effect: Some("Delete important file".to_string()),
        };
        assert!(needs_approval(&del_step, ReviewMode::Matters).is_some());
        assert!(needs_approval(&del_step, ReviewMode::Never).is_none());
        assert!(needs_approval(&win_step, ReviewMode::All).is_some());
    }
}
