import { useCallback, useEffect, useRef, useState } from "react";
import type { PointerEvent as ReactPointerEvent } from "react";
import {
  ArrowUpRight,
  ChevronDown,
  Circle,
  ClipboardCopy,
  Copy,
  Maximize2,
  Minimize2,
  Minus,
  Pencil,
  Redo2,
  Save,
  ScanLine,
  Square,
  Type,
  Undo2,
  X,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import { useScreenshotStore } from "../../stores/screenshotStore";
import { toast } from "../../stores/uiStore";
import { errorText } from "../../utils/errors";
import { copyScreenshotImage, revealEditorWindow } from "../../services/screenshot";
import {
  windowIsFullscreen,
  windowIsMaximized,
  windowMinimize,
  windowSetFullscreen,
  windowToggleMaximize,
} from "../../services/window";

type Tool = "rect" | "ellipse" | "arrow" | "pen" | "text" | "mosaic";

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
  /** Index of the text shape being edited, or null for a new text. */
  index: number | null;
  x: number;
  y: number;
  value: string;
  color: string;
  size: number;
  fontSize: number;
  fontFamily: string;
}

const TOOLS: { id: Tool; label: string; icon: typeof Square }[] = [
  { id: "rect", label: "矩形", icon: Square },
  { id: "ellipse", label: "椭圆", icon: Circle },
  { id: "arrow", label: "箭头", icon: ArrowUpRight },
  { id: "pen", label: "画笔", icon: Pencil },
  { id: "text", label: "文字", icon: Type },
  { id: "mosaic", label: "马赛克", icon: ScanLine },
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
const MIN_TEXT_SIZE = 12;
const MAX_TEXT_SIZE = 160;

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
  ctx.fillText(text, x, y);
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

/** Full-screen screenshot annotation editor overlay. */
export function ScreenshotEditor() {
  const editor = useScreenshotStore((state) => state.editor);
  const saving = useScreenshotStore((state) => state.editorSaving);
  const closeEditor = useScreenshotStore((state) => state.closeEditor);
  const saveEditor = useScreenshotStore((state) => state.saveEditor);

  const [tool, setTool] = useState<Tool>("rect");
  const [color, setColor] = useState(COLORS[0]);
  const [size, setSize] = useState(4);
  const [textSize, setTextSize] = useState(DEFAULT_TEXT_SIZE);
  const [textFont, setTextFont] = useState(DEFAULT_FONT);
  const [fontMenuOpen, setFontMenuOpen] = useState(false);
  const [shapes, setShapes] = useState<Shape[]>([]);
  const [redo, setRedo] = useState<Shape[]>([]);
  const [draft, setDraft] = useState<Shape | null>(null);
  const [image, setImage] = useState<HTMLImageElement | null>(null);
  const [textEdit, setTextEdit] = useState<TextEditState | null>(null);
  const [editSession, setEditSession] = useState(0);
  const [displayScale, setDisplayScale] = useState(1);
  const [copying, setCopying] = useState(false);
  const [zoom, setZoom] = useState(1);
  const [fitScale, setFitScale] = useState(1);
  const [isFullscreen, setIsFullscreen] = useState(false);
  const [isMaximized, setIsMaximized] = useState(false);

  const canvasRef = useRef<HTMLCanvasElement>(null);
  const stageRef = useRef<HTMLDivElement>(null);
  const prevZoomRef = useRef(1);
  const textInputRef = useRef<HTMLInputElement>(null);
  const dragRef = useRef<{ startX: number; startY: number } | null>(null);
  const shapesRef = useRef<Shape[]>([]);
  const redoRef = useRef<Shape[]>([]);
  const textEditRef = useRef<TextEditState | null>(null);

  const recordId = editor?.record.id ?? null;
  const imageData = editor?.imageData ?? "";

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

  useEffect(() => {
    applyShapes([]);
    applyRedo([]);
    setDraft(null);
    setTextState(null);
    setImage(null);
    setFontMenuOpen(false);
    setTextSize(DEFAULT_TEXT_SIZE);
    setTextFont(DEFAULT_FONT);
    setZoom(1);
    prevZoomRef.current = 1;
    dragRef.current = null;
    if (!recordId) return;
    let cancelled = false;
    Promise.all([windowIsFullscreen(), windowIsMaximized()])
      .then(([fullscreen, maximized]) => {
        if (!cancelled) {
          setIsFullscreen(fullscreen);
          setIsMaximized(maximized);
        }
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [recordId, applyShapes, applyRedo, setTextState]);

  useEffect(() => {
    if (!fontMenuOpen) return;
    const onDown = (event: MouseEvent) => {
      const target = event.target as Element | null;
      if (!target?.closest?.(".shot-editor-font-picker")) setFontMenuOpen(false);
    };
    document.addEventListener("mousedown", onDown);
    return () => document.removeEventListener("mousedown", onDown);
  }, [fontMenuOpen]);

  useEffect(() => {
    if (!imageData) return;
    const img = new Image();
    img.onload = () => setImage(img);
    img.src = imageData;
    return () => {
      img.onload = null;
    };
  }, [imageData]);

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
    const canvas = canvasRef.current;
    if (!canvas || !image) return;
    const update = () => {
      const rect = canvas.getBoundingClientRect();
      if (image.naturalWidth > 0 && rect.width > 0) {
        setDisplayScale(rect.width / image.naturalWidth);
      }
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(canvas);
    window.addEventListener("resize", update);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", update);
    };
  }, [image]);

  useEffect(() => {
    const stage = stageRef.current;
    if (!stage || !image) return;
    const update = () => {
      const w = Math.max(60, stage.clientWidth - 32);
      const h = Math.max(60, stage.clientHeight - 32);
      const next = Math.min(1, w / image.naturalWidth, h / image.naturalHeight);
      if (Number.isFinite(next) && next > 0) setFitScale(next);
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(stage);
    window.addEventListener("resize", update);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", update);
    };
  }, [image]);

  useEffect(() => {
    const stage = stageRef.current;
    if (!stage || !image) return;
    const onWheel = (event: WheelEvent) => {
      if (!event.ctrlKey) return;
      event.preventDefault();
      const factor = event.deltaY < 0 ? 1.12 : 1 / 1.12;
      setZoom((prev) => Math.min(8, Math.max(0.25, prev * factor)));
    };
    stage.addEventListener("wheel", onWheel, { passive: false });
    return () => stage.removeEventListener("wheel", onWheel);
  }, [image]);

  useEffect(() => {
    const stage = stageRef.current;
    if (!stage) return;
    const previous = prevZoomRef.current;
    if (previous > 0 && Math.abs(previous - zoom) > 0.0001) {
      const ratio = zoom / previous;
      const centerX = stage.scrollLeft + stage.clientWidth / 2;
      const centerY = stage.scrollTop + stage.clientHeight / 2;
      stage.scrollLeft = Math.max(0, centerX * ratio - stage.clientWidth / 2);
      stage.scrollTop = Math.max(0, centerY * ratio - stage.clientHeight / 2);
    }
    prevZoomRef.current = zoom;
  }, [zoom]);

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
  }, [image, shapes, draft, textEdit]);

  useEffect(() => {
    redraw();
  }, [redraw, displayScale]);

  // The main window stays hidden while the captured image is decoded and drawn;
  // reveal it only now so the editor appears directly in place with no flash.
  // NOTE: hidden WebViews throttle rAF/timers, so reveal synchronously from the
  // effect (the redraw effect above has already painted the canvas).
  useEffect(() => {
    if (!image) return;
    void revealEditorWindow().catch(() => {});
  }, [image]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (textEditRef.current) return;
      if (event.key === "Escape") {
        event.preventDefault();
        closeEditor();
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
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [closeEditor, applyShapes, applyRedo]);

  if (!editor) return null;
  if (editor.loading || !image) {
    return (
      <div className="shot-editor-overlay">
        <div className="shot-editor-loading">
          <span className="shot-editor-spinner" />
          <span>正在载入图片…</span>
        </div>
      </div>
    );
  }

  const displayWidth = Math.max(1, Math.round(image.naturalWidth * fitScale * zoom));
  const displayHeight = Math.max(1, Math.round(image.naturalHeight * fitScale * zoom));
  const zoomPercent = Math.round(fitScale * zoom * 100);

  const changeZoom = (factor: number) => {
    setZoom((prev) => Math.min(8, Math.max(0.25, prev * factor)));
  };

  const handleToggleMaximize = async () => {
    try {
      await windowToggleMaximize();
      setIsMaximized(await windowIsMaximized());
    } catch {
      // ignore window API failures
    }
  };

  const handleToggleFullscreen = async () => {
    try {
      await windowSetFullscreen(!isFullscreen);
      setIsFullscreen(await windowIsFullscreen());
    } catch {
      // ignore window API failures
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
      const fs = resolveFontSize(shape);
      const width = measureTextWidth(shape.text, fs, resolveFontFamily(shape));
      const height = fs * 1.3;
      const pad = 10;
      if (
        point.x >= shape.x - pad &&
        point.x <= shape.x + width + pad &&
        point.y >= shape.y - pad &&
        point.y <= shape.y + height + pad
      ) {
        return i;
      }
    }
    return null;
  };

  const beginTextEdit = (point: Point, existingIndex: number | null) => {
    setFontMenuOpen(false);
    if (existingIndex != null) {
      const existing = shapesRef.current[existingIndex];
      if (!existing || existing.tool !== "text" || !existing.text) return;
      const fontSize = resolveFontSize(existing);
      const fontFamily = resolveFontFamily(existing);
      setColor(existing.color);
      setTextSize(fontSize);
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
        fontSize: textSize,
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

  const adjustTextSize = (delta: number) => {
    const base = textEditRef.current?.fontSize ?? textSize;
    const fontSize = Math.min(MAX_TEXT_SIZE, Math.max(MIN_TEXT_SIZE, base + delta));
    setTextSize(fontSize);
    const editing = textEditRef.current;
    if (editing) {
      const next = { ...editing, fontSize };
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
    if (event.button !== 0) return;
    event.preventDefault();
    const point = toImagePoint(event);
    if (tool === "text") {
      if (textEditRef.current) commitTextEdit();
      const existingIndex = hitTestText(point);
      beginTextEdit(point, existingIndex);
      return;
    }
    if (textEditRef.current) commitTextEdit();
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
    const drag = dragRef.current;
    if (!drag || !draft) return;
    const point = toImagePoint(event);
    if (draft.tool === "pen") {
      const points = draft.points ?? [];
      const last = points[points.length - 1];
      if (last && Math.hypot(point.x - last.x, point.y - last.y) < 2) return;
      setDraft({ ...draft, points: [...points, point] });
    } else {
      setDraft({ ...draft, x: drag.startX, y: drag.startY, w: point.x - drag.startX, h: point.y - drag.startY });
    }
  };

  const finishDraft = (event: ReactPointerEvent<HTMLCanvasElement>) => {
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

  const exportPng = (): string => {
    const committed = commitTextEdit();
    const canvas = document.createElement("canvas");
    canvas.width = image.naturalWidth;
    canvas.height = image.naturalHeight;
    const ctx = canvas.getContext("2d");
    if (!ctx) return "";
    ctx.drawImage(image, 0, 0);
    for (const shape of committed) drawShape(ctx, image, shape);
    return canvas.toDataURL("image/png");
  };

  const handleSave = async (mode: "overwrite" | "copy") => {
    const data = exportPng();
    if (!data) return;
    await saveEditor(data, mode);
  };

  const handleCopy = async () => {
    if (copying) return;
    const data = exportPng();
    if (!data) return;
    setCopying(true);
    try {
      await copyScreenshotImage(data);
      toast("图片已复制到剪贴板", "success");
    } catch (error) {
      toast(errorText(error), "error");
    } finally {
      setCopying(false);
    }
  };

  const editingScale = displayScale > 0 ? displayScale : 1;
  const activeFontSize = textEdit?.fontSize ?? textSize;
  const activeFontFamily = textEdit?.fontFamily ?? textFont;
  const activeFontLabel = FONTS.find((item) => item.value === activeFontFamily)?.label ?? "默认";
  const textInputStyle = textEdit
    ? {
        left: textEdit.x * editingScale,
        top: textEdit.y * editingScale,
        width: Math.max(72, measureTextWidth(textEdit.value || " ", textEdit.fontSize, textEdit.fontFamily) * editingScale + 26),
        height: Math.max(20, Math.round(textEdit.fontSize * 1.35 * editingScale)),
        fontSize: Math.max(12, textEdit.fontSize * editingScale),
        lineHeight: Math.max(14, Math.round(textEdit.fontSize * 1.25 * editingScale)),
        fontFamily: textEdit.fontFamily,
        fontWeight: 600,
        caretColor: textEdit.color === "#ffffff" ? "#0a84ff" : textEdit.color,
      }
    : undefined;

  return (
    <div className="shot-editor-overlay">
      <div className="shot-editor-header" data-tauri-drag-region>
        <div className="shot-editor-file" data-tauri-drag-region>
          <span className="shot-editor-name" data-tauri-drag-region>
            {editor.record.filename}
          </span>
          <span className="shot-editor-meta" data-tauri-drag-region>
            {editor.record.width} × {editor.record.height}
          </span>
        </div>
        <div className="shot-editor-actions">
          <button type="button" className="shot-editor-action" disabled={copying} onClick={() => void handleCopy()}>
            <ClipboardCopy size={14} />
            {copying ? "复制中…" : "复制"}
          </button>
          <button type="button" className="shot-editor-action" disabled={saving} onClick={() => void handleSave("copy")}>
            <Copy size={14} />
            另存副本
          </button>
          <button
            type="button"
            className="shot-editor-action primary"
            disabled={saving}
            onClick={() => void handleSave("overwrite")}
          >
            <Save size={14} />
            {saving ? "保存中…" : "保存"}
          </button>
          <div className="shot-editor-win-controls">
            <button type="button" className="shot-editor-win-btn" title="最小化" onClick={() => void windowMinimize()}>
              <Minus size={15} />
            </button>
            <button
              type="button"
              className="shot-editor-win-btn"
              title={isMaximized ? "还原" : "最大化"}
              onClick={() => void handleToggleMaximize()}
            >
              <Square size={11.5} />
            </button>
            <button
              type="button"
              className="shot-editor-win-btn"
              title={isFullscreen ? "退出全屏" : "全屏"}
              onClick={() => void handleToggleFullscreen()}
            >
              {isFullscreen ? <Minimize2 size={14} /> : <Maximize2 size={14} />}
            </button>
          </div>
          <button type="button" className="shot-editor-icon-btn" title="关闭编辑器" onClick={closeEditor}>
            <X size={16} />
          </button>
        </div>
      </div>

      <div className="shot-editor-toolbar">
        <div className="shot-editor-tools">
          {TOOLS.map((item) => {
            const Icon = item.icon;
            return (
              <button
                key={item.id}
                type="button"
                className={`shot-tool-btn ${tool === item.id ? "active" : ""}`}
                title={item.label}
                onClick={() => {
                  if (textEditRef.current) commitTextEdit();
                  setTool(item.id);
                }}
              >
                <Icon size={16} />
              </button>
            );
          })}
        </div>
        <span className="shot-editor-divider" />
        <div className="shot-editor-colors">
          {COLORS.map((value) => (
            <button
              key={value}
              type="button"
              className={`shot-color-dot ${color === value ? "active" : ""}`}
              style={{ background: value }}
              title="颜色"
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => applyColor(value)}
            />
          ))}
        </div>
        <span className="shot-editor-divider" />
        <div className="shot-editor-sizes">
          {SIZES.map((value) => (
            <button
              key={value}
              type="button"
              className={`shot-size-btn ${size === value ? "active" : ""}`}
              title={`线宽 ${value}`}
              onClick={() => setSize(value)}
            >
              <span style={{ width: value + 2, height: value + 2 }} />
            </button>
          ))}
        </div>
        {tool === "text" || textEdit ? (
          <>
            <span className="shot-editor-divider" />
            <div className="shot-editor-text-options">
              <div className="shot-editor-font-picker">
                <button
                  type="button"
                  className="shot-editor-font-trigger"
                  title="字体"
                  onMouseDown={(event) => event.preventDefault()}
                  onClick={() => setFontMenuOpen((open) => !open)}
                >
                  <span>{activeFontLabel}</span>
                  <ChevronDown size={12} />
                </button>
                {fontMenuOpen ? (
                  <div className="shot-editor-font-menu">
                    {FONTS.map((item) => (
                      <button
                        key={item.label}
                        type="button"
                        className={`shot-editor-font-option ${activeFontFamily === item.value ? "active" : ""}`}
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
              <div className="shot-editor-font-size">
                <button
                  type="button"
                  title="减小字号"
                  onMouseDown={(event) => event.preventDefault()}
                  onClick={() => adjustTextSize(-4)}
                >
                  A-
                </button>
                <span className="shot-editor-font-size-value">{activeFontSize}px</span>
                <button
                  type="button"
                  title="增大字号"
                  onMouseDown={(event) => event.preventDefault()}
                  onClick={() => adjustTextSize(4)}
                >
                  A+
                </button>
              </div>
            </div>
          </>
        ) : null}
        <span className="shot-editor-divider" />
        <div className="shot-editor-history">
          <button type="button" className="shot-tool-btn" disabled={shapes.length === 0} title="撤销" onClick={undo}>
            <Undo2 size={16} />
          </button>
          <button type="button" className="shot-tool-btn" disabled={redo.length === 0} title="重做" onClick={redoAction}>
            <Redo2 size={16} />
          </button>
        </div>
        <span className="shot-editor-divider" />
        <div className="shot-editor-zoom">
          <button
            type="button"
            className="shot-tool-btn"
            title="缩小（Ctrl + 滚轮）"
            onClick={() => changeZoom(1 / 1.15)}
          >
            <ZoomOut size={16} />
          </button>
          <button type="button" className="shot-editor-zoom-value" title="适应窗口" onClick={() => setZoom(1)}>
            {zoomPercent}%
          </button>
          <button
            type="button"
            className="shot-tool-btn"
            title="放大（Ctrl + 滚轮）"
            onClick={() => changeZoom(1.15)}
          >
            <ZoomIn size={16} />
          </button>
        </div>
      </div>

      <div className="shot-editor-stage" ref={stageRef}>
        <div className="shot-editor-stage-inner">
        <div className="shot-editor-canvas-wrap">
          <canvas
            ref={canvasRef}
            className={`shot-editor-canvas tool-${tool}`}
            style={{ width: displayWidth, height: displayHeight }}
            onPointerDown={onPointerDown}
            onPointerMove={onPointerMove}
            onPointerUp={finishDraft}
            onPointerCancel={finishDraft}
            onDoubleClick={onDoubleClick}
          />
          {textEdit && textInputStyle ? (
            <input
              ref={textInputRef}
              className="shot-editor-text-input"
              style={textInputStyle}
              value={textEdit.value}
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
                } else if (event.key === "Enter" && !event.nativeEvent.isComposing) {
                  event.preventDefault();
                  commitTextEdit();
                }
              }}
            />
          ) : null}
        </div>
        </div>
      </div>
    </div>
  );
}
