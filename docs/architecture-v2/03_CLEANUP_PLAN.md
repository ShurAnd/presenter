# 03. Мёртвый код, дубли и план очистки

## 1. Правила доказательства

Текстовый поиск использовался как индекс, но не как единственное доказательство.
Учитывались вызовы из тестов, `cfg`, serde, FFI, COM, callbacks и режимы запуска.
`pub` внутри одного binary crate не делает функцию внешним API, но и не доказывает
неиспользуемость. Всего найдено **107 явных `#[allow(dead_code)]`** в 33 файлах
и один `cfg_attr(... allow(dead_code))`; это очередь проверки, не 107 кандидатов
на удаление.

Ничего не удалено. `SAFE_DELETE` ниже означает достаточные статические доказательства
для отдельного будущего коммита с проверками, а не разрешение удалить сейчас.

## 2. Кандидаты на удаление

| Категория | Файл / диапазон | Причина и подтверждение | Скрытые зависимости | Действие, риск, пакет |
|---|---|---|---|---|
| SAFE_DELETE | `src/ui_net.rs:1-133`, `main.rs:47-48` | `network_panel` не вызывается из production; единственный модуль помечен dead_code. Вкладка «Сеть» и старый транспорт не должны возвращаться | Метод вызывает живые helpers `network.rs`; удалять только UI, не их автоматически | Удалить module + файл после переноса/удаления связанных тестов; низкий риск; №3 |
| SAFE_DELETE | 35 `.presentator-preview-*` в `tests/fixtures` | Игнорируемые снимки старого размещения; текущий root задаёт `preview_temp.rs:47-66`; размеры показывают дубли fixtures | Не удалять одноимённые пользовательские файлы вне точного списка; сначала сравнить SHA с оригиналом | Удалить точные пути; низкий риск при списке; №3 |
| SAFE_DELETE | `target` и `review_packages` как локальные artifacts | Не отслеживаются, не исходники; 42,10 ГБ и 34,65 МБ соответственно | Могут быть нужны текущему владельцу для истории/отладки; не включать в Git | Только отдельным локальным решением, не документационным коммитом; №3 |
| DEFER_DELETE | `src/ui.rs:458-508`, `572-621`, `1666-1695`: `alarm_bar`, `health_window`, `reserve_window`, `version_bar` | Production update их не вызывает; найденные вызовы — тесты и внутри этих же старых окон | `commands_flow_tests` проверяет no-panic; `network.rs` использует часть логики | Удалить со старыми сетевыми окнами после разбора тестов; низкий/средний; №3–4 |
| DEFER_DELETE | `src/net.rs`, `network.rs`, `net_loopback_tests.rs`, `src/tests.rs` | Старый WebSocket server/client/upload отключён от запуска (`README.md:49-52`), но типы `Cmd`, `StateMsg`, handles всё ещё используются Classic и тестами | Нельзя удалять файл целиком: общие DTO и локальная маршрутизация зависят от него | Сначала вынести нейтральные DTO, затем удалить transport по решению о legacy; высокий риск; №3–6 |
| DEFER_DELETE | Поля `Config::{ip,port,password,servers,reserve,mirror}` и старый `Net.autostart` (`config.rs:8-26`, `main.rs:926`) | Нужны отключённой сети/её тестам, но не Fleet | Формат конфигурации и совместимость; serde читает старые файлы | Не ломать чтение; удалить runtime использование после migration/compatibility decision; средний; №3–8 |
| DEFER_DELETE | A-код операторского PowerPoint из документа 01 | Подлежит замене OOXML, но всё ещё является текущим runtime | Нельзя затронуть Native Agent, Classic, preview export, Raster | Удалить только после полного функционального паритета и приёмки OOXML; высокий; №17 |
| DEFER_DELETE | Тесты старого operator HWND/visibility/correction | Проверяют заменяемую реализацию | Некоторые покрывают универсальные generation/close/animation правила | Сначала REWRITE уникальных контрактов, затем удалить остальные; средний; №13–17 |
| DEFER_DELETE | `stage761-test-driver` (`main.rs:42-43`, `stage761_test_driver.rs`) | Единственный старый feature flag; аварийный test driver, не production path | Используется сценариями 7.6; не доказано, что внешние скрипты не вызывают его | Перенести в integration harness, потом убрать feature; средний; №4 |
| INVESTIGATE | `watchdog::set_autostart` (`watchdog.rs:187`), часть `registry.rs` | Текущий UI не вызывает; watchdog CLI и migration всё ещё активны (`main.rs:183-202`) | HKCU Run, реестр PowerPoint в agent diagnostics, native tests | Не удалять watchdog целиком; решить будущий автозапуск отдельно; средний; №3 |
| INVESTIGATE | `Preview*` поля/методы с dead_code (`preview.rs`, особенно `32-175`, `906-1404`) | Комментарии ссылаются на будущие/тестовые использования разных эпох | LRU, Raster, offline export, тесты и поздние callbacks | Составить symbol-level call graph при разделении preview; средний; №3–6 |
| INVESTIGATE | 12 `allow(dead_code)` в `show_coordinator.rs` | Большинство — публичные входы, используемые тестами или сохранённые для Native API | Нельзя судить по одному модулю: `ui_fleet`, recovery и тесты вызывают API | Оставить до стабилизации Application API; низкий риск ожидания; №5–9 |
| INVESTIGATE | Wrapper `controller::start` (`fleet/controller.rs:727-736`) | Production использует `start_with_sync`; wrapper вызывают тесты | Удобен integration tests; не функциональный дубль | Объединить вызовы или оставить явный test helper; низкий; №4 |
| KEEP | `FleetConfig` legacy `secret_blob` (`fleet/config.rs:28-29`, `81-82`) | Не используется для авторизации, но читается/сохраняется для старых конфигураций | Совместимость данных и миграция доверия | Не удалять как «мёртвое поле» без миграции формата; №8 |
| KEEP | `fleet::{backup_file,restore_file,remove_file_if_exists}` (`fleet/mod.rs:351-379`) | Используются атомарной сменой identity в `ui_fleet.rs:4824-4873` | Безопасность доверия | Сохранить и перенести в storage/security; не дубль |
| KEEP | `ProfilePaths`, lab API, public runtime wrappers | Используются CLI/lab/тестами или нужны для совместимости | Несколько режимов запуска | Не удалять ради warning cleanup |

## 3. Дубли и избыточные слои

| Категория | Места | Что именно совпадает / почему не тривиально | Предлагаемое действие и пакет |
|---|---|---|---|
| CONSOLIDATE | `vinteo/credentials.rs:56-94` и crate `base64`, уже используемый в `fleet/config.rs:139-141` | Ручные b64/unb64 повторяют стандартный кодек; ошибки padding должны сохраниться | Один base64, regression на DPAPI; низкий/средний; №3 |
| CONSOLIDATE | `net::safe_name` (`net.rs:464`), использование в `fleet/transfer.rs:176`, отдельный boolean `safe_name` в `fleet/offline.rs:282` | Sanitizer и validator имеют разные контракты; общий код в старой сети создаёт ложную зависимость | Перенести явные `sanitize_file_name` и `validate_pack_name` в core/storage, не смешивать их семантику; №3–6 |
| CONSOLIDATE | `config::write_atomic` (`config.rs:146`), `trust::save_locked` (`fleet/trust.rs:590`), `recovery::ActiveShowStore`, cache index (`transfer.rs:940`) | Все пишут JSON, но отличаются lock, coalesce, critical flush и ownership | Общий низкоуровневый atomic writer; политику locks/coalesce не скрывать в нём; №6–8 |
| CONSOLIDATE | `render::load_image`, `net::decode_image`, `background::decode`, `preview::decode_preview_image`, `agent_raster::decode_slide` | Повторяются decode/RGBA conversion, но limits, animated frames, SHA и pin различаются | Общий bounded decode primitive; runtime lifecycle оставить отдельным; №6/15 |
| CONSOLIDATE | `preview::fit_size` (`preview.rs:706`), `operator_runtime::fit_operator_size` (`4824`), UI `fit_rect` (`ui_operator.rs:358`) | Независимые вычисления aspect fit с разными units | Один numeric helper в core; egui Rect остаётся UI; №5/11 |
| CONSOLIDATE | `render::Renderer`, `pdf_preview::PdfPreview`, `agent_pdf::PdfRuntime` | Повторяются open/render/close и engine selection, но разные подтверждения показа и очереди | Общий PDF render adapter, не единый комбайн состояния; №6/15 |
| CONSOLIDATE | `Cmd` (`net.rs:24`), `PresentationCommand` (`fleet/protocol.rs:825`), `FleetCommand` (`1079`) | Три разных назначения: Classic UI, wire protocol, device admin | Ввести нейтральный AppCommand и mapping; **не объединять wire форматы**; №5/9 |
| CONSOLIDATE | `ShowCoordinator::start/start_with_mode/start_with_modes` (`show_coordinator.rs:2007-2043`) | Два удобных wrapper вокруг основного метода, много тестовых вызовов | Оставить один основной API и явные constructors в тестах; №5 |
| CONSOLIDATE | `fleet::config::{load,save}`, `FleetState::save`, `save_to/save_section` | Часть wrapper нужна тестам, часть выполняет разные секционные/secret правила | Маленький ConfigRepository; не упрощать секционные правила; №5–8 |
| CONSOLIDATE | Повторные test helpers в `show_coordinator.rs:7396-7490`, `ui_operator.rs:5139-5350`, `fleet/tests.rs` | Одинаковые FileMeta, ParticipantSeed, status и group builders | Общие `test-support` builders только под cfg/test или в test crate; №4 |
| KEEP | Старый `net` и Fleet `sync` | Оба передают файлы, но разные доверие, wire и совместимость | Не сливать протоколы; старый удалить только как legacy |
| KEEP | `preview` hard-link publish и `config` rename | Разные требования безопасности файлов; hard-link fallback намеренно запрещён | Не сводить к одному `rename`; сохранить специальные реализации |

## 4. Подавления, пометки и устаревшие комментарии

- 107 `dead_code` и 28 `clippy::too_many_arguments`/`large_enum_variant` показывают
  области для разбиения, но не являются доказательством дефекта или мёртвости.
- Поиск `TODO`, `FIXME`, `HACK`, `XXX`, `todo!`, `unimplemented!` не выявил таких
  рабочих маркеров. Больших закомментированных блоков кода выбранный поиск не нашёл.
- `agent_video.rs:58-119` содержит исторические комментарии «сетевой адаптер
  появится в 6.4.2», хотя сетевой адаптер уже подключён. Это устаревшее описание,
  а не основание удалить код.
- `ui_fleet_agent.rs:1-2` говорит «без видео», хотя `AgentShow` уже содержит
  `VideoRuntime`. Зафиксировано как документационный дефект; исправляется при
  переносе модуля, не в исследовательском пакете.
- `README.md:13-18` и часть старого индекса описывают удалённое видео/анимации как
  нереализованные, вопреки текущему `FIX 6.6.4`. При следующем общем обновлении
  документации сверять с `PROJECT.md`, не копировать устаревшие ограничения в v2.

## 5. Скрипты и ресурсы

- **KEEP:** `build_release.ps1`, `prepare_pdfium.ps1`, `start_fleet_lab.ps1`,
  актуальные Fleet/Raster/preview scripts, `scan_ui_symbols.py` на время egui.
- **INVESTIGATE:** `verify_stage13.ps1`…`verify_stage17.ps1`, coverage stage13–17,
  `stage13_process.ps1`: они связаны со старыми этапами, но могут быть единственными
  runners нативных регрессий. Сначала сопоставить с тестами и перенести полезное в
  единый runner; произвольно не удалять.
- **INVESTIGATE:** корневые `collect_rust_project.ps1`, `Export-Project.ps1`,
  `prepare_for_ai.py`, `prepare_presentator_work.ps1` и review scripts: внешнее
  использование не видно из Git-ссылок.
- **KEEP:** четыре файла `assets` используются приложением/build или генерацией
  иконки. Неиспользуемый бинарный ресурс не доказан.
- **KEEP:** `vendor/libmpv/libmpv-2.zip` и PDFium packaging нужны одно-EXE сборке;
  их размер не является техническим долгом исходного кода.

## 6. Безопасная последовательность очистки

1. №3: удалить только точно доказанный неиспользуемый UI и перечисленные artifacts;
   не трогать общие DTO/форматы.
2. №4: переместить уникальные тестовые контракты и общие builders; только после этого
   рассматривать более глубокие `dead_code`.
3. №5–9: удалять обёртки одновременно с появлением независимого API, сохраняя
   compatibility tests.
4. №17: удалить A-код и его специфические тесты после OOXML acceptance; B/C/D
   предварительно извлечены и продолжают проходить отдельно.
5. Каждый cleanup commit содержит доказательство ссылок, целевые проверки и список
   намеренно сохранённых скрытых зависимостей. Массовое удаление по `dead_code`
   или по названию `stage` запрещено.
