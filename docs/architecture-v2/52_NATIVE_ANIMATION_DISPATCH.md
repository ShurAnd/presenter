# HOTFIX №14.4.4 — Native Animation Dispatch Regression

Дата: 17 декабря 2026. Ветка `v3.2`, приложение **3.2.0**, Fleet Protocol **4**,
Application API **1**. Baseline: `fefcb57b8d8445e6dbf8ff76104bb02100ec0b60`.

Объём ограничен последовательной Native-навигацией PPTX и её адресной диагностикой.
Единый Application Runtime/ShowCoordinator, per-Agent FIFO/ACK, accepted OOXML outcomes,
material/show/session/generation/authority guards и Close priority сохранены.

## 1. Причина регрессии

В FIX №14.4.3 `pump_native_action` стал требовать для `AnimationStarted` одновременно
совпадение semantic→Native mapping и `ClickIndex < ClickCount`. Для `PreviousStep`
также потребовался изученный mapping. Это создало цикл: mapping появляется после
NativeAction ACK, но первый NativeAction без mapping не отправлялся.

Независимо PowerPoint сразу после `GotoSlide` возвращает временный `ClickCount=0`, а
затем фактическое значение. Старый guard отменял intent при нуле. Диагностика
`NATIVE_STALE_BASELINE_WITHHELD` дополнительно показывала `expected_click`, предназначенный
для `AnimationCompleted`, вместо `before_click` текущего `AnimationStarted`.

## 2. Исправление

`NativeSequentialDecision` разделяет Dispatch, ожидание ClickCount и отказ с причиной:

- Неизвестный before-mapping не считается противоречием. При подтверждённых material,
  ShowId, session, generation, authority, slide и Native position один текущий intent
  получает guarded relative Next/Previous. Per-Agent pending/inflight и queue limits
  сохранены; PSE step не приравнивается к PowerPoint ClickIndex.
- Известный before-mapping должен совпадать с актуальным Native baseline. Противоречие,
  смена слайда, Previous при ClickIndex=0 и Next при `ClickIndex >= ClickCount > 0`
  отменяются с конкретной причиной в журнале.
- `ClickCount=None/0` сохраняет queued semantic intent и ждёт свежую telemetry в рамках
  существующего bounded deadline. Следующий scheduler tick после положительного count
  отправляет тот же intent; Close и stale supersession отменяют его.
- ACK с ростом/уменьшением ClickIndex по-прежнему проходит через
  `NativeActionResult::AnimationStepObserved` и `remember_semantic_click`. Это же правило
  применено к `AnimationCompleted`, если readback доказал рост ClickIndex на том же слайде;
  неизменившийся ClickIndex остаётся VisualPhaseUnknown.
- Доказанный target mapping использует существующий `GotoClickAbsolute`. Unknown target
  получает один sequential guarded action для изучения. Automatic correction требует
  подтверждённый `ClickIndex < ClickCount`; VisualPhaseUnknown не разрешает blind Next.
- Диагностика отказа теперь выводит before-click для AnimationStarted/PreviousStep и
  expected-click для AnimationCompleted. Добавлены `NATIVE_CLICK_COUNT_WAIT` и
  `NATIVE_SEMANTIC_MAPPING_PROBE`.

Изменения PDF, Video, Audio, Scene, Fleet Setup, enrollment, TLS, Agent cursor и форматов
Protocol/API отсутствуют. Initial-phase Previous между слайдами сохранён.

## 3. Адресные regressions

Команды:

```powershell
cargo test --locked -p presentator-application show_coordinator::tests::multi_agent -- --test-threads=1
cargo test --locked -p presentator-application show_coordinator::tests::animations -- --test-threads=1
cargo check --locked --workspace --all-targets
git diff --check
```

Результат: **41/41 multi_agent PASS**, **25/25 animations PASS**, workspace check и
diff check PASS. Новые сценарии покрывают:

1. Первый AnimationStarted на новом слайде с пустым mapping и временным `0→2` ClickCount.
2. Изучение `(slide, semantic step) → ClickIndex` по terminal ACK.
3. Automatic completion и последовательные Native OnClick до четырёх шагов.
4. Медленные Next/Previous без предварительно изученных соответствий.
5. Быстрые Next и уже завершённый Native effect без дополнительного Next.
6. Известный stale baseline, последний Native шаг и Previous boundary остаются запрещены.
7. Close во время ожидания ClickCount отменяет backlog и не перезапускает pump.

Существующие regressions также подтверждают absolute recovery, ограничение одной
коррекции, stale identity/session/material и межслайдовый Previous в initial phase.
Полный cargo test, Clippy, audit, полный Fleet Lab и R0–R5 не запускались.

## 4. Реальный Native PowerPoint Debug

Оригинал владельца `b9462878c9346668a40a4251b741e53aad6ba94307469cb034ae6116c110c585.pptx`
не изменён. Использованы существующие `--embedded-player-probe` и
`scripts/test_multi_agent_navigation.ps1`; новый runner не создавался. Адресный режим
`-AnimationSlides 5,6,7` проверяет фактический Native readback и сохраняет кадры после
semantic terminal.

Профиль `nav132-082313-13332`, evidence `target/fix1444-evidence/debug-final/`:

- Slide 5: Next `0→1`, затем `1→2`; Previous `2→1`; COM metadata `OnClick=2`.
- Slide 6: четыре Next `0→1→2→3→4`; Previous `4→3`; metadata `OnClick=4`.
- Slide 7: initial automatic completion `0→1`, затем Next `1→2→3→4`; Previous `4→3`;
  metadata `OnClick=4`.
- Каждый AnimationStarted дал ровно один Native ClickIndex и terminal
  `animation_step_observed`. `NATIVE_STALE_BASELINE_WITHHELD` отсутствует.
- 16 сохранённых переходов, включая same-click completion, имеют разные SHA-256.
  Ручной просмотр кадров подтвердил появление/изменение анимируемых объектов, включая
  правые области и итоговые предупреждения на слайдах 6 и 7.
- Финальные per-Agent queues=0, `reconciliation=false`, `visual_unknown=false`,
  `EMBEDDED_PLAYER_PROBE OK kind=PowerPoint closed=true`, Close=122 ms.

Это реальный Native PowerPoint на same-host Native+Raster Lab, а не проверка только номера
слайда или финального положения. Отдельные физические устройства владельца остаются
ручной приёмкой. Подготовительный запуск без Vite завершился frontend readiness timeout;
после запуска штатного Debug frontend выполнен указанный выше PASS.

## 5. Release и ручная приёмка

Штатная команда `powershell -NoProfile -ExecutionPolicy Bypass -File
./scripts/build_release.ps1 -SkipTests`: **PASS**. Frontend typecheck/production build,
workspace all-targets и custom-protocol checks прошли; Rust Release занял **6 m 46 s**.
Первая попытка остановилась на `npm ci EPERM`, поскольку запущенный для Debug Vite держал
Rolldown binary. После завершения только этого дочернего процесса штатная сборка прошла.

Release EXE: `target/release/presentator.exe`, **108 229 120 bytes**, SHA-256
`d6b2ff1faad5d9cba272807d365baf3910dec83a3a289a7ac3ce86b8023bedfb`.

Финальный smoke выполнен на этом EXE без доступного Vite/dev server. Профиль
`nav132-083529-19056`, evidence `target/fix1444-evidence/release/`: **PASS**.

- Slide 5: два OnClick до `2/2`, Previous→1.
- Slide 6: четыре OnClick до `4/4`, Previous→3.
- Slide 7: четыре OnClick до `4/4`, Previous→3. Initial automatic phase в этом прогоне
  завершилась до первой команды, поэтому дополнительный completion NativeAction не нужен.
- Все NativeAnimationStarted получили `animation_step_observed`; unknown mapping на слайдах
  6 и 7 имеет `NATIVE_SEMANTIC_MAPPING_PROBE` и последующий ACK. Stale-withheld отсутствует.
- 17 кадров, 17 уникальных SHA-256; первый и последний кадры визуально проверены.
- Финальные queues=0, `reconciliation=false`, `visual_unknown=false`; Close=222 ms,
  `EMBEDDED_PLAYER_PROBE OK closed=true`. Shutdown содержит только известный незатронутый
  `material_save_failed` из backlog.

Владельцу нужно повторить обычные последовательные Next/Previous на слайдах 5–7 на
физических Native Agent и убедиться в появлении объектов на каждом шаге. Следующий пакет
не начинать. Итоговый HEAD, diff и SHA-256 компактного review ZIP фиксируются после коммита.
