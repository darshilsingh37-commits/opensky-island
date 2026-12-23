import React from "react";
import { motion } from "framer-motion";

interface AudioEqualizerProps {
  level: number;
  active: boolean;
  bars?: number;
  compact?: boolean;
}

const WEIGHTS = [0.45, 0.78, 1.0, 0.82, 0.56, 0.92, 0.64];

export const AudioEqualizer: React.FC<AudioEqualizerProps> = ({
  level,
  active,
  bars = 5,
  compact = false,
}) => {
  const maxH = compact ? 14 : 26;
  const minH = compact ? 3 : 4;

  return (
    <div className="flex items-center gap-[2.5px]">
      {Array.from({ length: bars }).map((_, idx) => {
        const w = WEIGHTS[idx % WEIGHTS.length];
        const target = active
          ? Math.max(minH, Math.min(maxH, minH + level * maxH * w))
          : minH + (idx % 2 === 0 ? 1 : 2);
        return (
          <motion.span
            key={idx}
            className="w-[2.5px] rounded-full bg-gradient-to-t from-sky-400 to-cyan-200"
            animate={{
              height: target,
              opacity: active ? 0.95 : 0.45,
            }}
            transition={{
              type: "spring",
              stiffness: 420,
              damping: 26,
            }}
          />
        );
      })}
    </div>
  );
};
