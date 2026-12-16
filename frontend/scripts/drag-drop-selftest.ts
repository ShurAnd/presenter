import { isMaterialPanelDrop, partitionDroppedFiles } from '../src/dragDrop.js';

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
const mp3 = partitionDroppedFiles(['C:\\media\\one.MP3']);
require(mp3.audio.length === 1 && mp3.materials.length === 0, 'MP3 routed to materials');
const wav = partitionDroppedFiles(['C:\\media\\two.wav']);
require(wav.audio.length === 1 && wav.materials.length === 0, 'WAV routed to materials');
const several = partitionDroppedFiles(['a.mp3', 'b.wav', 'c.opus']);
require(several.audio.length === 3 && several.materials.length === 0, 'multiple audio split failed');
const mixed = partitionDroppedFiles(['deck.pptx', 'book.pdf', 'movie.mp4', 'photo.JPG', 'sound.mp3']);
require(mixed.materials.length === 4 && mixed.audio.join() === 'sound.mp3', 'mixed drop split failed');
const duplicate = partitionDroppedFiles(['C:\\Media\\Sound.mp3', 'c:/media/sound.MP3', 'deck.pptx', 'deck.pptx']);
require(duplicate.audio.length === 1 && duplicate.materials.length === 1, 'duplicate path added twice');
console.log('DRAG_DROP_TARGET_SELFTEST OK');
