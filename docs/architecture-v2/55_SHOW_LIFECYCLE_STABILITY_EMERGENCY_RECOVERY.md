# №14.4.7 — Show Lifecycle Stability & Emergency Recovery

Дата: 17–18 декабря 2026. Ветка `v3.2`; исходный HEAD
`284a2151ef83a2fe3746f382d5b88a5a478073fd`, промежуточный коммит
`6985e76a08864ee0b4f861835fcbfb18e244f311`.
Application API **1**, Fleet Protocol **4**, `.fleet` **2**, `.presentatorpack` **1** сохранены.

**Статус: технически завершён в проверенном объёме; физическая приёмка владельцем — PENDING.**

## 1. Первопричины

### Повторный Start и рассогласование ShowId

`AgentShow::open_decision_mode` считал Open того же материала и режима уже существующим
без учёта ShowId. `ack_existing` затем присваивал живому player новые `operation_id` и
`show_id`, сохраняя прежний PSE lease/generation. Повторный Start создавал новую группу,
но Agent не создавал соответствующий player: навигация и Close попадали под identity guards.

Исправлено на трёх уровнях:

- React не отправляет повторный Start активного материала.
- Application Runtime до создания группы выполняет no-op для повторного StartAuto и для
  эквивалентного StartSelected. GroupId, per-Agent ShowId, позиция, animations/media,
  Chairman и player lease сохраняются. Проверка работает и в Preparing.
- StartSelected с другим валидным составом/режимом участников отклоняется явно, а не
  маскируется под эквивалентный повтор. StartAuto standalone→group сохраняет LocalRebind.
- Agent различает `(operation_id, show_id, material, display_mode)`. Повтор с тем же
  ShowId не создаёт player и не меняет lifecycle generation; другой ShowId не переназначает
  живой lease, а отклоняется как конфликт. Identity guards не ослаблены.

После обычного Close тот же материал получает новую корректную identity. Явные Restore,
Sync и аварийный сброс не смешиваются с duplicate Start.

### PSE → Image

При параллельном завершении старого PSE и открытии нового материала timeout старого PSE
Close записывал `Failed` в общий `PresentationStatus` и мог отнести старую ошибку к новому
Image. Теперь `finishing.failure` принадлежит только старому lifecycle и не меняет фазу
нового `current`. Общий Failed старого показа допускается только при отсутствии нового current.

Файл `test (2).txt` и оригинальные PPTX/PDF/JPG владельца в доступном рабочем дереве не
найдены. Поэтому причина установлена анализом кода и специализированными материалами, а не
повторным воспроизведением оригинального журнала. SHA `3ddd7a2e…c2ea` не проверялся.

### Бесконечный Closing

Обычный Close ждал очистки всех участников и всех `retired`; timeout активного участника
обрабатывался лишь как ошибка повторной отправки retired. Недоступное устройство могло
удерживать группу. Теперь Close имеет bounded 45-секундный lifecycle: участник с
неподтверждённым закрытием остаётся в `retired` с честной ошибкой, а активная группа после
terminal обработки освобождается. Тайм-ауты не увеличены, ложный ACK не создаётся.

Корректные overlapping A/B-переходы сохранены: освобождение B не завершает группу, пока A
штатно закрывается. Повторный Close безопасен и не продлевает первый deadline бесконечно.

### Material-команды

`src/ui/tauri/preview_host.rs` отправлял `UpdateRasterReadiness` каждые 30 мс с одинаковыми
`(item_id, sha256, ready, slides)`. `MaterialService` уже подавлял no-op revision, но IPC,
Runtime command и лог продолжали создаваться. PreviewHost теперь отправляет только фактические
изменения этого кортежа. Реальные readiness updates сохранены.

## 2. Исправленный lifecycle и защита от stale events

- Старый PSE timeout, Failed, Idle, ACK и Close привязаны к своему ShowId/generation.
- Запоздалый Shown не активирует старый player и не меняет новую группу.
- Agent имеет отдельную bounded ForceReset-очередь до обычных Open/navigation; команды
  старше reset operation boundary игнорируются как `STALE_SHOW_EVENT_IGNORED`.
- Отсутствующий старый player подтверждается отдельно, без закрытия нового current.
- При ошибке движка или release публикуется Failed/Unconfirmed, а не полный успех.
- Fleet Server, соединения, материалы, кэш, trust, engine preferences и `show_enabled`
  сохраняются. Посторонние процессы PowerPoint не завершаются.

## 3. Семантика ForceResetShow

Application API 1 получил `force_reset_show`; старый `force_finish` сохранён для совместимости.
Protocol 4 получил capability-gated `PresentationCommand::ForceReset { operation_id, show_id }`
и optional `emergency_reset` (default false). Текущий Windows Agent объявляет capability.

Групповой сброс:

1. Запрещает новые обычные действия старого lifecycle и отменяет pending presentations/effects.
2. Инвалидирует active group, Chairman и связанные поколения.
3. Закрывает локальный показ и отправляет приоритетный ForceReset каждому соответствующему Agent.
4. Освобождает блокирующую группу сразу, не останавливая Fleet Server.
5. Публикует в `snapshot.emergency` per-Agent running/confirmed/partial/unconfirmed/
   unavailable/failed и их операции/причины.

Accepted и dispatch не считаются фактическим завершением. Подтверждение Agent требует
освобождения соответствующего player и фактически нарисованного native background.
Следующий Start доступен уже на существующих подключениях.

## 4. Семантика ForceResetAgentShow

`force_reset_agent_show { agent_id }` использует существующий scoped retired lifecycle:

- завершает PSE/Native/Raster/PDF/Video/Image только выбранного Agent;
- отзывает его Chairman authority, сохраняя права Operator;
- не меняет ShowId/позицию/анимации остальных Agent и не отключает сеть/кэш/настройки;
- подавляет автоматическое возвращение только к сброшенному ShowId;
- явный `restore_device` создаёт новый ShowId с актуальной позицией и режимом;
- следующий материал снова использует обычную политику участия.

Auto-participation проверяет эту временную exclusion. Она снимается явным Restore/включением
или новым Start, поэтому цикл Reset → автоматический Restore → Reset исключён.

## 5. PSE window transition

Прежняя ветка `stage_window()` скрывала native background при PSE `Shown` до гарантированного
fullscreen reveal WebView2. Теперь фон остаётся под fullscreen PSE. При Close/Error он уже
доступен для обратного безопасного перехода. Произвольный Sleep/fade не добавлялись;
metadata prewarm сохранён.

Same-host серии кадров не показали рабочего стола, панели задач или белой вспышки:
зафиксированы фон, PSE, Image и возврат PSE. Это не заменяет физическую приёмку мониторов,
DPI и Windows 10 Agent владельцем.

## 6. Изменённые компоненты

- Application Runtime, commands, ShowRuntime/ShowCoordinator/ShowService;
- Application API commands/snapshots/probes;
- Fleet Protocol 4, Controller и Agent bounded queues/capabilities;
- AgentShow, PseBridge и native background;
- React Presentations/types/commands/API;
- PreviewHost readiness dedup и command diagnostics;
- Application API Contract и Fleet integration/security documentation;
- существующие diagnostic probes и `test_multi_agent_navigation.ps1` для opt-in lifecycle
  сценариев и корректных non-Native engine checks.

## 7. Проверки

### Rust/frontend/API

| Проверка | Результат |
|---|---|
| Workspace `cargo check --locked --workspace --all-targets` | PASS |
| Agent lifecycle regressions | **42 passed** |
| Agent PSE bridge regressions | **4 passed** |
| Coordinator participants | **29 passed, 3 исходных FAIL** |
| Fleet ForceReset wire roundtrip | PASS |
| Application API probe | **44 scenarios PASS**, включая duplicate Preparing/active, individual/group Reset, offline Agent и stale Shown |
| Tauri shell/executor probes | PASS |
| Agent production/lifecycle/stage probes | PASS; WM_PAINT/cursor release подтверждены |
| WebView2 check | PASS, `159.0.4402.55` |
| Frontend typecheck/store/preview/OOXML selftests/build | PASS |
| `scan_ui_symbols.py`, `git diff --check` | PASS |

Три coordinator FAIL воспроизведены отдельно на чистом исходном HEAD с теми же ошибками:
`agent_reporting_wrong_mode_fails_without_reopen_loop`,
`mixed_start_preserves_modes_for_scoped_rejoin`,
`native_status_cannot_claim_raster_participant_is_synchronized`.
Они не относятся к текущему diff. Общий `cargo test`, Clippy, audit, Fleet Lab, R0–R5,
mixed-version Labs и Vinteo smoke не запускались.

Отдельный `--application-probe` останавливается на исходном ожидании recovery prompt,
несовместимом с удалённым восстановлением Operator из №14.4.6. Он не выдаётся за PASS;
актуальные сценарии проверены через Application API probe.

### Реальные same-host Agent

| Сценарий | Результат |
|---|---|
| Два PSE Agent: duplicate Start, Next/Previous/GoTo | PASS; GroupId/ShowId/позиция не изменились |
| Индивидуальный Reset | PASS; фон подтверждён, второй Agent продолжил показ, auto-return отсутствует |
| Explicit Restore после Reset | PASS; новый ShowId только у сброшенного Agent |
| Reset назначенного Chairman | PASS; `CHAIRMAN_REVOKE`, права Operator сохранены |
| Групповой Reset | PASS; фон всех Agent, Fleet сохранён, новый Start Shown |
| Недоступный Agent | PASS в API: confirmed/unavailable разделены, группа не блокируется |
| PSE → Image → PSE | PASS; оба Agent подтвердили `IMAGE_PRESENTED` |
| PDF → PPTX(PSE) → Image | PASS; PDF navigation, PSE Open, `IMAGE_PRESENTED`, Close |
| Close во время PSE Open | PASS |
| Native + Raster Start/Next/Previous/Close | PASS на реальном PowerPoint; произвольная animation phase остаётся LIMITED |
| PSE background/Image/PSE кадры | PASS same-host; desktop/taskbar/white flash не зафиксированы |

Первый Chairman-запуск не дошёл до Reset из-за PSE Open Failed после двойного
mount/attach React StrictMode; повторный сценарий прошёл. Эта intermittency не объявляется
устранённой. Дополнительные long-animation runner-сценарии оказались несовместимы с
выбранными fixtures и не выдаются за PASS; компактные Start/Next/Previous/Close выполнены
отдельно. Физические Agent остаются **OWNER PENDING**.

### Командная нагрузка

Baseline EXE не запускался. «До» установлено по коду PreviewHost: около 33 одинаковых
`UpdateRasterReadiness`/с при активном Raster item. «После» измерено за ~30 секунд на
текущем Debug с `COMMAND_LOAD_BEGIN/END` и фактическими журналами:

| Состояние | Runtime commands | Material / `UpdateRasterReadiness` | Revision | CPU, % одного core |
|---|---:|---:|---:|---:|
| Operator Idle | 0 | 0 / 0 | 0 | 12.02 |
| Fleet + один Agent, материалы готовы | 4 | 1 / 1 | 14 | 29.13 |
| Активный PSE PPTX | 3 | 0 / 0 | 285 | 40.27 |

Постоянный Material-поток исчез. Revision в Idle равен нулю. Изменения active revision
относятся к playback/preview/lifecycle, а не к Material readiness. CPU — короткий Debug
замер всего дерева процессов, не isolated benchmark. Start/Close в проверенных сценариях
оставались отзывчивыми: PSE Open около 0.8–2.5 с, Close около 20–180 мс.

## 8. Оставшиеся ограничения и NOT TESTED

- Оригинальные материалы владельца и `test (2).txt` — **NOT TESTED**, доступны только
  эквивалентные специализированные fixtures.
- Физические Agent, звук, multi-monitor/DPI, Windows 10 и длительный soak — **OWNER PENDING**.
- Искусственная ошибка Image → Close → успешный PPTX — **NOT TESTED** как реальный GUI-сценарий.
- Полная матрица всех форматов/движков/состояний, mixed-version EXE и большие файлы — не выполнялась.
- Зависший Native COM может вернуть Unconfirmed; безопасное освобождение только своих ресурсов,
  чужие процессы не завершаются.
- MPEG остаётся BLOCKED по №14.4.6 и не входит в пакет. Лимит передачи 10 ГиБ и отдельный
  PSE limit 256 МиБ сохранены.

## 9. Release и handoff

Штатная `scripts/build_release.ps1 -SkipTests` **PASS**. Финальный rebuild занял 262.217 с;
предыдущая полная сборка — 306.014 с. Первая попытка остановилась на `EPERM` rolldown binding
и была повторена после завершения точного Vite child PID.

`target/release/presentator.exe`: **109 423 616 bytes**, SHA-256
`3dcfbc62a288cc016c750159e9cfe35ce9f3bdd724ac8488fbb42c541bbcacd0`.

Release smoke:

- Application API **42 scenarios PASS**; Tauri shell и Agent production probes PASS без Vite.
- Два PSE Agent: duplicate Start, individual/group ForceReset, background ACK, explicit Restore,
  Fleet preservation, PSE → Image → PSE и Close — **PASS**.
- Video Start/Pause/Resume/Seek/EOF/Stop/Restart и Close — **PASS**.
- Внутренний hyperlink к слайду 3 через реальный DOM-rect/foreground/click — **PASS**.

Физическая приёмка владельцем не подменяется лабораторией.

Рекомендуемая ручная проверка:

1. Повторный Start активной PPTX на 3-м слайде и во время Preparing; сверить ShowId/позицию.
2. PDF → PPTX → Image, затем PSE → Image → PSE на физических Agent.
3. Close Preparing/Failed/Closing и новый Start после ошибки.
4. ForceResetShow при зависшей операции и одном недоступном Agent; проверить фон/Fleet/новый Start.
5. ForceResetAgentShow на одном из двух Agent и на Chairman; проверить отсутствие auto-return,
   явный Restore и следующий материал.
6. Покадрово проверить фон → PSE, PSE → фон и PSE ↔ Image на физическом мониторе.
7. В Idle/Ready/Active 30 секунд проверить Material-команды, реальные readiness и отзывчивость Close.

Отдельного человеко-учёта времени не велось; фактические wall time сборок и проверок
сохраняются в логах. Дата и результаты Release добавляются после фактического завершения.


## 10. Матрица критериев приёмки

| Критерий | Статус |
|---|---|
| Повторный Start активной PPTX не создаёт новый ShowId | **PASS** |
| Повторный Start во время Preparing безопасен | **PASS** |
| PSE player lease согласован | **PASS** |
| Next, Previous и цифровая/absolute навигация после повторного Start | **PASS** |
| PSE → Image | **PASS** |
| Image подтверждает фактический Shown | **PASS** |
| PDF → PPTX → Image не блокирует Runtime | **PASS** |
| Старые lifecycle events не влияют на новый показ | **PASS** |
| Close доступен после ошибки | **PASS** |
| Close не остаётся бесконечно в Closing | **PASS**; bounded unit/API, длительный soak не заявляется |
| Принудительное завершение группового показа | **PASS** |
| Индивидуальный сброс Agent к фону | **PASS** |
| Индивидуальный сброс не прерывает остальных Agent | **PASS** |
| Сброшенный Agent не запускает старый показ самопроизвольно | **PASS** |
| Сброшенный Agent можно вручную восстановить | **PASS** |
| Новый Start после аварийного завершения | **PASS** |
| Fleet Server и подключения доступных Agent сохраняются | **PASS** |
| Отсутствие ответа одного Agent не блокирует группу | **PASS** в API; физический unavailable — **NOT TESTED** |
| Дефект появления рабочего стола при PSE | **PASS** same-host кадры; физический монитор — **OWNER PENDING** |
| Постоянный поток избыточных Material-команд устранён | **PASS** |
| Реальные обновления readiness продолжают работать | **PASS** |
| Существующие механизмы безопасности сохранены | **PASS** |
| Native, PSE и Raster сохранены | **PASS** |
| PDF, Video и Image сохранены | **PASS** |
| Финальная Release-сборка | **PASS** |
| Git-коммит текущего пакета | **PENDING на момент записи отчёта; фактический hash возвращается в handoff** |
