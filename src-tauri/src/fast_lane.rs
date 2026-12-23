use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// Port of Opensky's adaptive `Room` VAD (app/speech.js).
/// Tracks the last 150 x 20ms blocks (3 seconds) of audio energy and sets
/// the noise floor at the 5th percentile (index 7) so fans or headset hiss
/// never keep VAD stuck open.
pub struct RoomVad {
    levels: VecDeque<f32>,
    floor: f32,
    limit: f32,
    audible: f32,
}

impl RoomVad {
    pub fn new() -> Self {
        let audible = (340.0_f32 / 32768.0).powi(2);
        Self {
            levels: VecDeque::with_capacity(152),
            floor: 0.0,
            limit: audible,
            audible,
        }
    }

    /// Returns `(is_loud, normalized_level_0_to_1)` for one 20ms PCM block.
    pub fn process_pcm_f32(&mut self, samples: &[f32], limit_peaks: bool) -> (bool, f32) {
        if samples.is_empty() {
            return (false, 0.0);
        }
        let level = samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32;
        self.levels.push_back(level);
        if self.levels.len() > 150 {
            self.levels.pop_front();
            let mut sorted: Vec<f32> = self.levels.iter().copied().collect();
            sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            self.floor = sorted[7.min(sorted.len() - 1)];

            let speech_ref = (4096.0_f32 / 32768.0).powi(2);
            let upper = speech_ref.max(self.floor * 1.7_f32.powi(2));
            let triple = self.floor * 9.0;
            self.limit = self.audible.max(triple.min(upper));
        }

        let effective = if limit_peaks {
            let cap = self.limit * 16.0;
            samples.iter().map(|s| (s * s).min(cap)).sum::<f32>() / samples.len() as f32
        } else {
            level
        };

        let rms = level.sqrt();
        let norm = (rms * 14.0).clamp(0.0, 1.0);
        (effective > self.limit, norm)
    }
}

/// Deterministic local commands mirroring Opensky's `local()` in app/commands.js.
/// These bypass the Vision-Language Model for sub-300ms execution.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FastCommand {
    Open { target: String },
    FocusWindow { query: String },
    CloseWindow { query: String },
    Scroll { dy: i32 },
    Volume { direction: String },
    Press { chord: String },
    Type { text: String },
    Window { action: String },
}

static PREFIX_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)^(?:(?:hey,?\s+)?open\s*sky,?\s+|(?:please,?\s+)?(?:can|could)\s+you\s+|please,?\s+)+").unwrap()
});
static OPEN_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)^open\s+(?:up\s+)?(?:(?:my|the)\s+)?([a-z0-9 ]+?)(?:\s+(?:app|folder))?$").unwrap()
});
static CLOSE_WIN_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)^close\s+(?:the\s+)?([a-z0-9 ._-]+?)(?:\s+window|\s+app)?$").unwrap()
});
static SWITCH_WIN_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)^(?:switch\s+to|focus|bring\s+up|go\s+to)\s+(?:the\s+)?([a-z0-9 ._-]+?)(?:\s+window|\s+app)?$").unwrap()
});
static TYPE_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^type\s+([\s\S]+)$").unwrap());
static PRESS_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^press\s+([\s\S]+)$").unwrap());
static YT_SEARCH_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)^(?:open\s+(?:chrome|browser|youtube)\s+(?:in\s+a\s+new\s+tab\s+)?(?:and\s+)?search\s+(?:youtube\s+)?for|search\s+youtube\s+for|youtube\s+search)\s+(.+)$").unwrap()
});
static GOOGLE_SEARCH_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)^(?:search\s+(?:google\s+)?for|google\s+search|google)\s+(.+)$").unwrap()
});

fn url_encode_query(q: &str) -> String {
    q.trim()
        .bytes()
        .flat_map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => vec![b as char],
            b' ' => vec!['+'],
            other => format!("%{:02X}", other).chars().collect(),
        })
        .collect()
}

fn strip_punctuation(s: &str) -> String {
    s.trim()
        .trim_end_matches(|c: char| matches!(c, '.' | '!' | '?' | ',' | '。'))
        .trim()
        .to_string()
}

pub fn normalize_alias(name: &str) -> String {
    let clean = name.trim().to_lowercase();
    match clean.as_str() {
        "safari" | "web browser" | "default browser" => "browser",
        "google chrome" => "chrome",
        "microsoft edge" => "edge",
        "vs code" | "visual studio code" => "vscode",
        "file explorer" | "finder" | "explorer" => "files",
        "system settings" | "system preferences" => "settings",
        "calc" => "calculator",
        "term" | "powershell" | "cmd" | "command prompt" => "terminal",
        other => other,
    }
    .to_string()
}

pub fn normalize_chord(raw: &str) -> String {
    raw.to_lowercase()
        .split('+')
        .map(|part| match part.trim() {
            "control" | "ctl" | "cmd" | "command" | "primary" => "ctrl",
            "windows" | "win" | "super" | "os" | "gui" => "meta",
            "option" | "opt" => "alt",
            "return" | "cr" => "enter",
            "esc" => "escape",
            "del" => "delete",
            "bs" => "backspace",
            "spacebar" | "space bar" => "space",
            "arrow up" | "arrowup" | "arrow_up" => "up",
            "arrow down" | "arrowdown" | "arrow_down" => "down",
            "arrow left" | "arrowleft" | "arrow_left" => "left",
            "arrow right" | "arrowright" | "arrow_right" => "right",
            "page up" | "pgup" | "page_up" => "pageup",
            "page down" | "pgdn" | "page_down" => "pagedown",
            other => other,
        })
        .collect::<Vec<_>>()
        .join("+")
}

pub fn parse_fast_command(input: &str) -> Option<FastCommand> {
    let raw = input.trim();
    if raw.is_empty() {
        return None;
    }

    // Preserve literal text for `type ...`
    if let Some(cap) = TYPE_RE.captures(raw) {
        let text = cap.get(1)?.as_str().trim();
        if !text.is_empty() {
            return Some(FastCommand::Type {
                text: text.to_string(),
            });
        }
    }

    let stripped = strip_punctuation(&PREFIX_RE.replace(raw, ""));
    let lower = stripped
        .to_lowercase()
        .trim_end_matches(", please")
        .trim_end_matches(" please")
        .trim()
        .to_string();

    // Instant URL search fast-lane (<30ms, zero LLM calls!)
    if let Some(cap) = YT_SEARCH_RE.captures(&stripped) {
        let raw_q = cap.get(1)?.as_str().trim();
        let is_yt = raw_q.to_lowercase().contains("youtube")
            || lower.contains("youtube")
            || lower.contains("video");
        let clean_q = raw_q
            .replace("on youtube", "")
            .replace("on YouTube", "")
            .trim()
            .to_string();
        if !clean_q.is_empty() && !lower.contains("play the first") && !lower.contains("and play") {
            let url = if is_yt {
                format!("https://www.youtube.com/results?search_query={}", url_encode_query(&clean_q))
            } else {
                format!("https://www.google.com/search?q={}", url_encode_query(&clean_q))
            };
            return Some(FastCommand::Open { target: url });
        }
    }
    if let Some(cap) = GOOGLE_SEARCH_RE.captures(&stripped) {
        let clean_q = cap.get(1)?.as_str().trim();
        if !clean_q.is_empty() && !lower.contains(" and ") {
            let url = format!("https://www.google.com/search?q={}", url_encode_query(clean_q));
            return Some(FastCommand::Open { target: url });
        }
    }

    // Scroll fast lane
    if matches!(
        lower.as_str(),
        "scroll down" | "go down" | "page down" | "scroll down a bit"
    ) {
        return Some(FastCommand::Scroll { dy: 480 });
    }
    if matches!(
        lower.as_str(),
        "scroll up" | "go up" | "page up" | "scroll up a bit"
    ) {
        return Some(FastCommand::Scroll { dy: -480 });
    }
    if matches!(lower.as_str(), "scroll to top" | "go to top") {
        return Some(FastCommand::Press {
            chord: "ctrl+home".to_string(),
        });
    }
    if matches!(lower.as_str(), "scroll to bottom" | "go to bottom") {
        return Some(FastCommand::Press {
            chord: "ctrl+end".to_string(),
        });
    }

    // Volume fast lane
    match lower.as_str() {
        "volume up" | "louder" | "turn up the volume" | "increase volume" => {
            return Some(FastCommand::Volume {
                direction: "up".to_string(),
            });
        }
        "volume down" | "quieter" | "turn down the volume" | "decrease volume" => {
            return Some(FastCommand::Volume {
                direction: "down".to_string(),
            });
        }
        "mute" | "unmute" | "toggle mute" | "mute volume" => {
            return Some(FastCommand::Volume {
                direction: "mute".to_string(),
            });
        }
        _ => {}
    }

    // Media fast lane
    match lower.as_str() {
        "play" | "pause" | "play pause" | "resume music" | "pause music" => {
            return Some(FastCommand::Press {
                chord: "mediaplaypause".to_string(),
            });
        }
        "next track" | "next song" | "skip" | "skip song" => {
            return Some(FastCommand::Press {
                chord: "medianext".to_string(),
            });
        }
        "previous track" | "previous song" | "last song" => {
            return Some(FastCommand::Press {
                chord: "mediaprev".to_string(),
            });
        }
        _ => {}
    }

    // Window control fast lane
    match lower.as_str() {
        "minimize window" | "minimize" => {
            return Some(FastCommand::Window {
                action: "minimize".to_string(),
            });
        }
        "maximize window" | "maximize" => {
            return Some(FastCommand::Window {
                action: "maximize".to_string(),
            });
        }
        "close tab" => {
            return Some(FastCommand::Press {
                chord: "ctrl+w".to_string(),
            });
        }
        "show desktop" | "go to desktop" => {
            return Some(FastCommand::Press {
                chord: "meta+d".to_string(),
            });
        }
        "new tab" => {
            return Some(FastCommand::Press {
                chord: "ctrl+t".to_string(),
            });
        }
        "go back" | "back" => {
            return Some(FastCommand::Press {
                chord: "alt+left".to_string(),
            });
        }
        "go forward" | "forward" => {
            return Some(FastCommand::Press {
                chord: "alt+right".to_string(),
            });
        }
        "refresh" | "reload" | "reload page" => {
            return Some(FastCommand::Press {
                chord: "ctrl+r".to_string(),
            });
        }
        "copy" => {
            return Some(FastCommand::Press {
                chord: "ctrl+c".to_string(),
            });
        }
        "paste" => {
            return Some(FastCommand::Press {
                chord: "ctrl+v".to_string(),
            });
        }
        "undo" => {
            return Some(FastCommand::Press {
                chord: "ctrl+z".to_string(),
            });
        }
        _ => {}
    }

    // Explicit `press <chord>`
    if let Some(cap) = PRESS_RE.captures(&lower) {
        let raw_chord = cap.get(1)?.as_str().trim();
        if !raw_chord.is_empty() {
            let chord = normalize_chord(raw_chord);
            if !matches!(chord.as_str(), "ctrl" | "alt" | "shift" | "meta") {
                return Some(FastCommand::Press { chord });
            }
        }
    }

    // Native Win32 switch/focus window (NO fake Alt+Tab)
    if let Some(cap) = SWITCH_WIN_RE.captures(&lower) {
        let query = cap.get(1)?.as_str().trim();
        if !query.is_empty()
            && !query.contains(" and ")
            && query != "top"
            && query != "bottom"
            && query != "desktop"
        {
            return Some(FastCommand::FocusWindow {
                query: query.to_string(),
            });
        }
    }

    // Native Win32 close window via WM_CLOSE (NO fake Alt+F4)
    if let Some(cap) = CLOSE_WIN_RE.captures(&lower) {
        let query = cap.get(1)?.as_str().trim();
        if !query.is_empty()
            && !query.contains(" and ")
            && query != "tab"
            && query != "this"
        {
            return Some(FastCommand::CloseWindow {
                query: query.to_string(),
            });
        }
    }

    // Open app / folder fast lane
    if let Some(cap) = OPEN_RE.captures(&lower) {
        let target = normalize_alias(cap.get(1)?.as_str());
        const KNOWN: &[&str] = &[
            "desktop",
            "downloads",
            "documents",
            "pictures",
            "videos",
            "calendar",
            "mail",
            "calculator",
            "notes",
            "notepad",
            "files",
            "browser",
            "settings",
            "music",
            "camera",
            "terminal",
            "blender",
            "youtube",
            "google",
            "github",
        ];
        if KNOWN.contains(&target.as_str()) {
            return Some(FastCommand::Open { target });
        }
    }

    None
}

/// Parses either a single deterministic command OR a simple chained command
/// separated by `" and "` / `", then "` (e.g. `"close file explorer and switch to chrome"`).
/// Returns an empty `Vec` unless EVERY clause resolves cleanly to a fast-lane action.
pub fn parse_fast_commands(input: &str) -> Vec<FastCommand> {
    let trimmed = input.trim();
    // Split compound commands FIRST so greedy regexes can't swallow `" and "`.
    let split_re = regex::Regex::new(r"(?i)\s+(?:and\s+then|and|,?\s+then)\s+").unwrap();
    let parts: Vec<&str> = split_re
        .split(trimmed)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() >= 2 && parts.len() <= 4 {
        let mut cmds = Vec::with_capacity(parts.len());
        let mut all_ok = true;
        for part in &parts {
            match parse_fast_command(part) {
                Some(c) => cmds.push(c),
                None => {
                    all_ok = false;
                    break;
                }
            }
        }
        if all_ok {
            return cmds;
        }
    }
    if let Some(single) = parse_fast_command(trimmed) {
        return vec![single];
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chained_win32_fast_lane_works() {
        let cmds = parse_fast_commands("close file explorer and switch to chrome");
        assert_eq!(cmds.len(), 2);
        assert_eq!(cmds[0], FastCommand::CloseWindow { query: "file explorer".to_string() });
        assert_eq!(cmds[1], FastCommand::FocusWindow { query: "chrome".to_string() });
    }

    #[test]
    fn never_emits_fake_alt_tab_or_alt_f4() {
        assert_eq!(parse_fast_command("switch to notepad"), Some(FastCommand::FocusWindow { query: "notepad".to_string() }));
        assert_eq!(parse_fast_command("close explorer"), Some(FastCommand::CloseWindow { query: "explorer".to_string() }));
    }

    #[test]
    fn open_commands_route_to_fast_lane() {
        assert_eq!(parse_fast_command("please open calculator"), Some(FastCommand::Open { target: "calculator".to_string() }));
        assert_eq!(parse_fast_command("open blender"), Some(FastCommand::Open { target: "blender".to_string() }));
    }

    #[test]
    fn search_commands_bypass_llm_via_direct_url() {
        let cmd = parse_fast_command("open chrome in a new tab and search for class 10th Lite").unwrap();
        assert_eq!(cmd, FastCommand::Open { target: "https://www.google.com/search?q=class+10th+Lite".to_string() });
        let yt = parse_fast_command("search youtube for class 10th lite").unwrap();
        assert_eq!(yt, FastCommand::Open { target: "https://www.youtube.com/results?search_query=class+10th+lite".to_string() });
    }
}
