export interface DropPoint {
  x: number;
  y: number;
}

export interface DropRect {
  left: number;
  top: number;
  width: number;
  height: number;
}

export function isMaterialPanelDrop(point: DropPoint, rect: DropRect | null, pixelRatio: number): boolean {
  if (!rect || !Number.isFinite(pixelRatio) || pixelRatio <= 0 || rect.width <= 0 || rect.height <= 0) {
    return false;
  }
  const x = point.x / pixelRatio;
  const y = point.y / pixelRatio;
  return (
    Number.isFinite(x) &&
    Number.isFinite(y) &&
    x >= rect.left &&
    x < rect.left + rect.width &&
    y >= rect.top &&
    y < rect.top + rect.height
  );
}
