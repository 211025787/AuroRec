import { useCallback, useEffect, useRef, useState } from "react";
import type { PointerEvent as ReactPointerEvent } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  ArrowUpRight,
  Check,
  ChevronDown,
  ChevronsDown,
  Circle,
  ClipboardCopy,
  Download,
  Hand,
  Pencil,
  Redo2,
  ScanLine,
  Square,
  Type,
  Undo2,
} from "lucide-react";
import type { ImmersiveContext, LongMaskContext } from "../../types";
import { EVENTS } from "../../services/events";
import {
  closeImmersiveEditor,
  copyScreenshotImage,
  getImmersiveState,
  markImmersiveReady,
  saveScreenshotEdit,
  startLongFromEditor,
} from "../../services/screenshot";
import { LongShotMask } from "../../components/LongShotMask/LongShotMask";
import { errorText } from "../../utils/errors";

type Tool = "rect" | "ellipse" | "arrow" | "pen" | "text" | "mosaic" | "pan";

interface Point {
  x: number;
  y: number;
}

interface Shape {
  id: string;
  tool: Tool;
  color: string;
  size: number;
  x: number;
  y: number;
  w: number;
  h: number;
  points?: Point[];
  text?: string;
  fontSize?: number;
  fontFamily?: string;
}

interface TextEditState {
  index: number | null;
  x: number;
  y: number;
  value: string;
  color: string;
  size: number;
  fontSize: number;
  fontFamily: string;
}

interface CssRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

interface ContentView {
  zoom: number;
  x: number;
  y: number;
}

function clampContentView(view: ContentView, frame: CssRect, nativeW: number, nativeH: number): ContentView {
  const w = nativeW * view.zoom;
  const h = nativeH * view.zoom;
  let x: number;
  let y: number;
  if (w <= frame.w) {
    x = frame.x + (frame.w - w) / 2;
  } else {
    x = Math.min(Math.max(view.x, frame.x + frame.w - w), frame.x);
  }
  if (h <= frame.h) {
    y = frame.y + (frame.h - h) / 2;
  } else {
    y = Math.min(Math.max(view.y, frame.y + frame.h - h), frame.y);
  }
  return { zoom: view.zoom, x, y };
}

const TOOLS: { id: Tool; label: string; icon: typeof Square }[] = [
  { id: "rect", label: "矩形", icon: Square },
  { id: "ellipse", label: "椭圆", icon: Circle },
  { id: "arrow", label: "箭头", icon: ArrowUpRight },
  { id: "pen", label: "画笔", icon: Pencil },
  { id: "text", label: "文字", icon: Type },
  { id: "mosaic", label: "马赛克", icon: ScanLine },
  { id: "pan", label: "拖动画面（或按住空格拖动）", icon: Hand },
];

const COLORS = ["#ff453a", "#ff9f0a", "#ffd60a", "#30d158", "#0a84ff", "#ffffff", "#1c1c1e"];
const SIZES = [2, 4, 7];
const FONTS: { label: string; value: string }[] = [
  { label: "默认", value: '-apple-system, "Segoe UI", "Microsoft YaHei", sans-serif' },
  { label: "微软雅黑", value: '"Microsoft YaHei", "PingFang SC", sans-serif' },
  { label: "宋体", value: '"SimSun", "Songti SC", serif' },
  { label: "黑体", value: '"SimHei", "Heiti SC", sans-serif' },
  { label: "楷体", value: '"KaiTi", "STKaiti", serif' },
  { label: "Segoe UI", value: '"Segoe UI", sans-serif' },
  { label: "Arial", value: "Arial, Helvetica, sans-serif" },
  { label: "Times New Roman", value: '"Times New Roman", Times, serif' },
  { label: "Consolas", value: 'Consolas, "Courier New", monospace' },
];
const DEFAULT_FONT = FONTS[0].value;
const DEFAULT_TEXT_SIZE = 36;

let shapeSeq = 0;
function nextShapeId(): string {
  shapeSeq += 1;
  return `shape_${Date.now()}_${shapeSeq}`;
}

function textFontSize(size: number): number {
  return Math.round(16 + size * 4);
}

function resolveFontSize(shape: Shape): number {
  return shape.fontSize ?? textFontSize(shape.size);
}

function resolveFontFamily(shape: Shape): string {
  return shape.fontFamily ?? DEFAULT_FONT;
}

function fontFor(fontSize: number, fontFamily: string): string {
  return `600 ${Math.max(1, Math.round(fontSize))}px ${fontFamily}`;
}

function normalizeShape(shape: Shape): Shape {
  if (shape.tool === "arrow" || shape.tool === "pen" || shape.tool === "text") return shape;
  let { x, y, w, h } = shape;
  if (w < 0) {
    x += w;
    w = -w;
  }
  if (h < 0) {
    y += h;
    h = -h;
  }
  return { ...shape, x, y, w, h };
}

type ResizeHandle = "n" | "s" | "e" | "w" | "nw" | "ne" | "se" | "sw";
type ShapeInteractionMode = "move" | ResizeHandle;

interface ShapeHit {
  index: number;
  mode: ShapeInteractionMode;
}

interface ShapeBounds {
  x: number;
  y: number;
  w: number;
  h: number;
}

interface ShapeDragState {
  index: number;
  mode: ShapeInteractionMode;
  startPoint: Point;
  original: Shape;
  frame: ShapeBounds;
  pendingTextEdit: boolean;
  moved: boolean;
}

const HANDLE_CURSORS: Record<ResizeHandle, string> = {
  n: "ns-resize",
  s: "ns-resize",
  e: "ew-resize",
  w: "ew-resize",
  nw: "nwse-resize",
  se: "nwse-resize",
  ne: "nesw-resize",
  sw: "nesw-resize",
};

function cursorForMode(mode: ShapeInteractionMode): string {
  return mode === "move" ? "move" : HANDLE_CURSORS[mode];
}

function shapeFrame(
  shape: Shape,
  measureText: (text: string, fontSize: number, fontFamily: string) => number,
): ShapeBounds {
  if (shape.tool === "text") {
    const fontSize = resolveFontSize(shape);
    const fontFamily = resolveFontFamily(shape);
    const lines = (shape.text ?? "").split("\n");
    let width = 1;
    for (const line of lines) {
      width = Math.max(width, measureText(line || " ", fontSize, fontFamily));
    }
    return {
      x: shape.x,
      y: shape.y,
      w: Math.max(8, width),
      h: Math.max(8, fontSize * 1.3 * Math.max(1, lines.length)),
    };
  }
  if (shape.tool === "arrow") {
    const x1 = shape.x;
    const y1 = shape.y;
    const x2 = shape.x + shape.w;
    const y2 = shape.y + shape.h;
    const pad = Math.max(8, shape.size * 1.6);
    return {
      x: Math.min(x1, x2) - pad,
      y: Math.min(y1, y2) - pad,
      w: Math.abs(x2 - x1) + pad * 2,
      h: Math.abs(y2 - y1) + pad * 2,
    };
  }
  if (shape.tool === "pen" && shape.points && shape.points.length > 0) {
    const xs = shape.points.map((p) => p.x);
    const ys = shape.points.map((p) => p.y);
    const pad = Math.max(8, shape.size * 1.6);
    const minX = Math.min(...xs);
    const maxX = Math.max(...xs);
    const minY = Math.min(...ys);
    const maxY = Math.max(...ys);
    return { x: minX - pad, y: minY - pad, w: Math.max(1, maxX - minX) + pad * 2, h: Math.max(1, maxY - minY) + pad * 2 };
  }
  const l = Math.min(shape.x, shape.x + shape.w);
  const t = Math.min(shape.y, shape.y + shape.h);
  return { x: l, y: t, w: Math.max(1, Math.abs(shape.w)), h: Math.max(1, Math.abs(shape.h)) };
}

function pointSegmentDistance(px: number, py: number, ax: number, ay: number, bx: number, by: number): number {
  const vx = bx - ax;
  const vy = by - ay;
  const len2 = vx * vx + vy * vy;
  if (len2 <= 1e-6) return Math.hypot(px - ax, py - ay);
  const t = Math.min(1, Math.max(0, ((px - ax) * vx + (py - ay) * vy) / len2));
  return Math.hypot(px - (ax + t * vx), py - (ay + t * vy));
}

function hitShapeFrame(
  frame: ShapeBounds,
  point: Point,
  scale: number,
  allowResize: boolean,
): ShapeInteractionMode | null {
  const edge = 7 / Math.max(0.05, scale);
  const corner = 11 / Math.max(0.05, scale);
  const insideX = point.x >= frame.x - edge && point.x <= frame.x + frame.w + edge;
  const insideY = point.y >= frame.y - edge && point.y <= frame.y + frame.h + edge;
  if (!insideX || !insideY) return null;
  if (allowResize) {
    const nearL = Math.abs(point.x - frame.x) <= corner;
    const nearR = Math.abs(point.x - (frame.x + frame.w)) <= corner;
    const nearT = Math.abs(point.y - frame.y) <= corner;
    const nearB = Math.abs(point.y - (frame.y + frame.h)) <= corner;
    if (nearL && nearT) return "nw";
    if (nearR && nearT) return "ne";
    if (nearL && nearB) return "sw";
    if (nearR && nearB) return "se";
    const lEdge = Math.abs(point.x - frame.x) <= edge;
    const rEdge = Math.abs(point.x - (frame.x + frame.w)) <= edge;
    const tEdge = Math.abs(point.y - frame.y) <= edge;
    const bEdge = Math.abs(point.y - (frame.y + frame.h)) <= edge;
    if (lEdge) return "w";
    if (rEdge) return "e";
    if (tEdge) return "n";
    if (bEdge) return "s";
  }
  if (point.x >= frame.x && point.x <= frame.x + frame.w && point.y >= frame.y && point.y <= frame.y + frame.h) {
    return "move";
  }
  return null;
}

function resizeShapeFrame(
  original: ShapeBounds,
  handle: ResizeHandle,
  dx: number,
  dy: number,
  minW: number,
  minH: number,
  maxW: number,
  maxH: number,
): ShapeBounds {
  let l = original.x;
  let t = original.y;
  let r = original.x + original.w;
  let b = original.y + original.h;
  if (handle.includes("w")) l = Math.max(0, Math.min(r - minW, original.x + dx));
  if (handle.includes("e")) r = Math.min(maxW, Math.max(l + minW, original.x + original.w + dx));
  if (handle.includes("n")) t = Math.max(0, Math.min(b - minH, original.y + dy));
  if (handle.includes("s")) b = Math.min(maxH, Math.max(t + minH, original.y + original.h + dy));
  return { x: l, y: t, w: Math.max(1, r - l), h: Math.max(1, b - t) };
}

function clampMoveOffset(offset: number, start: number, size: number, limit: number): number {
  const minOffset = start < 0 ? 0 : -start;
  const maxOffset = start + size > limit ? 0 : limit - start - size;
  if (minOffset > maxOffset) return 0;
  return Math.min(Math.max(offset, minOffset), maxOffset);
}

function movedShapeFrame(original: ShapeBounds, dx: number, dy: number, maxW: number, maxH: number): { dx: number; dy: number } {
  return {
    dx: clampMoveOffset(dx, original.x, original.w, maxW),
    dy: clampMoveOffset(dy, original.y, original.h, maxH),
  };
}

function remapShape(shape: Shape, oldFrame: ShapeBounds, newFrame: ShapeBounds): Shape {
  if (shape.tool === "rect" || shape.tool === "ellipse" || shape.tool === "mosaic") {
    return normalizeShape({ ...shape, x: newFrame.x, y: newFrame.y, w: newFrame.w, h: newFrame.h });
  }
  if (shape.tool === "arrow" || shape.tool === "pen") {
    const sx = oldFrame.w > 1e-6 ? newFrame.w / oldFrame.w : 1;
    const sy = oldFrame.h > 1e-6 ? newFrame.h / oldFrame.h : 1;
    const mapX = (x: number) => newFrame.x + (x - oldFrame.x) * sx;
    const mapY = (y: number) => newFrame.y + (y - oldFrame.y) * sy;
    if (shape.tool === "arrow") {
      const x1 = mapX(shape.x);
      const y1 = mapY(shape.y);
      const x2 = mapX(shape.x + shape.w);
      const y2 = mapY(shape.y + shape.h);
      return { ...shape, x: x1, y: y1, w: x2 - x1, h: y2 - y1 };
    }
    const points = (shape.points ?? []).map((p) => ({ x: mapX(p.x), y: mapY(p.y) }));
    const xs = points.map((p) => p.x);
    const ys = points.map((p) => p.y);
    return {
      ...shape,
      points,
      x: xs.length ? Math.min(...xs) : shape.x,
      y: ys.length ? Math.min(...ys) : shape.y,
      w: xs.length ? Math.max(...xs) - Math.min(...xs) : shape.w,
      h: ys.length ? Math.max(...ys) - Math.min(...ys) : shape.h,
    };
  }
  return shape;
}

function drawShapeOverlay(
  ctx: CanvasRenderingContext2D,
  frame: ShapeBounds,
  scale: number,
  showHandles: boolean,
) {
  const line = 1.6 / Math.max(0.05, scale);
  ctx.save();
  ctx.strokeStyle = "#0a84ff";
  ctx.lineWidth = line;
  ctx.setLineDash([5 / scale, 4 / scale]);
  ctx.strokeRect(frame.x, frame.y, frame.w, frame.h);
  ctx.setLineDash([]);
  if (showHandles) {
    const size = 9 / Math.max(0.05, scale);
    const half = size / 2;
    const points: [number, number][] = [
      [frame.x, frame.y],
      [frame.x + frame.w / 2, frame.y],
      [frame.x + frame.w, frame.y],
      [frame.x + frame.w, frame.y + frame.h / 2],
      [frame.x + frame.w, frame.y + frame.h],
      [frame.x + frame.w / 2, frame.y + frame.h],
      [frame.x, frame.y + frame.h],
      [frame.x, frame.y + frame.h / 2],
    ];
    ctx.fillStyle = "#ffffff";
    ctx.strokeStyle = "#0a84ff";
    ctx.lineWidth = 1.6 / Math.max(0.05, scale);
    for (const [px, py] of points) {
      ctx.beginPath();
      ctx.rect(px - half, py - half, size, size);
      ctx.fill();
      ctx.stroke();
    }
  }
  ctx.restore();
}

function drawText(
  ctx: CanvasRenderingContext2D,
  text: string,
  x: number,
  y: number,
  color: string,
  fontSize: number,
  fontFamily: string,
) {
  ctx.save();
  ctx.font = fontFor(fontSize, fontFamily);
  ctx.textBaseline = "top";
  ctx.fillStyle = color;
  ctx.shadowColor = "rgba(0, 0, 0, 0.38)";
  ctx.shadowBlur = 4;
  ctx.shadowOffsetX = 0;
  ctx.shadowOffsetY = 1;
  const lines = text.split("\n");
  const lineHeight = fontSize * 1.3;
  for (let i = 0; i < lines.length; i++) {
    ctx.fillText(lines[i], x, y + i * lineHeight);
  }
  ctx.restore();
}

function drawShape(ctx: CanvasRenderingContext2D, image: HTMLImageElement, shape: Shape) {
  const color = shape.color;
  const lineWidth = Math.max(1, shape.size);
  ctx.save();
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  ctx.strokeStyle = color;
  ctx.fillStyle = color;
  ctx.lineWidth = lineWidth;

  if (shape.tool === "rect" || shape.tool === "ellipse") {
    const x = Math.min(shape.x, shape.x + shape.w);
    const y = Math.min(shape.y, shape.y + shape.h);
    const w = Math.abs(shape.w);
    const h = Math.abs(shape.h);
    ctx.beginPath();
    if (shape.tool === "rect") ctx.rect(x, y, w, h);
    else ctx.ellipse(x + w / 2, y + h / 2, w / 2, h / 2, 0, 0, Math.PI * 2);
    ctx.stroke();
  } else if (shape.tool === "arrow") {
    const x2 = shape.x + shape.w;
    const y2 = shape.y + shape.h;
    ctx.beginPath();
    ctx.moveTo(shape.x, shape.y);
    ctx.lineTo(x2, y2);
    ctx.stroke();
    const angle = Math.atan2(y2 - shape.y, x2 - shape.x);
    const head = Math.max(12, lineWidth * 4.2);
    ctx.beginPath();
    ctx.moveTo(x2, y2);
    ctx.lineTo(x2 - head * Math.cos(angle - Math.PI / 7), y2 - head * Math.sin(angle - Math.PI / 7));
    ctx.moveTo(x2, y2);
    ctx.lineTo(x2 - head * Math.cos(angle + Math.PI / 7), y2 - head * Math.sin(angle + Math.PI / 7));
    ctx.stroke();
  } else if (shape.tool === "pen" && shape.points && shape.points.length > 1) {
    ctx.beginPath();
    ctx.moveTo(shape.points[0].x, shape.points[0].y);
    for (let i = 1; i < shape.points.length; i++) ctx.lineTo(shape.points[i].x, shape.points[i].y);
    ctx.stroke();
  } else if (shape.tool === "text" && shape.text) {
    drawText(ctx, shape.text, shape.x, shape.y, color, resolveFontSize(shape), resolveFontFamily(shape));
  } else if (shape.tool === "mosaic") {
    const x = Math.max(0, Math.round(Math.min(shape.x, shape.x + shape.w)));
    const y = Math.max(0, Math.round(Math.min(shape.y, shape.y + shape.h)));
    const w = Math.min(image.naturalWidth - x, Math.round(Math.abs(shape.w)));
    const h = Math.min(image.naturalHeight - y, Math.round(Math.abs(shape.h)));
    if (w > 1 && h > 1) {
      const block = Math.max(10, Math.round(shape.size * 4));
      const sw = Math.max(1, Math.ceil(w / block));
      const sh = Math.max(1, Math.ceil(h / block));
      const small = document.createElement("canvas");
      small.width = sw;
      small.height = sh;
      const sctx = small.getContext("2d");
      if (sctx) {
        sctx.imageSmoothingEnabled = true;
        sctx.drawImage(image, x, y, w, h, 0, 0, sw, sh);
        ctx.beginPath();
        ctx.rect(x, y, w, h);
        ctx.clip();
        ctx.imageSmoothingEnabled = false;
        ctx.drawImage(small, 0, 0, sw, sh, x, y, sw * block, sh * block);
      }
    }
  }
  ctx.restore();
}

/** Fullscreen immersive in-place screenshot editor (dimmed backdrop, frozen
 *  screenshot at its screen position, selection frame/handles/size badge, and
 *  a floating annotation toolbar). */
export function ImmersiveEditor({
  initialState = null,
  initialImage = null,
}: {
  initialState?: ImmersiveContext | null;
  initialImage?: HTMLImageElement | null;
}) {
  const [context, setContext] = useState<ImmersiveContext | null>(initialState ?? null);
  const [image, setImage] = useState<HTMLImageElement | null>(initialImage ?? null);
  const [viewport, setViewport] = useState({ width: window.innerWidth, height: window.innerHeight });

  const [tool, setTool] = useState<Tool>("rect");
  const [color, setColor] = useState(COLORS[0]);
  const [size, setSize] = useState(4);
  const [textFont, setTextFont] = useState(DEFAULT_FONT);
  const [fontMenuOpen, setFontMenuOpen] = useState(false);
  const [contentView, setContentView] = useState<ContentView | null>(null);
  const [panning, setPanning] = useState(false);
  const [spaceHeld, setSpaceHeld] = useState(false);
  const [shapes, setShapes] = useState<Shape[]>([]);
  const [redo, setRedo] = useState<Shape[]>([]);
  const [draft, setDraft] = useState<Shape | null>(null);
  const [textEdit, setTextEdit] = useState<TextEditState | null>(null);
  const [editSession, setEditSession] = useState(0);
  const [saving, setSaving] = useState(false);
  const [copying, setCopying] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [toolbarSize, setToolbarSize] = useState({ width: 720, height: 46 });
  const [scrollLaunch, setScrollLaunch] = useState<"auto" | "manual" | null>(null);
  const [longMask, setLongMask] = useState<LongMaskContext | null>(null);
  const [shapeHover, setShapeHover] = useState<ShapeHit | null>(null);
  const [shapeActive, setShapeActive] = useState<ShapeHit | null>(null);
  const [shapeCursor, setShapeCursor] = useState<string | undefined>(undefined);

  const canvasRef = useRef<HTMLCanvasElement>(null);
  const toolbarRef = useRef<HTMLDivElement>(null);
  const textInputRef = useRef<HTMLTextAreaElement>(null);
  const dragRef = useRef<{ startX: number; startY: number } | null>(null);
  const shapesRef = useRef<Shape[]>([]);
  const redoRef = useRef<Shape[]>([]);
  const textEditRef = useRef<TextEditState | null>(null);
  const busyRef = useRef(false);
  const launchingRef = useRef(false);
  const shapeDragRef = useRef<ShapeDragState | null>(null);
  const scaleRef = useRef(1);
  const noticeTimerRef = useRef<number | null>(null);
  const viewRef = useRef<{
    view: ContentView;
    frameRect: CssRect;
    nativeW: number;
    nativeH: number;
  } | null>(null);
  const panDragRef = useRef<{
    startX: number;
    startY: number;
    view: ContentView;
    frameRect: CssRect;
    nativeW: number;
    nativeH: number;
    capture: EventTarget | null;
    pointerId: number;
  } | null>(null);
  const spaceHeldRef = useRef(false);
  busyRef.current = saving || copying || scrollLaunch !== null;

  const applyShapes = useCallback((next: Shape[]) => {
    shapesRef.current = next;
    setShapes(next);
  }, []);

  const applyRedo = useCallback((next: Shape[]) => {
    redoRef.current = next;
    setRedo(next);
  }, []);

  const setTextState = useCallback((next: TextEditState | null) => {
    textEditRef.current = next;
    setTextEdit(next);
  }, []);

  const showNotice = useCallback((message: string) => {
    setNotice(message);
    if (noticeTimerRef.current !== null) window.clearTimeout(noticeTimerRef.current);
    noticeTimerRef.current = window.setTimeout(() => setNotice(null), 1800);
  }, []);

  const loadState = useCallback(async () => {
    try {
      const state = await getImmersiveState();
      if (state) setContext(state);
    } catch {
      // ignore
    }
  }, []);

  useEffect(() => {
    void loadState();
    const openPending = listen(EVENTS.screenshotImmersiveOpen, () => {
      setLongMask(null);
      void loadState();
    });
    const resetPending = listen(EVENTS.screenshotImmersiveReset, () => {
      setLongMask(null);
      setContext(null);
      setImage(null);
    });
    const longMaskPending = listen<LongMaskContext>(EVENTS.screenshotLongMask, (event) => {
      setLongMask(event.payload);
    });
    const onResize = () => setViewport({ width: window.innerWidth, height: window.innerHeight });
    window.addEventListener("resize", onResize);
    return () => {
      window.removeEventListener("resize", onResize);
      void openPending.then((unlisten) => unlisten());
      void resetPending.then((unlisten) => unlisten());
      void longMaskPending.then((unlisten) => unlisten());
      if (noticeTimerRef.current !== null) window.clearTimeout(noticeTimerRef.current);
    };
  }, [loadState]);

  const recordId = context?.record.id ?? null;
  const imageData = context?.imageData ?? "";

  useEffect(() => {
    applyShapes([]);
    applyRedo([]);
    setDraft(null);
    setTextState(null);
    setFontMenuOpen(false);
    setContentView(null);
    setPanning(false);
    spaceHeldRef.current = false;
    setSpaceHeld(false);
    panDragRef.current = null;
    setTool("rect");
    setTextFont(DEFAULT_FONT);
    dragRef.current = null;
    shapeDragRef.current = null;
    setShapeHover(null);
    setShapeActive(null);
    setShapeCursor(undefined);
    launchingRef.current = false;
    setScrollLaunch(null);
    setLongMask(null);
  }, [recordId, imageData, applyShapes, applyRedo, setTextState]);

  useEffect(() => {
    setShapeHover(null);
    setShapeCursor(undefined);
  }, [tool]);

  useEffect(() => {
    if (!imageData) {
      setImage(null);
      return;
    }
    // Already decoded (preloaded by the picker) — keep the same image element.
    if (image && image.src === imageData) return;
    let cancelled = false;
    const img = new Image();
    img.onload = () => {
      if (!cancelled) setImage(img);
    };
    img.src = imageData;
    return () => {
      cancelled = true;
      img.onload = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [imageData, recordId]);

  useEffect(() => {
    if (!fontMenuOpen) return;
    const onDown = (event: MouseEvent) => {
      const target = event.target as Element | null;
      if (!target?.closest?.(".immersive-font-picker")) setFontMenuOpen(false);
    };
    document.addEventListener("mousedown", onDown);
    return () => document.removeEventListener("mousedown", onDown);
  }, [fontMenuOpen]);

  useEffect(() => {
    const el = toolbarRef.current;
    if (!el) return;
    const update = () => {
      const rect = el.getBoundingClientRect();
      if (rect.width > 0 && rect.height > 0) {
        setToolbarSize((prev) =>
          Math.abs(prev.width - rect.width) < 0.5 && Math.abs(prev.height - rect.height) < 0.5
            ? prev
            : { width: rect.width, height: rect.height },
        );
      }
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(el);
    return () => observer.disconnect();
  }, [context?.record.id, image, tool, textEdit, fontMenuOpen, viewport.width]);

  // Ctrl + mouse wheel zoom, anchored at the mouse cursor position inside the
  // fixed editor frame (the image transforms inside the frame).
  useEffect(() => {
    const onWheel = (event: WheelEvent) => {
      if (!event.ctrlKey) return;
      event.preventDefault();
      const info = viewRef.current;
      if (!info) return;
      const { view, frameRect, nativeW, nativeH } = info;
      const factor = event.deltaY < 0 ? 1.12 : 1 / 1.12;
      const nextZoom = Math.min(8, Math.max(0.1, view.zoom * factor));
      if (Math.abs(nextZoom - view.zoom) < 0.0001) return;
      const contentW = nativeW * view.zoom;
      const contentH = nativeH * view.zoom;
      const u = (event.clientX - view.x) / Math.max(1, contentW);
      const v = (event.clientY - view.y) / Math.max(1, contentH);
      const newW = nativeW * nextZoom;
      const newH = nativeH * nextZoom;
      const rawX = event.clientX - u * newW;
      const rawY = event.clientY - v * newH;
      setContentView(clampContentView({ zoom: nextZoom, x: rawX, y: rawY }, frameRect, nativeW, nativeH));
    };
    window.addEventListener("wheel", onWheel, { passive: false });
    return () => window.removeEventListener("wheel", onWheel);
  }, []);

  const redraw = useCallback(() => {
    const canvas = canvasRef.current;
    if (!canvas || !image) return;
    const width = image.naturalWidth;
    const height = image.naturalHeight;
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.clearRect(0, 0, width, height);
    ctx.drawImage(image, 0, 0);
    const editing = textEditRef.current;
    for (let i = 0; i < shapes.length; i++) {
      if (editing && editing.index === i) continue;
      drawShape(ctx, image, shapes[i]);
    }
    if (draft) drawShape(ctx, image, draft);
    if (editing && editing.value.trim()) {
      drawText(ctx, editing.value, editing.x, editing.y, editing.color, editing.fontSize, editing.fontFamily);
    }
    const overlayHit = shapeActive ?? shapeHover;
    if (overlayHit) {
      const overlayShape = shapes[overlayHit.index];
      if (overlayShape && !(editing && editing.index === overlayHit.index)) {
        const measureForOverlay = (text: string, fontSize: number, fontFamily: string): number => {
          ctx.save();
          ctx.font = fontFor(fontSize, fontFamily);
          const value = ctx.measureText(text).width;
          ctx.restore();
          return value;
        };
        const overlayFrame = shapeFrame(overlayShape, measureForOverlay);
        drawShapeOverlay(ctx, overlayFrame, scaleRef.current, true);
      }
    }
  }, [image, shapes, draft, textEdit, shapeHover, shapeActive]);

  useEffect(() => {
    redraw();
  }, [redraw, viewport.width, viewport.height]);

  useEffect(() => {
    const id = requestAnimationFrame(() => redraw());
    return () => cancelAnimationFrame(id);
  }, [contentView, redraw]);

  // Signal the backend once the captured image has been drawn and presented,
  // so the picker/selector underneath can be dismissed without any flash.
  useEffect(() => {
    if (!image) return;
    let cancelled = false;
    let raf1 = 0;
    let raf2 = 0;
    raf1 = requestAnimationFrame(() => {
      raf2 = requestAnimationFrame(() => {
        if (!cancelled) void markImmersiveReady().catch(() => {});
      });
    });
    return () => {
      cancelled = true;
      cancelAnimationFrame(raf1);
      cancelAnimationFrame(raf2);
    };
  }, [image]);

  const commitTextEdit = useCallback((): Shape[] => {
    const current = textEditRef.current;
    if (!current) return shapesRef.current;
    textEditRef.current = null;
    setTextEdit(null);
    const value = current.value.trim();
    let next = shapesRef.current;
    if (current.index != null) {
      next = shapesRef.current.slice();
      if (value) {
        const existing = next[current.index];
        if (existing) {
          next[current.index] = {
            ...existing,
            text: value,
            color: current.color,
            size: current.size,
            fontSize: current.fontSize,
            fontFamily: current.fontFamily,
            x: current.x,
            y: current.y,
          };
        }
      } else {
        next.splice(current.index, 1);
      }
    } else if (value) {
      next = [
        ...shapesRef.current,
        {
          id: nextShapeId(),
          tool: "text",
          color: current.color,
          size: current.size,
          x: current.x,
          y: current.y,
          w: 0,
          h: 0,
          text: value,
          fontSize: current.fontSize,
          fontFamily: current.fontFamily,
        },
      ];
    }
    applyShapes(next);
    if (current.index == null && value) applyRedo([]);
    return next;
  }, [applyShapes, applyRedo]);

  const cancelTextEdit = useCallback(() => {
    textEditRef.current = null;
    setTextEdit(null);
  }, []);

  useEffect(() => {
    if (!textEdit) return;
    const id = requestAnimationFrame(() => {
      const input = textInputRef.current;
      if (input) {
        input.focus();
        input.select();
      }
    });
    return () => cancelAnimationFrame(id);
  }, [editSession]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.code === "Space" && !textEditRef.current) {
        event.preventDefault();
        if (!spaceHeldRef.current) {
          spaceHeldRef.current = true;
          setSpaceHeld(true);
        }
        return;
      }
      if (textEditRef.current) return;
      if (event.key === "Escape") {
        event.preventDefault();
        void closeImmersiveEditor().catch(() => {});
      } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "z") {
        event.preventDefault();
        if (event.shiftKey) {
          if (redoRef.current.length === 0) return;
          const last = redoRef.current[redoRef.current.length - 1];
          applyRedo(redoRef.current.slice(0, -1));
          applyShapes([...shapesRef.current, last]);
        } else {
          if (shapesRef.current.length === 0) return;
          const last = shapesRef.current[shapesRef.current.length - 1];
          applyShapes(shapesRef.current.slice(0, -1));
          applyRedo([...redoRef.current, last]);
        }
      }
    };
    const onKeyUp = (event: KeyboardEvent) => {
      if (event.code === "Space") {
        spaceHeldRef.current = false;
        setSpaceHeld(false);
      }
    };
    const onBlur = () => {
      spaceHeldRef.current = false;
      setSpaceHeld(false);
    };
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
      window.removeEventListener("blur", onBlur);
    };
  }, [applyShapes, applyRedo]);

  if (longMask) {
    return <LongShotMask initialCtx={longMask} hosted />;
  }

  if (!context) {
    return <div className="immersive-root" />;
  }

  // -------- geometry: selection display rectangle (CSS px) --------
  const natW = image?.naturalWidth ?? context.record.width;
  const natH = image?.naturalHeight ?? context.record.height;
  if (!natW || !natH) {
    return <div className="immersive-root" />;
  }
  const scaleX = viewport.width / Math.max(1, context.monitorWidth);
  const scaleY = viewport.height / Math.max(1, context.monitorHeight);

  const nativeW = natW * scaleX;
  const nativeH = natH * scaleY;

  // -------- fixed editor frame (window) --------
  // The frame keeps its position and size at all times; zooming and dragging
  // only transform the image content clipped inside it.
  let frameRect: CssRect;
  let defaultZoom = 1;
  if (context.rect) {
    const r = context.rect;
    const expW = r.width * scaleX;
    const expH = r.height * scaleY;
    const overlapsMonitor =
      r.x + r.width > context.monitorX &&
      r.x < context.monitorX + context.monitorWidth &&
      r.y + r.height > context.monitorY &&
      r.y < context.monitorY + context.monitorHeight;
    if (overlapsMonitor && expW <= viewport.width + 1 && expH <= viewport.height + 1) {
      const fx = Math.min(Math.max((r.x - context.monitorX) * scaleX, 0), Math.max(0, viewport.width - expW));
      const fy = Math.min(Math.max((r.y - context.monitorY) * scaleY, 0), Math.max(0, viewport.height - expH));
      frameRect = { x: fx, y: fy, w: expW, h: expH };
    } else {
      const availW = Math.max(120, viewport.width - 64);
      const availH = Math.max(120, viewport.height - 28 - 90);
      const k = Math.min(availW / Math.max(1, expW), availH / Math.max(1, expH), 1);
      const fw = Math.max(40, expW * k);
      const fh = Math.max(40, expH * k);
      frameRect = { x: (viewport.width - fw) / 2, y: 28 + (availH - fh) / 2, w: fw, h: fh };
    }
    defaultZoom = 1;
  } else {
    // Long screenshots (and existing-record editing): show the whole stitched
    // image centered on screen, scaled to fit completely inside the available
    // area (toolbar below). Use Ctrl+wheel zoom + drag to inspect details at
    // native resolution; save/copy always export the full original pixels.
    const availW = Math.max(120, viewport.width - 64);
    const availH = Math.max(120, viewport.height - 28 - 90);
    const k = Math.min(availW / Math.max(1, nativeW), availH / Math.max(1, nativeH), 1);
    const fw = Math.max(40, nativeW * k);
    const fh = Math.max(40, nativeH * k);
    frameRect = { x: (viewport.width - fw) / 2, y: 28 + (availH - fh) / 2, w: fw, h: fh };
    defaultZoom = k;
  }

  const defaultContentView = clampContentView(
    (() => {
      const cw = nativeW * defaultZoom;
      const ch = nativeH * defaultZoom;
      const x = cw <= frameRect.w ? frameRect.x + (frameRect.w - cw) / 2 : frameRect.x;
      const y = ch <= frameRect.h ? frameRect.y + (frameRect.h - ch) / 2 : frameRect.y;
      return { zoom: defaultZoom, x, y };
    })(),
    frameRect,
    nativeW,
    nativeH,
  );
  const view = clampContentView(contentView ?? defaultContentView, frameRect, nativeW, nativeH);
  const contentW = nativeW * view.zoom;
  const contentH = nativeH * view.zoom;
  const displayScale = contentW / Math.max(1, natW);
  const contentOffsetX = view.x - frameRect.x;
  const contentOffsetY = view.y - frameRect.y;
  viewRef.current = { view, frameRect, nativeW, nativeH };
  scaleRef.current = displayScale;

  const x0 = Math.max(0, Math.min(viewport.width, frameRect.x));
  const y0 = Math.max(0, Math.min(viewport.height, frameRect.y));
  const x1 = Math.max(0, Math.min(viewport.width, frameRect.x + frameRect.w));
  const y1 = Math.max(0, Math.min(viewport.height, frameRect.y + frameRect.h));

  if (!image) {
    // Placeholder identical to the picker's dim + selection frame, so swapping
    // the picker UI to the editor inside the same window has no visible flash.
    return (
      <div className="immersive-root">
        <div className="immersive-dim" style={{ left: 0, top: 0, width: viewport.width, height: y0 }} />
        <div
          className="immersive-dim"
          style={{ left: 0, top: y1, width: viewport.width, height: Math.max(0, viewport.height - y1) }}
        />
        <div className="immersive-dim" style={{ left: 0, top: y0, width: x0, height: Math.max(0, y1 - y0) }} />
        <div
          className="immersive-dim"
          style={{ left: x1, top: y0, width: Math.max(0, viewport.width - x1), height: Math.max(0, y1 - y0) }}
        />
        <div
          className="immersive-selection loading"
          style={{ left: frameRect.x, top: frameRect.y, width: frameRect.w, height: frameRect.h }}
        />
      </div>
    );
  }

  const beginPan = (event: ReactPointerEvent<HTMLElement>) => {
    const info = viewRef.current;
    if (!info) return;
    event.preventDefault();
    event.stopPropagation();
    try {
      event.currentTarget.setPointerCapture(event.pointerId);
    } catch {
      // ignore
    }
    panDragRef.current = {
      startX: event.clientX,
      startY: event.clientY,
      view: info.view,
      frameRect: info.frameRect,
      nativeW: info.nativeW,
      nativeH: info.nativeH,
      capture: event.currentTarget,
      pointerId: event.pointerId,
    };
    setPanning(true);
  };

  const updatePan = (event: { clientX: number; clientY: number }) => {
    const drag = panDragRef.current;
    if (!drag) return;
    const dx = event.clientX - drag.startX;
    const dy = event.clientY - drag.startY;
    setContentView(
      clampContentView(
        { zoom: drag.view.zoom, x: drag.view.x + dx, y: drag.view.y + dy },
        drag.frameRect,
        drag.nativeW,
        drag.nativeH,
      ),
    );
  };

  const finishPan = (event: ReactPointerEvent<HTMLElement>) => {
    const drag = panDragRef.current;
    if (!drag) return;
    event.stopPropagation();
    panDragRef.current = null;
    setPanning(false);
    try {
      const capture = drag.capture as Element | null;
      capture?.releasePointerCapture?.(drag.pointerId);
    } catch {
      // ignore
    }
  };

  const onRootPointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (panDragRef.current) return;
    const target = event.target as HTMLElement;
    if (target.closest(".immersive-toolbar") || target.closest(".shot-editor-text-input")) return;
    if (event.button === 1 || tool === "pan" || spaceHeldRef.current) {
      beginPan(event);
    }
  };

  const toImagePoint = (event: { clientX: number; clientY: number }): Point => {
    const canvas = canvasRef.current!;
    const rect = canvas.getBoundingClientRect();
    return {
      x: ((event.clientX - rect.left) / Math.max(1, rect.width)) * canvas.width,
      y: ((event.clientY - rect.top) / Math.max(1, rect.height)) * canvas.height,
    };
  };

  const measureTextWidth = (text: string, fontSize: number, fontFamily: string): number => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!ctx) return text.length * fontSize;
    ctx.save();
    ctx.font = fontFor(fontSize, fontFamily);
    const width = ctx.measureText(text).width;
    ctx.restore();
    return width;
  };

  const hitTestText = (point: Point): number | null => {
    const list = shapesRef.current;
    for (let i = list.length - 1; i >= 0; i--) {
      const shape = list[i];
      if (shape.tool !== "text" || !shape.text) continue;
      const frame = shapeFrame(shape, measureTextWidth);
      const pad = 10;
      if (
        point.x >= frame.x - pad &&
        point.x <= frame.x + frame.w + pad &&
        point.y >= frame.y - pad &&
        point.y <= frame.y + frame.h + pad
      ) {
        return i;
      }
    }
    return null;
  };

  const frameOfShape = (shape: Shape): ShapeBounds => shapeFrame(shape, measureTextWidth);

  const shapeNearStroke = (shape: Shape, point: Point, scale: number): boolean => {
    const tolerance = Math.max(shape.size, 8 / Math.max(0.05, scale)) + shape.size / 2;
    if (shape.tool === "arrow") {
      return pointSegmentDistance(point.x, point.y, shape.x, shape.y, shape.x + shape.w, shape.y + shape.h) <= tolerance;
    }
    if (shape.tool === "pen" && shape.points && shape.points.length > 1) {
      for (let i = 1; i < shape.points.length; i++) {
        const a = shape.points[i - 1];
        const b = shape.points[i];
        if (pointSegmentDistance(point.x, point.y, a.x, a.y, b.x, b.y) <= tolerance) return true;
      }
    }
    return false;
  };

  const hitShapeAt = (point: Point): ShapeHit | null => {
    const scale = Math.max(0.05, scaleRef.current);
    const list = shapesRef.current;
    for (let i = list.length - 1; i >= 0; i--) {
      const shape = list[i];
      const frame = frameOfShape(shape);
      if (shape.tool === "text") {
        const mode = hitShapeFrame(frame, point, scale, true);
        if (!mode) continue;
        return { index: i, mode };
      }
      const mode = hitShapeFrame(frame, point, scale, true);
      if (!mode) continue;
      if (mode === "move" && (shape.tool === "arrow" || shape.tool === "pen") && !shapeNearStroke(shape, point, scale)) {
        continue;
      }
      return { index: i, mode };
    }
    return null;
  };

  const hitAtPoint = (point: Point): ShapeHit | null => {
    if (tool === "text") {
      const index = hitTestText(point);
      if (index == null) return null;
      const shape = shapesRef.current[index];
      const mode = hitShapeFrame(frameOfShape(shape), point, Math.max(0.05, scaleRef.current), true);
      return { index, mode: mode ?? "move" };
    }
    return hitShapeAt(point);
  };

  const updateShapeHover = (point: Point) => {
    if (shapeDragRef.current || dragRef.current || panDragRef.current || textEditRef.current) return;
    const hit = hitAtPoint(point);
    setShapeHover((prev) => (prev?.index === hit?.index && prev?.mode === hit?.mode ? prev : hit));
    setShapeCursor(hit ? cursorForMode(hit.mode) : undefined);
  };

  const clearShapeHover = () => {
    setShapeHover((prev) => (prev ? null : prev));
    setShapeCursor(undefined);
  };

  const beginShapeDrag = (
    hit: ShapeHit,
    point: Point,
    event: ReactPointerEvent<HTMLCanvasElement>,
    pendingTextEdit: boolean,
  ) => {
    if (textEditRef.current) commitTextEdit();
    const source = shapesRef.current[hit.index];
    if (!source) return;
    const original: Shape = { ...source, points: source.points?.map((p) => ({ ...p })) };
    try {
      event.currentTarget.setPointerCapture(event.pointerId);
    } catch {
      // ignore
    }
    shapeDragRef.current = {
      index: hit.index,
      mode: hit.mode,
      startPoint: point,
      original,
      frame: frameOfShape(original),
      pendingTextEdit,
      moved: false,
    };
    setShapeHover({ index: hit.index, mode: hit.mode });
    setShapeActive({ index: hit.index, mode: hit.mode });
    setShapeCursor(pendingTextEdit ? "move" : cursorForMode(hit.mode));
  };

  const applyShapeDrag = (point: Point) => {
    const drag = shapeDragRef.current;
    if (!drag || !image) return;
    const scale = Math.max(0.05, scaleRef.current);
    const dx = point.x - drag.startPoint.x;
    const dy = point.y - drag.startPoint.y;
    if (drag.pendingTextEdit && !drag.moved) {
      if (Math.hypot(dx * scale, dy * scale) < 4) return;
      drag.moved = true;
    }
    const maxW = image.naturalWidth;
    const maxH = image.naturalHeight;
    let nextShape: Shape;
    if (drag.mode === "move") {
      const clamped = movedShapeFrame(drag.frame, dx, dy, maxW, maxH);
      nextShape = {
        ...drag.original,
        x: drag.original.x + clamped.dx,
        y: drag.original.y + clamped.dy,
      };
      if (drag.original.tool === "pen" && drag.original.points) {
        nextShape.points = drag.original.points.map((p) => ({ x: p.x + clamped.dx, y: p.y + clamped.dy }));
      }
    } else {
      const minSize = Math.max(8, 14 / scale);
      const nextFrame = resizeShapeFrame(drag.frame, drag.mode, dx, dy, minSize, minSize, maxW, maxH);
      if (drag.original.tool === "text") {
        // Text has no manual font-size controls: dragging an edge/corner scales
        // the font so the text auto-fills the resized box.
        const sx = drag.frame.w > 1e-6 ? nextFrame.w / drag.frame.w : 1;
        const sy = drag.frame.h > 1e-6 ? nextFrame.h / drag.frame.h : 1;
        const horizontal = drag.mode.includes("e") || drag.mode.includes("w");
        const vertical = drag.mode.includes("n") || drag.mode.includes("s");
        const bothAxes = horizontal && vertical;
        let factor = bothAxes ? Math.min(sx, sy) : horizontal ? sx : sy;
        factor = Math.max(0.15, Math.min(8, factor));
        const baseFont = resolveFontSize(drag.original);
        const fontSize = Math.max(8, Math.min(400, baseFont * factor));
        const candidate: Shape = { ...drag.original, fontSize };
        const rendered = shapeFrame(candidate, measureTextWidth);
        let nx = drag.original.x;
        let ny = drag.original.y;
        if (drag.mode.includes("w")) nx = drag.frame.x + drag.frame.w - rendered.w;
        if (drag.mode.includes("n")) ny = drag.frame.y + drag.frame.h - rendered.h;
        nx = Math.min(Math.max(0, nx), Math.max(0, maxW - rendered.w));
        ny = Math.min(Math.max(0, ny), Math.max(0, maxH - rendered.h));
        nextShape = { ...candidate, x: nx, y: ny, w: 0, h: 0 };
      } else {
        nextShape = remapShape(drag.original, drag.frame, nextFrame);
      }
    }
    const next = shapesRef.current.slice();
    next[drag.index] = nextShape;
    applyShapes(next);
  };

  const beginTextEdit = (point: Point, existingIndex: number | null) => {
    setFontMenuOpen(false);
    if (existingIndex != null) {
      const existing = shapesRef.current[existingIndex];
      if (!existing || existing.tool !== "text" || !existing.text) return;
      const fontSize = resolveFontSize(existing);
      const fontFamily = resolveFontFamily(existing);
      setColor(existing.color);
      setTextFont(fontFamily);
      setTextState({
        index: existingIndex,
        x: existing.x,
        y: existing.y,
        value: existing.text,
        color: existing.color,
        size: existing.size,
        fontSize,
        fontFamily,
      });
    } else {
      setTextState({
        index: null,
        x: point.x,
        y: point.y,
        value: "",
        color,
        size,
        fontSize: DEFAULT_TEXT_SIZE,
        fontFamily: textFont,
      });
    }
    setEditSession((value) => value + 1);
  };

  const applyFontFamily = (fontFamily: string) => {
    setTextFont(fontFamily);
    setFontMenuOpen(false);
    const editing = textEditRef.current;
    if (editing) {
      const next = { ...editing, fontFamily };
      textEditRef.current = next;
      setTextEdit(next);
    }
  };

  const applyColor = (value: string) => {
    setColor(value);
    const editing = textEditRef.current;
    if (editing) {
      const next = { ...editing, color: value };
      textEditRef.current = next;
      setTextEdit(next);
    }
  };

  const onPointerDown = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    if (event.button === 1 || tool === "pan" || spaceHeldRef.current) {
      beginPan(event);
      return;
    }
    if (event.button !== 0) return;
    event.preventDefault();
    const point = toImagePoint(event);
    if (textEditRef.current) commitTextEdit();
    if (tool === "text") {
      const existingIndex = hitTestText(point);
      if (existingIndex != null) {
        const existing = shapesRef.current[existingIndex];
        const hitMode = hitShapeFrame(frameOfShape(existing), point, Math.max(0.05, scaleRef.current), true);
        if (hitMode && hitMode !== "move") {
          beginShapeDrag({ index: existingIndex, mode: hitMode }, point, event, false);
          return;
        }
        // Drag moves the text; a click without movement opens the text editor.
        beginShapeDrag({ index: existingIndex, mode: "move" }, point, event, true);
        return;
      }
      beginTextEdit(point, null);
      return;
    }
    const hit = hitShapeAt(point);
    if (hit) {
      beginShapeDrag(hit, point, event, false);
      return;
    }
    clearShapeHover();
    event.currentTarget.setPointerCapture(event.pointerId);
    dragRef.current = { startX: point.x, startY: point.y };
    if (tool === "pen") {
      setDraft({ id: nextShapeId(), tool, color, size, x: point.x, y: point.y, w: 0, h: 0, points: [point] });
    } else {
      setDraft({ id: nextShapeId(), tool, color, size, x: point.x, y: point.y, w: 0, h: 0 });
    }
  };

  const onDoubleClick = (event: React.MouseEvent<HTMLCanvasElement>) => {
    const point = toImagePoint(event);
    const existingIndex = hitTestText(point);
    if (existingIndex == null) return;
    if (textEditRef.current) commitTextEdit();
    setTool("text");
    beginTextEdit(point, existingIndex);
  };

  const onPointerMove = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    if (panDragRef.current) {
      event.stopPropagation();
      updatePan(event);
      return;
    }
    if (shapeDragRef.current) {
      applyShapeDrag(toImagePoint(event));
      return;
    }
    const drag = dragRef.current;
    const point = toImagePoint(event);
    if (!drag || !draft) {
      if (!drag) updateShapeHover(point);
      return;
    }
    if (draft.tool === "pen") {
      const points = draft.points ?? [];
      const last = points[points.length - 1];
      if (last && Math.hypot(point.x - last.x, point.y - last.y) < 2 / Math.max(0.1, displayScale)) return;
      setDraft({ ...draft, points: [...points, point] });
    } else {
      setDraft({ ...draft, x: drag.startX, y: drag.startY, w: point.x - drag.startX, h: point.y - drag.startY });
    }
  };

  const finishDraft = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    if (panDragRef.current) {
      event.stopPropagation();
      finishPan(event);
      return;
    }
    const shapeDrag = shapeDragRef.current;
    if (shapeDrag) {
      shapeDragRef.current = null;
      try {
        event.currentTarget.releasePointerCapture(event.pointerId);
      } catch {
        // ignore
      }
      setShapeActive(null);
      if (shapeDrag.pendingTextEdit && !shapeDrag.moved && event.type !== "pointercancel") {
        setShapeHover(null);
        setShapeCursor(undefined);
        beginTextEdit(shapeDrag.startPoint, shapeDrag.index);
      } else if (shapeDrag.pendingTextEdit && !shapeDrag.moved) {
        setShapeHover(null);
        setShapeCursor(undefined);
      } else {
        updateShapeHover(toImagePoint(event));
      }
      return;
    }
    if (!dragRef.current) return;
    dragRef.current = null;
    try {
      event.currentTarget.releasePointerCapture(event.pointerId);
    } catch {
      // ignore
    }
    if (!draft) return;
    let shape = draft;
    if (shape.tool === "pen") {
      if (!shape.points || shape.points.length < 2) {
        setDraft(null);
        return;
      }
      shape = normalizeShape(shape);
    } else {
      shape = normalizeShape(shape);
      const minSize = shape.tool === "arrow" ? 8 : 4;
      if (Math.abs(shape.w) < minSize || Math.abs(shape.h) < minSize) {
        setDraft(null);
        return;
      }
    }
    applyShapes([...shapesRef.current, shape]);
    applyRedo([]);
    setDraft(null);
  };

  const undo = () => {
    if (textEditRef.current) commitTextEdit();
    if (shapesRef.current.length === 0) return;
    const last = shapesRef.current[shapesRef.current.length - 1];
    applyShapes(shapesRef.current.slice(0, -1));
    applyRedo([...redoRef.current, last]);
  };

  const redoAction = () => {
    if (textEditRef.current) commitTextEdit();
    if (redoRef.current.length === 0) return;
    const last = redoRef.current[redoRef.current.length - 1];
    applyRedo(redoRef.current.slice(0, -1));
    applyShapes([...shapesRef.current, last]);
  };

  const buildPng = (committed: Shape[]): string => {
    const canvas = document.createElement("canvas");
    canvas.width = natW;
    canvas.height = natH;
    const ctx = canvas.getContext("2d");
    if (!ctx) return "";
    ctx.drawImage(image, 0, 0);
    for (const shape of committed) drawShape(ctx, image, shape);
    return canvas.toDataURL("image/png");
  };

  const handleCopy = async () => {
    if (busyRef.current || !context) return;
    setCopying(true);
    try {
      const committed = commitTextEdit();
      const data = buildPng(committed);
      await copyScreenshotImage(data);
      showNotice("已复制到剪贴板");
    } catch (error) {
      showNotice(errorText(error));
    } finally {
      setCopying(false);
    }
  };

  const handleSaveOnly = async () => {
    if (busyRef.current || !context) return;
    setSaving(true);
    try {
      const committed = commitTextEdit();
      const data = buildPng(committed);
      const updated = await saveScreenshotEdit(context.record.id, data);
      setContext((prev) => (prev ? { ...prev, record: updated } : prev));
      showNotice("已保存");
    } catch (error) {
      showNotice(errorText(error));
    } finally {
      setSaving(false);
    }
  };

  const handleDone = async () => {
    if (busyRef.current || !context) return;
    setSaving(true);
    try {
      const committed = commitTextEdit();
      if (committed.length > 0) {
        const data = buildPng(committed);
        await saveScreenshotEdit(context.record.id, data);
      }
      await closeImmersiveEditor();
    } catch (error) {
      showNotice(errorText(error));
      setSaving(false);
    }
  };

  const scrollTarget =
    context?.targetKind === "window" || context?.targetKind === "region" ? context.targetKind : null;

  const handleEnterScroll = async (mode: "auto" | "manual") => {
    if (!context || !scrollTarget || busyRef.current || launchingRef.current) return;
    launchingRef.current = true;
    if (textEditRef.current) commitTextEdit();
    setFontMenuOpen(false);
    setScrollLaunch(mode);
    try {
      // Let the annotation toolbar / side buttons retract smoothly; the long
      // capture overlay (live preview + top confirm pill) then animates in on
      // top of the editor before the editor is dismissed.
      await new Promise((resolve) => window.setTimeout(resolve, 230));
      await startLongFromEditor(mode);
    } catch (error) {
      launchingRef.current = false;
      setScrollLaunch(null);
      showNotice(errorText(error));
      if (noticeTimerRef.current !== null) window.clearTimeout(noticeTimerRef.current);
      noticeTimerRef.current = window.setTimeout(() => setNotice(null), 2200);
    }
  };

  const activeFontFamily = textEdit?.fontFamily ?? textFont;
  const activeFontLabel = FONTS.find((item) => item.value === activeFontFamily)?.label ?? "默认";
  const textInputStyle = textEdit
    ? (() => {
        const lines = textEdit.value.split("\n");
        let maxLineWidth = 1;
        for (const line of lines) {
          maxLineWidth = Math.max(maxLineWidth, measureTextWidth(line || " ", textEdit.fontSize, textEdit.fontFamily));
        }
        return {
          left: contentOffsetX + textEdit.x * displayScale,
          top: contentOffsetY + textEdit.y * displayScale,
          width: Math.max(72, maxLineWidth * displayScale + 26),
          height: Math.max(20, Math.round(textEdit.fontSize * 1.3 * Math.max(1, lines.length) * displayScale + 10)),
          fontSize: Math.max(12, textEdit.fontSize * displayScale),
          lineHeight: Math.max(14, Math.round(textEdit.fontSize * 1.3 * displayScale)),
          fontFamily: textEdit.fontFamily,
          fontWeight: 600,
          caretColor: textEdit.color === "#ffffff" ? "#0a84ff" : textEdit.color,
        };
      })()
    : undefined;

  const gap = 10;
  const toolbarW = Math.min(toolbarSize.width || 720, Math.max(120, viewport.width - 16));
  const toolbarH = toolbarSize.height || 46;
  const selectionCenterX = frameRect.x + frameRect.w / 2;
  let toolbarLeft = selectionCenterX - toolbarW / 2;
  toolbarLeft = Math.min(Math.max(toolbarLeft, 8), Math.max(8, viewport.width - toolbarW - 8));
  let toolbarTop = frameRect.y + frameRect.h + gap;
  if (toolbarTop + toolbarH > viewport.height - 8) {
    const above = frameRect.y - toolbarH - gap;
    if (above >= 8) toolbarTop = above;
    else
      toolbarTop = Math.min(
        Math.max(frameRect.y + frameRect.h - toolbarH - gap, 8),
        Math.max(8, viewport.height - toolbarH - 8),
      );
  }

  const scrollW = 100;
  const scrollH = 96;
  let scrollLeft = frameRect.x + frameRect.w + gap;
  if (scrollLeft + scrollW > viewport.width - 8) {
    scrollLeft = Math.max(8, viewport.width - scrollW - 8);
  }
  let scrollTop = frameRect.y + frameRect.h / 2 - scrollH / 2;
  scrollTop = Math.min(Math.max(scrollTop, 8), Math.max(8, viewport.height - scrollH - 8));

  const badgeInside = frameRect.y < 30;
  const busy = saving || copying;
  const hintHit = shapeActive ?? shapeHover;
  const hintShape = hintHit ? shapes[hintHit.index] : undefined;
  const shapeHint =
    hintHit && hintShape
      ? hintShape.tool === "text"
        ? "拖动移动 · 拖动边缘缩放文字"
        : hintHit.mode === "move"
          ? "拖动移动 · 拖动边缘缩放"
          : "拖动边缘缩放 · 拖动内部移动"
      : null;

  return (
    <div
      className={`immersive-root ${tool === "pan" || spaceHeld ? "pan-ready" : ""} ${panning ? "panning" : ""} ${scrollLaunch ? "scroll-launching" : ""}`}
      onPointerDown={onRootPointerDown}
      onPointerMove={(event) => {
        if (panDragRef.current) {
          event.stopPropagation();
          updatePan(event);
        }
      }}
      onPointerUp={(event) => {
        if (panDragRef.current) finishPan(event);
      }}
      onPointerCancel={(event) => {
        if (panDragRef.current) finishPan(event);
      }}
      onContextMenuCapture={(event) => {
        event.preventDefault();
        event.stopPropagation();
        if (!busyRef.current) void closeImmersiveEditor().catch(() => {});
      }}
    >
      <div className="immersive-dim" style={{ left: 0, top: 0, width: viewport.width, height: y0 }} />
      <div
        className="immersive-dim"
        style={{ left: 0, top: y1, width: viewport.width, height: Math.max(0, viewport.height - y1) }}
      />
      <div className="immersive-dim" style={{ left: 0, top: y0, width: x0, height: Math.max(0, y1 - y0) }} />
      <div
        className="immersive-dim"
        style={{ left: x1, top: y0, width: Math.max(0, viewport.width - x1), height: Math.max(0, y1 - y0) }}
      />

      <div
        className="immersive-selection"
        style={{ left: frameRect.x, top: frameRect.y, width: frameRect.w, height: frameRect.h }}
      >
        <div className="immersive-clip">
          <canvas
            ref={canvasRef}
            className={`immersive-canvas tool-${tool}`}
            style={{
              left: contentOffsetX,
              top: contentOffsetY,
              width: contentW,
              height: contentH,
              cursor: tool === "pan" || spaceHeld || panning ? undefined : shapeCursor,
            }}
            onPointerDown={onPointerDown}
            onPointerMove={onPointerMove}
            onPointerUp={finishDraft}
            onPointerCancel={finishDraft}
            onPointerLeave={() => {
              if (!shapeDragRef.current && !dragRef.current && !panDragRef.current) clearShapeHover();
            }}
            onDoubleClick={onDoubleClick}
          />
          {textEdit && textInputStyle ? (
            <textarea
              ref={textInputRef}
              className="shot-editor-text-input"
              style={textInputStyle}
              value={textEdit.value}
              rows={Math.max(1, textEdit.value.split("\n").length)}
              spellCheck={false}
              aria-label="输入文字"
              onChange={(event) => {
                const next = { ...textEdit, value: event.target.value };
                textEditRef.current = next;
                setTextEdit(next);
              }}
              onPointerDown={(event) => event.stopPropagation()}
              onBlur={() => {
                if (textEditRef.current === textEdit) commitTextEdit();
              }}
              onKeyDown={(event) => {
                if (event.key === "Escape") {
                  event.preventDefault();
                  event.stopPropagation();
                  cancelTextEdit();
                } else if (event.key === "Enter" && event.altKey) {
                  // Excel-style line break: Alt + Enter inserts a new line.
                  event.preventDefault();
                  event.stopPropagation();
                  const el = event.currentTarget;
                  const start = el.selectionStart ?? textEdit.value.length;
                  const end = el.selectionEnd ?? start;
                  const nextValue = `${textEdit.value.slice(0, start)}\n${textEdit.value.slice(end)}`;
                  const next = { ...textEdit, value: nextValue };
                  textEditRef.current = next;
                  setTextEdit(next);
                  requestAnimationFrame(() => {
                    try {
                      el.selectionStart = start + 1;
                      el.selectionEnd = start + 1;
                    } catch {
                      // ignore
                    }
                  });
                } else if (event.key === "Enter" && !event.nativeEvent.isComposing) {
                  event.preventDefault();
                  commitTextEdit();
                }
              }}
            />
          ) : null}
        </div>
        {["nw", "n", "ne", "e", "se", "s", "sw", "w"].map((handle) => (
          <span key={handle} className={`immersive-handle ${handle}`} />
        ))}
        <span className={`immersive-badge ${badgeInside ? "inside" : ""}`}>
          {natW} * {natH}
          {Math.abs(view.zoom - 1) > 0.01 ? ` · ${Math.round(view.zoom * 100)}%` : ""}
        </span>
      </div>

      <div
        ref={toolbarRef}
        className="immersive-toolbar"
        style={{ left: toolbarLeft, top: toolbarTop }}
        onPointerDown={(event) => event.stopPropagation()}
      >
        <div className="immersive-group">
          {TOOLS.map((item) => {
            const Icon = item.icon;
            return (
              <button
                key={item.id}
                type="button"
                className={`immersive-tool ${tool === item.id ? "active" : ""}`}
                title={item.label}
                onClick={() => {
                  if (textEditRef.current) commitTextEdit();
                  setTool(item.id);
                }}
              >
                <Icon size={18} strokeWidth={1.8} />
              </button>
            );
          })}
        </div>
        <span className="immersive-divider" />
        <div className="immersive-group">
          {COLORS.map((value) => (
            <button
              key={value}
              type="button"
              className={`immersive-color ${color === value ? "active" : ""}`}
              style={{ background: value }}
              title="颜色"
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => applyColor(value)}
            />
          ))}
        </div>
        <span className="immersive-divider" />
        <div className="immersive-group">
          {SIZES.map((value) => (
            <button
              key={value}
              type="button"
              className={`immersive-size-btn ${size === value ? "active" : ""}`}
              title={`线宽 ${value}`}
              onClick={() => setSize(value)}
            >
              <span style={{ width: value + 3, height: value + 3 }} />
            </button>
          ))}
        </div>
        {tool === "text" || textEdit ? (
          <>
            <span className="immersive-divider" />
            <div className="immersive-group immersive-text-options">
              <div className="immersive-font-picker">
                <button
                  type="button"
                  className="immersive-font-trigger"
                  title="字体"
                  onMouseDown={(event) => event.preventDefault()}
                  onClick={() => setFontMenuOpen((open) => !open)}
                >
                  <span>{activeFontLabel}</span>
                  <ChevronDown size={12} />
                </button>
                {fontMenuOpen ? (
                  <div className="immersive-font-menu">
                    {FONTS.map((item) => (
                      <button
                        key={item.label}
                        type="button"
                        className={`immersive-font-option ${activeFontFamily === item.value ? "active" : ""}`}
                        style={{ fontFamily: item.value }}
                        onMouseDown={(event) => event.preventDefault()}
                        onClick={() => applyFontFamily(item.value)}
                      >
                        {item.label}
                      </button>
                    ))}
                  </div>
                ) : null}
              </div>
            </div>
          </>
        ) : null}
        <span className="immersive-divider" />
        <div className="immersive-group">
          <button type="button" className="immersive-tool" disabled={shapes.length === 0} title="撤销" onClick={undo}>
            <Undo2 size={18} strokeWidth={1.8} />
          </button>
          <button
            type="button"
            className="immersive-tool"
            disabled={redo.length === 0}
            title="重做"
            onClick={redoAction}
          >
            <Redo2 size={18} strokeWidth={1.8} />
          </button>
        </div>
        <span className="immersive-divider" />
        <div className="immersive-group">
          <button
            type="button"
            className="immersive-tool"
            disabled={busy}
            title="复制到剪贴板"
            onClick={() => void handleCopy()}
          >
            <ClipboardCopy size={18} strokeWidth={1.8} />
          </button>
          <button
            type="button"
            className="immersive-tool"
            disabled={busy}
            title="保存修改"
            onClick={() => void handleSaveOnly()}
          >
            <Download size={18} strokeWidth={1.8} />
          </button>
          <button
            type="button"
            className="immersive-tool confirm"
            disabled={busy}
            title="完成并返回"
            onClick={() => void handleDone()}
          >
            <Check size={19} strokeWidth={2.2} />
          </button>
        </div>
      </div>

      {scrollTarget ? (
        <div
          className="immersive-scroll-actions"
          style={{ left: scrollLeft, top: scrollTop }}
          onPointerDown={(event) => event.stopPropagation()}
          onContextMenu={(event) => {
            event.preventDefault();
            event.stopPropagation();
          }}
        >
          <button
            type="button"
            className="immersive-scroll-btn"
            disabled={busy || scrollLaunch !== null}
            title="收起标注栏并自动滚动截取长图"
            onClick={() => void handleEnterScroll("auto")}
          >
            <ChevronsDown size={16} strokeWidth={2} />
            自动滚动
          </button>
          <button
            type="button"
            className="immersive-scroll-btn"
            disabled={busy || scrollLaunch !== null}
            title="收起标注栏并手动滚动截取长图"
            onClick={() => void handleEnterScroll("manual")}
          >
            <Hand size={16} strokeWidth={1.9} />
            手动滚动
          </button>
        </div>
      ) : null}

      {shapeHint ? <div className="immersive-shape-hint">{shapeHint}</div> : null}

      {notice ? <div className="immersive-notice">{notice}</div> : null}
    </div>
  );
}
