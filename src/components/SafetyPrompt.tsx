import React from "react";
import { ShieldAlert, Check, X } from "lucide-react";
import type { PendingApproval } from "../types";

interface SafetyPromptProps {
  approval: PendingApproval;
  onDecision: (id: string, approved: boolean) => void;
}

export const SafetyPrompt: React.FC<SafetyPromptProps> = ({
  approval,
  onDecision,
}) => {
  return (
    <div className="rounded-2xl border border-amber-400/30 bg-amber-500/10 p-3 text-white">
      <div className="flex items-start gap-2.5">
        <div className="mt-0.5 rounded-lg bg-amber-400/20 p-1.5 text-amber-300">
          <ShieldAlert className="h-4 w-4" />
        </div>
        <div className="min-w-0 flex-1">
          <div className="text-[11px] font-semibold uppercase tracking-wider text-amber-300">
            Approval Required · {approval.action}
          </div>
          <div className="mt-0.5 truncate text-xs font-medium text-white/95">
            {approval.summary}
          </div>
          <div className="mt-0.5 text-[11px] text-white/60">
            {approval.risk_reason}
            {approval.x !== null && approval.y !== null
              ? ` (${approval.x}, ${approval.y})`
              : ""}
          </div>
        </div>
      </div>
      <div className="mt-3 flex gap-2">
        <button
          onClick={() => onDecision(approval.id, true)}
          className="flex flex-1 items-center justify-center gap-1.5 rounded-xl bg-emerald-500/90 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-emerald-400"
        >
          <Check className="h-3.5 w-3.5" />
          Approve
        </button>
        <button
          onClick={() => onDecision(approval.id, false)}
          className="flex flex-1 items-center justify-center gap-1.5 rounded-xl bg-white/10 px-3 py-1.5 text-xs font-semibold text-white/90 transition hover:bg-rose-500/80 hover:text-white"
        >
          <X className="h-3.5 w-3.5" />
          Deny
        </button>
      </div>
    </div>
  );
};
