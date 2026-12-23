// Pointer-gesture classification and display->device coordinate mapping.
// Protocol (droidsim control.sock, Android CLI 1.1.17205650):
//   input tap X Y | input swipe X1 Y1 X2 Y2 [MS]
//   input down|move|up|cancel X Y | input scroll X Y DV [DH]
//   input pinch CX CY R1 R2 [MS]
// Coordinates are device display pixels.

export type Point = { x: number; y: number };

export type Gesture =
  | { kind: "tap"; at: Point }
  | { kind: "long-press"; at: Point; ms: number }
  | { kind: "swipe"; from: Point; to: Point; ms: number };

export const TAP_MAX_DIST_PX = 12; // in CSS pixels on the preview
export const LONG_PRESS_MS = 500;

export function classifyGesture(
  from: Point, to: Point, durationMs: number, cssDistPx: number,
): Gesture {
  if (cssDistPx >= TAP_MAX_DIST_PX) {
    return { kind: "swipe", from, to, ms: clamp(Math.round(durationMs), 50, 2000) };
  }
  if (durationMs >= LONG_PRESS_MS) {
    return { kind: "long-press", at: to, ms: clamp(Math.round(durationMs), LONG_PRESS_MS, 3000) };
  }
  return { kind: "tap", at: to };
}

export function gestureCommand(g: Gesture): string[] {
  switch (g.kind) {
    case "tap":
      return [`input tap ${g.at.x} ${g.at.y}`];
    case "swipe":
      return [`input swipe ${g.from.x} ${g.from.y} ${g.to.x} ${g.to.y} ${g.ms}`];
    case "long-press":
      // Caller sends down, waits ms, then up (see App.tsx).
      return [`input down ${g.at.x} ${g.at.y}`, `input up ${g.at.x} ${g.at.y}`];
  }
}

export function pinchCommand(center: Point, r1: number, r2: number, ms = 300): string {
  const a = clamp(Math.round(r1), 20, 1200);
  const b = clamp(Math.round(r2), 20, 1200);
  return `input pinch ${center.x} ${center.y} ${a} ${b} ${clamp(Math.round(ms), 50, 2000)}`;
}

export function scrollCommand(at: Point, deltaY: number, deltaX: number): string {
  // DV > 0 scrolls away from the user (content moves up), matching wheel-down.
  const dv = clamp(Math.round(deltaY), -1200, 1200);
  const dh = clamp(Math.round(deltaX), -1200, 1200);
  return `input scroll ${at.x} ${at.y} ${dv} ${dh}`;
}

export function clamp(v: number, lo: number, hi: number): number {
  return Math.min(hi, Math.max(lo, v));
}

/**
 * Map a pointer position inside the preview element to device pixels,
 * accounting for object-fit: contain letterboxing. Returns null when the
 * pointer is in a letterbox bar, so black-bar clicks never reach the app.
 */
export function toDevicePoint(
  clientX: number, clientY: number,
  rect: { left: number; top: number; width: number; height: number },
  natural: { width: number; height: number },
): Point | null {
  if (!natural.width || !natural.height || !rect.width || !rect.height) return null;
  const scale = Math.min(rect.width / natural.width, rect.height / natural.height);
  const dispW = natural.width * scale;
  const dispH = natural.height * scale;
  const offX = rect.left + (rect.width - dispW) / 2;
  const offY = rect.top + (rect.height - dispH) / 2;
  const x = (clientX - offX) / scale;
  const y = (clientY - offY) / scale;
  if (x < 0 || y < 0 || x >= natural.width || y >= natural.height) return null;
  return { x: Math.round(x), y: Math.round(y) };
}

/** Fraction of near-black pixels in RGBA data (sampled). */
export function blackRatio(data: Uint8ClampedArray): number {
  let black = 0;
  let total = 0;
  for (let i = 0; i + 2 < data.length; i += 16) { // every 4th pixel
    total++;
    if (data[i] < 14 && data[i + 1] < 14 && data[i + 2] < 14) black++;
  }
  return total ? black / total : 0;
}
