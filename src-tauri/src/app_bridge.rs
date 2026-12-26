use crate::state::OpenWindowInfo;
use std::path::PathBuf;
use std::process::Command;

#[cfg(target_os = "windows")]
use windows_sys::Win32::Foundation::{BOOL, CloseHandle, HWND, LPARAM, RECT};
#[cfg(target_os = "windows")]
use windows_sys::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::Shell::ShellExecuteW;
#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GetForegroundWindow, GetWindowLongPtrW, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, MoveWindow, PostMessageW,
    SetForegroundWindow, SetWindowDisplayAffinity, SetWindowLongPtrW, ShowWindow,
    SystemParametersInfoW, GWL_EXSTYLE, SPI_GETWORKAREA, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE,
    SW_SHOW, WDA_EXCLUDEFROMCAPTURE, WM_CLOSE, WS_EX_NOACTIVATE,
};

#[cfg(target_os = "windows")]
fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(target_os = "windows")]
fn get_process_name(hwnd: HWND) -> String {
    unsafe {
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 {
            return String::new();
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return String::new();
        }
        let mut buf = vec![0u16; 260];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size);
        CloseHandle(handle);
        if ok == 0 || size == 0 {
            return String::new();
        }
        let full = String::from_utf16_lossy(&buf[..size as usize]);
        std::path::Path::new(&full)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_lowercase()
    }
}

/// Dynamically enables or clears `WS_EX_NOACTIVATE` on the Dynamic Island HWND:
/// - `no_activate = true` when collapsed so clicking the pill never steals focus.
/// - `no_activate = false` when Settings or input bar is open so typing/pasting API keys works!
pub fn set_window_no_activate(hwnd_raw: isize, no_activate: bool) {
    #[cfg(target_os = "windows")]
    unsafe {
        let hwnd = hwnd_raw as HWND;
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let next = if no_activate {
            style | WS_EX_NOACTIVATE as isize
        } else {
            style & !(WS_EX_NOACTIVATE as isize)
        };
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
    }
}

/// Excludes an overlay window (Dynamic Island / AI Companion Cursor) from
/// Windows Graphics Capture at the compositor level — ZERO flicker, ZERO hide/show sleep!
pub fn exclude_window_from_capture(hwnd_raw: isize) -> bool {
    #[cfg(target_os = "windows")]
    unsafe {
        SetWindowDisplayAffinity(hwnd_raw as HWND, WDA_EXCLUDEFROMCAPTURE) != 0
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hwnd_raw;
        false
    }
}

/// Enumerates visible top-level Windows with `{ hwnd, title, process, is_foreground }`.
#[allow(unused_assignments)]
pub fn list_open_windows() -> Vec<OpenWindowInfo> {
    let mut results: Vec<OpenWindowInfo> = Vec::new();
    #[cfg(target_os = "windows")]
    unsafe {
        let fg = GetForegroundWindow();
        struct Ctx {
            list: Vec<OpenWindowInfo>,
            fg: HWND,
        }
        let mut ctx = Ctx {
            list: Vec::new(),
            fg,
        };
        extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            unsafe {
                if IsWindowVisible(hwnd) == 0 {
                    return 1;
                }
                let len = GetWindowTextLengthW(hwnd);
                if len == 0 {
                    return 1;
                }
                let mut buf = vec![0u16; (len + 1) as usize];
                let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), len + 1);
                if copied > 0 {
                    let title = String::from_utf16_lossy(&buf[..copied as usize]);
                    let trimmed = title.trim();
                    if !trimmed.is_empty()
                        && trimmed != "Opensky Island"
                        && trimmed != "Opensky Reticle"
                        && trimmed != "Program Manager"
                    {
                        let ctx = &mut *(lparam as *mut Ctx);
                        let process = get_process_name(hwnd);
                        ctx.list.push(OpenWindowInfo {
                            hwnd: hwnd as isize,
                            title: trimmed.to_string(),
                            process,
                            is_foreground: hwnd == ctx.fg,
                        });
                    }
                }
                1
            }
        }
        EnumWindows(Some(enum_proc), &mut ctx as *mut _ as LPARAM);
        results = ctx.list;
    }
    results.truncate(30);
    results
}

fn find_matching_window(query: &str) -> Option<OpenWindowInfo> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return None;
    }
    let normalized = match q.as_str() {
        "file explorer" | "files" | "folder" => "explorer",
        "google chrome" => "chrome",
        "microsoft edge" => "msedge",
        "vs code" | "visual studio code" => "code",
        "command prompt" | "powershell" | "terminal" => "windowsterminal",
        other => other,
    };
    let wins = list_open_windows();
    // Exact process or strong title match first
    wins.iter()
        .find(|w| w.process.contains(normalized) || w.title.to_lowercase().contains(normalized))
        .or_else(|| wins.iter().find(|w| w.title.to_lowercase().contains(&q) || w.process.contains(&q)))
        .cloned()
}

/// Brings a window cleanly to the foreground using `AttachThreadInput` + `SetForegroundWindow`.
/// Never uses fake `Alt+Tab` keystrokes.
pub fn focus_window_hwnd(hwnd_raw: isize) {
    #[cfg(target_os = "windows")]
    unsafe {
        let hwnd = hwnd_raw as HWND;
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        } else {
            ShowWindow(hwnd, SW_SHOW);
        }
        let fg = GetForegroundWindow();
        let fg_thread = if !fg.is_null() {
            GetWindowThreadProcessId(fg, std::ptr::null_mut())
        } else {
            0
        };
        let cur_thread = GetCurrentThreadId();
        let attached = fg_thread != 0 && fg_thread != cur_thread;
        if attached {
            AttachThreadInput(cur_thread, fg_thread, 1);
        }
        BringWindowToTop(hwnd);
        SetForegroundWindow(hwnd);
        if attached {
            AttachThreadInput(cur_thread, fg_thread, 0);
        }
    }
}

/// Deterministic Win32 `focus_window(query)` (<15ms).
pub fn focus_window_by_query(query: &str) -> anyhow::Result<String> {
    let Some(win) = find_matching_window(query) else {
        anyhow::bail!("No open window matched '{}'", query);
    };
    focus_window_hwnd(win.hwnd);
    Ok(format!("Focused window: {}", win.title))
}

/// Deterministic Win32 `close_window(query)` using `PostMessageW(hwnd, WM_CLOSE, 0, 0)`.
/// Never sends fake `Alt+F4` keystrokes and never hits the Tauri overlay.
pub fn close_window_by_query(query: &str) -> anyhow::Result<String> {
    let Some(win) = find_matching_window(query) else {
        anyhow::bail!("No open window matched '{}'", query);
    };
    #[cfg(target_os = "windows")]
    unsafe {
        let ok = PostMessageW(win.hwnd as HWND, WM_CLOSE, 0, 0);
        if ok == 0 {
            anyhow::bail!("PostMessageW(WM_CLOSE) failed for '{}'", win.title);
        }
    }
    Ok(format!("Closed window: {}", win.title))
}

fn resolve_target_hwnd(query: &str) -> anyhow::Result<(isize, String)> {
    let q = query.trim().to_lowercase();
    if q.is_empty() || matches!(q.as_str(), "active" | "current" | "this" | "foreground") {
        #[cfg(target_os = "windows")]
        unsafe {
            let fg = GetForegroundWindow();
            if !fg.is_null() {
                let len = GetWindowTextLengthW(fg);
                let mut buf = vec![0u16; (len + 1) as usize];
                let n = GetWindowTextW(fg, buf.as_mut_ptr(), len + 1);
                let title = if n > 0 {
                    String::from_utf16_lossy(&buf[..n as usize])
                } else {
                    "Active Window".to_string()
                };
                return Ok((fg as isize, title));
            }
        }
        anyhow::bail!("No active foreground window found");
    }
    let Some(win) = find_matching_window(query) else {
        anyhow::bail!("No open window matched '{}'", query);
    };
    Ok((win.hwnd, win.title))
}

/// Jiwa-style exact work-area window snapping (`snap_left` / `snap_right`).
/// Works even in background without stealing focus!
pub fn snap_window(query: &str, side: &str) -> anyhow::Result<String> {
    let (hwnd_raw, title) = resolve_target_hwnd(query)?;
    #[cfg(target_os = "windows")]
    unsafe {
        let hwnd = hwnd_raw as HWND;
        let mut work = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work as *mut _ as *mut _, 0);
        let work_w = (work.right - work.left).max(400);
        let work_h = (work.bottom - work.top).max(300);
        let half = work_w / 2;
        let (x, w) = if side == "right" {
            (work.left + half, work_w - half)
        } else {
            (work.left, half)
        };
        ShowWindow(hwnd, SW_RESTORE);
        MoveWindow(hwnd, x, work.top, w, work_h, 1);
    }
    Ok(format!("Snapped '{}' {}", title, side))
}

/// Native Win32 minimize/maximize by window query (supports `"active"`).
pub fn set_window_state(query: &str, maximize: bool) -> anyhow::Result<String> {
    let (hwnd_raw, title) = resolve_target_hwnd(query)?;
    #[cfg(target_os = "windows")]
    unsafe {
        let cmd = if maximize { SW_MAXIMIZE } else { SW_MINIMIZE };
        ShowWindow(hwnd_raw as HWND, cmd);
    }
    Ok(format!("{} '{}'", if maximize { "Maximized" } else { "Minimized" }, title))
}

/// Saves a full primary-monitor PNG screenshot into `Pictures/Opensky` (Jiwa `"Screenshot lo"`).
pub fn save_screenshot_png() -> anyhow::Result<String> {
    use xcap::Monitor;
    let monitors = Monitor::all()?;
    let monitor = monitors
        .iter()
        .find(|m| m.is_primary().unwrap_or(false))
        .or_else(|| monitors.first())
        .ok_or_else(|| anyhow::anyhow!("No monitor detected"))?;
    let raw = monitor.capture_image()?;
    let dir = dirs::picture_dir()
        .unwrap_or_else(|| std::env::temp_dir())
        .join("Opensky");
    std::fs::create_dir_all(&dir)?;
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = dir.join(format!("screenshot-{}.png", ts));
    raw.save(&path)?;
    Ok(format!("Saved screenshot: {}", path.display()))
}

/// Launches an app, executable path, or `https://` URL via native `ShellExecuteW`.
pub fn shell_execute_open(target: &str) -> anyhow::Result<()> {
    #[cfg(target_os = "windows")]
    unsafe {
        let op = to_wide("open");
        let file = to_wide(target);
        let res = ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOW as i32,
        );
        if (res as isize) <= 32 {
            anyhow::bail!("ShellExecuteW failed ({}) for '{}'", res as isize, target);
        }
    }
    Ok(())
}

/// Searches standard Windows installation paths for Blender / Acrobat / common apps.
pub fn find_executable(app_name: &str) -> Option<PathBuf> {
    let low = app_name.trim().to_lowercase();
    if low == "blender" {
        for root in [
            r"C:\Program Files\Blender Foundation",
            r"C:\Program Files (x86)\Blender Foundation",
        ] {
            if let Ok(entries) = std::fs::read_dir(root) {
                for entry in entries.flatten() {
                    let exe = entry.path().join("blender.exe");
                    if exe.exists() {
                        return Some(exe);
                    }
                }
            }
        }
    } else if low.contains("acrobat") {
        for c in [
            r"C:\Program Files\Adobe\Acrobat DC\Acrobat\Acrobat.exe",
            r"C:\Program Files (x86)\Adobe\Acrobat Reader DC\Reader\AcroRd32.exe",
            r"C:\Program Files\Adobe\Acrobat Reader DC\Reader\AcroRd32.exe",
        ] {
            let p = PathBuf::from(c);
            if p.exists() {
                return Some(p);
            }
        }
    }
    None
}

/// Copies text to Windows clipboard cleanly using `arboard` for fast Ctrl+V paste.
pub fn set_clipboard_text(text: &str) -> anyhow::Result<()> {
    let mut cb = arboard::Clipboard::new()?;
    cb.set_text(text.to_string())?;
    Ok(())
}

/// Runs a `bpy` Python script inside Blender (opening live UI so user sees the 3D scene build).
pub fn run_blender_script(code: &str) -> anyhow::Result<String> {
    let tmp_dir = std::env::temp_dir().join("opensky-island");
    let _ = std::fs::create_dir_all(&tmp_dir);
    let script_path = tmp_dir.join(format!("blender-{}.py", uuid::Uuid::new_v4()));
    std::fs::write(&script_path, code)?;

    if let Some(blender_exe) = find_executable("blender") {
        Command::new(blender_exe)
            .args(["--python", &script_path.to_string_lossy()])
            .spawn()?;
        Ok(format!("Launched Blender with live script ({})", script_path.display()))
    } else {
        Command::new("blender")
            .args(["--python", &script_path.to_string_lossy()])
            .spawn()?;
        Ok("Launched Blender script via PATH".to_string())
    }
}

/// Launches a PDF in Adobe Acrobat if installed, else the default Windows viewer.
pub fn open_pdf_viewer(pdf_path: &str) -> anyhow::Result<String> {
    if let Some(acrobat) = find_executable("acrobat") {
        Command::new(acrobat).arg(pdf_path).spawn()?;
        Ok(format!("Opened {} in Adobe Acrobat", pdf_path))
    } else {
        shell_execute_open(pdf_path)?;
        Ok(format!("Opened {} in default PDF viewer", pdf_path))
    }
}

/// Toggle Windows startup registry entry (HKCU Run) silently without flashing cmd.exe.
pub fn set_launch_on_startup(enabled: bool) -> anyhow::Result<()> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let exe = std::env::current_exe()?;
        let exe_str = format!("\"{}\"", exe.display());
        if enabled {
            Command::new("reg")
                .creation_flags(CREATE_NO_WINDOW)
                .args([
                    "add",
                    r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
                    "/v",
                    "OpenskyIsland",
                    "/t",
                    "REG_SZ",
                    "/d",
                    &exe_str,
                    "/f",
                ])
                .output()?;
        } else {
            let _ = Command::new("reg")
                .creation_flags(CREATE_NO_WINDOW)
                .args([
                    "delete",
                    r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
                    "/v",
                    "OpenskyIsland",
                    "/f",
                ])
                .output();
        }
    }
    Ok(())
}
