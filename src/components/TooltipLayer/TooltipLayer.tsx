import { useEffect, useState } from "react";
import { createPortal } from "react-dom";

interface TooltipState {
  text: string;
  x: number;
  y: number;
}

const TARGET_SELECTOR = "[data-tooltip], button[title], [role='button'][title], a[title]";

function findTipTarget(node: EventTarget | null): HTMLElement | null {
  if (!(node instanceof Element)) return null;
  return node.closest(TARGET_SELECTOR) as HTMLElement | null;
}

/** Global floating tooltip layer. Any element with data-tooltip (or native
 *  title on buttons) gets an immediate styled tooltip on hover, instead of
 *  relying on the browser's slow native title tooltip. */
export function TooltipLayer() {
  const [tip, setTip] = useState<TooltipState | null>(null);

  useEffect(() => {
    let current: HTMLElement | null = null;

    const showFor = (target: HTMLElement, x: number, y: number) => {
      if (current && current !== target) {
        // leaving previous target
      }
      if (!target.hasAttribute("data-tooltip")) {
        const title = target.getAttribute("title");
        if (title) {
          target.setAttribute("data-tooltip", title);
          target.removeAttribute("title");
        }
      }
      const text = target.getAttribute("data-tooltip") ?? "";
      if (!text) {
        setTip(null);
        return;
      }
      current = target;
      setTip({ text, x, y });
    };

    const onOver = (event: PointerEvent) => {
      const target = findTipTarget(event.target);
      if (!target) {
        current = null;
        setTip(null);
        return;
      }
      showFor(target, event.clientX, event.clientY);
    };

    const onMove = (event: PointerEvent) => {
      const target = findTipTarget(event.target);
      if (!target) return;
      if (target !== current || !target.hasAttribute("data-tooltip")) {
        showFor(target, event.clientX, event.clientY);
      } else {
        const x = event.clientX;
        const y = event.clientY;
        setTip((prev) => (prev ? { ...prev, x, y } : prev));
      }
    };

    const onOut = (event: PointerEvent) => {
      const from = findTipTarget(event.target);
      if (!from) return;
      const to = findTipTarget(event.relatedTarget);
      if (to !== from) {
        current = null;
        setTip(null);
      }
    };

    const hide = () => {
      current = null;
      setTip(null);
    };

    document.addEventListener("pointerover", onOver, true);
    document.addEventListener("pointermove", onMove, true);
    document.addEventListener("pointerout", onOut, true);
    document.addEventListener("pointerdown", hide, true);
    window.addEventListener("blur", hide);
    document.addEventListener("scroll", hide, true);
    return () => {
      document.removeEventListener("pointerover", onOver, true);
      document.removeEventListener("pointermove", onMove, true);
      document.removeEventListener("pointerout", onOut, true);
      document.removeEventListener("pointerdown", hide, true);
      window.removeEventListener("blur", hide);
      document.removeEventListener("scroll", hide, true);
    };
  }, []);

  if (!tip || typeof document === "undefined") return null;
  const viewportW = window.innerWidth;
  const viewportH = window.innerHeight;
  const approxHalf = Math.min(180, Math.max(36, tip.text.length * 6 + 14));
  const x = Math.min(Math.max(tip.x, approxHalf + 8), Math.max(approxHalf + 8, viewportW - approxHalf - 8));
  const below = tip.y < 56;
  const style = below
    ? { left: x, top: Math.min(viewportH - 8, tip.y + 18), transform: "translate(-50%, 0)" }
    : { left: x, top: Math.max(8, tip.y - 12), transform: "translate(-50%, -100%)" };

  return createPortal(
    <div className="app-tooltip" role="tooltip" style={style}>
      {tip.text}
    </div>,
    document.body,
  );
}
