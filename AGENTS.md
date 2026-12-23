# AGENTS.md — постоянные правила Presentator

Этот файл — регламент, а не журнал пакетов. Прочитайте его и только относящиеся к задаче
документы из `docs/README.md`; при работе в подкаталоге проверьте вложенный `AGENTS.md`.

## Проект, язык и Git

- Presentator — Windows-приложение для локального и группового показа презентаций,
  PDF, изображений и видео, с локальным аудио, Fleet и Vinteo.
- Общение и содержательные комментарии — на русском. Идентификаторы и протоколы не переводятся.
- Рабочая ветка — `v3.2`. Ветку и worktree `v3.1` не изменять.
- Версия — 3.2.0, Application API — 1, Fleet Protocol — 4, `.fleet` — 2,
  `.presentatorpack` — 1. Менять их только по отдельному заданию.
- Не использовать `git reset --hard`, `git clean -fdx`, перезапись истории,
  принудительное переключение веток или удаление чужих изменений.
- Push, merge, rebase и tag выполняются только по отдельной команде владельца.

## Карта исходников

| Область | Путь |
|---|---|
| Composition root, CLI, режимы | `src/main.rs`, `src/bootstrap.rs`, `src/ui/shell.rs` |
| Application Runtime и прикладные владельцы | `crates/presentator-application/` |
| Application API v1 | `crates/presentator-api/` |
| Единственный владелец группы | `crates/presentator-application/src/show_coordinator.rs` |
| Tauri Controller/Agent, Windows hosts | `src/ui/tauri/`, `src/ui/agent/` |
| React frontend и PSE adapter | `frontend/src/` |
| Native PowerPoint/COM | `src/engines/powerpoint/` |
| PDF, видео, изображения, аудио | `src/engines/`, `crates/presentator-engines/` |
| Fleet Protocol, WSS, cache, sync, offline | `crates/presentator-fleet/` |
| Material DTO и PPTX XML analysis | `crates/presentator-core/`, `crates/presentator-pptx/` |
| Профили, журнал, Windows, Vinteo, recovery | `crates/presentator-{storage,diagnostics,platform-windows,vinteo,recovery}/` |
| Production OOXML viewer и лицензии | `frontend/vendor/ooxml/` |
| Постоянные входы тестов | `tests/fixtures/` |
| Сборка и диагностические runners | `scripts/` |

## Архитектурные границы

- Один EXE содержит Controller, Agent и `--mode classic`; production GUI — Tauri 2/React/
  WebView2, Legacy egui запускается только через `--ui legacy`.
- Существует один Application Runtime и один `ShowCoordinator`. Не создавать второй
  координатор, Fleet runtime или параллельный список материалов.
- Пользовательские команды проходят через Application API/Runtime; observations,
  platform handles, Fleet handles и trusted effects не открывать JavaScript.
- Активная группа одна. Controller не является демонстрационным Agent; standalone playback —
  внутренний контракт, а не отдельный пользовательский режим.
- Production `.pptx/.ppsx` использует PSE по умолчанию; Native PowerPoint, COM export,
  PDFium/Hayro, libmpv/MFPlay, локальное аудио и Legacy сохраняются.
- Команды и события проверяют session/show/group/material/generation/operation identity.
  Запоздалые события не должны менять новый показ.
- Timeout, Accepted или dispatch не подтверждают Close/Closed/release. Новый Runtime
  не создаётся при неосвобождённых конфликтующих ресурсах.
- Не возвращать `SetParent`/`PptHost`, старый server/client, вкладку «Сеть», общий
  пароль или резервный сервер. Не завершать чужие PowerPoint и физические Agent.
- Не проводить масштабный рефакторинг или замену движков вне задания. Сначала найти
  существующую реализацию и все точки вызова.

## Безопасность и файлы

- Fleet работает только в авторизованной WSS/TLS-сессии с certificate pinning и
  индивидуальным HMAC Agent. Новые wire-поля требуют совместимости и capability.
- Сообщения ограничены 64 КиБ; содержимое передаётся блоками. Передачи привязаны к
  `session_id`/`transfer_id`; `FileCancel` нельзя терять.
- Объект кэша публикуется только после полной SHA-256 проверки. Не смешивать `.part`,
  offline import и pinned objects; не перезаписывать чужие preview/reparse points.
- Пароли, HMAC, токены, cookies, ключи, сертификаты, DPAPI, пользовательские настройки
  и материалы не помещать в Git, журналы или архивы анализа.
- Не удалять пользовательские исходники, профили, trust/identity, готовый кэш,
  текущий Release EXE или глобальные Cargo cache без отдельного разрешения.
- Сохранять комментарии о потоках, COM, атомарности, безопасности и ownership.
  Не скрывать последствия очистки через `allow(dead_code)`.

## Сборка и проверки

Обычный минимум после изменения рабочего кода:

```powershell
cargo check --locked --workspace --all-targets
git diff --check
python scripts/scan_ui_symbols.py  # после изменения egui GUI
```

Для Tauri/Application API по затронутой области:

```powershell
npm --prefix frontend ci
npm --prefix frontend run typecheck
npm --prefix frontend run selftest:store
npm --prefix frontend run selftest:preview
npm --prefix frontend run selftest:ooxml
npm --prefix frontend run build
```

Release из полного репозитория:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build_release.ps1
```

Полный `cargo test`, Clippy, audit, длительные Fleet Lab, Vinteo smoke и Release требуют
явного разрешения. Тесты ограничиваются изменённой логикой; старые/mixed-version Agent
не тестируются. Не удалять падающий тест и не ослаблять проверки. Same-host probes не
заменяют физическую приёмку. Для UI input использовать актуальный DOM rect и foreground/
HWND/PID/DPI guards; после неудачи диагностировать причину, не подбирать координаты.
Временные результаты писать в `target/test-results/` или `.tmp/`; runners сами создают
выходные каталоги.

## Завершение и документация

- Указывать только фактические PASS/FAIL/SKIP и оставшиеся ограничения. Перед завершением
  проверить diff, status, ссылки и новые артефакты; не включать посторонние изменения.
- После успешно проверенного задания владелец разрешает создать Git-коммит без
  дополнительного запроса. Перед коммитом проверить секреты и состав diff.
- `AGENTS.md` меняется только при изменении постоянных правил. Разделы пакетов,
  SHA сборок и историю проверок добавлять запрещено.
- `PROJECT.md` описывает актуальное устройство; `CHANGELOG.md` получает краткую запись
  о значимом изменении; профильный документ обновляется по существу.
- Не создавать отчёт на каждый FIX, дублировать пакет, добавлять логи/screenshots в Git или создавать review-архив без запроса.
- Архив анализа: `powershell -ExecutionPolicy Bypass -File scripts\export_project.ps1`.
Навигация: `PROJECT.md`, `docs/README.md`, `docs/backlog.md`.
