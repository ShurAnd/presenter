# FIX №14.4.3 — Playback Consistency & Runtime Recovery

Дата: 16–17 декабря 2026. Ветка `v3.2`, приложение **3.2.0**, Fleet Protocol **4**,
Application API **1**, `.fleet` **2**, `.presentatorpack` **1**.
Baseline HEAD: `651f3297d83ff61f5d5614a32f19b71024c6be03`.

Объём ограничен семью дефектами владельца. Единый Application Runtime,
`ShowCoordinator`, accepted-only OOXML outcomes, per-Agent FIFO/ACK, Close priority,
Chairman и trusted resource bridge сохранены. Оригиналы в
`review_packages/fix1443_input/` не изменялись и не включаются в Git/review ZIP.

## 1. Первопричины и исправления

### PPTX rapid Next/Previous и восстановление

- Относительный Native Next мог исполняться при уже достигнутой целевой семантической
  фазе, пока PSE завершал текущий эффект. `AnimationCompleted` без целевого соответствия
  мог запустить следующий эффект PowerPoint.
- Доказанный mapping искался только в последней navigation, хотя ACK может относиться к
  более раннему элементу bounded history. Одинаковый ClickIndex ошибочно мог считаться
  достаточным доказательством промежуточной фазы.

Исправления в существующем `ShowCoordinator`:

- Semantic step → Native ClickIndex mapping сохраняется per Agent и ищется в bounded
  `navigation_history`; material/generation/ recovery invalidation сохранены.
- При доказанном mapping используется существующий `PendingSlide` → `GotoClickAbsolute`,
  без дополнительной слепой серии Next. Mapping не приравнивает OOXML step к COM index.
- Initial phase имеет отдельный абсолютный ClickIndex=0. Initial completion допускается
  только при Native ClickIndex=0 и OOXML step=1; последующие completion требуют ACK mapping.
- `AnimationStarted`, `AnimationCompleted`, `PreviousStep` и `SlideChanged` разделены.
  На Native границе ClickIndex=ClickCount следующий эффект не запускается, если цель
  остаётся на том же слайде. Relative fallback сохранён только для старого capability path
  без absolute animation support.
- При неизвестном mapping/промежуточной automatic фазе команды не угадываются: публикуется
  LIMITED/UNKNOWN и `requires_reconciliation`. Глобального debounce и ожидания самого
  медленного Agent нет.
- «Синхронизировать» использует тот же absolute Restore/ACK lifecycle, сохраняет позицию
  Operator, не отзывает Chairman и не затрагивает исключённые устройства. Raster получает
  только номер слайда; slide-only recovery не называется полной синхронизацией анимаций.

### Previous между слайдами

Проверен приоритетный вариант «предыдущий слайд в финальной последовательной фазе».
Реальный Native `GotoClick(-2)` вернул COM success, но readback показал
`slide=7, ClickIndex=0/4`: HRESULT не подтвердил требуемое визуальное состояние.

Выбран согласованный резервный вариант:

- Next на новый слайд — начальная фаза.
- Previous на предыдущий слайд — начальная фаза на PSE и Native.
- Выбор миниатюры — начальная фаза.
- «Синхронизировать» — актуальное подтверждённое состояние Operator при известном mapping.
- Recovery — последняя достоверно достижимая фаза; неизвестная фаза не выдаётся за Restored.

OOXML использует существующий `viewer.prev()` и при межслайдовом seeded-completed переходе
повторный `prev()`, вызывающий существующий `replayCurrentSlide`. Это сбрасывает визуальные
styles без воспроизведения всех OnClick эффектов. Триггеры, hyperlinks и embedded media не
используются для получения фазы. Последующий automatic запуск PSE может дать semantic step 1
при Native ClickIndex=0; это ограничение явно LIMITED/UNKNOWN, а не доказанный pixel match.

### PDF у Operator

Исходный журнал показывает Agent Shown на страницах 2–4 без соответствующего нового LARGE
ресурса Operator. Дефект имел два независимых слоя:

1. При Video → большой PDF пользовательский Next поступил при `PlaybackPhase::Opening`.
   Group target уже стал страницей 2, но ранний выход не создал `LocalStep`. После фактического
   Active локальный PDF остался на странице 1. Трасса: `PDF_NEXT_ENTER phase=Opening`,
   `target=Some(Indexed(2))` при отсутствии `LOCAL_STEP_QUEUED`/`PDF_NAV_REQUEST`.
2. `pdf_step` отклонял новый intent при ещё не подтверждённом предыдущем `want_page`, поэтому
  быстрые переходы могли потерять последнюю страницу.

Исправления:

- `PlaybackRuntime` после фактического Active сравнивает текущий PDF с авторитетной
  `active.playback.desired` и при расхождении отправляет identity-bound absolute `GoTo`.
  Одна deferred-цель на generation/page, один pending `local_step`; после Cancelled нет
  бесконечного автоматического повтора. Новая пользовательская цель обрабатывается отдельно.
- `StageState` считает следующий переход от `want_page`, coalesces быстрые переходы,
  завершает superseded renders как Cancelled, игнорирует устаревшие страницы и отменяет
  возврат на уже отображаемую страницу.
- PreviewService и frontend используют фактическую позицию текущего показа. Thumbnail/LARGE
  lazy loading, resource identity и bounded caches сохранены; 494 страницы целиком в полном
  разрешении не загружаются.
- Probe теперь ждёт Active именно для нового material ID и engine, а не принимает stale Active
  предыдущего Video.

### Локальный Close

- React cleanup мог вызвать `engine.close()`/destroy и detach до позднего LocalClose. Host
  больше не имел player, способного принять Close, хотя viewer уже был уничтожен.
- Stage Close оставлял PDF/PPT/video operations ожидающими terminal состояния.
- После Unconfirmed явный повторный Close не имел ограниченного маршрута повторной отправки.

Исправления:

- `OoxmlHost` хранит bounded detached evidence (до 128 поколений). Close после фактического
  detach завершает только совпадающий generation и освобождает его lease. Порядок Close → detach
  из FIX №14.4.1 сохранён; reattach снимает detached mark.
- `StageState::close_local` терминально отменяет принадлежащие generation PDF renders,
  PPT steps и video controls до освобождения. Completed для несозданного/уже освобождённого
  ресурса разрешает pending Open; stale identity не закрывает новый показ.
- Явный повторный Close после Unconfirmed выполняет bounded retry той же generation/material/
  group. Автоматического бесконечного цикла и увеличения таймаутов нет.
- Audio worker получил подтверждение выхода. `AudioService::shutdown` вызывает существующий
  `AudioPort::shutdown`, а не постоянно сообщает `release_confirmed=false`.
  `material_save_failed` при отсутствии пути мероприятия остаётся отдельной backlog-задачей.

### Video Stop

Backend Stop сохранял prepared lease, но frontend продолжал выбирать live native surface.
Теперь подтверждённый `stopped` переключает центральную область на существующий static
thumbnail с сохранённой ориентацией и `MF_MT_DEFAULT_STRIDE` исправлением.

- Пуск запускает prepared video; Пауза/Продолжить сохраняют позицию.
- Стоп останавливает звук, возвращает позицию к началу и сохраняет показ/повторный Start.
- Сначала запускает с начала. Закрыть показ освобождает ресурсы и возвращает Agent к фону.
- Seek, group/scoped mute, Sound ON по умолчанию, Chairman controls и локальное воспроизведение
  без streaming сохранены. Playhead/clock/drift synchronization не добавлялись.

### Audio Drag & Drop

Drop обрабатывался только в панели материалов и весь список направлялся в AddMaterials.
Теперь существующий Tauri drop route на любом участке Controller разделяет файлы по типу,
дедуплицирует нормализованные пути и один раз вызывает `audio_add`/`add_materials`.
Audio использует существующие AudioService/playlist и список из 12 расширений
`MaterialKind::Audio`; тот же список использует диалог выбора аудио. Autoplay и принудительная
смена вкладки отсутствуют; повторная передача Agent не создаётся.

### Часы и таймер Agent

При пустом `selected_targets` вне активной группы существующий SceneService вычислял пустой
scope. Fleet dispatch и Agent renderer были исправны, но не получали целей. Новый
`SceneService::scope_with_enabled` использует registry при пустом legacy selected set и
фильтрует существующий `ParticipationService::show_enabled`.

Background → Clock → Timer → Background, material priority, CloseScene, ACK/reconnect и
часовой пояс/tick остаются в существующей SceneService/Fleet/Agent цепочке. Cursor hiding по
`WM_SETCURSOR` и видимый курсор настроек Agent не изменены.

## 2. Адресные проверки

### Unit/frontend

- `show_coordinator::tests::multi_agent`: **35 PASS**; `animations`: **25 PASS**.
- `restore`: **21 PASS**; `scene::tests`: **7 PASS**.
- Chairman: **44 PASS, 1 skipped**. Пропущенный
  `chairman_media_targets_selected_shape_without_loop` падает на старом assertion
  `оператор не конкурирует с председателем` (`chairman.rs:640`). Изменённый media route не
  затрагивался; baseline probe этого теста не запускался. Он не исправлялся в этом пакете.
- OOXML lifecycle: **25 PASS**; audio flow: **6 PASS**; PlaybackRuntime: **2 PASS**,
  включая Opening→Active absolute PDF target и bounded explicit Close retry.
- Frontend `typecheck`, `selftest:store`, `selftest:preview`, `selftest:ooxml`,
  `selftest:dragdrop`: PASS. Проверены MP3/WAV/мульти-audio/mixed Drop и duplicate paths.
- `cargo check --locked --workspace --all-targets`, `cargo build --locked`,
  `git diff --check`, `python scripts/scan_ui_symbols.py`: PASS.

### Реальный локальный Native+Raster стенд

- Оригинальный PPTX `b9462878…c585`: `target/fix1443-evidence/pptx-final2/`.
  Автоматические группы, Previous между слайдами 8→7, быстрые Next/Previous/Next/Next
  с интервалами 75/125/50 мс, очереди=0, совпадающий итоговый номер слайда, Sync и Close.
  Автоматическая фаза получила UNKNOWN/LIMITED. Скриншоты сохранены; они не считаются
  универсальным pixel-sync PASS.
- Малый PDF: `target/fix1443-evidence/scene-pdf-final/`. Next=2, GoTo=3,
  rapid Next/Next/Previous→4, PDF→PPTX→PDF и Close PASS. Часы/таймер фактически видны на
  участвующем Agent; исключённый Agent сохранил фон; после включения он получил Timer.
- Оригинальный MP4 `16468555192050.mp4`, SHA-256
  `4eb963d5b820e37c05818e8ab8854a602b656c0ee4c2829e4d3435239adf8424`:
  Start/Seek/Pause/Resume/mute/Restart/Stop, static Stop preview, Start после Stop, повторный
  Restart/Stop и Close. `target/fix1443-evidence/video-pdf-final/`: итоговый runner **PASS**,
  `CLOSE close_ms=142`, `OK kind=Video closed=true`. Более ранний FAIL post-processing
  исправлен: Native COM profile требуется только для PPTX-прогонов.
- Оригинальный 494-страничный PDF `0d370fbf…a4172`: прямой запуск и Next/GoTo/rapid→4 PASS.
  Video→PDF также дал фактические кадры 2/3/4, `PDF_NAV presented=true agents=2` и Close.
  `PDF_NAV label=after_material_switch next_ms=1441 goto_ms=1757`.
- Отдельный PDF→PPTX на same-host стенде получил FAIL: у одного PowerPoint PID обнаружены два
  одинаковых `screenClass`, identity=`ambiguous_or_unconfirmed`, Agent phase=Failed. Это
  ограничение стенда/Native identity не выдаётся за PASS; оконная политика в пакете не менялась.

Close Preparing на оригинальном PPTX: `OK kind=PowerPoint close_during_open=true`; Close после
инжектированной Video Error: `stale_rejected=true reopen=true`, последующий Close=122 ms.
Image→PDF и возврат Image: `target/fix1443-evidence/image-pdf-audio-debug/`, **PASS**;
PDF подтвердил страницы 2/3/4. Предоставленный MP3 прошёл `AUDIO_ADD no_autoplay=true
decoder_progress=true stop=true`; shutdown не содержит `audio_release_unconfirmed` или
`playback_resources_unconfirmed`.

Application API: **40 scenarios PASS**. Tauri shell/executor PASS (`local_open=active`,
`local_close=idle`, runtime stopped). Agent stage: `wm_paint=confirmed`, `cursor_hidden=true`,
HWND released. WebView2 159.0.4402.55 проверен. Production frontend build PASS.

Физические устройства, слышимый звук, произвольная automatic phase и ручной Drop
из Explorer остаются отдельной приёмкой владельца.

## 3. Границы и дальнейшая приёмка

- Не заявляются pixel-identical animation, сложные WithPrevious/AfterPrevious phases, replay
  интерактивных actions, streaming или drift correction.
- Повторить на физическом Native Agent: быстрые серии 50–150 мс, Previous с четырьмя OnClick,
  отставание/опережение, Sync при pending и Close во время recovery.
- Проверить большой PDF кнопками, Left/Right и миниатюрой, включая PPTX→PDF→PPTX→PDF;
  сравнить номер, выделение и видимый кадр.
- Проверить MP4 Stop без остаточного звука, повторный Start, Сначала и Close во время
  Preparing/Error; затем открыть другой материал.
- Перетащить одиночные/множественные и смешанные файлы из Explorer в список, центр и Player;
  проверить отсутствие дублей/autoplay и обычное воспроизведение через существующий плеер.
- На Agent выполнить Фон→Часы→Таймер→Фон→PDF→Часы→Закрыть сцену; проверить cursor,
  reconnect и исключённые устройства.

## 4. Время и артефакты

Начало анализа: 2026-12-16T22:49:49+03:00. Первая правка runner/production кода:
2026-12-16T22:59:39+03:00; первый целевой Rust regression: 23:13:24. Реализация с адресной
диагностикой и повторными затронутыми проверками продолжалась до 2026-12-17T01:36+03:00.
Штатная Release-сборка `powershell -NoProfile -ExecutionPolicy Bypass -File
./scripts/build_release.ps1 -SkipTests`: **PASS**, общий wall time **281.017 s**, Rust release
**3 m 26 s**. Скрипт штатно выполнил `npm ci`, frontend production build и workspace checks.
Release EXE: `target/release/presentator.exe`, **109 752 320 bytes**, SHA-256
`c9bd01571a8ca6ecaae9e964a99c3700b4c8735bbbc54b586e17085b6fa5b268`.

Release smoke выполнен на этом EXE без Vite/dev server:

- Application API: **38 scenarios PASS**. Embedded frontend: `TAURI_FRONTEND_PROBE OK role=controller
  api=1 lifecycle=running`; executor и Agent stage PASS, `cursor_hidden=true`.
- `pptx-release/result.json`: **PASS**. Previous 8→7 absolute, rapid intervals 75/125/50 ms,
  итоговый слайд 2 и queues=0. Sync: Native UNKNOWN при отсутствии mapping, Raster already_healthy.
  `CLOSE close_ms=141`, A→B→A PASS.
- `video-pdf-release/result.json`: **PASS**. Stop/static preview/Start/Restart, большой PDF
  `next_ms=273`, `goto_ms=435`, rapid→4 и повторный Close=142 ms.
- `scene-pdf-release/result.json`: **PASS**. PDF initial/after PPT return, Clock/Timer/Background,
  exclusion, material priority, CloseScene и terminal OK.
- Release Close Preparing: `OK kind=PowerPoint close_during_open=true`; Close после Video Error:
  stale callback rejected, новый generation Active, последующий Close=172 ms.
- Основная серия smoke: **148.140 s**, Close Preparing/Error: **12.738 s**. Во всех трёх runner
  shutdown отсутствуют `OOXML player operations`, `playback_resources_unconfirmed` и
  `audio_release_unconfirmed`; только известный отдельный `material_save_failed`.

Итоговый HEAD, diff и SHA-256 review ZIP фиксируются во внешнем manifest
`review_packages/fix1443_review/` после коммита и упаковки.
