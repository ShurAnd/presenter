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

const AUDIO_EXTENSIONS = new Set([
  'mp3', 'wav', 'flac', 'ogg', 'oga', 'opus', 'm4a', 'aac', 'wma', 'aif', 'aiff', 'mka',
]);

export interface DroppedFiles {
  materials: string[];
  audio: string[];
}

export function partitionDroppedFiles(paths: string[]): DroppedFiles {
  const result: DroppedFiles = { materials: [], audio: [] };
  const seen = new Set<string>();
  for (const path of paths) {
    if (!path.trim()) continue;
    const key = path.replace(/\\/g, '/').toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    const extension = path.split('.').pop()?.toLowerCase() ?? '';
    if (AUDIO_EXTENSIONS.has(extension)) result.audio.push(path);
    else result.materials.push(path);
  }
  return result;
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
