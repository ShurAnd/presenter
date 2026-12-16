# FIX №14.4.1 — Runtime Stability: Animation Sync & Standalone Video

Дата: 16 декабря 2026. Ветка `v3.2`, приложение **3.2.0**, Application API **1**,
Fleet Protocol **4**, `.fleet` **2**, `.presentatorpack` **1**.
Baseline HEAD: `9865703506fdb14bf19a43f2a8abc4948340d694`.

Статус: **технически завершено в проверенном Debug/Release объёме; ожидается ручная
повторная проверка владельца**. Единый Application Runtime, `ShowCoordinator`,
`PlaybackRuntime`, per-Agent FIFO, accepted-only outcomes, Chairman, anti-echo, Close priority
и stale guards сохранены. Номера протоколов и форматов не изменены.

## 1. Исходные материалы и сопоставление журналов

Использованы оригинальные файлы владельца из `review_packages/physical_test_20261216/`:

- PPTX: 9 слайдов, 130 929 734 bytes, SHA-256
  `b9462878c9346668a40a4251b741e53aad6ba94307469cb034ae6116c110c585`;
- MP4: 66 724 968 bytes, SHA-256
  `cd528d9658a2759da85e06aee20bda17dce3bf8b4e64554d20c86f31e3ca2eda`.

Оба SHA совпали с заданием. Файлы не изменялись и не добавлялись в Git. Журналы Controller и
Agent сопоставлялись по ShowId, OperationId и IntentId, а не по часам устройств.

## 2. P0.1 — standalone video и невозможность Close

### Первопричины

1. `PreviewHost` направлял MP4 через wildcard-ветку `PptHost::preview_open`. Отсюда
   `TauriPreview OPEN` и `PPT_OPENED ok=false` при `kind=Video`. Это подтверждённый
   самостоятельный routing defect, но не единственная причина блокировки показа.
2. При смене центрального материала React размонтировал OOXML player и вызывал `detach`.
   Если `LocalClose` ещё не был исполнен, Host сохранял lease/operation, но player для их
   выполнения уже отсутствовал. `PlaybackRuntime` по ресурсному инварианту удерживал старое
   поколение Closing и не открывал MP4 поверх него. Простой сброс UI-флага был бы ложным
   подтверждением освобождения.

### Изменения

- Video/Audio больше не выбираются как слайдовый Preview material. Их thumbnail pipeline
  сохранён; прежний слайдовый Preview document закрывается штатно. Дополнительные defensive
  ветки запрещают Video/Audio `PreviewOpen/PreviewExport` через PowerPoint COM.
- `OoxmlHost::detach` после фактического `engine.close()/destroyViewer` завершает только уже
  запрошенный pending Close с совпадающими player instance, generation, EffectId и authority.
  Обычный detach для reload сохраняет lease для последующего attach. Несовпадающий Close не
  подтверждается.
- Существующие Stage video generation guards, terminal `Ready/Failed/Closed`, `stop_async` и
  `CloseCurrent` используются без обхода. Close во время Preparing отменяет open; stale callbacks
  старого поколения не меняют Idle. Новый материал можно открыть после Failed и Close.

### Фактические проверки Debug

- Чистый Controller + оригинальный MP4: **PASS**, Active/Play/Seek/Close,
  `review_packages/Presentator_package114_evidence/fix1441-mp4-debug.out.log`.
- Standalone PPTX → MP4 → Close → PPTX: **PASS**,
  `fix1441-switch2-debug.out.log`.
- Close непосредственно после Start во время Video Preparing: **PASS**, process exit 0,
  `target/fix1441-evidence/close-during-prepare.out.log`.
- Инжектированная `VideoEvent::Error`: Failed → Close → stale Ready rejected → новое поколение
  Active → Play/Seek/Close: **PASS**, `fix1441-error-debug.out.log`.
- Реальные Native+Raster Agent, PPTX fixture → оригинальный MP4 → Close → PPTX: **PASS**.
  Оба Agent получили `VIDEO_READY` и затем `IDLE`. Evidence:
  `target/fix1441-evidence/native-raster-switch-only2-debug/result.json`.
- Два unit regression для pending/ordinary detach: **PASS**.

## 3. P0.2 — автоматические анимации и Previous

### Первопричины

- OOXML `Next` завершал активную автоматическую группу как `AnimationCompleted` с неизменными
  slide/step. Coordinator не отправлял NativeAction, поэтому Native продолжал цепочку.
- `PreviousStep` безусловно превращался в Native `Previous`. При фактическом Native
  `ClickIndex=0` PowerPoint переходит на предыдущий слайд, тогда как OOXML остаётся на текущем.
  XML timing groups, OOXML step index и COM ClickIndex по-прежнему не отождествляются.
- После такого ухода `operator-local-authority` сохранял цель Operator, но само расхождение
  оставалось без абсолютного восстановления.

### Изменения

- Только при доказанном `before.animation_running=true`, неизменных slide/step и действии Next
  отправляется один guarded `NativeAction::Next` через существующую per-Agent FIFO. Baseline
  Native slide обязан совпадать с Operator. Это не безусловный дополнительный Next.
- `PreviousStep` запрещается при Native ClickIndex=0/None или baseline slide mismatch.
  Относительная команда не отправляется; публикуется Unknown/reconciliation.
- Неожиданный слайд после NativeAction и baseline mismatch получают один абсолютный
  `GoToSlide` к актуальной Operator target через существующий `PendingSlide`/ACK lifecycle.
  Повторных относительных Next/Previous для коррекции нет.
- Неизменный ClickIndex после completion не доказывает совпадение всей автоматической цепочки:
  `VisualPhaseUnknown` сохраняется и не выдаётся за подтверждённую визуальную синхронизацию.

### Фактические проверки Debug

Выбранные regressions: **26 multi_agent + 25 animations + 2 detach = 53 PASS**.
Покрыты guarded completion, FIFO после ACK, Previous boundary, baseline mismatch, один
absolute recovery, отсутствие повторной относительной команды, Close и stale outcomes.

Основной сценарий на оригинальном PPTX с двумя текущими Debug Agent:
`target/fix1441-evidence/runtime-stability7-debug/result.json` — **PASS**:

- slide 2: `AnimationCompleted`, Native IntentId совпал, ACK 76 ms, слайды 2/2;
- slide 5: последовательные `AnimationStarted` и `AnimationCompleted`, Native остаётся на 5;
- Previous после автоанимации на 8: относительный Previous не отправлен, слайды 8/8;
- следующий Previous: Operator и Native перешли на 7 абсолютно;
- быстрая серия Next/Previous/Next: очереди 0, финальный слайд 2 на Operator и Agent;
- Close/Reopen и A→Clean→A завершены, `close_ms=173`, terminal `IDLE` на Agent.

Промежуточные сценарии probe выявили зависимость auto-phase от способа входа на слайд и
гонку completion. Один реальный переход Native на другой слайд был возвращён одним
`NATIVE_ABSOLUTE_RECOVERY`; бесконечной серии не возникло. Эти прогоны не выдаются за исходные
PASS; итоговый результат указан выше.

## 4. Ограничения

- Надёжного COM readback произвольной активной AfterPrevious/WithPrevious цепочки нет.
  Один guarded Next может совпасть по времени с самостоятельным завершением эффекта и перейти
  на следующий слайд. В этом случае допускается один absolute recovery; точная visual phase
  остаётся UNKNOWN. Полная arbitrary auto-chain/pixel synchronization не заявляется.
  Альтернативные COM API не перебирались: основной sequential route и bounded recovery
  соответствуют ограничению P1 по времени исследования.
- Previous на нулевом/неизвестном Native ClickIndex безопасно удерживается. Не утверждается,
  что OOXML и PowerPoint всегда могут восстановить одинаковую начальную auto-phase.
- Проверка выполнена на одной Windows machine с двумя lab Agent. Это не заменяет повторную
  физическую приёмку владельца на двух отдельных Native Agent, звук, DPI/monitors и soak.
- Повторяющиеся `Materials autosave_failed` при отсутствии пути мероприятия вынесены в backlog
  как отдельная P2; текущий пакет их не расширяет.
- Полная матрица R0–R5, полный `cargo test`, Clippy, audit, Vinteo smoke и старые/mixed-version
  Agent не запускались по ограничениям задания.

## 5. Проверки кода и Release

- `cargo check --locked --workspace --all-targets`: **PASS**;
- frontend typecheck, `selftest:store`, `selftest:preview`, `selftest:ooxml`, production build:
  **PASS** (`SNAPSHOT_STORE_SELFTEST OK`, `PREVIEW_RESOURCE_SELFTEST OK`, `OOXML_SELFTEST OK`);
- `git diff --check`: PASS;
- штатная Release-сборка `scripts/build_release.ps1 -SkipTests`: **PASS**,
  release profile 5m52s, wall task 413.282s. Промежуточная сборка 8m19s также проверила video;
  финальный EXE пересобран после уточнения probe projection по trusted `effect_id`;
- адресные Release-сценарии двух дефектов: **PASS**. `PPTX → MP4 → Close → PPTX`,
  injected Error/stale/reopen/PPTX и владельческий auto-chain/Previous/rapid на двух Agent;
- Release EXE: `target/release/presentator.exe`, 107 784 192 bytes, SHA-256
  `94c2a25f101340be26150d20177d56d3ec9e6544cfe90196a5adb1114b691b69`;
- основное Release evidence: `target/fix1441-evidence/runtime-stability-release-final/result.json`,
  `switch-release-final.out.log`, `video-error-release-final.out.log`;
- финальный HEAD, diff и review ZIP: фиксируются после обязательного Git commit.

## 6. Время

Начало анализа: `2026-12-16T10:10:24+03:00`.
Реализация и диагностика P0.1/P0.2: до `2026-12-16T12:25:00+03:00`.
Debug tests и Native+Raster probes: `10:32–12:30` Europe/Moscow, включая повторные прогоны
после анализа failures. Workspace/frontend checks: `12:33`. Release builds и адресные
Release probes: `12:35–13:01` Europe/Moscow. Упаковка и commit выполняются после `13:01`.
