# 22. Preview, Raster и Offline: прикладное владение

Пакет №5.6.4. Исходный HEAD: `ada8166de4005f67bbb87403cefcdf8f2933db08`.
Физическая приёмка не выполнялась; она остаётся в №5.7.

## 1. Preview и Thumbnail

Владелец прикладного решения — `application::preview::PreviewService` внутри
Application Runtime. Он хранит:

- выбранный пользователем материал (`SelectMaterial`);
- активный target: Fleet-группа, standalone playback или выбранная строка;
- `MaterialId`, SHA-256, kind, name/path;
- generation и `PreviewSnapshot`;
- desired slide/page;
- приоритет (ActiveGroup > Standalone > Selected);
- список материалов, для которых нужны миниатюры, с ожидаемым количеством;
- ошибки, привязанные к generation.

Правило владельца сохранено: при активном показе центральный preview — это
демонстрируемый материал. Выбор другой строки не меняет активный target, но
сохраняется в `selected_material` и попадает в план фоновой подготовки.
После завершения показа preview возвращается к сохранённому выбору.
Standalone playback определяется по `PlaybackLifecycleSnapshot`.

Видео не получает слайдовой семантики: `target_slide=None`, expected
thumbnails=1. Image сохраняет single-image `target_slide=1`. PDF/PPTX
используют реальный `pages`/target.

GUI `preview_tick` больше не вычисляет desired material/target/is_group;
он читает `ApplicationSnapshot.preview` и исполняет существующий
платформенный `PreviewEngine`. GUI сохраняет TextureHandle, viewport, zoom,
scroll, hover, COM/PDFium/image workers и технический кеш.

`thumbnail_prep_sync_queue` берёт список и ожидаемое количество из
`PreviewSnapshot.thumbnails`; платформенный `ThumbnailPrep` по-прежнему
выполняет lazy loading, disk cache, atomic publication, SHA-256 и ограничение
параллельных работ. Приоритет активного материала задаётся порядком плана.

## 2. Raster

`application::raster::RasterService` владеет:

- `active_need` по Raster-участникам активной группы;
- текущим PowerPoint item и приоритетом;
- явным запросом подготовки (`PrepareItem`) и его generation;
- recovery target (материал + слайд);
- адресным набором Agent для Selective Sync (`target_agents`);
- отменой (`Cancel`).

GUI `preview_finish_tick` читает `ApplicationSnapshot.raster`, вызывает
платформенный `RasterPreparation` только как adapter и передаёт адресный набор
в `set_target_agents`. `RasterPreparation` публикует `RasterSource` уже с
`targets`, а существующий sync worker выполняет transfer/readiness. SHA-256,
profile, export version, per-Agent readiness, pinning, resume, атомарная
публикация и SharedCache не менялись.

## 3. Offline Controller export

`application::offline::OfflineExportService` владеет:

- запросом (`material ids`, include original/raster, destination);
- проверкой параметров;
- планом экспорта: материалов, raster ids, warnings, generation;
- внешними dependency warnings (наблюдения PPTX analysis поступают командами);
- progress и terminal result;
- отменой и shutdown-состоянием.

GUI открывает файловый диалог, отображает параметры и запускает существующий
`offline::start_export` по плану Runtime. Длительный ZIP выполняется в
существующем worker-потоке, не в потоке Application Runtime. GUI передаёт
`Progress`/`Finished` обратно с generation; старый результат не применяется.

## 4. Agent Offline import

`application::offline::OfflineImportService` не зависит от Controller Runtime:

- запускает существующий `offline::start_import` с переданным SharedCache;
- владеет pending/progress/summary/cancel/shutdown;
- сообщает terminal result и не считает разрыв канала успехом.

AgentApp хранит только сервис и отображает его snapshot. Отдельный Controller
Runtime и второй SharedCache не создаются. `.presentatorpack` v1, manifest,
`objects/<sha>.<ext>`, path traversal protection, лимиты и atomic publication
не менялись.

## 5. Проверки и ограничения

Probe №5.6.4 проверяет Preview A/B/active/standalone/video, поздний result,
thumbnail plan, Raster explicit/cancel, реальный export маленьких файлов,
Raster plan/cancel, external warning, Agent import в реальный SharedCache,
terminal/shutdown состояния. Платформенный COM/PDFium/PNG export и физическая
приёмка не заявляются.

Остаются №5.6.5 (Vinteo и оставшиеся службы) и №5.7 (физическая приёмка).

Финальный debug probe:
`APPLICATION_PROBE OK instance=117760623577464833 revision=267 commands=188 deadlines=345 snapshots=267 cancelled=256 state_removed=true`.

Метрики относительно `ada8166`: Rust-файлов 186→189, строк 142 713→144 571,
application 23→26 файлов и 15 822→17 574 строк, полей `App` 61→66,
GUI-dependent Preview/Raster target decisions 1/1→0/0, GUI-owned Offline
lifecycle 2→0 (worker execution остаётся adapter'ом).

## 6. Уточнения №5.6.5

- Pending Offline Export хранит CommandId и точное намерение; worker
  запускается только по Accepted этого CommandId. Rejected/Cancelled не
  запускают ZIP.
- Cancel адресован generation; Cancel до запуска не запускает worker, поздний
  Started/Progress не возвращает Cancelled в Running, duplicate Finished не
  переписывает terminal outcome.
- Preview local slide наблюдение содержит MaterialId, SHA и EngineGeneration;
  старая generation игнорируется, Busy/Rejected не считается доставкой.
- Raster `all_agents` отличает фоновую подготовку для всех совместимых Agent
  от адресного (включая пустой) набора; Cancel вызывается при удалении
  материала и отмене offline export.


## Стейт №5.7 (итоговый аудит)

Пакет №5 технически завершён: прикладные владельцы RuntimeState, ShowRuntime,
PlaybackRuntime, AudioService, SyncService, PreviewService, RasterService,
OfflineExportService, VinteoService и SceneService проверены по production
routes. GUI использует commands и read-only snapshots; SceneService исправлен
для closing-групп, per-target сцен, точной session/operation correlation и
bounded Applied deadline; Vinteo получил command validation, mode guard,
stale-generation probe и разделённый shutdown. Offline получил generation-aware
cancel, нормализацию destination и Raster orchestration state; terminal
Finished повторяется bounded. Физическая приёмка и Release probe описаны в
`23_PACKAGE5_ACCEPTANCE.md`; карта владельцев и handoff №6 — в
`24_PACKAGE5_AUDIT_AND_HANDOFF.md`. Физические окна, сеть, COM/GPU и Vinteo
остаются PENDING до проверки владельцем.