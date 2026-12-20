# Tauri и React production shell

## Роли и composition

Один EXE запускает Controller (`--mode controller`), Agent (`--mode agent`) или Legacy
(`--ui legacy`). Tauri Controller использует Application API v1; Agent — отдельный
Agent Runtime/API v1. React получает роль от Rust и не загружает Controller components
в Agent.

`ShellState` владеет сменой роли: подтверждённый shutdown старой роли, сохранение режима,
запуск новой и React readiness. При Unconfirmed новая роль не создаётся. Повторный запуск
открывает последнюю успешно выбранную роль; явный CLI override имеет приоритет.

## Controller hosts

- `StageHost` — локальные PSE/PDF/Image/Video effects и native surfaces.
- `PreviewHost` — PreviewEngine/Worker, PDF preview, thumbnails и RasterPreparation.
- `EffectHost` — направление application effects в платформенный StageHost.
- `OfflineHost` — существующий ZIP worker и Raster pipeline.

Эти hosts не создают второй Runtime или ShowCoordinator. Видео telemetry привязана к
generation; PDF/Image target и observed slide разделены; PSE visibility подтверждается
наблюдением. Terminal result фиксирует release и не дублируется.

## IPC и resources

Frontend использует typed client и SnapshotStore. Подписки имеют EventSeq/EventGap,
monotonic revision, RuntimeInstanceId, bounded queues и resync. Поздние snapshots и
unknown subscription не оставляют старое состояние активным.

Preview resources передаются raw bytes через Tauri. `PreviewUrlManager` и
`usePreviewResource` управляют Blob URL по стабильной identity, retry и unmount.
Drag & Drop преобразуется в существующие AddMaterials/Audio commands; autoplay не
создаётся побочным эффектом.

Release включает feature `custom-protocol`; `scripts/build_release.ps1` собирает
`frontend/dist`, а Tauri встраивает его в EXE. Node/Vite нужны только на машине сборки.
CSP и capabilities ограничивают frontend; секреты и platform handles в DTO не попадают.

## Диагностика

По затронутой области и с разрешением задания используются:

- `--application-api-probe`, `--tauri-shell-probe`, `--tauri-executor-probe`;
- `--agent-production-probe`, `--agent-lifecycle-probe`, `--agent-stage-probe`;
- `--role-switch-probe` и `scripts/test_role_switch.ps1`;
- `--webview2-check`;
- `--embedded-player-probe` с `PRESENTATOR_PROBE_FILE`;
  `PRESENTATOR_PROBE_OPEN_CLOSE_CYCLES=20` повторяет реальные Open/Close в одном процессе
  с сохранением фактического engine каждого Agent; `PRESENTATOR_PROBE_REPEAT_GROUP_RESET=1`
  добавляет второй подтверждённый group Reset и новый Start;
- `PRESENTATOR_PROBE_IMAGE_RECOVERY=1` проверяет Image Failed → ForceReset → PSE с двумя
  lab Agent; инжекция на Agent разрешена только Debug/`--lab` через
  `PRESENTATOR_PROBE_AGENT_IMAGE_FAILURE=1`;
- frontend typecheck, build и selftests store/preview/ooxml/dragdrop.

Probes подтверждают конкретные контракты, но не заменяют визуальную/физическую приёмку.
