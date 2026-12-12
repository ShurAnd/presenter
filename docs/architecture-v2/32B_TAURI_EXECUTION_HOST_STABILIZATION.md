# 32B. Пакет №10.1.1 — стабилизация Tauri Execution Host

Дата: 2026-12-12. Ветка: `v3.2`. Исходный HEAD: `c1f8266`.

Статус: технически завершён в проверенном объёме; физическая приёмка PENDING.
Пакет не меняет принятую архитектуру №10.1: один Application Runtime, один
ShowCoordinator, один EXE, StageHost/PreviewHost/OfflineHost, Legacy Controller и
Agent на egui сохранены.

## 1. Исходные замечания внешнего ревью

1. PDF/Image Close может подтверждать Idle, оставляя видимое окно и старый кадр.
2. PPTX `PptLease` инициализирует observed slide/click целевыми значениями;
   PDF не применяет target page.
3. StageHost не применяет политику видимости PowerPoint после Ready.
4. Видео события не привязаны к generation/resource; `LocalVideoControl`
   обходил identity; SetMuted/Stop/Pause/Seek подтверждались недостаточно.
5. `effect_open` не очищается после успешного Open; deadline может повторно
   завершить эффект; Ledger не фиксирует фактическое освобождение.
6. SnapshotStore имеет гонки start/stop, поздних snapshot и EventGap; App
   дублирует polling; Blob URL могут утекать.
7. Локальная видеотелеметрия не публикуется в Application API.

## 2. Подтверждение причин по коду

Все семь замечаний подтверждены на исходном состоянии №10.1:

- `close_local` для Image завершал Close без `StageWindow::hide`/очистки кадра;
  PDF скрывал окно неявно только через renderer, `StageWindow` оставался видимым.
- `open_ppt` заполнял `PptLease.slide` из `target_slide`, а Ready отправлял это
  значение как observed. `open_pdf` всегда рендерил страницу 1.
- на StageHost Ready отсутствовал вызов `operator_visibility`; legacy Controller
  делал это отдельно.
- события видео шли через общий `Receiver<VideoEvent>` без generation;
  `video_control(..., local=false)` проверял identity, а `LocalVideoControl`
  пропускал её; `SetMuted` завершался Completed сразу; Seek имел допуск 1.5 с;
  Stop завершался по `!playing`.
- `open_pdf/open_image/video Ready/ppt Ready` не очищали `effect_open`; deadline
  мог отправить второй terminal result; `record_released` не вызывался.
- `App.tsx` создавал собственную подписку и polling параллельно `SnapshotStore`;
  `SnapshotStore.start()` могла завершить subscribe после `stop()` и оставить
  подписку/перезаписать новое состояние.
- `PlaybackLifecycleSnapshot` не содержал локальной видеотельметрии; Pos не
  публиковался в Application API.

## 3. Реализованные исправления

### 3.1 PDF/Image

- `StageHost` скрывает GDI-окно и очищает кадр перед любым новым материалом и
  при Close Image/PDF.
- Close Image — детерминированный Completed после фактического hide; PDF —
  hide сразу, terminal Completed только после подтверждения остановки renderer.
- Повторный Close идёт через `EngineResourceLedger` (`AlreadyReleased`), не
  закрывает новый ресурс.
- `open_pdf` рендерит целевую страницу, observed page берётся из `PdfEvent::Page`.
  Некорректная страница отклоняется до Open.
- PDF step не меняет actual page до получения `Page`; stale page и PageErr
  отклоняются/завершают эффект терминально.

### 3.2 PPTX

- `PptLease` разделяет `requested_slide/requested_click` и
  `observed_slide/observed_click`; observed заполняется только Click/Telemetry.
- После Ready выполняется `goto_checked`/`goto_click_checked` для target, затем
  ожидается фактический Click/Telemetry. Open Completed возможен только при
  подтверждённых visibility и observed target.
- Ready больше не подтверждает Open и видимость. `operator_visibility` вызывается
  с bounded retry; VisibilityConfirmed с ошибкой не выдаётся за успех.
- `Pos` не стирает подтверждённый click; целевой click -2 проверяется через
  ClickCount.
- WindowChanged переустанавливает видимость только для текущего generation.

### 3.3 Video

- Канал StageHost теперь `(generation, VideoEvent)`; callback каждого экземпляра
  `Video` захватывает generation. Поздние события старого видео игнорируются.
- `VideoLease` хранит fact state, sequence numbers, stopped/muted/ready.
- `LocalVideoControl` использует те же generation/group/material проверки, что и
  `VideoControl`.
- Подтверждение команд:
  - Pause/Play — по Pos с новым seq и фактическим playing;
  - Stop — по явному `VideoEvent::Stopped`/stop_seq, а не только по !playing;
  - Seek — по Pos с допуском 1.0 с;
  - Restart — по Pos около начала;
  - SetMuted — по `Mute { confirmed }`; ошибка backend завершает Failed.
- Поздний Closed/Error/Ready старого generation не меняет новый lease.
- Pos публикуется в `LocalEngineObservation` с throttling 250 мс, но при
  ожидающей команде/смене playing — немедленно.

### 3.4 Terminal results и Ledger

- Open очищает `effect_open` при Completed/Failed/Unconfirmed; deadline после
  успешного Open не повторяет terminal result.
- Close dedupe сохраняется; повторный Close после release классифицируется
  Ledger как AlreadyReleased.
- PDF/Image/PPTX/Video подтверждённое освобождение вызывает
  `record_released`.
- `Close` до завершения Open терминально отменяет Open.
- Shutdown освобождает current/closing video и очищает окно/кадр.

### 3.5 Application API telemetry

`PlaybackDto` содержит `video`:

```text
position_seconds, duration_seconds, playing, stopped, muted, seek_available
```

Источник — фактические `LocalEngineObservation`; `position` не подменяется
последним Seek. TypeScript DTO и диагностический App обновлены.

### 3.6 SnapshotStore/frontend

- App использует единый `SnapshotStore`; собственный polling удалён.
- start/stop идемпотентны; stop во время subscribe освобождает позднюю
  подписку; restart создаёт новую.
- Поздние snapshot/resync не перезаписывают более новую revision.
- EventGap → resync; ошибка resync сохраняет needsResync и повторяется с
  backoff 500–5000 мс. Ошибка initial start также восстанавливается.
- Preview Blob URL освобождаются при замене, отсутствии ресурса и unmount;
  поздний fetch после unmount не публикует URL.
- Добавлен детерминированный `npm run selftest:store` (Vite SSR + Node):
  start/stop-before-subscribe, restart, поздний snapshot, EventGap, EventGap
  failure recovery, initial start failure recovery.

## 4. Изменения контрактов

- `PlaybackDto.video` — новое optional поле (обратно совместимо).
- `VideoTelemetryDto` добавлен в Rust/TypeScript.
- `LocalEngineObservation.video` — internal engine contract; frontend JSON не
  расширяется произвольными internal fields.
- `31_APPLICATION_API_CONTRACT.json` фиксирует поля/частоту телеметрии.
- Fleet Protocol 4, `.fleet` v2, `.presentatorpack` v1, recovery/cache formats не
  менялись.

## 5. Диагностические проверки

Добавлены/усилены:

- `TAURI_EXECUTOR_PROBE` проверяет:
  - Image/PDF visible до Close и hidden после Close;
  - observed slide и его очистку;
  - PowerPoint visibility через фактический HWND;
  - target slide 5 для PDF и PPTX, включая reopen/повторный Close;
  - video Pause/Seek/Resume/Mute/Stop по фактической телеметрии;
  - PPTX cache-miss preview/thumbnails и Raster;
  - offline export image и PPTX WaitingForRaster → Done.
- `Application API probe` получил детерминированную readiness-подготовку и
  проверку 39 сценариев.
- `npm run selftest:store` — детерминированный frontend lifecycle selftest.

Фактические результаты фиксируются в evidence пакета. Не запускались: полный
`cargo test`, Clippy, audit, Fleet Lab, Vinteo smoke.

### 5.1 Фактические результаты №10.1.1

- `cargo check --locked`, `--workspace`, `--workspace --all-targets`, feature
  `stage761-test-driver` — PASS.
- frontend `npm ci`, `typecheck`, `selftest:store`, `build` — PASS.
- Debug Application probe ×2 — PASS.
- Debug Application API probe — 39/39 PASS.
- Debug Tauri shell probe — PASS.
- Debug executor:
  - Image/PDF visibility + Close, PDF Next/Previous — PASS;
  - PDF target 5 + duplicate Close + reopen — PASS;
  - PPTX local Next/Previous + PowerPoint visibility + Close — PASS;
  - PPTX target 5 + reopen — PASS (при доступном HWND PowerPoint);
  - PPTX cache-miss preview/thumbnails + Raster — PASS;
  - offline export image и PPTX WaitingForRaster → Done — PASS;
  - video Pause/Seek/Resume/Mute/Stop по телеметрии — PASS.
- Release Application/API/shell probes — PASS (API 37).
- Release executor matrix, включая target 5, video telemetry и offline — PASS.
- Tauri Controller auto-close, Legacy Controller и Agent — exit 0.
- WebView2 159.0.4402.55, UI scan и `git diff --check` — PASS.
- Release EXE: 97 505 792 bytes, SHA-256
  `7B33D8236B4E96B1E413477E00D942E6EAE64BE5C98D2B7E634C42A59DBF8C7F`.

Если PowerPoint COM отдаёт `hwnd=0`, target probe не выдаёт visibility PASS:
после bounded retry фиксируется Failed/Unconfirmed. Отдельный успешный прогон с
доступным HWND подтверждает target и видимость.

## 6. Известные ограничения

- Физическая приёмка Windows/PowerPoint/WebView2/двух Agent PENDING.
- Если PowerPoint COM сообщает `hwnd=0` и не создаёт доступное окно показа,
  StageHost не выдаёт Open за успешный: после bounded visibility retry Open
  завершается Failed/Unconfirmed. Это environmental/backend limitation, не
  маскируется.
- Fullscreen/monitor/TopMost policy для StageHost не добавлялась.
- Видео rejoin по-прежнему готовит материал Ready без автозапуска; playhead не
  восстанавливается.
- PDF-комплект всех миниатюр заранее не вычисляется.
- PPTX visual animation phase при быстрых Next — №13.

## 7. Готовность к №11

Frontend получает стабильные DTO и фактическую телеметрию; React GUI может
работать через `ApplicationClient` + `SnapshotStore`, не разбирая internal Rust
enums. Исправления execution host не добавляют второго Runtime/Coordinator и не
требуют переносить интеграции в №11.
