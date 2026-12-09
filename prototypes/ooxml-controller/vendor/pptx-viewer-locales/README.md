# Vendored locales bundle

`pptx-viewer-locales` is an internal upstream package (not published on npm).
The vanilla viewer build needs it at build time.

- Source: ChristopherVR/ooxml `viewers/pptx/packages/locales`, commit
  `f9cd986f0c9b7e9c76f77aa9f4f57fd50ecb2996`.
- `dist/index.js` was bundled from that source with esbuild; no locale strings
  were modified.
- License: Apache-2.0; see `LICENSE` and `NOTICE`.

The prototype does not call the locale dictionaries at runtime beyond the
viewer's default labels; this package exists so the vendored viewer is
reproducible.
