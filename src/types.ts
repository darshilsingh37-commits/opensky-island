export type IslandMode = "idle" | "listening" | "expanded";
export type AgentPhase =
  | "idle"
  | "listening"
  | "thinking"
  | "acting"
  | "approval"
  | "done"
  | "error";

export type ExecutionMode = "online" | "mix" | "offline";

export type ProviderKind =
  | "auto"
  | "nvidia"
  | "gemini"
  | "open_router"
  | "open_ai_compat"
  | "ollama";
export type ReviewMode = "matters" | "all" | "never";

export interface AppSettings {
  execution_mode: ExecutionMode;
  provider_order: ProviderKind[];
  provider: ProviderKind;
  nvidia_api_key: string;
  gemini_api_key: string;
  openrouter_api_key: string;
  custom_base_url: string;
  custom_api_key: string;
  ollama_base_url: string;
  review_mode: ReviewMode;
  auto_collapse_ms: number;
  dry_run: boolean;
  background_hwnd: number | null;
  background_title: string;
  companion_cursor: boolean;
  app_tools_enabled: boolean;
  continuous_voice: boolean;
  mic_device: string;
  cursor_color: string;
  compact_pill: boolean;
  sound_effects: boolean;
  launch_on_startup: boolean;
}

export type LogStatus =
  | "info"
  | "fast_lane"
  | "thinking"
  | "acting"
  | "approval"
  | "verified"
  | "done"
  | "error";

export interface LogEntry {
  id: string;
  status: LogStatus;
  title: string;
  detail: string;
  timestamp_ms: number;
}

export interface PendingApproval {
  id: string;
  action: string;
  summary: string;
  risk_reason: string;
  x: number | null;
  y: number | null;
}

export interface ReticleEvent {
  x: number;
  y: number;
  label: string;
  color: string;
  dry_run: boolean;
  click_pulse: boolean;
  box_w: number | null;
  box_h: number | null;
  id: string;
}

export interface OpenWindowInfo {
  hwnd: number;
  title: string;
  process?: string;
  is_foreground?: boolean;
}
