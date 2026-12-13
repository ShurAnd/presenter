import { isMaterialPanelDrop } from '../src/dragDrop.js';

declare const process: { exit: (code: number) => never };

function require(condition: unknown, message: string): void {
  if (!condition) throw new Error(message);
}

const rect = { left: 10, top: 100, width: 248, height: 500 };
require(isMaterialPanelDrop({ x: 20, y: 120 }, rect, 1), 'panel content rejected');
require(isMaterialPanelDrop({ x: 257, y: 599 }, rect, 1), 'bottom-right inside rejected');
require(!isMaterialPanelDrop({ x: 258, y: 120 }, rect, 1), 'right edge accepted');
require(!isMaterialPanelDrop({ x: 20, y: 600 }, rect, 1), 'bottom edge accepted');
require(isMaterialPanelDrop({ x: 40, y: 240 }, rect, 2), 'DPI 200% inside rejected');
require(!isMaterialPanelDrop({ x: 600, y: 300 }, rect, 2), 'DPI 200% center accepted');
require(!isMaterialPanelDrop({ x: 20, y: 120 }, null, 1), 'collapsed panel accepted');
require(!isMaterialPanelDrop({ x: 20, y: 120 }, rect, 0), 'invalid DPI accepted');
console.log('DRAG_DROP_TARGET_SELFTEST OK');
