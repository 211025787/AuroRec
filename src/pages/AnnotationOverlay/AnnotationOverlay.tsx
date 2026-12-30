import { useEffect, useRef, useState } from "react";
import type { PointerEvent as ReactPointerEvent } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  getAnnotationContext,
  type AnnotationState,
  type AnnotationTool,
} from "../../services/annotation";
import { EVENTS } from "../../services/events";

interface Point {
  x: number;
  y: number;
}

type Shape =
  | { type: "rect"; x: number; y: number; w: number; h: number; color: string; stroke: number }
  | { type: "pen"; points: Point[]; color: string; stroke: number }
  | { type: "arrow"; x1: number; y1: number; x2: number; y2: number; color: string; stroke: number }
  | { type: "text"; x: number; y: number; text: string; color: string; size: number };

interface TextDraft {
  x: number;
  y: number;
  value: string;
}

function drawArrow(ctx: CanvasRenderingContext2D, x1: number, y1: number, x2: number, y2: number, color: string, stroke: number) {
  ctx.strokeStyle = color;
  ctx.fillStyle = color;
  ctx.lineWidth = stroke;
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  ctx.beginPath();
  ctx.moveTo(x1, y1);
  ctx.lineTo(x2, y2);
  ctx.stroke();
  const angle = Math.atan2(y2 - y1, x2 - x1);
  const head = Math.max(11, stroke * 4.2);
  ctx.beginPath();
  ctx.moveTo(x2, y2);
  ctx.lineTo(x2 - head * Math.cos(angle - Math.PI / 7), y2 - head * Math.sin(angle - Math.PI / 7));
  ctx.lineTo(x2 - head * Math.cos(angle + Math.PI / 7), y2 - head * Math.sin(angle + Math.PI / 7));
  ctx.closePath();
  ctx.fill();
}

function drawShape(ctx: CanvasRenderingContext2D, shape: Shape) {
  ctx.save();
  ctx.shadowColor = "rgba(0,0,0,0.35)";
  ctx.shadowBlur = 3;
  ctx.shadowOffsetY = 1;
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  if (shape.type === "rect") {
    ctx.strokeStyle = shape.color;
    ctx.lineWidth = shape.stroke;
    ctx.strokeRect(shape.x, shape.y, shape.w, shape.h);
  } else if (shape.type === "pen") {
    if (shape.points.length < 2) {
      ctx.fillStyle = shape.color;
      ctx.beginPath();
      ctx.arc(shape.points[0].x, shape.points[0].y, shape.stroke / 2, 0, Math.PI * 2);
      ctx.fill();
    } else {
      ctx.strokeStyle = shape.color;
      ctx.lineWidth = shape.stroke;
      ctx.beginPath();
      ctx.moveTo(shape.points[0].x, shape.points[0].y);
      for (let i = 1; i < shape.points.length - 1; i++) {
        const midX = (shape.points[i].x + shape.points[i + 1].x) / 2;
        const midY = (shape.points[i].y + shape.points[i + 1].y) / 2;
        ctx.quadraticCurveTo(shape.points[i].x, shape.points[i].y, midX, midY);
      }
      const last = shape.points[shape.points.length - 1];
      ctx.lineTo(last.x, last.y);
      ctx.stroke();
    }
  } else if (shape.type === "arrow") {
    drawArrow(ctx, shape.x1, shape.y1, shape.x2, shape.y2, shape.color, shape.stroke);
  } else if (shape.type === "text") {
    ctx.fillStyle = shape.color;
    ctx.font = `600 ${shape.size}px "Microsoft YaHei", "Segoe UI", sans-serif`;
    ctx.textBaseline = "top";
    const lines = shape.text.split("\n");
    lines.forEach((line, index) => {
      ctx.fillText(line, shape.x, shape.y + index * shape.size * 1.25);
    });
  }
  ctx.restore();
}

function distToSegment(p: Point, a: Point, b: Point): number {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const len2 = dx * dx + dy * dy;
  if (len2 === 0) return Math.hypot(p.x - a.x, p.y - a.y);
  let t = ((p.x - a.x) * dx + (p.y - a.y) * dy) / len2;
  t = Math.max(0, Math.min(1, t));
  return Math.hypot(p.x - (a.x + t * dx), p.y - (a.y + t * dy));
}

function hitShape(ctx: CanvasRenderingContext2D, shape: Shape, p: Point): boolean {
  const pad = 8;
  if (shape.type === "rect") {
    const x0 = Math.min(shape.x, shape.x + shape.w);
    const y0 = Math.min(shape.y, shape.y + shape.h);
    const x1 = Math.max(shape.x, shape.x + shape.w);
    const y1 = Math.max(shape.y, shape.y + shape.h);
    return p.x >= x0 - pad && p.x <= x1 + pad && p.y >= y0 - pad && p.y <= y1 + pad;
  }
  if (shape.type === "pen") {
    const pts = shape.points;
    if (pts.length === 1) return Math.hypot(p.x - pts[0].x, p.y - pts[0].y) <= pad + 4;
    for (let i = 0; i < pts.length - 1; i++) {
      if (distToSegment(p, pts[i], pts[i + 1]) <= pad + shape.stroke / 2) return true;
    }
    return false;
  }
  if (shape.type === "arrow") {
    return distToSegment(p, { x: shape.x1, y: shape.y1 }, { x: shape.x2, y: shape.y2 }) <= pad + shape.stroke / 2;
  }
  const lines = shape.text.split("\n");
  ctx.save();
  ctx.font = `600 ${shape.size}px "Microsoft YaHei", "Segoe UI", sans-serif`;
  let width = 0;
  for (const line of lines) width = Math.max(width, ctx.measureText(line).width);
  ctx.restore();
  const height = lines.length * shape.size * 1.25;
  return p.x >= shape.x - pad && p.x <= shape.x + width + pad && p.y >= shape.y - pad && p.y <= shape.y + height + pad;
}

/** Transparent full-target annotation canvas shown while recording. Drawings
 *  are rendered on screen and captured into fullscreen / region recordings. */
export function AnnotationOverlay() {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const shapesRef = useRef<Shape[]>([]);
  const draftRef = useRef<Shape | null>(null);
  const pointerRef = useRef<{ pointerId: number; start: Point } | null>(null);
  const erasingRef = useRef(false);
  const [tool, setTool] = useState<AnnotationTool>("pen");
  const [color, setColor] = useState("#ff453a");
  const [textDraft, setTextDraft] = useState<TextDraft | null>(null);
  const toolRef = useRef(tool);
  const colorRef = useRef(color);
  toolRef.current = tool;
  colorRef.current = color;

  const render = () => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const dpr = window.devicePixelRatio || 1;
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    for (const shape of shapesRef.current) drawShape(ctx, shape);
    if (draftRef.current) drawShape(ctx, draftRef.current);
  };

  useEffect(() => {
    let disposed = false;
    const apply = (state: AnnotationState) => {
      if (disposed) return;
      setTool(state.tool);
      setColor(state.color);
      draftRef.current = null;
      pointerRef.current = null;
      setTextDraft(null);
      requestAnimationFrame(render);
    };
    getAnnotationContext().then(apply).catch(() => {});
    const stateListener = listen<AnnotationState>(EVENTS.annotationState, (event) => apply(event.payload));
    const commandListener = listen<string>(EVENTS.annotationCommand, (event) => {
      if (event.payload === "undo") {
        shapesRef.current.pop();
      } else if (event.payload === "clear") {
        shapesRef.current = [];
        draftRef.current = null;
      }
      render();
    });
    const resize = () => {
      const canvas = canvasRef.current;
      if (!canvas) return;
      const dpr = window.devicePixelRatio || 1;
      canvas.width = Math.max(1, Math.round(window.innerWidth * dpr));
      canvas.height = Math.max(1, Math.round(window.innerHeight * dpr));
      canvas.style.width = `${window.innerWidth}px`;
      canvas.style.height = `${window.innerHeight}px`;
      render();
    };
    resize();
    window.addEventListener("resize", resize);
    const onKey = (event: KeyboardEvent) => {
      if (event.key.toLowerCase() === "z" && (event.ctrlKey || event.metaKey) && !textDraft) {
        event.preventDefault();
        shapesRef.current.pop();
        render();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => {
      disposed = true;
      window.removeEventListener("resize", resize);
      window.removeEventListener("keydown", onKey);
      void stateListener.then((unlisten) => unlisten());
      void commandListener.then((unlisten) => unlisten());
    };
  }, []);

  useEffect(() => {
    if (textDraft) {
      const frame = requestAnimationFrame(() => inputRef.current?.focus({ preventScroll: true }));
      return () => cancelAnimationFrame(frame);
    }
  }, [!!textDraft]);

  const localPoint = (event: { clientX: number; clientY: number }): Point => ({
    x: event.clientX,
    y: event.clientY,
  });

  const commitText = () => {
    const draft = textDraft;
    setTextDraft(null);
    if (!draft) return;
    const text = draft.value.trim();
    if (!text) return;
    shapesRef.current.push({
      type: "text",
      x: draft.x,
      y: draft.y,
      text,
      color: colorRef.current,
      size: 22,
    });
    render();
  };

  const eraseAt = (point: Point) => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!ctx) return;
    for (let i = shapesRef.current.length - 1; i >= 0; i--) {
      if (hitShape(ctx, shapesRef.current[i], point)) {
        shapesRef.current.splice(i, 1);
        break;
      }
    }
    render();
  };

  const onPointerDown = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    if (event.button !== 0) return;
    if (textDraft) {
      commitText();
      return;
    }
    const point = localPoint(event);
    const activeTool = toolRef.current;
    if (activeTool === "text") {
      setTextDraft({ x: point.x, y: point.y, value: "" });
      return;
    }
    event.currentTarget.setPointerCapture(event.pointerId);
    if (activeTool === "eraser") {
      erasingRef.current = true;
      eraseAt(point);
      return;
    }
    pointerRef.current = { pointerId: event.pointerId, start: point };
    const stroke = 3.5;
    if (activeTool === "rect") {
      draftRef.current = { type: "rect", x: point.x, y: point.y, w: 0, h: 0, color: colorRef.current, stroke };
    } else if (activeTool === "arrow") {
      draftRef.current = { type: "arrow", x1: point.x, y1: point.y, x2: point.x, y2: point.y, color: colorRef.current, stroke };
    } else if (activeTool === "pen") {
      draftRef.current = { type: "pen", points: [point], color: colorRef.current, stroke };
    }
    render();
  };

  const onPointerMove = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    const point = localPoint(event);
    if (erasingRef.current) {
      eraseAt(point);
      return;
    }
    const draft = draftRef.current;
    const pointer = pointerRef.current;
    if (!draft || !pointer || pointer.pointerId !== event.pointerId) return;
    if (draft.type === "rect") {
      draft.w = point.x - pointer.start.x;
      draft.h = point.y - pointer.start.y;
    } else if (draft.type === "arrow") {
      draft.x2 = point.x;
      draft.y2 = point.y;
    } else if (draft.type === "pen") {
      const last = draft.points[draft.points.length - 1];
      if (Math.hypot(point.x - last.x, point.y - last.y) >= 1.5) draft.points.push(point);
    }
    render();
  };

  const finishPointer = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    if (erasingRef.current) {
      erasingRef.current = false;
      return;
    }
    const draft = draftRef.current;
    const pointer = pointerRef.current;
    draftRef.current = null;
    pointerRef.current = null;
    if (!draft || !pointer || pointer.pointerId !== event.pointerId) return;
    if (draft.type === "rect") {
      if (Math.abs(draft.w) >= 4 && Math.abs(draft.h) >= 4) shapesRef.current.push(draft);
    } else if (draft.type === "arrow") {
      if (Math.hypot(draft.x2 - draft.x1, draft.y2 - draft.y1) >= 6) shapesRef.current.push(draft);
    } else if (draft.type === "pen") {
      if (draft.points.length >= 2) shapesRef.current.push(draft);
    }
    render();
  };

  return (
    <div className="annotate-root">
      <canvas
        ref={canvasRef}
        className={`annotate-canvas tool-${tool}`}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={finishPointer}
        onPointerCancel={finishPointer}
        onContextMenu={(event) => event.preventDefault()}
      />
      {textDraft ? (
        <div
          className="annotate-text-wrap"
          style={{ left: textDraft.x, top: textDraft.y, color }}
        >
          <input
            ref={inputRef}
            className="annotate-text-input"
            style={{ color, width: Math.max(120, textDraft.value.length * 24 + 30) }}
            value={textDraft.value}
            placeholder="输入文字…"
            spellCheck={false}
            onChange={(event) => setTextDraft((draft) => (draft ? { ...draft, value: event.target.value } : draft))}
            onPointerDown={(event) => {
              event.stopPropagation();
            }}
            onKeyDown={(event) => {
              event.stopPropagation();
              if (event.key === "Enter") {
                event.preventDefault();
                commitText();
              } else if (event.key === "Escape") {
                event.preventDefault();
                setTextDraft(null);
              }
            }}
            onBlur={() => {
              if (textDraft?.value.trim()) commitText();
              else setTextDraft(null);
            }}
          />
        </div>
      ) : null}
    </div>
  );
}
