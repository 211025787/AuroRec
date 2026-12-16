import { useEffect, useRef, useState } from "react";

interface AudioLevelProps {
  /** Raw peak level in 0..1 emitted by the backend. */
  level: number;
  active: boolean;
}

/**
 * Animated microphone level indicator. Attack is nearly instant and release
 * decays exponentially so the bar feels like a native meter without needing a
 * high-frequency event stream.
 */
export function AudioLevel({ level, active }: AudioLevelProps) {
  const levelRef = useRef(level);
  levelRef.current = level;
  const activeRef = useRef(active);
  activeRef.current = active;
  const [display, setDisplay] = useState(0);

  useEffect(() => {
    let raf = 0;
    let current = 0;
    let last = performance.now();
    let lastPublish = 0;
    const tick = (now: number) => {
      const dt = Math.min(0.1, Math.max(0, (now - last) / 1000));
      last = now;
      const raw = activeRef.current ? Math.pow(Math.min(1, Math.max(0, levelRef.current)), 0.62) : 0;
      if (raw > current) {
        current += (raw - current) * Math.min(1, dt * 30);
      } else {
        current = Math.max(raw, current - dt * 1.5);
      }
      if (now - lastPublish > 45) {
        lastPublish = now;
        setDisplay(current);
      }
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, []);

  const clamped = Math.min(1, Math.max(0, display));
  const percent = Math.round(clamped * 100);
  return (
    <div className="audio-level-wrap" aria-hidden="true">
      <div className="audio-level">
        <div
          className="audio-level-fill"
          style={{ transform: `scaleX(${Math.max(0.012, clamped)})`, opacity: active ? 1 : 0.35 }}
        />
      </div>
      <span className="level-value">{percent < 1 ? "静音" : `${percent}%`}</span>
    </div>
  );
}
