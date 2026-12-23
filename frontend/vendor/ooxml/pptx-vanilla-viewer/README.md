# Vendored `pptx-vanilla-viewer`

Production PSE использует эту source-built локальную копию vanilla OOXML viewer.

- Upstream: ChristopherVR/ooxml.
- Commit: `f9cd986f0c9b7e9c76f77aa9f4f57fd50ecb2996`.
- Package: `4.10.1`, локальная сборка `4.10.1-presentator.1`.
- License: Apache-2.0; см. `LICENSE`, `NOTICE`, `THIRD-PARTY-LICENSES`.

## Назначение

Локальные изменения предоставляют достоверное step/runtime state, step-level Previous,
in-container presentation entry, `getPresentationState()` и управление последней
анимационной группой. npm-пакет в `frontend` нужен для published TypeScript types;
Vite направляет runtime на `dist/index.js` из этого каталога.

Исходники соответствуют upstream `viewers/pptx/packages/vanilla/src/**`. Locale bundle
находится рядом в `../pptx-viewer-locales/`. Test/spec files upstream не входят в
vendored source. Word/Excel/Visio engine не включается.

## Локальные patches

1. `0001-presentation-playback.patch` — state, retreat, completeCurrentStep, CSS-running
   detection и регистрация manual/auto animation groups.
2. `0002-viewer-controls.patch` — step-level Previous перед сменой слайда.
3. `0003-PptxViewer.patch` — in-container entry, presentation state и thumbnail model.
4. `0004-tracked-animation-controller.patch` — восстановление прежних visual states
   без повторного запуска media/triggers.
5. `0005-upstream-advance-main-sequence.patch` — upstream fix последней active animation;
   production frontend применяет эквивалент через собственный source-level adapter.
6. `0006-chrome-presentation-toolbar-dispose.patch` — освобождение document mousemove,
   auto-hide timer и toolbar при уничтожении chrome.

## Пересборка

```powershell
npm --prefix frontend\vendor\ooxml\pptx-vanilla-viewer ci
npm --prefix frontend\vendor\ooxml\pptx-vanilla-viewer run build
```

`dist/` отслеживается Git, поэтому обычная production сборка использует закреплённый
runtime. После изменения source/patches пересоберите и зафиксируйте новый `dist/`.
`node_modules/` не изменяется вручную и не включается в Git.

При обновлении upstream повторно перенесите source/licenses, адаптируйте patches,
пересоберите locales при необходимости и выполните профильную PSE матрицу.
