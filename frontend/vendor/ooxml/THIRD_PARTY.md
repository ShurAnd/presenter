# Сторонние OOXML-компоненты

## Происхождение

- ChristopherVR/ooxml, commit `f9cd986f0c9b7e9c76f77aa9f4f57fd50ecb2996`.
- `pptx-vanilla-viewer` 4.10.1, `ooxml-core` 2.14.1, `ooxml-ui` 2.13.1.
- License: Apache-2.0. LICENSE, NOTICE и third-party notice находятся в `licenses/`
  и в соответствующих пакетах.

NOTICE фиксирует модули из ChristopherVR/docx-viewer и ChristopherVR/pptx-viewer,
а также PowerPoint glyph-advance measurements. Font software не включён.

`pptx-vanilla-viewer/` содержит source, patches, lockfile и committed dist.
`pptx-viewer-locales/` содержит upstream locale bundle, необходимый для пересборки.
`lucide` 1.89.0 (ISC) является build dependency и включается в локальный dist.

## Основные npm dependencies

| Package | Version | License |
|---|---|---|
| `jszip` | 3.10.2 | MIT (dual MIT OR GPL-3.0-or-later; используется MIT) |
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
| Tauri crates | 2.13.0 / build 2.8.0 | Apache-2.0 OR MIT |
| `eframe` / `egui` | 0.31.x | MIT OR Apache-2.0 |

Полный transitive tree определяется `Cargo.lock`, `frontend/package-lock.json` и
`pptx-vanilla-viewer/package-lock.json`.

Все `node_modules/`, frontend build output и Rust `target/` исключены из Git.
Исключение — необходимый committed `frontend/vendor/ooxml/*/dist/`. Fixtures синтетические
или происходят из Apache-2.0 upstream corpus; пользовательские материалы и секреты
в этот каталог не помещаются.
