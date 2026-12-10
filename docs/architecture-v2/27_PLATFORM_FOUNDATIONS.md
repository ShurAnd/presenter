# 27. Пакет №8.1 — Storage, Diagnostics, Credentials и Vinteo

Статус: **технически завершён; ожидается внешнее ревью**. Это структурное
выделение реально используемых базовых библиотек без запланированных функциональных
изменений. Пакет №8.2, перенос Fleet/Application целиком, Tauri/React, production
OOXML и исправление анимаций не начинались.

- Ветка: `v3.2`.
- Исходный HEAD: `7cc11f5e643af82b182012062b8e324770a95678`.
- Исходный HEAD рабочего кода пакета №7:
  `749f59b842d77ebe7863797c8736577106ec6135`.
- Итоговый HEAD кода: `6c187b8aa78840b612c05c3302497d04c0e2dbbe`.
- Приложение 3.2.0, Fleet Protocol 4, `.fleet` 2 и `.presentatorpack` 1 сохранены.
- Известное отставание визуальной фазы анимации при быстрых Next остаётся в №13.

## 1. Контрольные коммиты

1. `17d509887734c284847eacd6677915c230953a08` — Clock contract и SystemClock;
2. `f70136a888b5a7f1b1a281e9b0399d15aec72e1a` — Storage и Windows FileLock;
3. `b8a788627c30bcea0cd84765f8d9c4c20be288cc` — Diagnostics и logging injection;
4. `a3a26e7b14eaa9c936222cc4016e3012bf495f07` — SecretProtector и общий DPAPI;
5. `76b4cbcf9e2d5e8f8273e077764a49e4193ab875` — Vinteo transport/models/worker;
6. `6c187b8aa78840b612c05c3302497d04c0e2dbbe` — Debug-only spawn re-export.

После каждой контрольной точки выполнялся `cargo check`; для Storage, Diagnostics,
DPAPI и Vinteo также выполнялся `--workspace --all-targets`. Один промежуточный
all-targets прогон Vinteo остановился на отсутствующем test-only import `VinteoApi`;
import исправлен без изменения worker, повторный прогон PASS. Это не probe FAIL.

## 2. Workspace и production dependency graph

Workspace содержит семь members: корневой binary package и шесть libraries.
Новые реально используемые crates — Storage, Diagnostics, Vinteo и компактный
platform adapter. Пустых crates нет.

```text
crates/
  presentator-core/               # Material/AppMode/Timer + LocalTime/Clock/SecretProtector
  presentator-pptx/               # прежний независимый PPTX analysis
  presentator-storage/            # Config/SavedServer, ProfilePaths, names, atomic write
  presentator-diagnostics/        # единственный journal + jlog!
  presentator-vinteo/             # client/protocol/wire/worker/models/config DTO
  presentator-platform-windows/   # GetLocalTime, named mutex, config lock, DPAPI
src/
  application/vinteo.rs           # прежний авторитетный VinteoService
  storage/                        # desktop profile state, preview temp, thin re-exports
  diagnostics/                    # health + journal re-export
  vinteo/                         # GUI form/state, desktop settings path, tests, re-exports
```

```text
presentator-core ────────────────┐
                                 ├──→ presentator-diagnostics ──┐
                                 ├──→ presentator-platform-windows ─┤
presentator-storage ─────────────┘                                ├──→ presentator-vinteo
                                                                 │
presentator-pptx ────────────────────────────────────────────────┤
                                                                 ↓
                                               presentator (desktop binary, один EXE)
```

Точнее по собственным directed edges:

```text
presentator-diagnostics      → presentator-core
presentator-platform-windows → presentator-core
presentator-vinteo           → presentator-diagnostics + presentator-platform-windows
                             + presentator-storage
presentator-pptx             → presentator-core
presentator                  → все шесть libraries
```

Циклических Cargo dependencies нет. `presentator-storage` не зависит от Fleet,
Vinteo, Diagnostics, GUI или desktop package. Нейтральные crates не импортируют
`windows::Win32`; Win32 локализован в `presentator-platform-windows`.

## 3. A — Clock contract

`presentator-core::LocalTime` сохраняет год, месяц, день, часы, минуты, секунды,
миллисекунды и день недели. `Clock` — единый port локального времени, передаваемый
composition. `presentator-platform-windows::SystemClock` реализует его через прежний
Win32 `GetLocalTime`, включая локальный часовой пояс Windows.

- GUI часов вызывает тот же platform adapter через `ui::common::screen::local_time`.
- Diagnostics получает `Arc<dyn Clock>` при инициализации.
- Application/Vinteo `now_text` использует тот же `local_time()` adapter.
- Instant-based Timer в `presentator-core` не изменён и не связан с wall clock.
- Не-Windows fallback сохранён только для сборки/отладки: он возвращает UTC и не
  претендует на локальный часовой пояс. Android clock adapter не реализован.

Win32 `GetLocalTime` удалён из `ui/common/screen.rs`; второй источник времени для
журнала или Vinteo не создан.

## 4. B — Storage и file safety

`presentator-storage` содержит единственные реализации:

- `Config`, `SavedServer`, defaults, serde names, null-as-empty и Classic alias;
- `ProfilePaths`, `paths_for`, `CliOptions` и разбор существующих profile/lab args;
- проверку имён, case collision и lab profile naming;
- `tmp_path` и запись через временный файл + rename + cleanup при ошибке;
- `CONFIG_FILE` без изменения имени пользовательского файла.

Desktop composition по-прежнему владеет `base_root`, `app_dir`, `config_path`,
`ProfileState`, выбором активного профиля и bootstrap decisions. Интеграционные тесты
профилей, использующие Fleet и Diagnostics, остались в desktop test module; циклических
dev-dependencies не появилось. Preview temp/reparse cleanup остаётся desktop/platform
policy и не был механически смешан с нейтральным `tmp_path`.

### FileLock

Прежняя Windows-реализация перенесена в
`presentator-platform-windows::file_lock::FileLock`; desktop path сохранён тонким
re-export. Не введена замена на lockfile ради кроссплатформенности.

Сохранены:

- canonicalize/lowercase normalization и имена `Local\PresentatorLock-<hash>`;
- named mutex, межпроцессная изоляция и RAII;
- `WAIT_OBJECT_0`, `WAIT_ABANDONED`, `WAIT_TIMEOUT`;
- ограниченное ожидание, `ReleaseMutex` и `CloseHandle`;
- прежний не-Windows fallback и его ограничения;
- тесты named mutex, включая cross-process/crash scenario, в platform crate.

Отдельный Vinteo read-modify-write `ConfigFileLock` также вынесен в platform adapter.
Он сохраняет PID ownership, `OpenProcess`, ограниченные 500 мс ожидание/10 мс poll,
запрет удаления активной блокировки и консервативный не-Windows fallback. Это другой
существующий контракт, а не объединение двух механизмов с разной семантикой.

Atomic write продолжает писать рядом `json.<pid>.tmp`, удалять временный файл при
ошибке rename и не менять пользовательские настройки самим переносом. Reparse/preview
hard-link и cache publication policy не ослаблены.

## 5. C — Diagnostics и изоляция журналов

`presentator-diagnostics::journal` — единственный журнал и единственный файловый sink.
Composition вызывает:

```text
journal::init(path_for(profile data_dir), Arc<SystemClock>, app version)
```

При ошибке profile init destination явно задаётся как `base_root`; при обычном запуске —
как каталог выбранного профиля. Журнал больше не читает `storage::profile::data_dir()`
и не импортирует UI clock.

Сохранены `presentator.log`, `presentator.old.log`, PID, локальное время с
миллисекундами, формат CRLF-строки, ротация после 2 МиБ, panic hook, стартовое и
существующие сообщения, повторное открытие после ошибки записи и best-effort ошибки без
прерывания показа. Инициализация выполняется до watchdog routes, чтобы ранние сообщения
не потерялись.

`jlog!` перенесён в библиотеку; `$crate::journal::write` указывает на неё, а не на
desktop module. Desktop использует тот же macro через re-export.

P0 test contract не зависит от `cfg(test)` desktop crate. До явной инициализации
`path()` возвращает только `%TEMP%/presentator-tests/presentator-<pid>.log`, а `write`
не открывает файл. Production инициализирует destination до любого журналируемого
route. Таким образом dependency tests не могут начать писать в пользовательский журнал
из-за отсутствия своего `cfg(test)`.

OS health sampler и визуальные health panels остались в desktop/platform/UI.

## 6. D — SecretProtector и DPAPI

`presentator-core::SecretProtector` задаёт нейтральные `protect`/`unprotect`.
`DpapiSecretProtector` и совместимые free functions реализованы один раз в
`presentator-platform-windows`.

Сохранены User-scope `CryptProtectData`/`CryptUnprotectData`,
`CRYPTPROTECT_UI_FORBIDDEN`, `LocalFree`, Base64 STANDARD, удаление whitespace из
существующих blobs и текущий формат credentials. Старые blobs читаются без миграции.
На не-Windows возвращаются прежние явные ошибки; plaintext fallback отсутствует.
Android Keystore и Linux Secret Service не реализованы.

Fleet trust/TLS/config/enrollment/agent/lab и Fleet UI используют общий platform
protector напрямую. `Fleet → vinteo::credentials` устранено во всех production и test
paths. Vinteo использует тот же protector через тонкий compatibility re-export.
Секреты не добавлены в snapshots, Debug, журналы или диагностические результаты.

## 7. E — Vinteo boundaries и lifecycle

`presentator-vinteo` содержит единственные реализации client, protocol, wire, worker,
models, config DTO/persistence, `VinteoRequest`, `VinteoEvent`, `VinteoHandle`,
`VinteoWhat`, spawn/start/start_diagnostic.

- `VinteoService` остаётся в `src/application/vinteo.rs` и остаётся единственным
  прикладным владельцем lifecycle, generation, unresolved operations и shutdown.
- `VinteoState`/form остаются legacy GUI; Application Runtime не перенесён.
- Availability/AuthState/CallState colors реализованы extension trait только в
  `ui/common/vinteo.rs`; labels и доменные состояния сохранены.
- Desktop adapter передаёт `vinteo_settings.json` path; config crate использует
  Storage atomic write и platform ConfigFileLock.
- HTTP endpoints, TLS/native-tls, authentication, redirects, timeouts и reconnect
  не переписаны.
- Call/HangUp/Reconcile/Acknowledge, origin-aware unresolved, generation checks,
  cancellation, bounded channels и shutdown algorithm сохранены.
- Неоднозначный POST автоматически не повторяется. Disconnect/shutdown не завершают
  физический разговор. Controller-only guard остаётся в Application.
- MockApi и HTTP tests перенесены в crate. Mock компилируется только для tests или
  `debug_assertions`; обычный Release production workflow его не содержит.
- Desktop integration tests Vinteo сохранены и подключены через совместимые re-exports.

## 8. Dependencies, GUI и OS gates

Полные фактические деревья сохранены в review `verification/tree-{storage,diagnostics,
platform-windows,vinteo}.txt`; `tree-core.txt` и `tree-pptx.txt` также приложены.

| Crate | Прямые dependencies | Транзитивные dependencies / OS | GUI direct/transitive |
|---|---|---|---|
| Storage | `serde` | serde core/derive support; Windows packages нет | 0 / 0 |
| Diagnostics | `presentator-core` | core + serde support; Windows packages нет | 0 / 0 |
| Platform Windows | `presentator-core`, `base64`, `windows` только `cfg(windows)` | serde support, windows core/targets family | 0 / 0 |
| Vinteo | Diagnostics, Platform Windows, Storage, `reqwest`, `serde`, `serde_json` | core, platform adapter и windows family; reqwest native-tls/Schannel, Tokio и прежнее HTTP tree | 0 / 0 |

Platform Windows использует только Win32 features `Win32_Foundation`,
`Win32_System_SystemInformation`, `Win32_System_Threading` и
`Win32_Security_Cryptography`. Clock, FileLock, DPAPI и process check имеют
`cfg(windows)`/`cfg(not(windows))`. Vinteo не объявляет собственных OS features;
Mock gate — `any(test, debug_assertions)`. Прежний desktop
`stage761-test-driver` сохранён.

Установлен только Rust target `x86_64-pc-windows-msvc`. Доступного не-Windows target
нет, поэтому cargo check нейтральных библиотек для Linux/Android — **PENDING**.
Отсутствие прямых Windows imports не выдаётся за доказанную Android сборку. Сборка
всего desktop package для Linux/Android не требовалась и не выполнялась.

## 9. Проверки и Release

Все финальные результаты относятся к коду `6c187b8`. Baseline до изменений:
`cargo check` PASS и Debug application probe PASS, Vinteo 20/20.

| Проверка | Результат |
|---|---|
| `cargo metadata --no-deps --format-version 1` | PASS, 7 members |
| `cargo check --locked` | PASS |
| `cargo check --locked --workspace` | PASS |
| `cargo check --locked --workspace --all-targets` | PASS |
| `cargo check --locked --workspace --all-targets --features presentator/stage761-test-driver` | PASS |
| Отдельные `cargo check --locked -p <new crate> --all-targets` | PASS для всех четырёх |
| `cargo tree -p <new crate>` | PASS, деревья сохранены |
| Два последовательных Debug application probe | **PASS / PASS**, Vinteo 20/20 |
| `scripts/build_release.ps1 -SkipTests` | PASS |
| Release application probe | PASS |
| `python scripts/scan_ui_symbols.py` | PASS |
| `git diff --check` | PASS |
| Не-Windows target check | **PENDING**, target не установлен |

Первый финальный Debug probe:

```text
APPLICATION_PROBE OK instance=117764135238631425 revision=426 commands=255 deadlines=1080 snapshots=426 cancelled=256 state_removed=true vinteo_checked=20 vinteo_scenarios=20 vinteo_pending=none vinteo_hardware=PENDING scene_checked=24 scene_scenarios=26 scene_pending=13_pending_close,14_rejected_close scene_errors=2 scene_locally_closed=0 scene_unconfirmed=2
```

Второй финальный Debug probe:

```text
APPLICATION_PROBE OK instance=117764137346334721 revision=425 commands=255 deadlines=1070 snapshots=425 cancelled=256 state_removed=true vinteo_checked=20 vinteo_scenarios=20 vinteo_pending=none vinteo_hardware=PENDING scene_checked=24 scene_scenarios=26 scene_pending=13_pending_close,14_rejected_close scene_errors=2 scene_locally_closed=0 scene_unconfirmed=2
```

Release probe:

```text
APPLICATION_PROBE OK instance=117764149025308673 revision=267 commands=194 deadlines=436 snapshots=267 cancelled=0 state_removed=true vinteo_checked=0 vinteo_scenarios=0 vinteo_pending=none vinteo_hardware=PENDING scene_checked=0 scene_scenarios=0 scene_pending=none scene_errors=9 scene_locally_closed=0 scene_unconfirmed=0
```

Повтор FAIL Vinteo 20 из пакета №6 не возник. Probe не ослаблялся; Vinteo hardware и
прежние Scene PENDING сохранены. Разный Debug/Release диагностический набор является
существующим поведением probe.

Release EXE:

```text
path=D:\rust_projects\presenter\target\release\presentator.exe
size=84321792 bytes
sha256=DCA0E234943268EEA048D3E3543BC3103D084CB8417D98B16F1CF7EF5AADDBB5
```

Один EXE, прежний path, assets/resources, embedded PDFium/libmpv, Release profile,
CLI, Controller/Agent, Classic alias и `--lab-agents` сохранены. Физическая приёмка
не проводилась.

Не запускались по ограничению задания: `cargo test`, `cargo test --list`, частичные
tests, Clippy, cargo audit, Fleet Lab и Vinteo smoke. `cargo update` не выполнялся.

## 10. Метрики относительно 7cc11f5

Методика совпадает с №6–7: Git blob `.rs` в `src` + `crates`, строки по LF;
test-only — `tests`, `flow_tests`, `regression_tests`, `test_support`,
`*_tests.rs`, `tests.rs`, `regression_tests.rs`; inline `#[cfg(test)]` остаётся в
production файлах. Сравнение выполнено строго с исходным HEAD.

| Метрика | 7cc11f5 | 6c187b8 | Изменение |
|---|---:|---:|---:|
| Workspace members | 3 | 7 | +4 |
| Реально выделенных library crates | 2 | 6 | +4 |
| Rust-файлов | 211 | 224 | +13 |
| Production/test-only файлов | 130 / 81 | 143 / 81 | +13 / 0 |
| Production Rust lines | 124 894 | 125 044 | +150 |
| Test-only Rust lines | 30 764 | 30 768 | +4 |
| Всего Rust lines | 155 658 | 155 812 | +154 |
| Временные re-export statements | 5 | 22 | +17 |
| Cargo.lock | baseline | +39 / −1 строк | собственные packages/edges |
| Изменённые сторонние versions/features | — | 0 | `cargo update` не выполнялся |
| Изменённые существующие публичные контракты | — | 0 | новые public library surfaces добавлены |

Новые crates по той же методике:

| Crate | Rust files | Rust lines | Rust bytes |
|---|---:|---:|---:|
| Storage | 3 | 380 | 17 714 |
| Diagnostics | 2 | 107 | 4 260 |
| Platform Windows | 5 | 517 | 21 120 |
| Vinteo | 9 | 4 209 | 186 320 |
| **Итого** | **19** | **5 213** | **229 414** |

Устранено семь нежелательных production compile-time направлений:
Diagnostics → Storage profile; Diagnostics → UI clock; Vinteo models → UI colors;
Application/Vinteo → UI clock; Fleet → Vinteo credentials; Storage config → desktop
glob; независимая часть Storage profile → desktop paths. Storage ↔ Diagnostics как
цикл новых crates отсутствует; прежний test-only контакт оставлен только в desktop
integration tests. Vinteo config больше не обращается к desktop App.

Прирост строк состоит из manifests/library contracts, adapters/re-exports и явного
logging composition. Четыре test-only строки — безопасный `VinteoHandle::from_parts`
вместо доступа к приватным полям dependency crate. Функциональные изменения не
потребовались. Существующие serde/wire/CLI/application/data contracts и тестовые
сценарии сохранены.

## 11. Оставшиеся ограничения

- Не-Windows compile check PENDING; Android/Linux adapters не реализованы.
- Физическая приёмка COM/WSS/GPU, окон, мониторов/DPI, двух Agent и Vinteo не
  повторялась; результаты №5 не выдаются за новую проверку №8.1.
- Preview temp/reparse safety и основная Windows platform масса остаются в desktop;
  новый platform crate не претендует на перенос COM/HWND/MF runtime.
- Fleet по-прежнему использует desktop profile state и прямые Windows capabilities;
  это сознательно оставлено для №8.2, а не скрыто под утверждением независимости.
- Известное отставание анимационной фазы при быстрых Next не исправлялось.

## 12. Handoff для пакета №8.2

Следующий пакет не начат. Предлагаемая карта, а не выполненная работа:

| Область | Текущая связь | Следующее разделение без изменения форматов |
|---|---|---|
| `fleet/recovery.rs` | Saved DTO + ActiveShowStore используют Fleet `FileMeta`, Application `LOCAL_TARGET`, desktop `data_dir`, FileLock | Вынести neutral recovery DTO/store; сохранить serde/version/limits/debounce; mapping `FileMeta` и participant kind делать в Fleet/Application |
| `application/recovery.rs` | Использует `ActiveShowStore`, `LoadOutcome`, `SavedActiveShow` из Fleet | Направить Application → neutral recovery contract; не создавать второго recovery owner |
| Fleet config/trust/TLS/enrollment | Используют Storage atomic write, platform FileLock/DPAPI, `profile::data_dir/is_active` | Composition передаёт paths и `SecretProtector`; neutral Fleet не должен выбирать desktop profile |
| Fleet agent/lab | Windows registry/display/process и desktop lab profile state | Оставить OS calls в adapters; Protocol 4, cache, SHA-256, resume и lab CLI не менять |
| `fleet/mod.rs` | Смешивает shared DTO/runtime и legacy UI state | До Fleet crate отделить Protocol/transport/cache от GUI projection, не создавая параллельный SyncService |
| Storage preview/file safety | Preview temp/reparse cleanup остаётся desktop | Ввести только необходимые FileSafety ports; не объединять atomic rename, preview hard-link и cache publish |
| Platform capabilities | Выделены только clock, locks, config process check, DPAPI | Window/Monitor/Process/Health/COM/MF переносить отдельными доказанными slices, не расширяя crate одним массовым перемещением |

Рекомендуемый порядок №8.2: neutral recovery DTO/store → явные profile/secret/path
ports → Fleet dependency inventory по production modules → только после зелёных
boundaries обсуждать Fleet crate. Не переносить Application Runtime и не менять
Protocol 4, `.fleet` 2, pack 1, recovery/cache/event formats или DPAPI blobs.

## 13. Артефакты и остановка

Review-комплект: `review_packages/Presentator_platform_foundations_20261211_003519.zip`.
Он содержит полный Git diff от `7cc11f5`, изменённые исходники/документы, manifests/
lock, metadata, dependency trees, checks/probe logs и metrics. EXE, `target`,
node_modules, секреты, пользовательские материалы и unchanged vendored OOXML не
включаются. Фактические SHA-256 ZIP/diff вычисляются после формирования артефактов и
указываются в итоговом отчёте и `.sha256` sidecar files.

Пакет остановлен для внешнего ревью. Push, merge и tag не выполнялись.
