# 10. Изоляция платформенного кода

## 1. Текущая поверхность Windows

Поиск `windows::`, Win32/HWND/DPAPI/Job Objects/Media Foundation/libmpv и связанных
маркеров нашёл 47 собственных Rust-файлов **включая test-only**. Это верхняя метрика
поверхности, а не число production modules: например, native test files намеренно
обращаются к Windows. Универсальные `show_coordinator.rs`, `material.rs`,
`fleet/protocol.rs` и `pptx_analysis.rs` таких зависимостей не имеют.

| Зависимость | Фактические места | Текущая ответственность | Целевой адаптер |
|---|---|---|---|
| Win32 HWND/window | `ppt.rs:546-729`, `988-1300`, `1756-2252`; `video.rs`; `stage.rs` | Проверка HWND, класс/PID/title, visibility, foreground, TopMost, z-order | `platform-windows::window`, `focus`, `z_order` |
| COM/IDispatch | `ppt.rs:4370-4622`, `4745-7670`; вызовы из `agent_show.rs` | PowerPoint Application/Presentation/SlideShow, медиа, export, errors | `platform-windows::com` + `engines::powerpoint` |
| Операторский Hide/Show | `ppt.rs:1897-2089`, `5003-5152`; `operator_runtime.rs` | Только A-код старого operator PowerPoint | Не переносить в новый OOXML; удалить после №17 |
| Пассивные стрелки | `ppt.rs:589-608`, `operator_runtime.rs:2659-2735` | `GetAsyncKeyState` и focus для старого operator окна | A-код; не становится универсальным input layer |
| Esc/global input | `ppt.rs:2277-2538`, `stage.rs` | Hotkey/Accept show input, принадлежность текущему показу | `platform-windows::input`; Agent/Classic сохранить |
| Мониторы/DPI | `display.rs:21-129`, `main.rs:377-409`, `theme.rs` | Monitor list/target/fit, HWND eframe, titlebar | `MonitorProvider`, `WindowPlacement`, `WindowHandleProvider` |
| DPAPI | `vinteo/credentials.rs:8-54`; вызовы `fleet/config.rs:144-151`, trust/enrollment | CryptProtect/Unprotect текущего пользователя, base64 blob | `SecretStore`/`SecretProtector` в storage/core, Windows implementation здесь |
| Job Objects/processes | `fleet/lab.rs`, `watchdog.rs`, `ppt.rs:2696-2807`, `4347` | Lab ownership, watchdog, owned PowerPoint exit/restart | `ProcessSupervisor`, `JobManager`; никогда не убивать чужие процессы |
| Реестр | `registry.rs`, `watchdog.rs`, `fleet/agent.rs:2701-2712` | HKCU Run, PowerPoint path, OS diagnostics | `Registry` только в platform, без generic registry keys в core |
| Media Foundation | `video.rs`, `video_thumb.rs`, `agent_video.rs` | MFPlay/Source Reader, video window, первый кадр | `MediaBackend`/`VideoWindow`; state machine остаётся engines |
| libmpv | `mpv.rs`, `video.rs` | Embedded ZIP, SHA, DLL extraction/load, player FFI | `platform-windows::mpv_bundle` + `engines::video::mpv` |
| PDFium DLL | `pdfium_bundle.rs`, `render.rs:608-643`, `build.rs` | Embedded DLL, extract/SHA/bind | `PdfiumProvider`; Hayro остаётся переносимым backend |
| Производительность | `health.rs:169-493` | CPU/GPU/process/PowerPoint probes | `HealthSampler`; assessment в diagnostics |
| Файловые механизмы | `lockfile.rs`, `preview_temp.rs:220-316`, `preview.rs:3034-3155`, `transfer.rs` | Named mutex, reparse points, hard-link publish, safe cache | `FileLock`, `SafeFileTree`, `AtomicPublisher`; политика в storage/materials |
| Ресурсы/сборка | `build.rs`, `scripts/build_release.ps1` | winresource, Windows x64, icon/PDFium | `apps/desktop/build.rs` и packaging scripts |

## 2. Порты вместо прямых вызовов

Не предлагается создавать отдельный trait для каждого Win32 вызова. Порты
соответствуют целым возможностям:

```rust
trait SecretProtector {
    fn protect(&self, secret: &str) -> Result<String, StorageError>;
    fn unprotect(&self, blob: &str) -> Result<String, StorageError>;
}

trait MonitorProvider {
    fn monitors(&self) -> Result<Vec<MonitorInfo>, PlatformError>;
}

trait ShowWindowController {
    fn reveal(&self, window: WindowRef) -> Result<WindowEvidence, PlatformError>;
    fn hide(&self, window: WindowRef) -> Result<WindowEvidence, PlatformError>;
    fn close(&self, window: WindowRef) -> Result<CloseEvidence, PlatformError>;
}

trait HealthSampler {
    fn sample(&mut self) -> Result<HealthSample, PlatformError>;
}
```

`WindowRef` не появляется в `AppSnapshot`: это внутренний тип platform/engines.
Доказательства (`WindowEvidence`) отличают успех, отказ Windows и неизвестность;
bool не превращает отсутствие HWND в Closed.

`SecretProtector` внедряется в Fleet/Vinteo storage. Это устраняет текущее обратное
направление `fleet::config → vinteo::credentials` (`fleet/config.rs:144-151`) без
копирования DPAPI в каждую подсистему.

## 3. Что остаётся универсальным

- `MaterialKind`, `ShowPosition`, capabilities и navigation decisions.
- ShowCoordinator: desired/actual, sessions, Native/Raster, Chairman, Restore.
- Fleet Protocol 4, HMAC, certificate pin logic, heartbeat/reconnect policy.
- Chunk framing, offsets, SHA-256, prefix checkpoint, scheduler и лимиты.
- Cache index и pack validation после выноса platform file primitives.
- PPTX ZIP/Quick XML analysis и animation metadata model.
- Конфигурация/профили как данные, атомарная политика записи и recovery mapping.
- Vinteo wire/state/backoff; только HTTP TLS и DPAPI находятся за адаптерами.

Rust `std::fs`, `PathBuf` и SHA сами по себе не являются Windows-зависимостью.
Не нужно искусственно абстрагировать весь filesystem. Выделяются операции с
особой Windows semantics: reparse/junction, named mutex, case collision, hard links,
процессы и владение.

## 4. Минимальная подготовка к будущему Android Agent

Android сейчас не реализуется. Достаточно устранить очевидные препятствия:

1. Не использовать HWND/COM/DPAPI в типах core, Fleet protocol или ShowCoordinator.
2. Agent command machine отделить от egui TextureHandle и Windows Scene.
3. Secret/cache/config получают traits и platform implementations; Android storage
   не проектируется заранее.
4. Пути не формируются через `%APPDATA%` в универсальных функциях; profile root
   приходит из platform configuration.
5. EngineRegistry допускает отсутствие PowerPoint, MFPlay и PDFium; capability
   сообщает только фактические Android backends, если они появятся позже.
6. Tokio/rustls/ring переносимость на Android отдельно проверяется в будущем; сейчас
   не утверждается и не добавляется Android toolchain.
7. Fleet wire format и SHA cache сохраняются, поэтому не требуют платформенной ветки
   протокола.

## 5. Ограничения изоляции

- Native PowerPoint остаётся Windows-only и не получает фиктивную реализацию на
  других ОС.
- Локальный показ, TopMost, multi-monitor, focus и window recovery требуют физической
  приёмки Windows после любого переноса.
- PDFium текущей сборки встроен для Windows x64 (`build.rs:7-13`); переносимый core
  не должен включать DLL через `include_bytes!`.
- Tauri/WebView2 принадлежит Controller shell, а не универсальному platform crate
  и не Agent.
- Для Android не создаются преждевременно UI, media engine, keystore или packaging.

## 6. Критерий изоляции

После пакета №8 `core`, protocol DTO, PPTX analysis и чистые модели ShowCoordinator
должны компилироваться без `windows` crate. Fleet/storage запускают unit tests с
in-memory SecretProtector и temp filesystem. Windows-specific tests ссылаются на
адаптеры явно, а application/API не импортируют HWND, COM или DPAPI напрямую.
