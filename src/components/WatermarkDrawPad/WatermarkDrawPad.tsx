import { useEffect, useRef } from "react";
import type { PointerEvent as ReactPointerEvent } from "react";

interface WatermarkDrawPadProps {
  color: string;
  brushSize: number;
  value: string;
  onChange: (dataUrl: string) => void;
}

const PAD_W = 600;
const PAD_H = 240;

/** Small transparent drawing pad used to hand-draw a custom watermark. The
 *  canvas is emitted as a PNG data URL so the desktop overlay can preview it. */
export function WatermarkDrawPad({ color, brushSize, value, onChange }: WatermarkDrawPadProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const drawingRef = useRef(false);
  const lastPointRef = useRef<{ x: number; y: number } | null>(null);
  const lastEmittedRef = useRef<string | null>(null);
  const colorRef = useRef(color);
  const brushRef = useRef(brushSize);
  colorRef.current = color;
  brushRef.current = brushSize;

  useEffect(() => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    if (value === lastEmittedRef.current) return;
    lastEmittedRef.current = value;
    ctx.clearRect(0, 0, PAD_W, PAD_H);
    if (!value) return;
    const image = new Image();
    image.onload = () => {
      ctx.clearRect(0, 0, PAD_W, PAD_H);
      ctx.drawImage(image, 0, 0, PAD_W, PAD_H);
    };
    image.src = value;
  }, [value]);

  useEffect(() => {
    const finish = () => {
      if (!drawingRef.current) return;
      drawingRef.current = false;
      lastPointRef.current = null;
      const canvas = canvasRef.current;
      if (!canvas) return;
      const url = canvas.toDataURL("image/png");
      lastEmittedRef.current = url;
      onChange(url);
    };
    window.addEventListener("pointerup", finish);
    window.addEventListener("pointercancel", finish);
    return () => {
      window.removeEventListener("pointerup", finish);
      window.removeEventListener("pointercancel", finish);
    };
  }, [onChange]);

  const toPoint = (event: { clientX: number; clientY: number }) => {
    const canvas = canvasRef.current!;
    const rect = canvas.getBoundingClientRect();
    return {
      x: ((event.clientX - rect.left) / Math.max(1, rect.width)) * PAD_W,
      y: ((event.clientY - rect.top) / Math.max(1, rect.height)) * PAD_H,
    };
  };

  const onPointerDown = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    try {
      canvas.setPointerCapture(event.pointerId);
    } catch {
      // ignore
    }
    const point = toPoint(event);
    drawingRef.current = true;
    lastPointRef.current = point;
    ctx.strokeStyle = colorRef.current;
    ctx.fillStyle = colorRef.current;
    ctx.lineWidth = brushRef.current;
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    ctx.beginPath();
    ctx.arc(point.x, point.y, Math.max(0.8, brushRef.current / 2), 0, Math.PI * 2);
    ctx.fill();
  };

  const onPointerMove = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    if (!drawingRef.current) return;
    const ctx = canvasRef.current?.getContext("2d");
    const last = lastPointRef.current;
    if (!ctx || !last) return;
    const point = toPoint(event);
    ctx.strokeStyle = colorRef.current;
    ctx.lineWidth = brushRef.current;
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    ctx.beginPath();
    ctx.moveTo(last.x, last.y);
    ctx.lineTo(point.x, point.y);
    ctx.stroke();
    lastPointRef.current = point;
  };

  return (
    <canvas
      ref={canvasRef}
      className="watermark-draw-canvas"
      width={PAD_W}
      height={PAD_H}
      aria-label="手绘水印画板"
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
    />
  );
}
