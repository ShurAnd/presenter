# PSE, PowerPoint и интерактивные материалы

## Production PSE

PSE — TypeScript player для `.pptx/.ppsx` в Controller и Agent. Rust предоставляет
SHA-checked raw resource и trusted lifecycle bridge; React adapter находится в
`frontend/src/players/ooxml/`, Windows/IPC bridge — `src/ui/tauri/ooxml.rs`,
Agent bridge — `src/ui/agent/pse.rs`.

Vite направляет `pptx-vanilla-viewer` в
`frontend/vendor/ooxml/pptx-vanilla-viewer/dist/index.js`. Закреплены upstream commit
`f9cd986f0c9b7e9c76f77aa9f4f57fd50ecb2996`, package 4.10.1, исходники, patches,
lockfile, dist, locale bundle, LICENSE/NOTICE и third-party notices. `node_modules`
не редактируется и не хранится в Git.

Пересборка viewer после изменения его исходников:

```powershell
npm --prefix frontend\vendor\ooxml\pptx-vanilla-viewer ci
npm --prefix frontend\vendor\ooxml\pptx-vanilla-viewer run build
npm --prefix frontend run build
```

PSE остаётся TypeScript-адаптером, а не обязательной зависимостью Rust core.
Внешние сетевые ресурсы не загружаются свободно; действуют CSP, ZIP/XML limits и
256 МиБ limit для PSE PPTX.

## Асинхронная подготовка

Interactive ZIP/XML analysis исполняется постоянным preparation worker на Controller или Agent,
а не в Application/Agent Runtime или общем EffectHost. Очередь ограничена 16 запросами,
poll-results — 32, кэш — 8 материалами с версиями analyzer/schema. Полная identity включает
operation/show/material/generation; Close и Reset инвалидируют preparation, поздние результаты
отбрасываются. PSE не считается готовым до обязательного анализа; ошибка имеет явный Failed
результат и не подменяется пустыми интерактивными метаданными. Новый поток на запрос не создаётся.
Активный анализ ограничен 120 секундами; panic перехватывается и получает terminal Failed с
диагностикой worker. Ограниченные cancelled/discarded tombstones исключают повторный анализ
вытесненной отменённой identity. Completed record и кэш ссылаются на один
`Arc<InteractiveAnalysis>`, без глубокого клонирования результата; state mutex не удерживается
во время ZIP/XML analysis. Навсегда зависший Rust thread принудительно не завершается и не
заменяется бесконечной серией новых потоков: полное восстановление такого analyzer относится
к owned process isolation в `ROADMAP_V3.md` №15.12.

## Навигация и interactive identity

LocalOpen/LocalStep/LocalClose/LocalRebind проходят через Application Runtime и trusted
bridge с player/generation/operation identity. Semantic outcome разделяет before/after,
слайд и animation phase. Неизвестная фаза публикуется как Unknown/Limited.

Attach, выдача pending и detach атомарны относительно текущего player. Повторный attach той же
generation получает незавершённые Open/Close; старый detach не удаляет replacement. Внутренний
Tauri detach IPC дополнительно принимает результат физического cleanup отдельным аргументом,
не меняя Application API 1 и поля `OoxmlPlayerRequest`: `released` сообщается только после
resolved `engine.close()`, включая `viewer.destroy()` и media cleanup. Такой detach завершает
matching Close, включая ещё не выданный frontend Close после React unmount; Close после успешного
detach освобождает lease ровно один раз без нового frontend. На Agent `Closed` и успешный
cleanup detach синхронно скрывают PSE HWND до освобождения lease; identity проверяется до этого
действия, а ошибка скрытия оставляет Close неподтверждённым. Обычный detach без evidence не
завершает Close и допускает handoff на reattach.

Исключение destroy/media cleanup либо отказ `engine.close()` передаётся как `failed` с диагностикой:
attachment снимается, но lease и физическое ownership сохраняются, Close получает Failed/Unconfirmed,
а Closed/ResourceReleased не синтезируется. Исключение конструктора до возврата viewer instance также
считается неподтверждённым cleanup. До вызова конструктора unclaimed Open закрывается без ожидания
несуществующего callback. `ViewerChrome.dispose()` вызывает `presentationToolbar.dispose()`:
document mousemove и auto-hide timer освобождаются вместе с chrome, поэтому persistent document
не сохраняет container завершённого viewer. Патч и пересобранный dist находятся в vendored viewer.
Получение одноразовой Next/Previous/Trigger/Media/LastViewed не доказывает
исполнение: после замены player такая операция получает Failed/Unconfirmed и не replay-ится
автоматически. Reset сохраняет lease до соответствующего Closed или честного terminal failure.

PSE Agent и PSE Controller имеют отдельные production adapters общего Player API. Они исполняют
typed Next/Previous/GoTo/trigger/media/Rebind через существующие PseBridge/OoxmlHost; semantic
step не приравнивается к Native ClickIndex, LastViewed и одноразовые действия не повторяются.

На Agent persistent StageHost покрывает монитор до подготовки PSE. WebView2 остаётся скрытым во
время Loading, Close, ошибки и Reset. React формирует кадр, но `Ready/Playing` попадает в AgentShow
только после проверки текущего lease и отсутствия Close. Tauri восстанавливает собственный HWND,
включая прежде минимизированный viewer, проверяет `IsWindowVisible`, `IsIconic`, PID, class и rect;
ошибка становится `Failed`, а не вечным Starting. Старый Ready не может активировать окно до этих
identity checks и не изменяет следующий материал. При подготовке следующего материала обычное окно
Agent не восстанавливается, поэтому промежуточный desktop/white WebView не должен появляться в
управляемом переходе. Явный выход из показа восстанавливает обычное окно по прежней политике.

Общий `PlayerSlot` получает generation/player identity ещё при принятии queued Open. PSE Accepted
и preparation не считаются Opened; Ready/Playing дают действующие Opened/FirstFrame/Shown evidence,
Closed и последующее освобождение ресурса записываются отдельно. Старый lease/COM callback может
завершить только собственный retirement и не меняет следующий показ.

StartSelected override относится к активному показу; next preference меняется только отдельной
командой. Планирование нового запуска использует авторитетный Runtime, а не UI default в snapshot.

Hyperlink identity включает Material SHA-256, persistent slide id, Shape.Id,
action/relationship и text-run fragment. Координаты служат только для hit-test.
Поддержаны specific/First/Last/Next/Previous/LastViewed и текущие/hidden slides.
HTTP/HTTPS требуют явного подтверждения; local/network/unsupported routes блокируются.

Trigger identity дополнительно включает sequence/group. Поддерживаются проверенные
shape-click reveal/hide и bounded scoped сценарии с hidden/covered guards. TriggerStarted
остаётся отдельным действием по identity даже при неизменном semantic step и не заменяется
absolute recovery. Произвольная групповая trigger sync не заявляется.

Embedded video/audio имеют MediaIdentity и поддерживают Auto/Click, Play/Pause/Resume/
Stop/Restart и cleanup. Внутренний viewer autoplay не запускает click-only объект: adapter
разрешает воспроизведение по подтверждённому режиму либо typed media command и учитывает
`suppress_auto_media`. Group/scoped mute использует фактический readback и capability;
Windows endpoint не изменяется. Точной групповой синхронизации playhead нет.

## Native

Native Agent использует PowerPoint COM и сохраняет шаги анимаций. Semantic→ClickIndex
mapping создаётся только из подтверждённых observations; guarded recovery не превращается
в повторяющийся blind Next. Native triggers ограничены проверенными initial Appear groups
и target observation. Typed Native Chairman trigger/media input не поддержан.

PSE и Native остаются независимыми движками без автоматического fallback. COM export
и thumbnails сохраняются для preview и не создают сетевых копий слайдов.

## Fixtures и проверки

- `tests/fixtures/ooxml/fixtures/` — upstream/synthetic corpus анимаций, hyperlink,
  trigger, media, fidelity и long-animation сценариев.
- `tests/fixtures/ooxml/scripts/` — необязательные PowerPoint COM generators.
- `tests/fixtures/interactive/` — интегрированный комплект, coordinates и Clean reference.
- `tests/fixtures/3.0/` — общие PDF/PPTX/Image/Video/Audio входы.

Frontend: `npm --prefix frontend run selftest:ooxml`. Реальные GUI runners находятся
в `scripts/test_ooxml_player.ps1`, `test_pptx_hyperlinks.ps1`, `test_pptx_triggers.ps1`,
`test_ooxml_media.ps1` и `test_integrated_144.ps1`. Они требуют явного разрешения,
интерактивный desktop и актуальные DOM/foreground/DPI guards. Результаты пишутся
в `target/test-results/` и не становятся входами сборки.
