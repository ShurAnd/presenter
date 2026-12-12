# 32C. Пакет №10.1.2 — Tauri Production Readiness

Дата: 2026-12-12. Ветка: `v3.2`. Исходный HEAD: `c1f8266`.

Статус: технически завершён в проверенном объёме; физическая приёмка PENDING.
Архитектура №10.1/№10.1.1 принята без перепроектирования. Пакет закрывает
четыре оставшихся замечания и подтверждает автономную production-загрузку React.

## 1. Production Tauri без Vite

### Причина

`tauri.conf.json` содержал `devUrl: http://localhost:1420`, но production
Cargo-сборка не включала `tauri/custom-protocol`. Release EXE пытался открыть
devUrl; без Vite это давало `ERR_CONNECTION_REFUSED`. Headless
`--tauri-shell-probe` не запускал WebView и не мог обнаружить дефект.

### Решение

- `Cargo.toml`: `custom-protocol = ["tauri/custom-protocol"]`.
- `scripts/build_release.ps1`: frontend `npm ci` + `npm run build`, проверка
  `cargo check --features custom-protocol`, production
  `cargo build --release --locked --features custom-protocol`.
- `build.rs`/`tauri-build` встраивают `frontend/dist`; Release не требует Node,
  npm, Vite или localhost.
- Development остаётся на `devUrl` и Vite (`custom-protocol` не default feature).
- `tauri.conf.json` CSP сохраняет local assets/IPC/blob; production React
  успешно вызывает API через custom protocol.

### Фактическая frontend readiness

Добавлены:

- `frontend_boot` — подтверждает, что production JS bundle реально выполняется;
- `frontend_ready` — React после успешного `SnapshotStore.start()` передаёт
  `api_version`, `RuntimeInstanceId`, `snapshot_revision`, `lifecycle`;
  backend проверяет identity/version и сохраняет readiness;
- `--tauri-production-probe`: запускает настоящий Tauri/WebView2, ждёт React
  readiness до 45 с, печатает диагностическую строку и завершает приложение с
  кодом 0; timeout — FAIL/exit 2.

Фактический прогон Release при выключенном Vite:

```text
TAURI_FRONTEND_PROBE OK api=1 runtime=117772263903789057 revision=2 lifecycle=running
[TauriFrontend] BOOT script executed
[TauriFrontend] READY report api=1 runtime=117772263903789057 revision=2 lifecycle=running
[TauriFrontend] READY accepted
```

Это подтверждает фактический mount React, получение Snapshot и IPC из WebView2.
`--tauri-shell-probe` сохранён как отдельная headless-проверка.

## 2. Позднее подтверждение закрытия видео

### Причина

`close_local` после deadline очищал `self.closing`, но `self.video` и identity
освобождаемого ресурса не сохранялись. Поздний `VideoEvent::Closed` игнорировался,
а следующий `LocalOpen` блокировался.

### Решение

- `VideoLease` снова хранит generation/group/SHA.
- На timeout identity переносится в `RetiredVideo`; terminal Unconfirmed
  отправляется один раз, поздний Closed больше не создаёт второй terminal.
- `on_video_closed(generation)` освобождает retired identity, вызывает
  `EngineResourceLedger::record_released` и публикует Idle, не затрагивая новый
  ресурс.
- Пока release не подтверждён, новый LocalOpen получает явный Failed, а не
  бесконечное молчаливое ожидание; поздний Closed разблокирует следующий Open.
- Диагностика: `PRESENTATOR_PROBE_VIDEO_LATE_CLOSE=1` детерминированно создаёт
  retired identity, проверяет блокировку Open, доставляет поздний Closed и
  подтверждает успешный следующий Open/Close.

Фактический результат:

```text
TAURI_EXECUTOR_PROBE OK material=1 video_late_close=ok runtime_stopped=true
```

## 3. Устойчивость preview

Добавлен `frontend/src/preview.ts` (`PreviewUrlManager`) и
`usePreviewResource.ts`:

- ключ — stable resource identity (`RuntimeInstanceId`, resource id,
  preview generation, SHA, page, kind, engine generation), а не object identity;
- повторные Snapshot с тем же ресурсом не отменяют текущий fetch;
- повторный `ensure` того же ключа переиспользует in-flight promise;
- смена ресурса инвалидирует старый fetch по epoch; поздний результат не
  публикуется;
- Blob URL освобождается при замене, clear и удалении компонента;
- bounded retry (3 попытки) и ручная кнопка повтора после terminal error;
- StrictMode mount/unmount/remount покрыт `npm run selftest:preview`:
  slow fetch, same-resource snapshots, switch during fetch, retry, remount,
  disposal/revocation.

## 4. Диагностика и восстановление

### PowerPoint Close probe

- `ClosingStage` хранит фактический HWND закрываемого показа.
- После COM `Closed` окно проверяется через `IsWindow/IsWindowVisible`; если оно
  ещё видимо, terminal Close откладывается/завершается Unconfirmed.
- `probe_ppt_close_verified() -> Option<bool>`: `None` при отсутствии HWND
  (нельзя считать закрытием), `Some(false)` только при фактически скрытом/
  уничтоженном окне.
- Executor проверяет `Some(false)`, а не обнулённый HWND.

Успешный прогон подтверждён логом:

```text
[TauriStage] PPT_CLOSE_VERIFIED gen=7000000000 hwnd=2230646 visible=false
```

### SnapshotStore unknown subscription

- `unknown_subscription` помечает `needsResync`; следующий tick создаёт новую
  подписку (epoch/sequence защита сохранена), backoff 500–5000 мс.
- Не выполняется повторный polling недействительного subscription_id.
- `npm run selftest:store` дополнен сценарием unknown subscription → resync.
  Остальные механизмы store не переписывались.

## 5. Фактические проверки

- `cargo metadata --locked` — PASS.
- `cargo check --locked`, `--workspace --all-targets`,
  `--features stage761-test-driver`, `--features custom-protocol` — PASS.
- frontend `npm ci`, `typecheck`, `selftest:store`, `selftest:preview`,
  production build — PASS.
- Debug/Release Application API probes — PASS (Debug 39, Release 37).
- Debug/Release Tauri shell probes — PASS.
- Debug/Release executor matrix: Image/PDF/PPTX visibility и Close, PDF/PPTX
  Next/Previous, target slide 5 + reopen, PPTX cache-miss preview/thumbnails,
  Raster, offline export image/PPTX, video Pause/Seek/Resume/Mute/Stop,
  video late Closed — PASS.
- Release Tauri без Vite: frontend readiness probe PASS; нормальный Tauri
  auto-close с загруженным React — exit 0.
- Legacy Controller и Agent — graceful exit 0.
- WebView2 159.0.4402.55, `scan_ui_symbols.py`, `git diff --check` — PASS.
- Полный `cargo test`, Clippy, audit, Fleet Lab, Vinteo smoke не запускались.

## 6. Release

- `target\release\presentator.exe`
- 97 858 560 bytes
- SHA-256
  `03DB84D81D0702397DB655880E217D105E07757E2C026B75D97CEC924BD80691`

## 7. Ограничения

- Физическая приёмка Windows/PowerPoint/WebView2/двух Agent PENDING.
- При PowerPoint `hwnd=0` visibility/Close не выдаются за подтверждённые.
- StageHost остаётся windowed; новая fullscreen/monitor/TopMost policy не
  добавлялась.
- Видео rejoin без автозапуска/восстановления playhead.
- PDF all-slide thumbnails не предвычисляются.
- PPTX visual animation phase — №13.
- Production probe проверяет React mount и IPC readiness; он не заменяет
  физическую проверку отображения на целевом дисплее/DPI.

## 8. Готовность к №11

Release запускается без Vite и Node; React+ApplicationClient+SnapshotStore
получают Snapshot из production custom protocol. Следующий пакет может
сосредоточиться на операторском GUI в `frontend/`, не подключая Rust engines,
COM, preview/Raster/Offline или transport.
