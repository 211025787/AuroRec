import { useEffect, useRef, useState } from "react";
import { Check } from "lucide-react";

export const WATERMARK_COLOR_SWATCHES = [
  "#ffffff",
  "#d5d5da",
  "#8e8e93",
  "#1c1c1e",
  "#ff453a",
  "#ff6b22",
  "#ff9f0a",
  "#ffd60a",
  "#30d158",
  "#00c7be",
  "#32ade6",
  "#0a84ff",
  "#5856d6",
  "#af52de",
  "#ff2d55",
  "#ff7eb6",
  "#a2845e",
  "#64d2ff",
];

interface Props {
  value: string;
  onChange: (value: string) => void;
}

function normalizeHex(raw: string): string | null {
  const hex = raw.replace(/[^0-9a-fA-F]/g, "").slice(0, 6);
  if (hex.length === 6) return `#${hex.toLowerCase()}`;
  return null;
}

/** Inline custom color picker (preset swatches + hex input). Avoids the
 *  WebView2 native color dialog which can render invisibly under our flags. */
export function WatermarkColorPanel({ value, onChange }: Props) {
  const current = /^#[0-9a-fA-F]{6}$/.test(value) ? value.toLowerCase() : "#ffffff";
  const [draft, setDraft] = useState(current.replace("#", ""));
  const [focused, setFocused] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!focused) setDraft(current.replace("#", ""));
  }, [current, focused]);

  const commitDraft = (raw: string) => {
    const cleaned = raw.replace(/[^0-9a-fA-F]/g, "").slice(0, 6);
    setDraft(cleaned);
    const hex = normalizeHex(cleaned);
    if (hex) onChange(hex);
  };

  return (
    <div className="watermark-color-panel" role="group" aria-label="选择水印颜色">
      <div className="watermark-swatches">
        {WATERMARK_COLOR_SWATCHES.map((color) => {
          const active = color.toLowerCase() === current;
          return (
            <button
              key={color}
              type="button"
              className={`watermark-swatch ${active ? "active" : ""}`}
              style={{ background: color }}
              title={color}
              aria-label={`颜色 ${color}`}
              aria-pressed={active}
              onClick={() => onChange(color)}
            >
              {active ? <Check size={12} strokeWidth={3} /> : null}
            </button>
          );
        })}
      </div>
      <div className="watermark-hex-row">
        <span className="watermark-hex-label">自定义</span>
        <div className="watermark-hex-input-wrap">
          <span>#</span>
          <input
            ref={inputRef}
            className="watermark-hex-input"
            value={draft}
            maxLength={6}
            spellCheck={false}
            autoComplete="off"
            aria-label="水印颜色十六进制值"
            onChange={(event) => commitDraft(event.target.value)}
            onFocus={() => setFocused(true)}
            onBlur={() => {
              setFocused(false);
              const hex = normalizeHex(draft);
              if (hex) onChange(hex);
              else setDraft(current.replace("#", ""));
            }}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                inputRef.current?.blur();
              }
            }}
          />
        </div>
        <span className="watermark-hex-preview" style={{ background: current }} />
      </div>
    </div>
  );
}
