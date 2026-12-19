# Архитектура Presentator

## Границы системы

Приложение собирается в один Windows EXE. Production Controller и Agent используют
Tauri/React; корневой crate отвечает за composition, CLI, Windows adapters и Legacy.
Прикладная логика не принадлежит GUI.

```text
React frontend
      │ Application API v1 / Agent API v1
      ▼
presentator-api ─────► presentator-application
                            │ neutral contracts / ports
                            ▼
                root Windows + Tauri composition
                            │
             Fleet / COM / PDF / Video / PSE / Storage
```

`presentator-application` содержит единственный Runtime и всех прикладных владельцев.
`ShowCoordinator` единственный владеет активной группой. `presentator-api` предоставляет
стабильные DTO и не раскрывает внутренние AppCommand, observations и platform handles.

## Workspace

| Crate | Ответственность | Не должно появляться |
|---|---|---|
| `presentator-core` | Material, navigation, AppMode, Timer | GUI, сеть, COM |
| `presentator-pptx` | Безопасный PPTX XML analysis | PowerPoint automation |
| `presentator-storage` | Config, ProfilePaths, atomic writes | Application state machines |
| `presentator-diagnostics` | Журнал с injected path/clock | GUI logging policy |
| `presentator-platform-windows` | DPAPI, locks, display, PDFium bundle | Прикладные решения |
| `presentator-fleet` | Protocol 4, WSS/TLS, trust, transfer/cache/offline | Vinteo credentials, GUI |
| `presentator-recovery` | Durable ActiveShowStore | Воспроизведение |
| `presentator-engine-api` | Neutral engine/image/media contracts, ledger | HWND/COM/Tauri |
| `presentator-materials` | Cache/decode/snapshot/thumbnail components | Application ownership |
| `presentator-engines` | PDFium/Hayro neutral renderer | egui/React |
| `presentator-application` | Runtime, services, ShowCoordinator, recovery | Platform handles |
| `presentator-api` | User commands, DTO, events, resources, trusted ports | Конкретные engines |

Зависимости направлены от composition к application и neutral libraries. Совместимые
re-export в `src/` поддерживают существующие вызовы, но не создают вторую реализацию.

## Прикладные владельцы

- Material/Event — списки, мероприятие, подготовка и сохранение.
- Playback — open/close/замена локального материала и generation.
- Show/ShowCoordinator — группа, участники, цели, Chairman, Restore и Reset.
- Preview/Raster — план, готовность, preparation/cancel и recovery.
- Sync — desired set и per-Agent transfer/readiness.
- Offline — export/import пакетов и terminal progress.
- Audio — локальный playlist/policy.
- Scene — Background/Clock/Timer и подтверждения.
- Vinteo — worker lifecycle, credentials, reconnect и favorites.

## Документы

- `APPLICATION_API.md` и `APPLICATION_API_CONTRACT.json` — frontend contract.
- `RUNTIME.md` — навигация, identity, Close, Reset и recovery.
- `PSE.md` — OOXML player, Native/Raster, interactive и fixtures.
- `TAURI.md` — shells, hosts, IPC, resources и диагностические probes.
- `FLEET.md` — Protocol 4, синхронизация и жизненный цикл соединений.
- `../design/FLEET_SECURITY.md` — TLS, trust, секреты и security limits.
- `../design/OFFLINE_PACK.md` — машинно значимый формат `.presentatorpack`.
