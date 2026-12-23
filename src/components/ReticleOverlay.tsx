import React, { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { motion, AnimatePresence } from "framer-motion";
import type { ReticleEvent } from "../types";

const COLOR_HEX: Record<string, { main: string; glow: string }> = {
  cyan: { main: "#38bdf8", glow: "rgba(56,189,248,0.85)" },
  indigo: { main: "#818cf8", glow: "rgba(129,140,248,0.85)" },
  emerald: { main: "#34d399", glow: "rgba(52,211,153,0.85)" },
  amber: { main: "#fbbf24", glow: "rgba(251,191,36,0.85)" },
};

interface TrailPoint {
  id: number;
  x: number;
  y: number;
}

/**
 * Opensky 0.9.12 Peak Companion Cursor Overlay:
 * Glides smoothly from its previous coordinate to the exact target tip,
 * performs a crisp tap dip on click, highlights bounding boxes, and shows
 * a sleek frosted-glass intent badge next to the tip.
 */
export const ReticleOverlay: React.FC = () => {
  const [target, setTarget] = useState<ReticleEvent | null>(null);
  const [visible, setVisible] = useState(false);
  const [tapping, setTapping] = useState(false);
  const [trail, setTrail] = useState<TrailPoint[]>([]);

  useEffect(() => {
    let counter = 0;
    const unlistenShow = listen<ReticleEvent>("show-reticle", (e) => {
      const ev = e.payload;
      setTarget(ev);
      setVisible(true);
      if (ev.click_pulse) {
        setTapping(true);
        window.setTimeout(() => setTapping(false), 240);
      }
      const id = ++counter;
      setTrail((prev) => [...prev.slice(-6), { id, x: ev.x, y: ev.y }]);
      window.setTimeout(() => {
        setTrail((prev) => prev.filter((p) => p.id !== id));
      }, 460);
    });
    const unlistenHide = listen("hide-reticle", () => {
      setVisible(false);
    });
    return () => {
      unlistenShow.then((fn) => fn());
      unlistenHide.then((fn) => fn());
    };
  }, []);

  const palette = COLOR_HEX[target?.color ?? "cyan"] ?? COLOR_HEX.cyan;

  return (
    <div className="pointer-events-none fixed inset-0 overflow-hidden bg-transparent">
      {/* Subtle fading trail particles */}
      {trail.map((pt, i) => (
        <motion.div
          key={pt.id}
          initial={{ opacity: 0.45, scale: 1 }}
          animate={{ opacity: 0, scale: 0.25 }}
          transition={{ duration: 0.42 }}
          style={{
            position: "fixed",
            left: pt.x - 4,
            top: pt.y - 4,
            background: palette.main,
            boxShadow: `0 0 10px ${palette.glow}`,
            opacity: (i + 1) / (trail.length + 1),
          }}
          className="h-2 w-2 rounded-full"
        />
      ))}

      <AnimatePresence>
        {visible && target && (
          <>
            {/* Target Bounding Box */}
            {target.box_w && target.box_h && (
              <motion.div
                key={`box-${target.id}`}
                initial={{ opacity: 0, scale: 1.12 }}
                animate={{ opacity: 0.92, scale: 1 }}
                exit={{ opacity: 0, scale: 0.95 }}
                transition={{ duration: 0.18 }}
                style={{
                  position: "fixed",
                  left: target.x - target.box_w / 2,
                  top: target.y - target.box_h / 2,
                  width: target.box_w,
                  height: target.box_h,
                  borderColor: palette.main,
                  boxShadow: `0 0 0 1.5px rgba(255,255,255,0.65), 0 0 24px ${palette.glow}`,
                }}
                className="rounded-xl border-2"
              />
            )}

            {/* Concentric Click Ripple */}
            {target.click_pulse && (
              <motion.div
                key={`ripple-${target.id}`}
                initial={{ scale: 0.3, opacity: 0.95 }}
                animate={{ scale: 2.2, opacity: 0 }}
                transition={{ duration: 0.5, ease: "easeOut" }}
                style={{
                  position: "fixed",
                  left: target.x - 20,
                  top: target.y - 20,
                  borderColor: palette.main,
                  boxShadow: `0 0 20px ${palette.glow}`,
                }}
                className="h-10 w-10 rounded-full border-2"
              />
            )}

            {/* Opensky 0.9.12 Peak Pointer SVG (tip aligned precisely to x, y) */}
            <motion.div
              key="opensky-peak-cursor"
              initial={{ opacity: 0, scale: 0.7 }}
              animate={{
                opacity: 1,
                scale: 1,
                x: target.x,
                y: target.y,
              }}
              exit={{ opacity: 0, scale: 0.7 }}
              transition={{
                type: "spring",
                stiffness: 360,
                damping: 26,
                mass: 0.65,
              }}
              style={{
                position: "fixed",
                left: 0,
                top: 0,
              }}
              className="flex items-start"
            >
              <motion.svg
                width="34"
                height="27"
                viewBox="12 20 102 80"
                animate={{
                  rotate: -38,
                  scale: tapping ? 0.78 : 1,
                }}
                transition={{ duration: 0.14, ease: "easeOut" }}
                style={{
                  transformOrigin: "18.8px 1.1px",
                  marginLeft: "-18.8px",
                  marginTop: "-1.1px",
                  overflow: "visible",
                  filter: `drop-shadow(0 0 7px ${palette.glow}) drop-shadow(0 0 18px ${palette.glow})`,
                }}
              >
                <path
                  d="M18 87 65 29q4-5 7 1l37 57-38-24z"
                  fill={palette.main}
                  fillOpacity="0.88"
                  stroke="#ffffff"
                  strokeWidth="7"
                  strokeLinejoin="round"
                />
              </motion.svg>

              {/* Floating Frosted-Glass Intent Pill */}
              <motion.div
                initial={{ opacity: 0, x: -4 }}
                animate={{ opacity: 1, x: 0 }}
                className="ml-2 mt-4 whitespace-nowrap rounded-full border px-2.5 py-1 text-[11px] font-semibold text-white shadow-xl"
                style={{
                  background: "rgba(10, 10, 14, 0.90)",
                  backdropFilter: "blur(16px)",
                  borderColor: target.dry_run
                    ? "rgba(251,191,36,0.7)"
                    : "rgba(255,255,255,0.22)",
                }}
              >
                {target.dry_run ? "🛡 " : "✦ "}
                {target.label}
              </motion.div>
            </motion.div>
          </>
        )}
      </AnimatePresence>
    </div>
  );
};
