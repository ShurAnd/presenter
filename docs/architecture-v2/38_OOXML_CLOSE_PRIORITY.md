# Пакет №12.1 — OOXML Close priority и подтверждённое освобождение

Дата: 13 декабря 2026. Ветка `v3.2`, приложение 3.2.0, Application API 1,
Fleet Protocol 4.

- Исходный HEAD: `896ea39ebb509dd07655398b30e21c74ee447b96`.
- Итоговый HEAD: `896ea39ebb509dd07655398b30e21c74ee447b96`.
- Commit, push, merge и tag не выполнялись.
- В исходном дереве уже находились незакоммиченные изменения пакета №12, включая
  untracked `src/ui/tauri/ooxml.rs`. Они сохранены. Diff пакета №12.1 для этого файла
  снят отдельно с сохранённой исходной копии.

Статус: **технически реализовано; ожидается внешнее ревью**.

## 1. Найденные причины

### Close зависел от обычных backlog

`OoxmlHost::apply` сначала проверял `state.outbound` и затем
`state.operations.len() >= MAX_OPERATIONS`. Ветка `LocalClose` находилась после этих
проверок. Поэтому 32 ожидающие операции навигации или обычный outbound backlog
отклоняли Close до отмены навигации и постановки Close.

`push_result` добавлял результаты без проверки `MAX_OUTBOUND`. При массовой отмене
очередь могла превысить 256. При извлечении команды и возврате после Runtime Busy
также требовалось сохранить слот для повторной постановки.

### Closed без EffectId освобождал ресурс

Отдельная ветка `observe` при `phase = Closed` и отсутствующем `effect_id` удаляла
Lease и Player. Такое наблюдение не было связано с ожидающей операцией Close и могло
подтвердить освобождение без EffectId и `Close Completed`.

## 2. Исправление Close и outbound capacity

Production-изменение находится в `src/ui/tauri/ooxml.rs`.

`LocalClose` теперь обрабатывается до обычных admission-проверок. Порядок:

1. Для retired generation немедленно формируется идемпотентный `Completed`.
2. Для активного Lease выбираются все операции того же `EngineGeneration`, кроме Close.
   Это сохраняет отмену Open во время загрузки и включает Next/Previous/GoTo/Rebind.
3. До изменения operations атомарно резервируются и ставятся все cancellation results.
   Каждый результат содержит исходный EffectId, generation и ровно один `Cancelled`.
4. Отменённые операции удаляются. В operations остаются/добавляются только Close.
5. Новый Close получает прежнюю Lease identity и становится доступен `claim_operations`.
   Позднее observation отменённого EffectId отклоняется и не создаёт второй terminal.
6. `flush` сначала доставляет критическую FIFO, затем обычную FIFO.

Outbound состоит из двух bounded FIFO внутри одного State:

- общий жёсткий предел — **256**;
- обычная часть — не более **222**;
- критический резерв — **34 = 32 cancellation + Closed observation + Close result**;
- observation и соответствующий terminal result ставятся одним `extend`, поэтому нет
  частично принятого terminal observation;
- дополнительных неограниченных очередей нет;
- при Runtime Busy или другой ошибки отправки извлечённая команда возвращается в front
  своей FIFO и доставляется поздним `flush`;
- mutex State удерживается во время неблокирующего `try_submit_retain`, поэтому другой
  callback не может занять слот, необходимый для возврата команды после Busy.

Обычные effects по-прежнему ограничены `MAX_OPERATIONS = 32`. Close не проходит через
эту проверку, а после отмены 32 navigation содержит одну операцию Close.

## 3. Подтверждение Closed

`Closed` без EffectId теперь отклоняется как `invalid` и не меняет авторитетный
lifecycle. Для освобождения необходимы одновременно:

- EffectId существующей ожидающей операции Close;
- claim этой операции тем же PlayerInstance;
- совпадение EngineGeneration, GroupId, MaterialId и SHA-256 с Player и operation;
- актуальная AuthorityEpoch;
- `phase = Closed`;
- `operation_outcome = Completed`.

`Closed` с EffectId навигации, другим исходом или другой операцией также отклоняется.
Только после всех проверок и успешного резервирования двух outbound commands операция
удаляется, выдаются `LocalEngineObservation(Idle)` и `Close Completed`, Lease
перемещается в bounded `retired`, Player удаляется. Повторный callback отклоняется;
повторный Close retired generation получает один новый идемпотентный Completed для
своего EffectId.

React unmount и отдельное наблюдение Closed не считаются подтверждением освобождения.

## 4. Адресные regression tests

Команда: `cargo test --locked ooxml::tests -- --nocapture`.
Финальный Debug результат: **12 passed, 0 failed, 1212 filtered out**.

| № | Сценарий / тест | Результат |
|---|---|---|
| 1 | `close_accepts_full_navigation_queue`: 32 Next/Previous/GoTo, Close принят | PASS |
| 2 | `close_cancels_pending_navigation_and_executes_only_close` | PASS |
| 3 | `every_cancelled_operation_has_exactly_one_terminal_result`: 32 уникальных Cancelled; поздний callback отклонён | PASS |
| 4 | `close_uses_reserved_capacity_with_normal_backlog`: 222 normal + 32 cancel + 2 Close = 256 | PASS |
| 5 | `full_outbound_preserves_strict_limit_and_critical_results`: предел 256, критический front сохранён | PASS |
| 6 | `closed_without_effect_id_does_not_release_resources` | PASS |
| 7 | `closed_with_wrong_effect_id_does_not_release_resources` | PASS |
| 8 | `closed_from_another_player_does_not_release_resources` | PASS |
| 9 | `closed_with_stale_authority_does_not_release_resources` | PASS |
| 10 | `confirmed_close_completed_releases_resources_once`: Lease retired, Player удалён, повторный callback отклонён | PASS |
| 11 | `repeated_close_for_retired_generation_is_idempotent` | PASS |
| 12 | `runtime_busy_retains_results_for_later_delivery`: порядок critical 3,4 затем normal 1,2; каждая команда доставлена один раз | PASS |

Проверенные максимумы: operations **32 до Close и 1 после Close**, outbound **256**,
normal **222**, critical reserve **34**. Превышение отклоняется атомарно без удаления
уже сформированных результатов.

## 5. Compile и frontend checks

PASS:

- `cargo check --locked --workspace`;
- `cargo check --locked --workspace --all-targets`;
- `cargo check --locked --workspace --all-targets --features custom-protocol`;
- `cargo check --locked --workspace --all-targets --features stage761-test-driver`;
- `cargo build --locked --features custom-protocol`;
- `cargo build --release --locked --features custom-protocol`;
- `scripts/build_release.ps1 -SkipTests`;
- frontend production `typecheck` и `build` в составе Release-скрипта;
- `selftest:store`, `selftest:preview`, `selftest:ooxml`;
- `python scripts/scan_ui_symbols.py`;
- `git diff --check`.

Существующие compiler warnings вне изменённого OOXML Host сохранились.

## 6. Debug/Release lifecycle и production probes

Финальный Debug и Final Release (`custom-protocol`) прошли:

- Close во время Open `many-slides-105.pptx`:
  `EMBEDDED_PLAYER_PROBE OK kind=PowerPoint close_during_open=true`;
- Controller→Agent после PPTX navigation:
  `ROLE_SWITCH role=agent ooxml_released=true`, leases/players/operations = 0.

Дополнительно:

- Debug `scripts/test_ooxml_player.ps1` long animation: PASS;
- Debug runner Controller→Agent: PASS;
- Release direct long animation, Next/Previous/GoTo, Close: PASS;
- Release direct `PRESENTATOR_PROBE_GROUP=1` + `PRESENTATOR_PROBE_RELOAD=1`:
  LocalRebind сохранил player, reload сохранил Runtime/generation, Close PASS;
- Release `--application-api-probe`: **38/38 PASS**;
- Release `--tauri-shell-probe`, `--tauri-executor-probe`,
  `--tauri-production-probe`, `--role-switch-probe`, `--webview2-check`: PASS.

### Зафиксированные FAIL/PENDING проверочной инфраструктуры

- Release `scripts/test_ooxml_player.ps1` трижды завершился `Marker timeout:
  EMBEDDED_PLAYER_PROBE READY` и пустыми stdout/stderr logs. Идентичные direct probes и
  ручной `Start-Process` с теми же Release EXE/аргументами прошли и записали все
  маркеры. Runner не засчитан как PASS; это остаётся отдельной проблемой диагностического
  ожидания маркера.
- Первый `scripts/build_release.ps1` без `-SkipTests` остановился на встроенном полном
  `cargo test`: **1083 passed, 95 failed, 46 ignored**. Все 12 OOXML tests в этом
  выводе PASS; failures находятся вне OOXML Host. Полный прогон не используется как
  приёмочный результат. Release затем собран штатным скриптом с предусмотренным
  `-SkipTests`.
- `cargo test --release --locked ooxml::tests` не компилирует существующий root test
  target: 188 ошибок из-за debug/test-gated Fleet/Vinteo helpers (например,
  `presentator_vinteo::start_with`, `presentator_vinteo::mock`, `controller::start`).
  Release unit tests поэтому не заявлены; Release lifecycle и production probes PASS.

Физическая приёмка владельцем и внешнее ревью остаются PENDING.

## 7. Release и review artifacts

- Release EXE: `target/release/presentator.exe`.
- Размер: **107 851 776 байт**.
- SHA-256: `e24be0e426627e799958deda81a37ecf76010a42462c07100b5b7fbaeaacc7da`.
- Изолированный production diff: `review_packages/Presentator_package121_review/ooxml-package121.diff`.
- Diff документации: `review_packages/Presentator_package121_review/docs-package121.diff`.
- Полный `git diff` исходного дерева с уже существовавшими изменениями №12:
  `review_packages/Presentator_package121_review/full-git.diff`.
- Исходный/final status: `review_packages/Presentator_package121_review/`.
- Review ZIP: `review_packages/Presentator_package121_review.zip`; SHA-256 находится
  рядом в `.sha256`.

## 8. Изменённые файлы пакета №12.1

Production:

- `src/ui/tauri/ooxml.rs`.

Документация:

- `AGENTS.md`;
- `docs/README.md`;
- `docs/architecture-v2/README.md`;
- `docs/architecture-v2/37_PRODUCTION_OOXML_PLAYER.md`;
- `docs/architecture-v2/38_OOXML_CLOSE_PRIORITY.md`.

Diagnostic evidence создавалось в `review_packages/Presentator_package12_evidence/` и
`docs/screenshots/package121-*`. Остальные исходные изменения пакета №12 не входят в
функциональный diff №12.1 и сохранены без отката.

## 9. Оставшиеся ограничения

- Описанный выше Release runner timeout требует отдельного разбора.
- Полный root test suite и Release test target имеют указанные выше не связанные с
  OOXML Host failures; они не исправлялись в №12.1.
- Внешняя физическая приёмка, длительный soak и сценарии нескольких физических Agent
  остаются PENDING как в №12.
- Пакеты №13 и №14 не начинались. Application API/DTO, Protocol 4, Runtime,
  ShowCoordinator, LocalRebind, PDF/Image/Video/Native Agent и vendored OOXML Player
  не изменялись.
