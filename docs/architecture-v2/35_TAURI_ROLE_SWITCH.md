# Пакет №11.3 — переключение Controller/Agent внутри Tauri

Дата: 12 декабря 2026. Ветка `v3.2`, приложение 3.2.0, Role Switch API 1.
Базовый HEAD экспорта №11.2: `24ef61dd2302b48db292be435422d01d40f5c05a`.
Незакоммиченные изменения №11.1/11.2 сохранены; пакет №11.3 добавлен поверх них.

## 1. Выбранный механизм

Выбрана последовательная замена роли в существующем процессе и существующем главном
WebView. Перезапуск EXE не используется. Это сохраняет активный профиль и его instance
lock, не создаёт окно поверх старого процесса и позволяет дождаться фактического release
перед созданием следующего Runtime. Thread affinity сохраняется: Application/Agent Runtime,
Stage/Preview/Offline/Effect hosts и COM/media workers создаются в собственных потоках,
как и до пакета.

Один `presentator.exe`, Tauri для обеих ролей, Legacy только через явный `--ui legacy`.
CLI, `--mode classic`, `--lab`, `--lab-agents` и форматы Protocol 4 / `.fleet` 2 /
`.presentatorpack` 1 не менялись. Пакет №11.4 не начинался.

Актуализация №11.4: `stop_starting_role` атомарно извлекает Starting и Running, не теряет
другой owner; host stop routes возвращают join/video release confirmation. Активный embedded
player закрывается перед сменой роли. Подробности и новые проверки:
[36_EMBEDDED_OPERATOR_PLAYER.md](36_EMBEDDED_OPERATOR_PLAYER.md).

## 2. Lifecycle

```text
ControllerRunning ⇄ AgentRunning
        │ request(target, runtime identity, frontend session)
        ▼
     Switching / Stopping
        │ блокировка новых команд, очистка subscriptions
        │ shutdown старой роли
        ├─ Unconfirmed ──► новый Runtime НЕ создаётся; доступен безопасный выход
        ▼ resources confirmed
     сохранение app_mode активного профиля
        ├─ Failed ───────► новый Runtime НЕ создаётся; сохранённая роль прежняя
        ▼
       Starting
        │ создание только новой роли, reload frontend
        ├─ Failed/Unconfirmed ──► stop новой роли; rollback app_mode
        ▼ frontend_ready + новый RuntimeInstanceId
     ControllerRunning или AgentRunning
```

Закрытие окна во время `Switching` устанавливает exit intent. После подтверждённого
освобождения старой роли новая не создаётся, процесс завершается. Закрытие во время
`Starting` останавливает новую роль до выхода. Reload сам по себе не выбирает роль и не
создаёт Runtime.

## 3. Единственный владелец

`src/ui/tauri/shell.rs` содержит единственный Tauri-managed `Arc<ShellState>`. Внутренний
`RoleOwner` представляет `ControllerRunning`, `AgentRunning`, соответствующие `Starting`,
`Switching`, `Stopping`, `Starting` без ресурса, `Failed`, `Unconfirmed` и `Stopped`.
Прежние отдельные `app.manage(Arc<ControllerState>)` и `app.manage(Arc<AgentState>)` удалены.

Controller и Agent IPC получают `ShellState` и временно клонируют Arc только активной роли.
При обращении к неактивной роли возвращается стабильная `NotReady/role_inactive`, а не panic
отсутствующего managed state. Во время остановки старая роль принадлежит transition worker;
в `ShellState` остаётся состояние перехода. Новая роль создаётся после освобождения старой.

`frontend_ready` проверяет API version и RuntimeInstanceId. Только этот callback переводит
`Starting` в `Running`. Поздний callback прежнего Runtime отклоняется по identity.

## 4. Shutdown guarantees

### Agent

`src/ui/agent/runtime.rs` сохраняет bounded queue 64. `request_shutdown` устанавливает
атомарный stopping intent и отправляет лишь необязательный Wake. Остановка не занимает место
в очереди и не теряется при `TrySendError::Full`.

Runtime loop проверяет intent до исполнения команды. После начала shutdown:

- новые submit отклоняются;
- queued commands не исполняются и получают terminal `cancelled` receipt;
- reconnect, delayed import connect и cache-clear reconnect запрещены;
- import останавливается, AgentShow закрывается;
- сетевые/cache/import/show release подтверждаются существующими done flags;
- timeout публикует `unconfirmed`, а не успешный release.

### Controller

`ControllerState::stop_for_role_switch` возвращает отдельный итог, не используя exit code 0
как доказательство. Он останавливает OfflineHost, Application Runtime, PreviewHost, StageHost,
PowerPoint Host и EffectHost. Проверяются Application `shutdown_confirmed`, причины
ShutdownReport и фактический PowerPoint release. Ошибка/timeout формирует список
`Unconfirmed`; новая роль не запускается.

EffectHost теперь join'ит оба material worker, а не только dispatcher. Startup cleanup guard
останавливает уже созданные Application/Stage/Preview/Offline/Effect/PPT ресурсы, если
последующий шаг composition вернул ошибку. Application ShutdownReport по-прежнему охватывает
playback, audio, sync, preview/raster/offline cancellation, Vinteo, scene, material save и
recovery flush. Физический Vinteo-разговор не завершается командой смены роли.

### Agent correlation

Повторный `request_id` проверяется повторно на авторитетной границе исполнения в Runtime
thread. Запись содержит fingerprint команды и frontend sequence. Два одновременных submit с
одинаковым ID дают одно исполнение; изменение команды при том же ID отклоняется.

Production AgentClient передаёт случайный `frontend_session_id` и монотонный
`client_sequence`. История результатов ограничена 128, идентифицированные sessions — 64.
После вытеснения результата sequence не выше high-water mark отклоняется как
`ResultUnavailable`; история не растёт бесконечно. Это покрывает Connect/Disconnect,
Chairman, import/cache clear, ReturnShow и остальные Agent команды. Role Switch имеет свой
одиночный transition lock и проверки session/runtime.

## 5. IPC contract

`src/ui/tauri/role_switch.rs`, версия 1:

- `frontend_role` → роль, lifecycle, RuntimeInstanceId, frontend session, API versions;
- `role_switch_state` → operation, phase, current/target role, previous/current Runtime IDs,
  ошибки и unconfirmed reasons;
- `request_role_switch` → `{ api_version, frontend_session_id, runtime_instance_id,
  target_role: controller|agent }`;
- `cancel_role_switch` → сообщает, что необратимый shutdown уже начался; отмена до него
  выполняется в диалоге подтверждения;
- `role_switch_exit` → безопасное завершение после Failed/Unconfirmed.

Frontend передаёт только намерение и identities. Он не получает произвольный shell/CLI,
profile locks или managed state. Page load меняет frontend session и очищает прежние Rust
subscriptions. Старые command results и callbacks изолируются RuntimeInstanceId.

## 6. Профиль и режим

Переиспользованы `AppMode`, `resolve_app_mode`, `persist_app_mode`,
`write_main_preference` и активные `ProfilePaths`. `persist_app_mode` теперь возвращает ошибку
записи. Режим сохраняется после подтверждённого shutdown и до запуска новой роли. При ошибке
запуска/reload/readiness выполняется попытка rollback прежнего режима; ошибка rollback также
показывается. Успешное GUI-переключение записывает режим даже если процесс был запущен с
явным `--mode`; следующий обычный запуск без override использует последнюю выбранную роль.

Каталог профиля, Controller/Agent sections, AgentId, ControllerId, trust, credentials, cache,
event/recovery files не переносятся и не пересоздаются. AgentId создаётся только прежней
однократной инициализацией, затем сохраняется при переходах.

## 7. React и GUI

`main.tsx` получает роль только из Rust. Controller сохраняет dynamic import. Во время
перехода глобальный overlay показывает завершение/освобождение и запуск; представление новой
роли монтируется для readiness. После `Running` overlay снимается. Reload повторно читает
Rust state. Размонтирование роли использует существующие cleanup subscriptions, timers,
resource requests, SnapshotStore и pending identities.

В настройках обеих ролей добавлен одинаковый раздел «Режим работы программы» с описаниями
Оператора и Агента и одной кнопкой перехода только в другую роль. Активный показ/операция
требуют предупреждения. Controller при `event.dirty` использует существующий Save Event
workflow и ждёт подтверждённого `dirty=false`; отмена диалога происходит до shutdown.

В `native_stage.rs` `StretchDIBits` проверяется по фактическому результату. Ошибка GDI не
подтверждает кадр. Подтверждения `WM_PAINT` хранятся по HWND и frame_id; другое окно не может
подтвердить кадр текущей сцены.

## 8. Проверки

Полный `cargo test`, Clippy, audit и повторный transfer module не запускались.

PASS:

- `cargo check --locked`;
- `cargo check --locked --workspace --all-targets`;
- `cargo check --locked --features custom-protocol`;
- `cargo check --locked --features stage761-test-driver`;
- `npm run typecheck`, `npm run build`;
- `SNAPSHOT_STORE_SELFTEST OK`, `PREVIEW_RESOURCE_SELFTEST OK`;
- `python scripts/scan_ui_symbols.py`, `git diff --check`;
- `powershell ... scripts/build_release.ps1 -SkipTests`.

Финальные Release probes:

```text
APPLICATION_PROBE OK ... state_removed=true
DESKTOP_APPLICATION_PROBE OK image_projection=2
APPLICATION_API_PROBE OK scenarios=37 ... shutdown=confirmed
TAURI_SHELL_PROBE OK ... lifecycle=Stopped shutdown_confirmed=true
TAURI_EXECUTOR_PROBE OK ... local_open=active local_close=idle runtime_stopped=true
AGENT_LIFECYCLE_PROBE OK ... duplicate=once eviction=bounded full_queue_cancelled=64 ... shutdown_confirmed=true
AGENT_STAGE_PROBE OK surface=win32_gdi ... wm_paint=confirmed
TAURI_FRONTEND_PROBE OK role=controller ... lifecycle=running
AGENT_PRODUCTION_PROBE OK role=agent ... lifecycle=running
ROLE_SWITCH_PROBE OK transitions=5 runtime_ids=6 ... agent_id_stable=true stale=inactive duplicate=rejected
WEBVIEW2 OK version=159.0.4402.55
```

`ROLE_SWITCH_PROBE` использует настоящие production Runtime и React readiness, не fake
Runtime. Он выполнен также в отдельном `--lab` профиле. После финальных пяти переходов обычный
запуск того же профиля без `--mode` прошёл `AGENT_PRODUCTION_PROBE`, подтвердив сохранённую
роль.

Реальная Release GUI automation (`scripts/test_role_switch.ps1`):

```text
ROLE_SWITCH_GUI_OK transitions=2 same_hwnd=true agent_id_stable=true screenshots=3
ROLE_SWITCH_CLOSE_GUI_OK resources_confirmed=true new_role_started=false
ROLE_SWITCH_GUI_OK transitions=2 ... reload_during_switch=true
```

Screenshots получены из Release окон:

- `docs/screenshots/controller-role-switch-settings.png`;
- `docs/screenshots/agent-role-switch-settings.png`;
- `docs/screenshots/role-switching.png`.

Release: `target/release/presentator.exe`, 98 543 616 байт,
SHA-256 `f290c7fb0832183d26f10503cc31c82ba2c3abc970822c982585ce13249c22f7`.

## 9. Матрица обязательных сценариев

| № | Сценарий | Результат |
|---:|---|---|
| 1–2 | Запуск Tauri Controller и Agent | PASS Release production probes |
| 3–4 | Controller→Agent и Agent→Controller из GUI | PASS Release UI Automation |
| 5 | Пять последовательных смен | PASS Debug/Release role-switch probe |
| 6 | Единственный активный Runtime | PASS single RoleOwner, inactive-role checks, same PID/HWND |
| 7 | Смена RuntimeInstanceId | PASS шесть уникальных ID на initial + 5 переходов |
| 8 | Очистка старых subscriptions | PASS page-load/session cleanup и stale checks |
| 9–10 | Профиль и настройки обеих ролей | PASS production probe и GUI config checks |
| 11 | Отсутствие второго AgentId | PASS Debug/Release/Lab и GUI |
| 12 | Старые запросы после смены | PASS stale session/runtime и inactive-role rejection |
| 13 | Повторный request_id | PASS одновременный Agent duplicate = одно исполнение; role duplicate rejected |
| 14 | Переполнение очереди перед shutdown | PASS 64 queued terminal cancelled, confirmed shutdown |
| 15 | Unconfirmed освобождение | PENDING физической индукции зависшего worker; blocking branch реализован |
| 16 | Закрытие окна во время перехода | PASS Release GUI, resources confirmed, новая роль не запущена |
| 17 | Reload WebView во время перехода | PASS Release GUI, BOOT подтверждён, обе роли продолжают работать |
| 18 | Ошибка создания новой роли | PENDING управляемой индукции; cleanup/Failed/rollback реализованы |
| 19 | Повторный обычный запуск с сохранённой ролью | PASS Release Agent production probe без `--mode` |
| 20 | Независимость лабораторных профилей | PASS отдельный Lab profile, пять переходов, стабильные настройки/AgentId |

Потеря сети во время перехода, физическое исчезновение подключённого Agent из реестра
удалённого Controller, реальный COM/video показ, темная тема/DPI и аварийные ошибки записи
конфигурации остаются пунктами физической приёмки. Прежние форматные/Chairman/Restore
PENDING из №11.2 не становятся PASS автоматически.

## 10. Ограничения и физический checklist

Для внешней приёмки:

1. Сохранить/отменить несохранённое мероприятие при Controller→Agent.
2. Переключиться во время локального и группового показа PPTX/PDF/image/video; проверить
   отсутствие TopMost/COM/video окон и корректный Offline на удалённом Controller.
3. Проверить подключённого Agent→Controller и исчезновение старого Agent из реестра при
   активной сети и при потере связи.
4. Индуцировать ошибку сохранения режима, ошибку создания новой роли и Unconfirmed release;
   убедиться в отсутствии второго Runtime и доступности безопасного выхода.
5. Проверить светлую/тёмную темы, компактные размеры, DPI 125/150%, minimized/reload и
   мониторы.
6. Повторить физическую матрицу форматов, Chairman/Restore из №11.2.

## 11. Handoff №11.4

Следующий отдельный пакет может решать только судьбу локального показа Controller и его
StageHost. Текущий local playback сохранён. Не начинать №11.4, №12, OOXML, удаление Legacy
или redesign в рамках этого handoff. Остановиться для внешнего ревью №11.3.
