import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import path from 'node:path';

const localViewer = path.resolve(
  __dirname,
  'vendor/pptx-vanilla-viewer/dist/index.js',
);

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
  },
  resolve: {
    alias: [
      // The local viewer is built from the vendored upstream source; the npm
      // package stays installed for its published types.
      { find: /^pptx-vanilla-viewer$/, replacement: localViewer },
      // Presentator's corrected advanceMainSequence (see 14_OOXML_PLAYER_CONTROL.md).
      {
        find: /^ooxml-ui\/pptx$/,
        replacement: path.resolve(__dirname, 'src/vendor/ooxml-ui-pptx.ts'),
      },
      {
        find: /^ooxml-ui\/pptx-upstream$/,
        replacement: path.resolve(__dirname, 'node_modules/ooxml-ui/dist/pptx/index.mjs'),
      },
      {
        find: /^ooxml-ui\/pptx\/ai\/host$/,
        replacement: path.resolve(__dirname, 'node_modules/ooxml-ui/dist/pptx/ai/index.mjs'),
      },
    ],
  },
  build: {
    target: 'es2022',
    sourcemap: false,
    chunkSizeWarningLimit: 9000,
  },
});
