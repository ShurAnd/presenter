# 25. Пакет №6 — реорганизация модулей и папок

Статус: контрольная точка A — инвентаризация и целевое дерево согласованы внутри
пакета. Кодовая реорганизация выполняется следующими коммитами. Cargo Workspace
не создаётся.

- Ветка: `v3.2`.
- Исходный HEAD документации: `d173bd6bcd19c4ac9dc405907c5ba1cf2042b612`.
- Исходный HEAD рабочего кода: `2840d03bca625718f4484d1c34f94acc9d8293dc`.
- Пакет №5 принят владельцем физически. Отставание визуальной фазы анимации при
  быстрых Next на отдельном Agent остаётся отложенным до №13 и здесь не исправляется.

## 1. Инвентаризация

| Подсистема | Текущие модули | Основные зависимости | Назначение |
|---|---|---|---|
| Application | `application/*`, `show_coordinator.rs` | core, Fleet DTO/transport handles, diagnostics | Сохранить существующих владельцев; координатор перенести без разбиения |
| Core/domain | `material.rs`, чистые DTO в `fleet/protocol.rs` | стандартная библиотека, serde | `core/`; Protocol 4 остаётся в Fleet |
| Fleet | `fleet/*` | core, storage, legacy net DTO, Vinteo credentials, Windows в lab/agent | Сохранить как единую подсистему; смешанные файлы не разделять в №6 |
| Legacy networking | `net.rs`, `network.rs` | Tokio, diagnostics, `impl App` | `network/`, явно legacy; не использовать как новый транспорт |
| Materials | `pptx_analysis*`, `preview*`, `material_prep`, `thumbnails`, `raster`, `video_thumb` | core, Fleet cache, engines, profile/storage, egui textures, `impl App` | `materials/`; application policy остаётся в `application/` |
| PowerPoint | `ppt.rs` | COM/Win32, Fleet, preview, diagnostics | `engines/powerpoint/`; Native/operator/export не разделять |
| PDF/render | `agent_pdf.rs`, `pdf_preview.rs`, `render.rs` | PDFium/Hayro, materials, video/audio dispatch, egui | `engines/pdf/`; `render.rs` документирован как смешанный dispatcher |
| Video | `video.rs`, `agent_video.rs`, `mpv.rs` | Win32, libmpv/MFPlay, PowerPoint z-order | `engines/video/` |
| Image/Raster/background | `agent_image.rs`, `agent_raster.rs`, `background.rs` | egui, Fleet, materials/storage | `engines/image/` |
| Audio/player | `audio.rs`, `player.rs` | mpv, legacy net DTO | `engines/audio/`; playlist authority остаётся в Application |
| Platform Windows | `display.rs`, `registry.rs`, `pdfium_bundle.rs`, `watchdog.rs` | Win32/COM/registry, diagnostics | `platform/windows/`; watchdog сохраняет CLI lifecycle |
| Storage/profile | `config.rs`, `lockfile.rs`, `profile.rs`, `preview_temp.rs` | файлы, Fleet paths, journal | `storage/`; preview temp остаётся связан с Materials через существующие вызовы |
| Recovery | `application/recovery.rs`, `fleet/recovery.rs` | ShowCoordinator, storage, core | Разделение owner/DTO сохранить; форматы не менять |
| Vinteo | `vinteo/*`, `application/vinteo.rs`, `ui_vinteo.rs` | reqwest, DPAPI, storage, diagnostics | Transport/domain в `vinteo/`, owner в Application, форма в UI |
| Diagnostics | `journal.rs`, `health.rs`, `application/probe.rs` | profile, screen time, Windows sampler | `diagnostics/` для общих модулей; probe остаётся в Application |
| Controller UI | `ui_fleet.rs`, `ui_operator.rs`, `operator_runtime.rs` | Application, Fleet, materials, engines, egui | `ui/controller/`; OperatorRuntime — смешанный platform/GUI adapter |
| Agent UI/runtime | `ui_fleet_agent.rs`, `agent_show.rs`, `stage.rs` | Fleet, engines, egui/Win32 | AgentApp и окно в `ui/agent/`; AgentShow — смешанный runtime adapter |
| Classic/UI common | `commands.rs`, `ui.rs`, `ui_player.rs`, `ui_preview.rs`, `ui_settings.rs`, `ui_vinteo.rs`, `theme.rs`, `dashboard.rs`, `screen.rs` | Application, engines, egui | `ui/classic/` и `ui/common/`; без изменения rendering |
| Test support | `test_support/*`, тематические `tests.rs`, `flow_tests`, native/feature drivers | production crate | Переносить рядом с модулем; имена сценариев и filters сохранить |

## 2. Смешанные модули и ограничения перемещения

Следующие файлы перемещаются целиком, без переписывания:

- `operator_runtime.rs` — `impl App`, egui viewport, playback adapter и ресурсы
  разных движков; требует разделения в №7–9.
- `agent_show.rs` — командная машина Agent и платформенный показ; не становится
  вторым Controller Application Runtime.
- `ppt.rs` — Native Agent/Classic, legacy operator, общий COM и export.
- `render.rs` — PDF/image rendering и общий `Renderer`/`Out` для остальных движков.
- `preview.rs`, `preview_app.rs`, `material_prep.rs`, `thumbnails.rs` — disk/RGBA,
  workers, GPU textures и `impl App`.
- `fleet/mod.rs`, `fleet/lab.rs`, `fleet/agent.rs`, `fleet/config.rs`,
  `fleet/recovery.rs` — DTO/runtime/GUI/platform/storage связи; протокол и форматы
  не затрагиваются.
- `stage.rs`, `screen.rs`, `background.rs` — чистые расчёты вместе с egui/Win32.
- `vinteo/models.rs` — содержит UI-цвета; доменный worker от этого не отделяется в №6.

## 3. Целевое дерево

```text
src/
  main.rs                  # объявления модулей, App и composition данных
  bootstrap.rs             # существующий CLI/init order, выделенный механически
  application/             # без смены command/effect/result/snapshot контрактов
    show_coordinator.rs
  core/
    material.rs
  fleet/                   # Protocol 4 и существующие workers сохранены
  network/                 # legacy DTO/transport compatibility
  materials/
  engines/
    powerpoint/
    pdf/
    video/
    image/
    audio/
  platform/windows/
  storage/
  vinteo/
  diagnostics/
  ui/
    shell.rs               # существующий AppShell/mode switch/shutdown
    controller/
    agent/
    classic/
    common/
  test_support/
```

Пустые каталоги и отдельные crates не создаются. Вложенные тесты остаются рядом с
соответствующими production-файлами. Временные crate-root re-exports не планируются:
пути адаптируются явно, чтобы карта зависимостей отражала новую структуру.

## 4. Начальная карта будущего Workspace

Предварительный порядок для №7, без фактического создания crates:
`core` → `diagnostics`/`storage` → `fleet`/`vinteo` → `materials`/`engines` →
`application` → legacy UI → desktop composition. До этого потребуется убрать
обратные зависимости Application → legacy App/OperatorRuntime, Fleet →
ShowCoordinator и Vinteo models → UI colors. Подробная карта и риски будут
дополнены после фактической проверки новой структуры.
