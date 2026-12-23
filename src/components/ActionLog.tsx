import React from "react";
import {
  Zap,
  Brain,
  MousePointerClick,
  ShieldAlert,
  CheckCircle2,
  AlertCircle,
  Eye,
  Info,
} from "lucide-react";
import type { LogEntry, LogStatus } from "../types";

const ICON_MAP: Record<LogStatus, React.ReactNode> = {
  info: <Info className="h-3.5 w-3.5 text-slate-400" />,
  fast_lane: <Zap className="h-3.5 w-3.5 text-sky-400" />,
  thinking: <Brain className="h-3.5 w-3.5 text-violet-400" />,
  acting: <MousePointerClick className="h-3.5 w-3.5 text-cyan-300" />,
  approval: <ShieldAlert className="h-3.5 w-3.5 text-amber-300" />,
  verified: <Eye className="h-3.5 w-3.5 text-emerald-300" />,
  done: <CheckCircle2 className="h-3.5 w-3.5 text-emerald-400" />,
  error: <AlertCircle className="h-3.5 w-3.5 text-rose-400" />,
};

export const ActionLog: React.FC<{ logs: LogEntry[] }> = ({ logs }) => {
  if (logs.length === 0) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-1.5 py-8 text-center text-xs text-white/40">
        <span>No actions yet</span>
        <span className="text-[11px] text-white/30">
          Try “open calculator”, “scroll down”, or ask a screen question
        </span>
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-1.5">
      {logs.map((entry) => (
        <div
          key={entry.id}
          className="flex items-start gap-2 rounded-xl border border-white/[0.06] bg-white/[0.03] px-2.5 py-2"
        >
          <div className="mt-0.5 shrink-0">{ICON_MAP[entry.status]}</div>
          <div className="min-w-0 flex-1">
            <div className="flex items-center justify-between gap-2">
              <span className="truncate text-[11px] font-semibold text-white/90">
                {entry.title}
              </span>
              <span className="shrink-0 text-[10px] text-white/35">
                {new Date(entry.timestamp_ms).toLocaleTimeString([], {
                  hour: "2-digit",
                  minute: "2-digit",
                  second: "2-digit",
                })}
              </span>
            </div>
            <p className="mt-0.5 break-words text-[11px] leading-snug text-white/60">
              {entry.detail}
            </p>
          </div>
        </div>
      ))}
    </div>
  );
};
