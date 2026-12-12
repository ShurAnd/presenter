# Пакет №11.4 — единый встроенный проигрыватель Controller

Дата: 12 декабря 2026. Ветка `v3.2`, приложение 3.2.0, Application API 1.
Baseline HEAD: `24ef61dd2302b48db292be435422d01d40f5c05a`.
Незакоммиченные изменения №11.1–11.3 сохранены и отделены снимком
`review_packages/Presentator_package114_baseline/`.

Статус: **технически завершён в проверенном объёме; ожидается внешнее ревью**.
Физическая приёмка владельцем и несколько физических Agent остаются PENDING.
Пакет №12 и production OOXML не начинались.

## 1. Пользовательская и прикладная модель

В production Controller один `StartShow { material_id }` запускает материал в большой
центральной области. Пользовательский выбор «локальный/групповой», переключатели
«Локальный экран» и локальная сцена удалены из React. Отсутствие Fleet/Agent и ручное
отключение всех Agent не запрещают воспроизведение.

Сохранены единственные Application Runtime, ShowRuntime, ShowCoordinator,
PlaybackRuntime, PreviewService, ParticipationService и MaterialService. Standalone —
внутреннее обозначение отсутствия удалённой группы, а не пользовательский режим.
`SetLocalPlaybackEnabled`/standalone variants остаются в Application API для Legacy,
но production frontend их не экспортирует и не вызывает.

`plan_auto_start` сначала определяет автоматических участников. Если готовых участников
нет или пока нет совместимых готовых устройств, материал открывается оператору; Agent
продолжают существующие Sync/preparation/recovery. Пустая Fleet-группа и фиктивный
`controller-local` participant не создаются. Recovery prompt, готовность и поддержка
формата остаются обязательными ограничениями.

## 2. Переходы и ownership

`PlaybackRuntime` сохраняет generation, material identity, pending Open/Close, terminal
results и retired resources. A→B выполняет подтверждённый Close A перед Open B.
Явный запуск выбранного материала отличается от одиночного selection preview.

При появлении первого готового Agent во время standalone Runtime создаёт обычную Fleet
группу и отправляет `LocalRebind` с прежней и новой group identity. Поколение и decoder
не меняются, Open повторно не выполняется. До terminal Rebind старая identity сохраняется.
Последняя подтверждённая страница остаётся центральной; новым Agent направляется GoTo
через существующий ShowRuntime. Для удалённого видео прежнее ограничение сохраняется:
late join/rejoin не восстанавливает удалённый playhead автоматически. Операторский decoder
при этом не перезапускается.

При смене материала после отключения всех Agent прежняя группа закрывается и pending
локальный Start применяется после освобождения группы. Пустая closing группа теперь может
завершиться и без participants. Отключение последнего Agent через scoped Close само по себе
не закрывает operator playback.

## 3. PDF и Image resource flow

```text
StartShow → PlaybackRuntime.LocalOpen → StageHost renderer/decoder
          → LocalEngineObservation(observed page/phase)
          → PreviewService current target → PreviewResourceRef
          → preview_resource_bytes / existing cache/source fallback
          → React img → img.onload
          → preview_resource_presented (та же полная identity)
          → PreviewService.presented → Snapshot
```

PDF использует существующий neutral Hayro/PDFium renderer, PreviewHost, PreviewService,
PreviewCache и source fallback. Новый renderer не создавался. Отдельный StageWindow для
PDF/Image в Tauri больше не создаётся; бывший constructor удалён. Next/Previous/GoTo идут
через Application Runtime. Standalone GoTo добавлен в существующий `LocalStep` contract.
Центральная проекция использует observed slide, а не target как факт.

Image использует существующий decoder и resource contract. Центральный source fallback
кодирует PNG, сохраняя alpha; JPEG cache миниатюр сохранён. `PreviewUrlManager` и стабильный
resource key предотвращают загрузку того же изображения на каждый snapshot. `presented`
не меняет resource generation и не порождает повторный fetch.

`preview_resource_presented` — ограниченное подтверждение только текущей resource identity.
Оно не является EffectResult и не заменяет подтверждение Open renderer/decoder. Поздний
onLoad прежнего material/page/generation отклоняется.

## 4. Видео: выбранный renderer

Рассмотрены четыре варианта:

1. libmpv render API с собственным GL/D3D surface — требует нового graphics context,
   swapchain и синхронизации с WebView composition;
2. нейтральные кадры в WebView — потребовали бы bounded frame channel, цветовое
   преобразование и большие CPU copies на интегрированном GPU;
3. HTML video — меняет codec/container/seek/audio compatibility и создаёт второго
   исполнителя, поэтому не принят;
4. собственная native child surface существующего Video worker — сохраняет libmpv,
   MFPlay fallback, аудио и lifecycle без передачи кадров через IPC.

Выбран вариант 4. В production `ControllerState` получает HWND главного Tauri window.
`Video::start_embedded` создаёт собственный `WS_CHILD` HWND непосредственно с этим parent;
`SetParent`, захват чужого/видимого окна и PowerPoint hosting не используются. Это не
отдельное top-level окно и не второй проигрыватель. Тот же worker владеет HWND и engine,
уничтожает engine перед окном и подтверждает Closed.

React сообщает только координаты и visibility через `update_video_surface`. Запросы
сериализуются и coalesce через `requestAnimationFrame`/ResizeObserver. Backend проверяет
API version, RuntimeInstanceId, surface mount id, group/material/SHA/generation и диапазоны
координат/DPR. Один mount id не позволяет позднему cleanup прежнего WebView скрыть новую
surface. Очередь StageHost ограничена. Файл path, media bytes и EffectResult через этот IPC
не передаются. CSP/capabilities и HTTP server не менялись.

Кадры не входят в JSON snapshot и не кодируются Base64. Нет очереди кадров или копирования
1080p RGBA на tick. Snapshot содержит только существующую наблюдаемую телеметрию не чаще
4 Гц и немедленные изменения состояния. Play/Pause/Resume/Stop/Restart/Seek/Mute используют
единый VideoControl. Стрелки и Space из native surface возвращаются в Application Runtime,
а не управляют decoder в обход authority. Двойной HTML audio/video отсутствует.

Дополнительно исправлена identity группового `VideoControl`: он использует фактический
engine generation локального ресурса, а ShowRuntime сопоставляет terminal result с ним;
Fleet controller generation остальных effects не изменена.

## 5. Lifecycle, роли и stop confirmation

`StageHost::stop` возвращает фактический результат thread join и ожидания video worker.
Preview/Offline/Effect host stop routes также возвращают join result. Application playback
Unconfirmed вычисляется до adapter stop, поэтому Controller composition откладывает именно
`playback_resources_unconfirmed` до фактического StageHost/PPT release; любая ошибка
сохраняет Unconfirmed. При Failed/Unconfirmed без owner главное окно явно уничтожается перед
`app.exit`, новая роль не создаётся. Timeout не становится Closed.

В `ShellState::stop_starting_role` Starting и Running извлекаются атомарно под одной
блокировкой. Это закрывает переход `frontend_ready` между проверкой и остановкой.
Неожиданный owner возвращается в ShellState вместо потери через `mem::replace`.
Глобальный Role Switch не переписывался.

Controller→Agent останавливает PlaybackRuntime, Preview/Offline hosts, native surface,
decoder/audio, PowerPoint host и EffectHost до создания Agent. RuntimeInstanceId меняется,
поэтому preview/surface identities прежней роли недействительны. Agent→Controller создаёт
новую surface только после остановки native Agent stage. Agent runtime, AgentId, профиль,
credentials/trust и Fleet Protocol 4 не изменены.

## 6. Legacy и Agent

Сохранены Legacy Controller/Classic, отдельные окна Legacy, Native PowerPoint operator route
до №12, Agent Win32/GDI PDF/Raster/Image, PowerPoint COM, libmpv/MFPlay, Chairman, Restore,
SceneService и AudioService. Временный Native PPTX остаётся единственным отдельным
операторским окном production Controller.

Для будущего №17 остаются: Legacy egui Controller/Classic и его operator runtime,
`open_standalone`/`close_standalone`/`reopen_standalone`/`set_local_playback_enabled`/
`set_local_scene` в API, старые StageWindow helper routes и operator PowerPoint A.
Их удаление требует отдельной физической приёмки и не входит в №11.4.

## 7. Диагностика

Baseline до изменений:

- Application probe PASS; Application API probe 39/39 PASS; Tauri shell/executor PASS.
- Debug role-switch без Vite: FAIL `initial frontend readiness timeout`; Release role-switch
  на встроенном frontend затем PASS, пять переходов.
- Первый PDF runner завершил backend PASS, но exit-code reader и capture были исправлены;
  первый перекрытый screenshot удалён из доказательств повторной записью. Первый video probe
  остановился до Open из-за неподтверждённого SHA и был исправлен ожиданием SHA. Первый
  handoff probe выявил DTO generation=0 после Rebind; после исправления projection PASS.
  Эти промежуточные FAIL не считаются исходными PASS.

После реализации:

- `cargo check --locked --workspace --all-targets` PASS;
- frontend typecheck, selftest:store, selftest:preview, build PASS;
- Application probe PASS; Application API probe 40/40 PASS, включая
  `40_standalone_group_handoff_preserves_engine`;
- Tauri shell PASS;
- PDF executor PASS: Active, Next/Previous, standalone GoTo, Close, без PDF native window;
- Image executor PASS, без Image native window;
- MP4 и WebM executor PASS: telemetry, Pause, Seek, Resume, Mute, Stop, Close;
- `python scripts/scan_ui_symbols.py` и `git diff --check` PASS;
- browser Playwright: PENDING на этой машине (Python package отсутствует);
- Release Application probe PASS; финальный Release Application API 38/38 PASS;
- Release Controller/Agent production, Agent lifecycle/stage и пять role-switch transitions PASS;
- Реальные PDF/Image/MP4/WebM GUI probes PASS; видео имеет разные кадры и наблюдаемые
  Play/Seek/EOF/Close, top-level media windows отсутствуют. Ссылки и метрики ниже;
- Reload активного MP4 PASS: тот же RuntimeInstanceId, surface восстановлена. Controller→Agent
  во время MP4 PASS после SaveEventAs: decoder/window освобождены, новая роль Running;
- GUI role-switch, close-during-switch и reload-during-switch PASS; временный Native PPTX
  executor PASS с Next/Previous/Close;
- Индуцированные startup/Unconfirmed faults и физические Agent остаются PENDING.

`--embedded-player-probe` с явным `PRESENTATOR_PROBE_FILE` использует production Tauri,
React и Application API. Он ждёт Active и фактический WebView/native presentation,
выполняет PDF Next/GoTo или video Play/Seek/Pause/Resume/Mute/EOF/Restart/Stop и закрывает
материал. `scripts/test_embedded_player.ps1` захватывает реальное Release окно, включая
child native surface, считает visible top-level windows и измеряет process tree RAM/CPU.

## 8. Метрики

Метод: Windows, Working Set и CPU root+WebView2 descendants; CPU — проценты одного ядра.
До/после используют одинаковый process-tree метод. Без дискретного GPU показатели являются
локальной диагностикой, не общей оптимизацией №21.

| Метрика | До №11.4 | После |
|---|---:|---:|
| Release EXE | 98 543 616 байт; SHA-256 `f290c7fb0832183d26f10503cc31c82ba2c3abc970822c982585ce13249c22f7` | 98 915 328 байт (+371 712); SHA-256 `b2b596fad9b95f0c38aa76ab9cb116579acd2929fdef800335dd89af58586fbd` |
| Controller idle process tree | 323,5 МиБ; 8,12 % ядра; 7 процессов | 323,7 МиБ; 1,56 % ядра; 7 процессов |
| PDF | Нет сопоставимого сохранённого GUI baseline | 358,2 МиБ; 8,59 % ядра; Open 272 мс, Next 373 мс, GoTo 121 мс |
| 1080p MP4 | Нет сопоставимого сохранённого GUI baseline | 434,6 МиБ; 14,06 % ядра; Open 1380 мс, Seek 20 мс |
| Одновременные operator video instances | отдельный Video | 1, тот же Video worker |
| Отдельные Controller PDF/Image/Video windows | 3 типа top-level routes | 0; PPTX временно сохранён |

Изменения №11.4 без предыдущих пакетов: Rust +1261/−267 строк, TypeScript +35/−16,
TSX +156/−41, CSS +9/−0, PowerShell runner +150. Пользовательские local playback routes
React: удалены два переключателя, локальная сцена и standalone helpers из client/commands.
Legacy variants и Agent routes сохранены для №17.

Точные Rust/TS/CSS diff и время Open/Seek фиксируются в итоговых артефактах. Старые числа
не выдаются за текущий Release.

## 9. Физический checklist

1. PDF без Fleet: Next/Previous/миниатюра/zoom/pan/resize.
2. Image: пропорции, portrait, alpha, zoom/pan.
3. MP4 H.264/AAC и WebM: живой кадр, Play/Pause/Resume, Seek начало/середина/конец,
   Mute, EOF, Restart, Stop, повторное Open.
4. PDF→Video→Image→PDF, быстрые A/B, Close во время загрузки, поздний ресурс.
5. Два физических Agent: автоматический Start, disable one/all, продолжение operator,
   re-enable, RestoreAll, reconnect и поздний join без перезапуска operator.
6. Смена роли во время PDF/Image/Video/PPTX, reload, minimize/restore, DPI 125/150%.
7. Закрытие во время видео и одновременный frontend_ready/shutdown; отсутствие overlay,
   зависших окон и Unconfirmed без причины.
8. Сохранение Native/Raster PPTX, существующих анимаций, Chairman, scenes и AudioService.

Физическая приёмка владельцем остаётся PENDING до выполнения этой матрицы на оборудовании.

### Реальные screenshots и observations

- `docs/screenshots/embedded-pdf.png` — PDF в центральной области;
- `docs/screenshots/embedded-image.png` — Image в центральной области;
- `docs/screenshots/embedded-video.png`, `embedded-video-playing.png`,
  `embedded-video-seek.png` — подготовленный кадр, играющее видео и кадр после Seek;
- `docs/screenshots/embedded-webm.png` — WebM в той же области;
- `docs/screenshots/embedded-settings-settings.png` — настройки без локального режима.

Журналы `review_packages/Presentator_package114_evidence/` содержат наблюдаемые
`open_ms`, `next_ms`, `goto_ms`, `seek_ms`, EOF и Close. Release exe находится в
`target/release/presentator.exe`; размер/SHA приведены выше. Итоговый git status сохранён
в `git-status-final.txt`.

## 10. Handoff №12 — точка OOXML Player

Монтирование: `frontend/src/SlidePreview.tsx`, ветка центрального `.canvas`, сейчас
PDF/Image используют identity-checked `<img>`, Video — `NativeVideoSurface`. Для PPTX в №12
в этой же ветке монтируется OOXML component вместо статического preview; temporary Native
PPTX StageHost route удаляется только после принятия OOXML lifecycle.

- Материал: `PlaybackDto.material_id/material_sha256`, `engine_generation`, `phase` и
  `PreviewResourceRef`; источник выдаёт trusted resource adapter, JS path не принимается.
- Generation: назначает PlaybackRuntime; OOXML instance связывается с MaterialId/SHA и
  EngineGeneration. Поздний callback прежнего instance отклоняется.
- Next/Previous/GoTo: существующие `next`, `previous`, `go_to_slide`, без отдельного набора
  кнопок или прямого Fleet вызова.
- Observations: ограниченный trusted adapter по образцу resource presentation и будущего
  `OoxmlPlayerObservation`; target не публикуется как observed. Нужны фактические
  slide/click/animation state и terminal errors.
- Close: CloseCurrent/LocalClose с ожиданием фактического OOXML release; роль/shutdown
  отзывает resources и subscriptions. React state сам по себе не подтверждает Close.
- Временные routes к замене: `StageHost::open_ppt`, PptLease visibility/goto/COM close и
  отдельное operator PowerPoint window. Preview COM export, thumbnails, Raster и Native
  Agent PowerPoint сохраняются.

Сам OOXML Player в настоящем пакете не реализуется.
