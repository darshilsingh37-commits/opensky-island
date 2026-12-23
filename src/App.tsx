import React, { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { DynamicIsland } from "./components/DynamicIsland";
import { ReticleOverlay } from "./components/ReticleOverlay";
import type {
  AgentPhase,
  AppSettings,
  IslandMode,
  LogEntry,
  PendingApproval,
} from "./types";

const DEFAULT_SETTINGS: AppSettings = {
  execution_mode: "online",
  provider_order: ["gemini", "open_router", "nvidia", "open_ai_compat"],
  provider: "auto",
  nvidia_api_key: "",
  gemini_api_key: "",
  openrouter_api_key: "",
  custom_base_url: "https://api.openai.com/v1",
  custom_api_key: "",
  ollama_base_url: "http://127.0.0.1:11434",
  review_mode: "matters",
  auto_collapse_ms: 4200,
  dry_run: false,
  background_hwnd: null,
  background_title: "",
  companion_cursor: true,
  app_tools_enabled: true,
  continuous_voice: true,
  mic_device: "",
  cursor_color: "cyan",
  compact_pill: false,
  sound_effects: true,
  launch_on_startup: false,
};

export function App() {
  const view = new URLSearchParams(window.location.search).get("view");
  if (view === "reticle") {
    return <ReticleOverlay />;
  }

  const [mode, setMode] = useState<IslandMode>("idle");
  const [phase, setPhase] = useState<AgentPhase>("idle");
  const [statusMessage, setStatusMessage] = useState("");
  const [audioLevel, setAudioLevel] = useState(0);
  const [voiceSpeech, setVoiceSpeech] = useState(false);
  const [voiceStatus, setVoiceStatus] = useState<"idle" | "listening" | "transcribing" | "error">("idle");
  const [micPaused, setMicPaused] = useState(false);
  const [transcript, setTranscript] = useState("");
  const [logs, setLogs] = useState<LogEntry[]>([]);
  const [approval, setApproval] = useState<PendingApproval | null>(null);
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [hotkey, setHotkey] = useState("Ctrl+Space");
  const [showSettings, setShowSettings] = useState(false);
  const [savedFlash, setSavedFlash] = useState(false);

  const modeRef = useRef<IslandMode>("idle");
  const settingsRef = useRef<boolean>(false);
  const soundRef = useRef<boolean>(true);
  const autoCollapseMsRef = useRef<number>(4200);
  const collapseTimer = useRef<number | null>(null);
  const saveDebounceRef = useRef<number | null>(null);
  const lastLocalJsonRef = useRef<string>("");

  const playChime = useCallback((freq: number, duration = 0.08) => {
    if (!soundRef.current) return;
    try {
      const ctx = new (window.AudioContext || (window as any).webkitAudioContext)();
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = "sine";
      osc.frequency.value = freq;
      gain.gain.setValueAtTime(0.04, ctx.currentTime);
      gain.gain.exponentialRampToValueAtTime(0.0001, ctx.currentTime + duration);
      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.start();
      osc.stop(ctx.currentTime + duration);
    } catch {
      // audio context unavailable
    }
  }, []);

  useEffect(() => {
    modeRef.current = mode;
    // Allow keyboard input when expanded/listening; restore WS_EX_NOACTIVATE when idle!
    invoke("set_activatable", { activatable: mode !== "idle" || settingsRef.current }).catch(() => {});
    // Keep native Rust cpal voice listener active whenever Listening pill is open.
    invoke("set_voice_listening", { active: mode === "listening" }).catch(() => {});
  }, [mode]);
  useEffect(() => {
    settingsRef.current = showSettings;
    invoke("set_activatable", { activatable: showSettings || modeRef.current !== "idle" }).catch(() => {});
  }, [showSettings]);
  useEffect(() => {
    soundRef.current = settings.sound_effects;
    autoCollapseMsRef.current = settings.auto_collapse_ms || 4200;
  }, [settings.sound_effects, settings.auto_collapse_ms]);

  const changeMode = useCallback((next: IslandMode) => {
    setMode(next);
    if (next !== "idle") {
      playChime(580, 0.06);
      invoke("focus_island").catch(() => {});
    }
  }, [playChime]);

  useEffect(() => {
    invoke<AppSettings>("get_settings")
      .then((s) => setSettings({ ...DEFAULT_SETTINGS, ...s }))
      .catch(() => {});
    invoke<string>("get_active_hotkey")
      .then((h) => setHotkey(h))
      .catch(() => {});
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        invoke("cancel_task").catch(() => {});
        setApproval(null);
        setShowSettings(false);
        setPhase("idle");
        changeMode("idle");
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [changeMode]);

  useEffect(() => {
    const unlisteners: Promise<() => void>[] = [];

    unlisteners.push(
      listen("toggle-island", () => {
        if (modeRef.current === "idle") {
          changeMode("listening");
        } else {
          setShowSettings(false);
          changeMode("idle");
        }
      }),
    );

    unlisteners.push(
      listen("emergency-stop", () => {
        setApproval(null);
        setShowSettings(false);
        setPhase("idle");
        setStatusMessage("Aborted (Esc×2)");
        changeMode("idle");
      }),
    );

    unlisteners.push(
      listen<AppSettings>("settings-updated", (e) => {
        // Ignore stale echoes while the user is actively typing/toggling locally.
        const incomingJson = JSON.stringify(e.payload);
        if (saveDebounceRef.current !== null || incomingJson === lastLocalJsonRef.current) {
          return;
        }
        setSettings({ ...DEFAULT_SETTINGS, ...e.payload });
      }),
    );

    unlisteners.push(
      listen("open-settings", () => {
        if (modeRef.current === "expanded") {
          setMode("idle");
        }
        setShowSettings(true);
        invoke("focus_island").catch(() => {});
      }),
    );

    unlisteners.push(
      listen<boolean>("mic-paused", (e) => {
        setMicPaused(e.payload);
      }),
    );

    unlisteners.push(
      listen<{ level: number; speech: boolean }>("audio-level", (e) => {
        setAudioLevel(e.payload.level);
        setVoiceSpeech(Boolean(e.payload.speech));
      }),
    );

    unlisteners.push(
      listen<{ status: "idle" | "listening" | "transcribing" | "error"; text?: string; error?: string }>(
        "voice-status",
        (e) => {
          setVoiceStatus(e.payload.status);
          if (e.payload.status === "listening") {
            setStatusMessage("Listening…");
          } else if (e.payload.status === "transcribing") {
            setStatusMessage("Transcribing…");
          } else if (e.payload.status === "idle" && !e.payload.text) {
            setStatusMessage((prev) =>
              prev === "Listening…" || prev === "Transcribing…" ? "" : prev,
            );
          } else if (e.payload.status === "error" && e.payload.error) {
            setStatusMessage(e.payload.error);
          }
        },
      ),
    );

    unlisteners.push(
      listen<string>("voice-command", (e) => {
        setTranscript("");
        setPhase("thinking");
        setStatusMessage(`Heard: "${e.payload}"`);
        changeMode("expanded");
      }),
    );

    unlisteners.push(
      listen<LogEntry>("agent-log", (e) => {
        setLogs((prev) => [e.payload, ...prev].slice(0, 60));
      }),
    );

    unlisteners.push(
      listen<{ phase: AgentPhase; message: string }>("agent-phase", (e) => {
        setPhase(e.payload.phase);
        setStatusMessage(e.payload.message);

        if (collapseTimer.current) {
          window.clearTimeout(collapseTimer.current);
          collapseTimer.current = null;
        }

        if (e.payload.phase === "approval") {
          changeMode("expanded");
        } else if (e.payload.phase === "done") {
          collapseTimer.current = window.setTimeout(() => {
            if (!settingsRef.current) {
              changeMode("idle");
              setPhase("idle");
            }
          }, autoCollapseMsRef.current);
        }
      }),
    );

    unlisteners.push(
      listen<PendingApproval>("approval-request", (e) => {
        setApproval(e.payload);
        changeMode("expanded");
      }),
    );

    return () => {
      if (collapseTimer.current) window.clearTimeout(collapseTimer.current);
      unlisteners.forEach((p) => p.then((fn) => fn()));
    };
  }, [changeMode]);

  const handleSubmit = (text: string) => {
    setTranscript("");
    setPhase("thinking");
    setStatusMessage("Thinking…");
    if (modeRef.current !== "idle") {
      changeMode("expanded");
    }
    invoke("submit_command", { text }).catch(() => {});
  };

  const handleCancel = () => {
    invoke("cancel_task").catch(() => {});
    setApproval(null);
    setPhase("idle");
    setStatusMessage("");
  };

  const handleApprovalDecision = (id: string, approved: boolean) => {
    setApproval(null);
    invoke("resolve_approval", { id, approved }).catch(() => {});
  };

  // Auto-save every setting change immediately to Rust so toggles & Online/Mix/Offline NEVER feel "just for show".
  const handleSettingsChange = useCallback((next: AppSettings) => {
    setSettings(next);
    lastLocalJsonRef.current = JSON.stringify(next);
    if (saveDebounceRef.current) window.clearTimeout(saveDebounceRef.current);
    saveDebounceRef.current = window.setTimeout(() => {
      saveDebounceRef.current = null;
      invoke("save_settings", { settings: next })
        .then(() => {
          setSavedFlash(true);
          window.setTimeout(() => setSavedFlash(false), 900);
        })
        .catch(() => {});
    }, 180);
  }, []);

  const handleShowSettingsChange = useCallback((show: boolean) => {
    // Keep the floating 440px Settings popover cleanly inside the fixed 640x560 canvas (never clip!).
    if (show && modeRef.current === "expanded") {
      setMode("idle");
    }
    setShowSettings(show);
    if (show) {
      invoke("focus_island").catch(() => {});
    }
  }, []);

  const handleSaveSettings = () => {
    if (saveDebounceRef.current) {
      window.clearTimeout(saveDebounceRef.current);
      saveDebounceRef.current = null;
    }
    lastLocalJsonRef.current = JSON.stringify(settings);
    invoke("save_settings", { settings })
      .then(() => {
        playChime(740, 0.07);
        setSavedFlash(true);
        setTimeout(() => setSavedFlash(false), 1600);
      })
      .catch((err) => {
        setLogs((prev) => [
          {
            id: String(Date.now()),
            status: "error",
            title: "Save Failed",
            detail: String(err),
            timestamp_ms: Date.now(),
          },
          ...prev,
        ]);
      });
  };

  const handleToggleMic = () => {
    invoke<boolean>("toggle_mic_paused")
      .then((paused) => setMicPaused(paused))
      .catch(() => {});
  };

  return (
    <DynamicIsland
      mode={mode}
      phase={phase}
      statusMessage={statusMessage}
      audioLevel={audioLevel}
      voiceSpeech={voiceSpeech}
      voiceStatus={voiceStatus}
      micPaused={micPaused}
      transcript={transcript}
      logs={logs}
      approval={approval}
      settings={settings}
      hotkey={hotkey}
      showSettings={showSettings}
      savedFlash={savedFlash}
      onModeChange={changeMode}
      onShowSettingsChange={handleShowSettingsChange}
      onTranscriptChange={setTranscript}
      onSubmit={handleSubmit}
      onCancel={handleCancel}
      onApprovalDecision={handleApprovalDecision}
      onSettingsChange={handleSettingsChange}
      onSaveSettings={handleSaveSettings}
      onToggleMic={handleToggleMic}
    />
  );
}

export default App;
