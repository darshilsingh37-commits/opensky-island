use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionMode {
    Online,
    Mix,
    Offline,
}

impl Default for ExecutionMode {
    fn default() -> Self {
        ExecutionMode::Online
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Auto,
    Nvidia,
    Gemini,
    OpenRouter,
    OpenAiCompat,
    Ollama,
}

impl Default for ProviderKind {
    fn default() -> Self {
        ProviderKind::Auto
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReviewMode {
    Matters,
    All,
    Never,
}

impl Default for ReviewMode {
    fn default() -> Self {
        ReviewMode::Matters
    }
}

fn default_provider_order() -> Vec<ProviderKind> {
    vec![
        ProviderKind::Gemini,
        ProviderKind::OpenRouter,
        ProviderKind::Nvidia,
        ProviderKind::OpenAiCompat,
    ]
}

fn default_custom_url() -> String {
    "https://api.openai.com/v1".to_string()
}
fn default_ollama_url() -> String {
    "http://127.0.0.1:11434".to_string()
}
fn default_collapse_ms() -> u64 {
    4200
}
fn default_true() -> bool {
    true
}
fn default_cursor_color() -> String {
    "cyan".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default)]
    pub execution_mode: ExecutionMode,
    #[serde(default = "default_provider_order")]
    pub provider_order: Vec<ProviderKind>,
    #[serde(default)]
    pub provider: ProviderKind,
    #[serde(default)]
    pub nvidia_api_key: String,
    #[serde(default)]
    pub gemini_api_key: String,
    #[serde(default)]
    pub openrouter_api_key: String,
    #[serde(default = "default_custom_url")]
    pub custom_base_url: String,
    #[serde(default)]
    pub custom_api_key: String,
    #[serde(default = "default_ollama_url")]
    pub ollama_base_url: String,
    #[serde(default)]
    pub review_mode: ReviewMode,
    #[serde(default = "default_collapse_ms")]
    pub auto_collapse_ms: u64,
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default)]
    pub background_hwnd: Option<isize>,
    #[serde(default)]
    pub background_title: String,
    #[serde(default = "default_true")]
    pub companion_cursor: bool,
    #[serde(default = "default_true")]
    pub app_tools_enabled: bool,
    #[serde(default = "default_true")]
    pub continuous_voice: bool,
    #[serde(default)]
    pub mic_device: String,
    #[serde(default = "default_cursor_color")]
    pub cursor_color: String,
    #[serde(default)]
    pub compact_pill: bool,
    #[serde(default = "default_true")]
    pub sound_effects: bool,
    #[serde(default)]
    pub launch_on_startup: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            execution_mode: ExecutionMode::Online,
            provider_order: default_provider_order(),
            provider: ProviderKind::Auto,
            nvidia_api_key: String::new(),
            gemini_api_key: String::new(),
            openrouter_api_key: String::new(),
            custom_base_url: default_custom_url(),
            custom_api_key: String::new(),
            ollama_base_url: default_ollama_url(),
            review_mode: ReviewMode::Matters,
            auto_collapse_ms: default_collapse_ms(),
            dry_run: false,
            background_hwnd: None,
            background_title: String::new(),
            companion_cursor: true,
            app_tools_enabled: true,
            continuous_voice: true,
            mic_device: String::new(),
            cursor_color: default_cursor_color(),
            compact_pill: false,
            sound_effects: true,
            launch_on_startup: false,
        }
    }
}

impl AppSettings {
    pub fn path() -> PathBuf {
        let base = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("opensky-island");
        let _ = fs::create_dir_all(&base);
        base.join("settings.json")
    }

    pub fn load() -> Self {
        let p = Self::path();
        if let Ok(raw) = fs::read_to_string(&p) {
            // Always strip UTF-8 BOM (e.g. files saved by PowerShell 5.1) so serde_json never drops keys.
            let clean = raw.trim_start_matches('\u{FEFF}');
            match serde_json::from_str::<AppSettings>(clean) {
                Ok(mut parsed) => {
                    if parsed.provider_order.is_empty() {
                        parsed.provider_order = default_provider_order();
                    }
                    return parsed;
                }
                Err(e) => {
                    tracing::error!("Failed to parse {}: {}", p.display(), e);
                }
            }
        }
        Self::default()
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let p = Self::path();
        let data = serde_json::to_string_pretty(self)?;
        fs::write(p, data)?;
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogStatus {
    Info,
    FastLane,
    Thinking,
    Acting,
    Approval,
    Verified,
    Done,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub id: String,
    pub status: LogStatus,
    pub title: String,
    pub detail: String,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingApproval {
    pub id: String,
    pub action: String,
    pub summary: String,
    pub risk_reason: String,
    pub x: Option<i32>,
    pub y: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReticleEvent {
    pub x: i32,
    pub y: i32,
    pub label: String,
    pub color: String,
    pub dry_run: bool,
    pub click_pulse: bool,
    pub box_w: Option<i32>,
    pub box_h: Option<i32>,
    pub id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenWindowInfo {
    pub hwnd: isize,
    pub title: String,
    pub process: String,
    pub is_foreground: bool,
}

/// In-memory circuit breaker + discovered model cache (10-minute TTL).
/// Eliminates wasted per-turn `/models` calls and dead/429 retries.
#[derive(Default)]
pub struct ModelHealthCache {
    pub cooldowns: HashMap<String, Instant>,
    pub discovered: HashMap<String, (Instant, Vec<String>)>,
    pub last_fast_model: HashMap<String, String>,
}

impl ModelHealthCache {
    pub fn is_cooling(&mut self, key: &str) -> bool {
        if let Some(&until) = self.cooldowns.get(key) {
            if Instant::now() < until {
                return true;
            }
            self.cooldowns.remove(key);
        }
        false
    }

    pub fn cool_down(&mut self, key: &str, secs: u64) {
        self.cooldowns
            .insert(key.to_string(), Instant::now() + Duration::from_secs(secs));
    }

    pub fn get_discovered(&self, provider: &str) -> Option<Vec<String>> {
        let (ts, list) = self.discovered.get(provider)?;
        if ts.elapsed() < Duration::from_secs(600) {
            Some(list.clone())
        } else {
            None
        }
    }

    pub fn set_discovered(&mut self, provider: &str, list: Vec<String>) {
        self.discovered
            .insert(provider.to_string(), (Instant::now(), list));
    }

    pub fn promote_last_working(&self, provider: &str, candidates: &mut Vec<String>) {
        if let Some(best) = self.last_fast_model.get(provider) {
            if let Some(idx) = candidates.iter().position(|m| m == best) {
                if idx > 0 {
                    let item = candidates.remove(idx);
                    candidates.insert(0, item);
                }
            }
        }
    }

    pub fn record_success(&mut self, provider: &str, model: &str) {
        self.last_fast_model
            .insert(provider.to_string(), model.to_string());
        let key = format!("{}:{}", provider, model);
        self.cooldowns.remove(&key);
    }

    pub fn clear(&mut self) {
        self.cooldowns.clear();
        self.discovered.clear();
    }
}

pub struct AppState {
    pub settings: Arc<Mutex<AppSettings>>,
    pub http_client: reqwest::Client,
    pub ollama_client: reqwest::Client,
    pub model_cache: Arc<Mutex<ModelHealthCache>>,
    pub cancel_flag: Arc<AtomicBool>,
    pub mic_paused: Arc<AtomicBool>,
    pub voice_listening: Arc<AtomicBool>,
    pub voice_force_flush: Arc<AtomicBool>,
    pub active_mic_name: Arc<Mutex<String>>,
    pub running: Arc<AtomicBool>,
    pub active_hotkey: Arc<Mutex<String>>,
    pub last_model_used: Arc<Mutex<String>>,
    pub interactive_bounds: Arc<Mutex<(f64, f64, bool)>>,
    pub pending_approvals: Arc<Mutex<HashMap<String, oneshot::Sender<bool>>>>,
    pub memory: Arc<Mutex<crate::task_session::ContextMemory>>,
}

impl AppState {
    pub fn new() -> Self {
        // Persistent HTTP/2 pooled cloud client with tight 12s per-request timeout
        // so dead/overloaded upstream models never stall a turn for a minute.
        let http_client = reqwest::Client::builder()
            .pool_max_idle_per_host(8)
            .tcp_keepalive(Duration::from_secs(60))
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(12))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        // Dedicated local Ollama client: bypasses system proxy/VPN (.no_proxy())
        // and allows 90s for cold-loading qwen3-vl:4b on CPU.
        let ollama_client = reqwest::Client::builder()
            .no_proxy()
            .pool_max_idle_per_host(4)
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(90))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            settings: Arc::new(Mutex::new(AppSettings::load())),
            http_client,
            ollama_client,
            model_cache: Arc::new(Mutex::new(ModelHealthCache::default())),
            cancel_flag: Arc::new(AtomicBool::new(false)),
            mic_paused: Arc::new(AtomicBool::new(false)),
            voice_listening: Arc::new(AtomicBool::new(false)),
            voice_force_flush: Arc::new(AtomicBool::new(false)),
            active_mic_name: Arc::new(Mutex::new("Auto".to_string())),
            running: Arc::new(AtomicBool::new(false)),
            active_hotkey: Arc::new(Mutex::new("Ctrl+Space".to_string())),
            last_model_used: Arc::new(Mutex::new("Auto".to_string())),
            interactive_bounds: Arc::new(Mutex::new((164.0, 44.0, false))),
            pending_approvals: Arc::new(Mutex::new(HashMap::new())),
            memory: Arc::new(Mutex::new(crate::task_session::ContextMemory::default())),
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel_flag.load(Ordering::SeqCst)
    }

    pub fn request_cancel(&self) {
        self.cancel_flag.store(true, Ordering::SeqCst);
        let mut map = self.pending_approvals.lock().unwrap();
        for (_, tx) in map.drain() {
            let _ = tx.send(false);
        }
    }

    pub fn resolve_approval(&self, id: &str, approved: bool) -> bool {
        if let Some(tx) = self.pending_approvals.lock().unwrap().remove(id) {
            tx.send(approved).is_ok()
        } else {
            false
        }
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
