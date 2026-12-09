# Third-party components

This prototype is a feasibility spike, not a distributable Presentator build.
Versions are pinned in `package-lock.json` and `src-tauri/Cargo.lock`.

## Upstream OOXML

- ChristopherVR/ooxml, commit `f9cd986f0c9b7e9c76f77aa9f4f57fd50ecb2996`.
- `pptx-vanilla-viewer` 4.10.1, `ooxml-core` 2.14.1, `ooxml-ui` 2.13.1.
- License: Apache-2.0.
- Full LICENSE, NOTICE and `pptx-viewer` THIRD-PARTY-LICENSES:
  `licenses/`.

The NOTICE records that `ooxml-core` contains modules extracted from
ChristopherVR/docx-viewer and ChristopherVR/pptx-viewer and PowerPoint
glyph-advance measurements. No font software is included.

Package 2.1 adds a source-built local copy under
`vendor/pptx-vanilla-viewer/` (Apache-2.0, same commit) and a locale bundle under
`vendor/pptx-viewer-locales/`. The local patches and build instructions are in
that directory. `lucide` 1.89.0 (ISC) is a build dependency of the vanilla
viewer and is bundled into its local `dist`.

## npm runtime/build dependencies

| Package | Version | License |
|---|---|---|
| `jszip` | 3.10.2 | MIT (dual MIT OR GPL-3.0-or-later; used as MIT) |
| `fast-xml-parser` | 5.12.1 | MIT |
| `dompurify` | 3.5.1 | MPL-2.0 OR Apache-2.0 |
| `lucide` | 1.89.0 | ISC |
| `opentype.js` | 2.0.0 | MIT |
| `html2canvas-pro` | 2.6.6 | MIT |
| `jspdf` | 4.2.1 | MIT |
| `react`, `react-dom` | 19.3.1 | MIT |
| `vite` | 8.4.2 | MIT |
| `typescript` | 7.0.2 | Apache-2.0 |
| `@vitejs/plugin-react` | 6.3.1 | MIT |
| `@tauri-apps/cli` | 2.13.0 | Apache-2.0 OR MIT |

## Rust

| Crate | Version | License |
|---|---|---|
| `tauri` | 2.13.0 | Apache-2.0 OR MIT |
| `tauri-build` | 2.8.0 | Apache-2.0 OR MIT |
| `eframe` / `egui` | 0.31.1 | MIT OR Apache-2.0 |

`cargo metadata`/`Cargo.lock` list the full transitive tree. This prototype does
not redistribute a bundled installer; the review archive contains source code,
not binaries of the dependencies.

## Notes

- The prototype's build `dist/`, every `node_modules/` and Rust `target/` are
  excluded from Git and from the source review archive. The vendored viewer's
  `vendor/pptx-vanilla-viewer/dist/` is intentionally tracked so a clean install
  reproduces the runtime.
- The probe fixtures are Apache-2.0 upstream fixtures or synthetic decks authored
  for this spike. No user presentation, font file, secret or certificate is
  included.
