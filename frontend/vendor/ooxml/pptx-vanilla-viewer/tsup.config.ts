import { defineConfig } from 'tsup';
export default defineConfig({
  entry: ['src/index.ts', 'src/internals.ts', 'src/ai.ts'],
  format: ['esm', 'cjs'],
  minify: true,
  dts: false,
  splitting: true,
  sourcemap: false,
  clean: true,
  external: [/^ooxml-ui(?:\/|$)/, /^ooxml-core(?:\/|$)/, 'jszip', 'fast-xml-parser', 'dompurify', 'three', /^three\//, 'html2canvas-pro', 'jspdf', 'yjs', 'y-webrtc', 'y-websocket', 'ai', '@napi-rs/canvas'],
  noExternal: [/^pptx-viewer-core(?:\/|$)/],
  treeshake: true,
  target: 'es2022',
  platform: 'browser'
});
