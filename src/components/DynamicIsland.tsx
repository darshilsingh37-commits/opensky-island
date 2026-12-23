import React, { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { motion, AnimatePresence } from "framer-motion";
import {
  Mic,
  MicOff,
  Send,
  Settings,
  X,
  Activity,
  ChevronUp,
} from "lucide-react";
import { AudioEqualizer } from "./AudioEqualizer";
import { ActionLog } from "./ActionLog";
import { SafetyPrompt } from "./SafetyPrompt";
import { FloatingSettingsPopover } from "./FloatingSettingsPopover";
import type {
  AgentPhase,
  AppSettings,
  IslandMode,
  LogEntry,
  PendingApproval,
} from "../types";

interface DynamicIslandProps {
  mode: IslandMode;
  phase: AgentPhase;
  statusMessage: string;
  audioLevel: number;
  voiceSpeech: boolean;
  voiceStatus: "idle" | "listening" | "transcribing" | "error";
  micPaused: boolean;
  transcript: string;
  logs: LogEntry[];
  approval: PendingApproval | null;
  settings: AppSettings;
  hotkey: string;
  showSettings: boolean;
  savedFlash: boolean;
  onModeChange: (mode: IslandMode) => void;
  onShowSettingsChange: (show: boolean) => void;
  onTranscriptChange: (value: string) => void;
  onSubmit: (text: string) => void;
  onCancel: () => void;
  onApprovalDecision: (id: string, approved: boolean) => void;
  onSettingsChange: (next: AppSettings) => void;
  onSaveSettings: () => void;
  onToggleMic: () => void;
}

const SPRING = {
  type: "spring" as const,
  stiffness: 420,
  damping: 32,
  mass: 0.8,
};

export const DynamicIsland: React.FC<DynamicIslandProps> = ({
  mode,
  phase,
  statusMessage,
  audioLevel,
  voiceSpeech,
  voiceStatus,
  micPaused,
  transcript,
  logs,
  approval,
  settings,
  hotkey,
  showSettings,
  savedFlash,
  onModeChange,
  onShowSettingsChange,
  onTranscriptChange,
  onSubmit,
  onCancel,
  onApprovalDecision,
  onSettingsChange,
  onSaveSettings,
  onToggleMic,
}) => {
  const inputRef = useRef<HTMLInputElement>(null);
  const [hovered, setHovered] = useState(false);

  useEffect(() => {
    if (mode === "listening") {
      setTimeout(() => inputRef.current?.focus(), 60);
    }
  }, [mode]);

  const speechActive = !micPaused && (voiceSpeech || voiceStatus === "listening");
  const isTranscribing = voiceStatus === "transcribing";

  const idleW = settings.compact_pill ? 132 : hovered ? 210 : 148;
  const dim =
    mode === "idle"
      ? { w: idleW, h: 34, r: 999 }
      : mode === "listening"
        ? { w: 390, h: 72, r: 36 }
        : { w: 460, h: 380, r: 28 };

  // Sync exact visible bounds to Rust for zero-lag per-pixel click-through
  useEffect(() => {
    invoke("set_interactive_bounds", {
      pillW: dim.w,
      pillH: dim.h,
      showSettings,
    }).catch(() => {});
  }, [dim.w, dim.h, showSettings]);

  const isThinking = phase === "thinking" || phase === "acting";
  const dotColor =
    phase === "error"
      ? "bg-rose-400 shadow-[0_0_10px_rgba(251,113,133,0.9)]"
      : phase === "approval"
        ? "bg-amber-400 shadow-[0_0_10px_rgba(251,191,36,0.9)]"
        : isThinking
          ? "bg-violet-400 shadow-[0_0_10px_rgba(167,139,250,0.9)]"
          : micPaused
            ? "bg-slate-500"
            : "bg-sky-400 shadow-[0_0_10px_rgba(56,189,248,0.9)]";

  const modeBadge = settings.dry_run
    ? "DRY"
    : settings.background_hwnd
      ? "BG"
      : settings.execution_mode === "offline"
        ? "OFF"
        : settings.execution_mode === "mix"
          ? "MIX"
          : "LIVE";

  const cycleExecutionMode = (e: React.MouseEvent) => {
    e.stopPropagation();
    if (settings.dry_run || settings.background_hwnd) {
      onShowSettingsChange(true);
      return;
    }
    const order = ["online", "mix", "offline"] as const;
    const idx = order.indexOf(settings.execution_mode);
    const nextMode = order[(idx + 1) % order.length];
    onSettingsChange({ ...settings, execution_mode: nextMode });
  };

  return (
    <div className="pointer-events-none flex h-full w-full flex-col items-center gap-2.5 pt-1">
      {/* Zero-Lag Dynamic Island Pill (inside fixed 640x560 canvas) */}
      <motion.div
        layout
        initial={false}
        animate={{
          width: dim.w,
          height: dim.h,
          borderRadius: dim.r,
        }}
        transition={SPRING}
        onMouseEnter={() => {
          setHovered(true);
          invoke("set_click_through", { ignore: false }).catch(() => {});
        }}
        onMouseLeave={() => {
          setHovered(false);
        }}
        className={`island-glass pointer-events-auto overflow-hidden text-white ${
          isThinking ? "shimmer-ring" : ""
        }`}
      >
        <AnimatePresence mode="wait">
          {/* STATE 1: COLLAPSED IDLE PILL */}
          {mode === "idle" && (
            <motion.div
              key="idle"
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.14 }}
              className="flex h-full w-full items-center justify-between px-3"
            >
              <button
                onClick={() => onModeChange("listening")}
                className="flex flex-1 cursor-pointer items-center gap-2"
                title={`Opensky Island (${hotkey})`}
              >
                <span
                  className={`h-2 w-2 rounded-full ${dotColor} ${
                    speechActive && !isThinking ? "animate-pulse" : ""
                  }`}
                />
                <span className="text-[11px] font-medium tracking-tight text-white/85">
                  {isThinking
                    ? "Working"
                    : isTranscribing
                      ? "Hearing…"
                      : phase === "approval"
                        ? "Review"
                        : micPaused
                          ? "Muted"
                          : speechActive
                            ? "Listening"
                            : "Opensky"}
                </span>
              </button>

              {hovered ? (
                <div className="flex items-center gap-1.5">
                  <button
                    onClick={cycleExecutionMode}
                    className="rounded-md bg-white/10 px-1.5 py-0.5 text-[9px] font-bold text-sky-300 transition hover:bg-white/20"
                    title="Click to cycle Online / Mix / Offline"
                  >
                    {modeBadge}
                  </button>
                  <button
                    onClick={() => onShowSettingsChange(!showSettings)}
                    className="flex h-5 w-5 items-center justify-center rounded-full bg-white/10 text-white/80 hover:bg-white/20"
                    title="Settings"
                  >
                    <Settings className="h-3 w-3" />
                  </button>
                </div>
              ) : (
                <AudioEqualizer
                  level={audioLevel}
                  active={!micPaused && (audioLevel > 0.08 || isThinking || speechActive)}
                  bars={4}
                  compact
                />
              )}
            </motion.div>
          )}

          {/* STATE 2: ACTIVE LISTENING / THINKING PILL */}
          {mode === "listening" && (
            <motion.div
              key="listening"
              initial={{ opacity: 0, scale: 0.96 }}
              animate={{ opacity: 1, scale: 1 }}
              exit={{ opacity: 0, scale: 0.96 }}
              transition={{ duration: 0.16 }}
              className="flex h-full w-full items-center gap-2.5 px-3.5"
            >
              <button
                onClick={() => {
                  if (voiceStatus === "listening") {
                    invoke("flush_voice_utterance").catch(() => {});
                  } else {
                    onToggleMic();
                  }
                }}
                className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-white/[0.08] text-sky-300 transition hover:bg-white/[0.15]"
                title={voiceStatus === "listening" ? "Finish speaking & send" : micPaused ? "Resume mic" : "Pause mic"}
              >
                {micPaused ? (
                  <MicOff className="h-4 w-4 text-white/50" />
                ) : (
                  <Mic className={`h-4 w-4 ${speechActive ? "animate-pulse" : ""}`} />
                )}
              </button>

              <div className="flex min-w-0 flex-1 flex-col">
                <form
                  onSubmit={(e) => {
                    e.preventDefault();
                    if (transcript.trim()) onSubmit(transcript.trim());
                  }}
                  className="flex items-center gap-1.5"
                >
                  <input
                    ref={inputRef}
                    value={transcript}
                    onChange={(e) => onTranscriptChange(e.target.value)}
                    placeholder={
                      isThinking
                        ? statusMessage
                        : "Speak or type… (e.g. make a 3D car in Blender)"
                    }
                    className="w-full bg-transparent text-xs text-white placeholder-white/40 outline-none"
                  />
                </form>
                <div className="mt-1 flex items-center justify-between">
                  <AudioEqualizer level={audioLevel} active={!micPaused} bars={6} compact />
                  <span className="truncate text-[10px] text-white/45">
                    {statusMessage || `${modeBadge} · Esc×2 abort`}
                  </span>
                </div>
              </div>

              <div className="flex shrink-0 items-center gap-1">
                {transcript.trim() ? (
                  <button
                    onClick={() => onSubmit(transcript.trim())}
                    className="flex h-7 w-7 items-center justify-center rounded-full bg-sky-500 text-white hover:bg-sky-400"
                    title="Send"
                  >
                    <Send className="h-3.5 w-3.5" />
                  </button>
                ) : (
                  <button
                    onClick={() => onModeChange("expanded")}
                    className="flex h-7 w-7 items-center justify-center rounded-full bg-white/[0.08] text-white/75 hover:bg-white/15"
                    title="Action Timeline"
                  >
                    <Activity className="h-3.5 w-3.5" />
                  </button>
                )}
                <button
                  onClick={() => onShowSettingsChange(!showSettings)}
                  className="flex h-7 w-7 items-center justify-center rounded-full bg-white/[0.08] text-white/70 hover:bg-white/15"
                  title="Settings"
                >
                  <Settings className="h-3.5 w-3.5" />
                </button>
                <button
                  onClick={() => {
                    onCancel();
                    onModeChange("idle");
                  }}
                  className="flex h-7 w-7 items-center justify-center rounded-full bg-white/[0.08] text-white/60 hover:bg-rose-500/75 hover:text-white"
                  title="Cancel"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </div>
            </motion.div>
          )}

          {/* STATE 3: EXPANDED ACTION CARD */}
          {mode === "expanded" && (
            <motion.div
              key="expanded"
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.16 }}
              className="flex h-full w-full flex-col p-3.5"
            >
              <div className="flex items-center justify-between pb-2.5">
                <div className="flex items-center gap-2">
                  <span className={`h-2 w-2 rounded-full ${dotColor}`} />
                  <span className="text-xs font-semibold tracking-tight">Opensky Island</span>
                  <button
                    onClick={cycleExecutionMode}
                    className="rounded-md bg-white/10 px-1.5 py-0.5 text-[9px] font-bold text-sky-300 transition hover:bg-white/20"
                    title="Click to cycle Online / Mix / Offline"
                  >
                    {modeBadge}
                  </button>
                </div>
                <div className="flex items-center gap-1.5">
                  <button
                    onClick={() => onShowSettingsChange(!showSettings)}
                    className={`flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium transition ${
                      showSettings
                        ? "bg-sky-500/20 text-sky-200"
                        : "bg-white/[0.06] text-white/70 hover:bg-white/15"
                    }`}
                  >
                    <Settings className="h-3 w-3" />
                    Settings
                  </button>
                  <button
                    onClick={() => {
                      onShowSettingsChange(false);
                      onModeChange("idle");
                    }}
                    className="flex h-6 w-6 items-center justify-center rounded-full bg-white/[0.08] text-white/60 hover:bg-white/20 hover:text-white"
                    title="Collapse"
                  >
                    <ChevronUp className="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>

              <div className="min-h-0 flex-1 overflow-y-auto pr-1">
                <div className="flex flex-col gap-2">
                  {approval && (
                    <SafetyPrompt approval={approval} onDecision={onApprovalDecision} />
                  )}
                  <ActionLog logs={logs} />
                </div>
              </div>

              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  if (transcript.trim()) onSubmit(transcript.trim());
                }}
                className="mt-2.5 flex items-center gap-2 rounded-2xl border border-white/10 bg-white/[0.05] px-3 py-1.5"
              >
                <input
                  value={transcript}
                  onChange={(e) => onTranscriptChange(e.target.value)}
                  placeholder="Command… (Blender, PDF, click, or scroll)"
                  className="min-w-0 flex-1 bg-transparent text-xs text-white placeholder-white/35 outline-none"
                />
                {isThinking ? (
                  <button
                    type="button"
                    onClick={onCancel}
                    className="rounded-lg bg-rose-500/80 px-2 py-1 text-[10px] font-semibold text-white hover:bg-rose-400"
                  >
                    Stop
                  </button>
                ) : (
                  <button
                    type="submit"
                    className="flex h-6 w-6 items-center justify-center rounded-lg bg-sky-500 text-white hover:bg-sky-400"
                  >
                    <Send className="h-3 w-3" />
                  </button>
                )}
              </form>
            </motion.div>
          )}
        </AnimatePresence>
      </motion.div>

      {/* Floating Glass Settings Popover right beneath the pill (zero window resize!) */}
      <AnimatePresence>
        {showSettings && (
          <FloatingSettingsPopover
            settings={settings}
            hotkey={hotkey}
            onChange={onSettingsChange}
            onSave={onSaveSettings}
            onClose={() => onShowSettingsChange(false)}
            savedFlash={savedFlash}
          />
        )}
      </AnimatePresence>
    </div>
  );
};
