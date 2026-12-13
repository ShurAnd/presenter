# Presentator

Presentator — Windows-приложение для показа PowerPoint, PDF, изображений, видео
и локального аудио. Controller объединяет рабочее место оператора, Vinteo и
управление парком Agent. Agent получает материалы по защищённому Fleet WSS/TLS
и показывает их из проверенного локального кэша.

- **Версия:** 3.2.0, ветка `v3.2`.
- **Платформа:** Windows 10/11 x64.
- **Развертывание:** один `presentator.exe`, без установки и Python.
- **Удалённые материалы:** Native/Raster PowerPoint, PDF, изображения и видео;
  удалённое аудио не реализовано.
- **Форматы совместимости:** Fleet Protocol 4, `.fleet` 2, `.presentatorpack` 1.

## Запуск

```text
presentator.exe                         # Controller
presentator.exe --mode controller
presentator.exe --mode agent            # управляемое устройство
presentator.exe --mode classic          # совместимый alias Controller
presentator.exe --add file.pdf          # добавить файл в локальный список
presentator.exe --profile work          # изолированный профиль
```

Controller и Agent можно переключать в работающем приложении после подтверждения
освобождения активных ресурсов. `--lab` включает локальный стенд; параметры
приведены в `src/profile.rs` и `docs/testing/FLEET_LAB.md`.

Старые `--server`, `--connect`, `--net` и `--watchdog --server` не запускают
прежнюю сеть. Удалённые устройства подключаются только как Fleet Agent.

## Сборка

В полном репозитории на Windows x64:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build_release.ps1
```

Результат: `target\release\presentator.exe`. Скрипт подготавливает PDFium и
встраивает PDFium/libmpv в EXE. Если `vendor\pdfium\pdfium.dll` уже подготовлен,
возможен обычный `cargo build --release`.

На согласованной контрольной точке разработки используется:

```powershell
cargo check --all-targets
git diff --check
```

Полный `cargo test`, Clippy, audit и Release не запускаются без отдельного
разрешения владельца. Правила и допустимые целевые проверки описаны в
[`AGENTS.md`](AGENTS.md). Автоматические проверки не заменяют физическую приёмку
PowerPoint, Vinteo, мониторов и Agent.

## Основные возможности

- единый встроенный проигрыватель PDF/Image/Video и удалённый показ на Agent;
- одна управляемая группа Agent с фактическими позициями;
- Native-анимации, встроенные медиа, Native/Raster по устройству;
- Next/Previous/GoTo, групповой видеопульт и Seek;
- Restore, Chairman Lock, Force Finish и Selective Sync;
- SHA-256 кэш, докачка, офлайн-пакеты и recovery;
- фон, таймер, часы и выбор монитора Agent; встроенный OOXML PPTX и Legacy diagnostics;
- ВКС Vinteo ГТ2-1080, включая DPAPI-хранение пароля.

Актуальные ограничения: [`PROJECT.md`](PROJECT.md). Открытый долг:
[`docs/backlog.md`](docs/backlog.md).

## Architecture v2

Пакет №12 интегрировал проверенный OOXML Player в production центральную область
Tauri. `.pptx/.ppsx` открываются без отдельного operator PowerPoint SlideShow; Agent
Native/Raster и COM export сохранены. Архитектура и ограничения:
[`docs/architecture-v2/37_PRODUCTION_OOXML_PLAYER.md`](docs/architecture-v2/37_PRODUCTION_OOXML_PLAYER.md).
Изолированный прототип остаётся в `prototypes/ooxml-controller/`.

Пакет №3 удалил доказанно мёртвый старый сетевой GUI и сократил документацию.
Следующий пакет №4 не начинается без отдельного задания.

- [`docs/architecture-v2/README.md`](docs/architecture-v2/README.md) — входная точка.
- [`docs/architecture-v2/11_ROADMAP.md`](docs/architecture-v2/11_ROADMAP.md) — Roadmap.
- [`docs/architecture-v2/15_CLEANUP_RESULTS.md`](docs/architecture-v2/15_CLEANUP_RESULTS.md) —
  результаты очистки.

## Документация

- [`PROJECT.md`](PROJECT.md) — актуальное описание продукта и архитектуры.
- [`CHANGELOG.md`](CHANGELOG.md) — краткая история.
- [`docs/README.md`](docs/README.md) — индекс специализированных и исторических
  документов.
- [`docs/design/SINGLE_EXE_BUILD.md`](docs/design/SINGLE_EXE_BUILD.md) — одно-EXE сборка.
- [`docs/design/VINTEO_INTEGRATION.md`](docs/design/VINTEO_INTEGRATION.md) — Vinteo.
- [`docs/testing/FLEET_LAB.md`](docs/testing/FLEET_LAB.md) — локальный Fleet Lab.
- [`tests/fixtures/3.0/README.md`](tests/fixtures/3.0/README.md) — fixtures.

## Каталоги

| Путь | Назначение |
|---|---|
| `src/` | Rust production-код и тесты одного binary crate |
| `prototypes/ooxml-controller/` | изолированный OOXML/Tauri/React spike |
| `docs/` | архитектура, дизайн, испытания, история и релизы |
| `scripts/` | сборка, проверки, стенд и генерация fixtures |
| `tests/fixtures/` | проверочные медиафайлы |
| `assets/` | иконка и стандартный фон |
| `vendor/` | упаковка PDFium/libmpv |

`target/`, `node_modules/`, review-архивы и локальные профили не являются
исходниками и не включаются в Git.

## Сторонние компоненты

- libmpv/FFmpeg — динамически загружаемая встроенная DLL; сборка shinchiro/GPL.
- PDFium — BSD-3-Clause, встроенная DLL.
- ChristopherVR/ooxml — Apache-2.0; закреплённые лицензии и NOTICE находятся в
  `prototypes/ooxml-controller/licenses/` и vendored viewer.
- Остальные Rust/npm зависимости и версии указаны в манифестах, lock-файлах и
  `prototypes/ooxml-controller/THIRD_PARTY.md`.
