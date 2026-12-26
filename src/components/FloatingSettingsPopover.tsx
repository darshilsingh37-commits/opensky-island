import React, { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { motion } from "framer-motion";
import {
  ArrowUp,
  ArrowDown,
  Globe,
  Cpu,
  Layers,
  Shield,
  Save,
  X,
  KeyRound,
  Mic,
  Palette,
  RefreshCw,
  CheckCircle2,
  Eye,
  EyeOff,
} from "lucide-react";
import type {
  AppSettings,
  ExecutionMode,
  OpenWindowInfo,
  ProviderKind,
  ReviewMode,
} from "../types";

interface FloatingSettingsPopoverProps {
  settings: AppSettings;
  hotkey: string;
  onChange: (next: AppSettings) => void;
  onSave: () => void;
  onClose: () => void;
  savedFlash: boolean;
}

type SettingsTab = "models" | "voice" | "safety" | "appearance";

const PROVIDER_META: Record<string, { name: string; placeholder: string }> = {
  nvidia: { name: "NVIDIA NIM", placeholder: "nvapi-..." },
  gemini: { name: "Google Gemini", placeholder: "AIza..." },
  open_router: { name: "OpenRouter", placeholder: "sk-or-..." },
  open_ai_compat: { name: "Custom OpenAI-Compat", placeholder: "sk-..." },
};

const GLOW_COLORS = [
  { id: "cyan", label: "Cyan", dot: "bg-sky-400" },
  { id: "indigo", label: "Indigo", dot: "bg-indigo-400" },
  { id: "emerald", label: "Emerald", dot: "bg-emerald-400" },
  { id: "amber", label: "Amber", dot: "bg-amber-400" },
];

export const FloatingSettingsPopover: React.FC<FloatingSettingsPopoverProps> = ({
  settings,
  hotkey,
  onChange,
  onSave,
  onClose,
  savedFlash,
}) => {
  const [tab, setTab] = useState<SettingsTab>("models");
  const [windows, setWindows] = useState<OpenWindowInfo[]>([]);
  const [micDevices, setMicDevices] = useState<string[]>([]);
  const [activeMic, setActiveMic] = useState<string>("Auto");
  const [testStatus, setTestStatus] = useState<string>("");
  const [testing, setTesting] = useState(false);
  const [showKeys, setShowKeys] = useState(false);

  const loadWindows = () => {
    invoke<OpenWindowInfo[]>("list_open_windows")
      .then((list) => setWindows(list))
      .catch(() => {});
  };

  const loadMics = () => {
    invoke<string[]>("list_mic_devices")
      .then((list) => setMicDevices(list))
      .catch(() => {});
    invoke<string>("get_active_mic")
      .then((n) => setActiveMic(n || "Auto"))
      .catch(() => {});
  };

  useEffect(() => {
    if (tab === "safety") loadWindows();
    if (tab === "voice") loadMics();
  }, [tab]);

  const moveProvider = (idx: number, delta: number) => {
    const order = [...settings.provider_order];
    const target = idx + delta;
    if (target < 0 || target >= order.length) return;
    [order[idx], order[target]] = [order[target], order[idx]];
    onChange({ ...settings, provider_order: order });
  };

  const hasKey = (p: ProviderKind) => {
    if (p === "nvidia") return settings.nvidia_api_key.trim().length > 0;
    if (p === "gemini") return settings.gemini_api_key.trim().length > 0;
    if (p === "open_router") return settings.openrouter_api_key.trim().length > 0;
    if (p === "open_ai_compat") return settings.custom_api_key.trim().length > 0;
    return true;
  };

  const handleTest = () => {
    setTesting(true);
    setTestStatus("Saving & testing providers…");
    // Flush latest unsaved settings to Rust BEFORE running Test Connection!
    invoke("save_settings", { settings })
      .then(() => invoke<string>("test_connection"))
      .then((res) => setTestStatus(res))
      .catch((e) => setTestStatus(String(e)))
      .finally(() => setTesting(false));
  };

  const inputCls =
    "w-full rounded-xl border border-white/10 bg-white/[0.06] px-2.5 py-1.5 text-[11px] text-white placeholder-white/30 outline-none focus:border-sky-400/70";

  const tabs: { id: SettingsTab; label: string; icon: React.ReactNode }[] = [
    { id: "models", label: "Models", icon: <KeyRound className="h-3 w-3" /> },
    { id: "voice", label: "Voice", icon: <Mic className="h-3 w-3" /> },
    { id: "safety", label: "Safety", icon: <Shield className="h-3 w-3" /> },
    { id: "appearance", label: "Look", icon: <Palette className="h-3 w-3" /> },
  ];

  const Toggle = ({
    label,
    desc,
    checked,
    onToggle,
  }: {
    label: string;
    desc: string;
    checked: boolean;
    onToggle: () => void;
  }) => (
    <button
      onClick={onToggle}
      className="flex w-full items-center justify-between rounded-xl border border-white/10 bg-white/[0.04] px-3 py-2 text-left transition hover:bg-white/[0.07]"
    >
      <div>
        <div className="text-[11px] font-semibold text-white">{label}</div>
        <div className="text-[10px] text-white/45">{desc}</div>
      </div>
      <div
        className={`relative h-5 w-9 rounded-full transition ${
          checked ? "bg-sky-500" : "bg-white/15"
        }`}
      >
        <div
          className={`absolute top-0.5 h-4 w-4 rounded-full bg-white shadow transition-transform ${
            checked ? "translate-x-4" : "translate-x-0.5"
          }`}
        />
      </div>
    </button>
  );

  return (
    <motion.div
      initial={{ opacity: 0, y: -10, scale: 0.96 }}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      exit={{ opacity: 0, y: -8, scale: 0.96 }}
      transition={{ type: "spring", stiffness: 420, damping: 32 }}
      className="settings-glass pointer-events-auto flex h-[440px] w-[420px] flex-col rounded-3xl p-3.5 text-white"
    >
      {/* Header */}
      <div className="flex items-center justify-between pb-2.5">
        <div className="flex items-center gap-2">
          <span className="text-xs font-semibold tracking-tight text-white">
            Settings & Control
          </span>
          {savedFlash && (
            <span className="rounded-full bg-emerald-500/20 px-2 py-0.5 text-[9.5px] font-semibold text-emerald-300">
              Saved
            </span>
          )}
        </div>
        <button
          onClick={onClose}
          className="flex h-6 w-6 items-center justify-center rounded-full bg-white/[0.08] text-white/70 transition hover:bg-white/20 hover:text-white"
        >
          <X className="h-3.5 w-3.5" />
        </button>
      </div>

      {/* 4 Clean Tabs */}
      <div className="mb-3 grid grid-cols-4 gap-1 rounded-2xl border border-white/10 bg-white/[0.04] p-1">
        {tabs.map((t) => (
          <button
            key={t.id}
            onClick={() => setTab(t.id)}
            className={`flex items-center justify-center gap-1 rounded-xl py-1.5 text-[11px] font-medium transition ${
              tab === t.id
                ? "bg-white/15 text-white shadow"
                : "text-white/50 hover:text-white/80"
            }`}
          >
            {t.icon}
            {t.label}
          </button>
        ))}
      </div>

      {/* Tab Body */}
      <div className="min-h-0 flex-1 overflow-y-auto pr-1">
        {tab === "models" && (
          <div className="flex flex-col gap-2.5">
            <div className="grid grid-cols-3 gap-1.5">
              {(
                [
                  { id: "online", label: "Online", icon: <Globe className="h-3.5 w-3.5 text-sky-400" /> },
                  { id: "mix", label: "Mix", icon: <Layers className="h-3.5 w-3.5 text-violet-400" /> },
                  { id: "offline", label: "Offline", icon: <Cpu className="h-3.5 w-3.5 text-emerald-400" /> },
                ] as { id: ExecutionMode; label: string; icon: React.ReactNode }[]
              ).map((m) => (
                <button
                  key={m.id}
                  onClick={() => onChange({ ...settings, execution_mode: m.id })}
                  className={`flex items-center justify-center gap-1.5 rounded-xl border py-1.5 text-[11px] font-semibold transition ${
                    settings.execution_mode === m.id
                      ? "border-sky-400/70 bg-sky-500/15 text-white"
                      : "border-white/10 bg-white/[0.03] text-white/55 hover:bg-white/[0.06]"
                  }`}
                >
                  {m.icon}
                  {m.label}
                </button>
              ))}
            </div>
            <div className="rounded-lg bg-white/[0.04] px-2.5 py-1 text-[10px] text-white/55">
              {settings.execution_mode === "online"
                ? "Cloud only (Gemini 4 Live → REST → OpenRouter → NVIDIA). Never calls Ollama."
                : settings.execution_mode === "mix"
                  ? "Cloud first in hierarchy order, then auto-fallback to local Ollama if cloud fails."
                  : "100% local Ollama (qwen3-vl:4b). Zero cloud API calls."}
            </div>

            <div className="flex flex-col gap-1.5">
              <div className="flex items-center justify-between px-0.5">
                <span className="text-[10px] font-semibold uppercase tracking-wider text-white/45">
                  API Keys & Endpoints
                </span>
                <button
                  onClick={() => setShowKeys((v) => !v)}
                  className="flex items-center gap-1 text-[10px] text-white/50 hover:text-white/80"
                >
                  {showKeys ? <EyeOff className="h-3 w-3" /> : <Eye className="h-3 w-3" />}
                  {showKeys ? "Hide" : "Show"}
                </button>
              </div>
              <input
                type={showKeys ? "text" : "password"}
                placeholder="Google Gemini API Key (AIza… or AQ.…)"
                value={settings.gemini_api_key}
                onChange={(e) => onChange({ ...settings, gemini_api_key: e.target.value })}
                className={inputCls}
              />
              <input
                type={showKeys ? "text" : "password"}
                placeholder="OpenRouter API Key (sk-or-…)"
                value={settings.openrouter_api_key}
                onChange={(e) => onChange({ ...settings, openrouter_api_key: e.target.value })}
                className={inputCls}
              />
              <input
                type={showKeys ? "text" : "password"}
                placeholder="NVIDIA NIM API Key (nvapi-…)"
                value={settings.nvidia_api_key}
                onChange={(e) => onChange({ ...settings, nvidia_api_key: e.target.value })}
                className={inputCls}
              />
              <div className="grid grid-cols-2 gap-1.5">
                <input
                  type="text"
                  placeholder="Custom Base URL"
                  value={settings.custom_base_url}
                  onChange={(e) => onChange({ ...settings, custom_base_url: e.target.value })}
                  className={inputCls}
                />
                <input
                  type={showKeys ? "text" : "password"}
                  placeholder="Custom API Key"
                  value={settings.custom_api_key}
                  onChange={(e) => onChange({ ...settings, custom_api_key: e.target.value })}
                  className={inputCls}
                />
              </div>
              <input
                type="text"
                placeholder="Ollama URL (http://127.0.0.1:11434)"
                value={settings.ollama_base_url}
                onChange={(e) => onChange({ ...settings, ollama_base_url: e.target.value })}
                className={inputCls}
              />
            </div>

            <div>
              <div className="mb-1 flex items-center justify-between">
                <span className="text-[10px] font-semibold uppercase tracking-wider text-white/45">
                  Provider Hierarchy (Top → Bottom)
                </span>
                <button
                  onClick={handleTest}
                  disabled={testing}
                  className="flex items-center gap-1 rounded-lg border border-sky-400/30 bg-sky-500/10 px-2 py-0.5 text-[10px] font-medium text-sky-300 transition hover:bg-sky-500/20"
                >
                  <CheckCircle2 className="h-3 w-3" />
                  {testing ? "Testing…" : "Test Connection"}
                </button>
              </div>
              {testStatus && (
                <div className="mb-1.5 rounded-lg bg-white/[0.05] px-2 py-1 text-[10px] text-sky-200">
                  {testStatus}
                </div>
              )}
              <div className="flex flex-col gap-1">
                {settings.provider_order.map((p, idx) => {
                  const meta = PROVIDER_META[p];
                  if (!meta) return null;
                  return (
                    <div
                      key={p}
                      className="flex items-center justify-between rounded-xl border border-white/10 bg-white/[0.04] px-2.5 py-1.5"
                    >
                      <div className="flex items-center gap-2">
                        <span className="text-[10px] font-bold text-sky-300">#{idx + 1}</span>
                        <span className="text-[11px] font-medium">{meta.name}</span>
                        <span
                          className={`rounded px-1.5 py-0.5 text-[9px] ${
                            hasKey(p)
                              ? "bg-emerald-500/20 text-emerald-300"
                              : "bg-white/10 text-white/35"
                          }`}
                        >
                          {hasKey(p) ? "Ready" : "No Key"}
                        </span>
                      </div>
                      <div className="flex gap-1">
                        <button
                          onClick={() => moveProvider(idx, -1)}
                          disabled={idx === 0}
                          className="rounded bg-white/[0.06] p-1 hover:bg-white/15 disabled:opacity-25"
                        >
                          <ArrowUp className="h-3 w-3" />
                        </button>
                        <button
                          onClick={() => moveProvider(idx, 1)}
                          disabled={idx === settings.provider_order.length - 1}
                          className="rounded bg-white/[0.06] p-1 hover:bg-white/15 disabled:opacity-25"
                        >
                          <ArrowDown className="h-3 w-3" />
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          </div>
        )}

        {tab === "voice" && (
          <div className="flex flex-col gap-2">
            <div className="flex items-center justify-between rounded-xl border border-white/10 bg-white/[0.04] px-3 py-2.5">
              <div>
                <div className="text-[11px] font-semibold">Global Toggle Hotkey</div>
                <div className="text-[10px] text-white/45">Auto-falls back to Alt+Space if reserved</div>
              </div>
              <span className="rounded-lg border border-sky-400/40 bg-sky-500/15 px-2.5 py-1 text-[11px] font-semibold text-sky-300">
                {hotkey}
              </span>
            </div>
            <Toggle
              label="Continuous Voice Listening"
              desc="Native Rust mic + Gemini audio STT (works while collapsed)"
              checked={settings.continuous_voice}
              onToggle={() =>
                onChange({ ...settings, continuous_voice: !settings.continuous_voice })
              }
            />
            <div className="rounded-xl border border-white/10 bg-white/[0.04] p-2.5">
              <div className="mb-1 flex items-center justify-between">
                <span className="text-[11px] font-semibold">Microphone Input</span>
                <button
                  onClick={loadMics}
                  className="flex items-center gap-1 text-[10px] text-sky-300 hover:underline"
                >
                  <RefreshCw className="h-3 w-3" />
                  Refresh
                </button>
              </div>
              <div className="mb-1.5 text-[10px] text-emerald-300/90">
                Active: {activeMic}
              </div>
              <select
                value={settings.mic_device}
                onChange={(e) => {
                  onChange({ ...settings, mic_device: e.target.value });
                  window.setTimeout(loadMics, 550);
                }}
                className="w-full rounded-lg border border-white/10 bg-[#14141a] px-2 py-1.5 text-[11px] text-white outline-none"
              >
                <option value="">Auto (Skips Virtual Cables)</option>
                {micDevices.map((d) => (
                  <option key={d} value={d}>
                    {d}
                  </option>
                ))}
              </select>
            </div>
            <div className="rounded-xl border border-white/10 bg-white/[0.03] px-3 py-2.5 text-[10.5px] leading-relaxed text-white/60">
              <strong className="text-white/90">Jiwa-Style Fast Commands (&lt;30ms):</strong> Try{" "}
              <em>“snap chrome left”</em>, <em>“chrome aur notepad side by side laga do”</em>,{" "}
              <em>“screenshot lo”</em>, <em>“neeche scroll karo”</em>, <em>“aawaz badhao”</em>,{" "}
              <em>“previous app”</em>, or <em>“resume task”</em>.
              <br />
              <strong className="text-white/90">Kill Switch:</strong> Tap{" "}
              <code>Esc</code> once to pause, or double-tap <code>Esc</code> to abort immediately.
            </div>
          </div>
        )}

        {tab === "safety" && (
          <div className="flex flex-col gap-2">
            <Toggle
              label="Dry-Run Preview Mode"
              desc="Show AI Companion Cursor & intent pill without real clicks"
              checked={settings.dry_run}
              onToggle={() => onChange({ ...settings, dry_run: !settings.dry_run })}
            />
            <Toggle
              label="AI Companion Cursor"
              desc="Animated glowing pointer, bounding box & click ripple"
              checked={settings.companion_cursor}
              onToggle={() =>
                onChange({ ...settings, companion_cursor: !settings.companion_cursor })
              }
            />
            <Toggle
              label="App Tool Integrations"
              desc="Allow Blender bpy scripts, PDF creation & PowerShell tools"
              checked={settings.app_tools_enabled}
              onToggle={() =>
                onChange({ ...settings, app_tools_enabled: !settings.app_tools_enabled })
              }
            />

            <div className="rounded-xl border border-white/10 bg-white/[0.04] p-2.5">
              <div className="mb-1.5 flex items-center justify-between">
                <span className="text-[11px] font-semibold">Background Target Window</span>
                <button
                  onClick={loadWindows}
                  className="flex items-center gap-1 text-[10px] text-sky-300 hover:underline"
                >
                  <RefreshCw className="h-3 w-3" />
                  Refresh
                </button>
              </div>
              <select
                value={settings.background_hwnd ?? ""}
                onChange={(e) => {
                  const val = e.target.value;
                  if (!val) {
                    onChange({ ...settings, background_hwnd: null, background_title: "" });
                  } else {
                    const win = windows.find((w) => String(w.hwnd) === val);
                    onChange({
                      ...settings,
                      background_hwnd: win?.hwnd ?? null,
                      background_title: win?.title ?? "",
                    });
                  }
                }}
                className="w-full rounded-lg border border-white/10 bg-[#14141a] px-2 py-1.5 text-[11px] text-white outline-none"
              >
                <option value="">Active Desktop (Default)</option>
                {windows.map((w) => (
                  <option key={w.hwnd} value={w.hwnd}>
                    {w.process ? `[${w.process}] ` : ""}{w.title}
                  </option>
                ))}
              </select>
            </div>

            <div>
              <span className="mb-1 block text-[10px] font-semibold uppercase tracking-wider text-white/45">
                Safety Confirmation Gate
              </span>
              <div className="grid grid-cols-3 gap-1.5">
                {(["matters", "all", "never"] as ReviewMode[]).map((m) => (
                  <button
                    key={m}
                    onClick={() => onChange({ ...settings, review_mode: m })}
                    className={`rounded-xl border py-1.5 text-[11px] font-medium capitalize transition ${
                      settings.review_mode === m
                        ? "border-amber-400/60 bg-amber-400/15 text-amber-200"
                        : "border-white/10 bg-white/[0.03] text-white/55"
                    }`}
                  >
                    {m === "matters" ? "Smart" : m}
                  </button>
                ))}
              </div>
            </div>
          </div>
        )}

        {tab === "appearance" && (
          <div className="flex flex-col gap-2">
            <div>
              <span className="mb-1.5 block text-[10px] font-semibold uppercase tracking-wider text-white/45">
                Companion Cursor Glow Color
              </span>
              <div className="grid grid-cols-4 gap-1.5">
                {GLOW_COLORS.map((c) => (
                  <button
                    key={c.id}
                    onClick={() => onChange({ ...settings, cursor_color: c.id })}
                    className={`flex flex-col items-center gap-1 rounded-xl border py-2 text-[10px] transition ${
                      settings.cursor_color === c.id
                        ? "border-sky-400/70 bg-white/10 text-white"
                        : "border-white/10 bg-white/[0.03] text-white/55"
                    }`}
                  >
                    <span className={`h-3.5 w-3.5 rounded-full ${c.dot}`} />
                    {c.label}
                  </button>
                ))}
              </div>
            </div>
            <Toggle
              label="Compact Idle Pill"
              desc="Slightly tighter top capsule width"
              checked={settings.compact_pill}
              onToggle={() => onChange({ ...settings, compact_pill: !settings.compact_pill })}
            />
            <Toggle
              label="Sound Effects"
              desc="Subtle feedback tones on activation"
              checked={settings.sound_effects}
              onToggle={() => onChange({ ...settings, sound_effects: !settings.sound_effects })}
            />
            <Toggle
              label="Launch on Windows Startup"
              desc="Automatically start Opensky Island at sign-in"
              checked={settings.launch_on_startup}
              onToggle={() =>
                onChange({ ...settings, launch_on_startup: !settings.launch_on_startup })
              }
            />
          </div>
        )}
      </div>

      {/* Footer Save */}
      <button
        onClick={onSave}
        className="mt-2.5 flex w-full items-center justify-center gap-1.5 rounded-2xl bg-sky-500 py-2 text-xs font-semibold text-white transition hover:bg-sky-400"
      >
        <Save className="h-3.5 w-3.5" />
        {savedFlash ? "Saved & Applied!" : "Save Settings"}
      </button>
    </motion.div>
  );
};
