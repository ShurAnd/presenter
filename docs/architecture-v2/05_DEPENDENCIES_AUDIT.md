# 05. Аудит зависимостей

## 1. Измерение

`Cargo.toml` описывает один package, а не Workspace (`Cargo.toml:1-11`). В lock-файле
539 package/version; это полный граф Cargo для всех поддерживаемых зависимостями
платформ, а не размер Windows-релиза. Для `x86_64-pc-windows-msvc` `cargo tree`
даёт 305 уникальных package/version и 294 имени.

Прямые края: **22 normal + 1 build = 23**. `[dev-dependencies]` нет; тестовый код
использует обычные зависимости и std. Версии и `Cargo.lock` не изменялись.

## 2. Прямые зависимости и фактическое использование

| Crate | Назначение / доказательство | Будущая область | Оценка |
|---|---|---|---|
| `eframe 0.31` | Главный GUI и `main()` (`main.rs:68`, `176`, `232`) | `apps/agent-ui`, временный Controller/Classic | KEEP до замены Controller; Agent сохраняет |
| `hayro 0.8` | Альтернативный PDF renderer (`render.rs:10-14`, `291-323`) | engines/pdf | KEEP; осознанное пересечение с PDFium |
| `pdfium-render =0.9.5` | Основной PDFium binding (`render.rs:14`, `608-643`) | engines/pdf + platform packaging | KEEP; версию не менять при переносе |
| `rfd 0.15` | Нативные file dialogs (`commands.rs:1475-1498`, Agent import) | Только текущий GUI | DEFER для Controller после React; Agent/Classic решить отдельно |
| `tokio 1` | Fleet runtimes/channels/timers (`fleet/controller.rs:26-27`, `fleet/agent.rs:861`) | fleet/application | KEEP универсальный async runtime |
| `tokio-tungstenite 0.26` | Fleet и старый WebSocket (`fleet/controller.rs:29`, `net.rs:15`) | fleet; legacy net | KEEP Fleet; старое использование удаляется отдельно |
| `tokio-rustls 0.26` | WSS acceptor/connector (`fleet/controller.rs:28`, `fleet/agent.rs:30`) | fleet | KEEP |
| `rustls 0.23` | Pinned verifier и TLS config (`fleet/tls.rs:12-14`, `282-335`) | fleet | KEEP; Protocol/сертификаты не менять |
| `rcgen 0.14` | Controller identity (`fleet/tls.rs:179-209`) | fleet/security | KEEP |
| `x509-parser 0.18` | Сроки/проверка сертификата (`fleet/tls.rs:117-134`, `297`) | fleet/security | KEEP |
| `time 0.3` | Даты генерации сертификата (`fleet/tls.rs:201-209`) | fleet/security | KEEP; не путать с `std::time` |
| `base64 0.22` | Enrollment/certificate blobs (`fleet/enrollment.rs:10-11`, `fleet/config.rs:139-141`) | core/storage/fleet | KEEP; ручной codec в credentials консолидировать |
| `futures-util 0.3` | WebSocket Sink/Stream (`fleet/controller.rs:19`, `fleet/agent.rs:23`) | fleet | KEEP |
| `serde 1`, `serde_json 1` | Протокол, настройки, cache, pack, recovery (`fleet/protocol.rs:9`, `recovery.rs:11`) | core/storage/fleet/vinteo | KEEP; форматы сериализации не менять |
| `reqwest 0.12` | Vinteo blocking HTTP, cookies/multipart (`vinteo/client.rs:112-140`, `559-605`) | vinteo | KEEP; native-tls/Schannel нужен корпоративным CA |
| `image 0.25` | PNG/JPEG/GIF/WebP/BMP и icon (`background.rs`, `main.rs:409`) | materials/engines/UI resources | KEEP; ограничения decode сохранить |
| `zip 9` | PPTX analysis, pack, libmpv embed (`pptx_analysis.rs:251`, `offline.rs:24-25`, `mpv.rs:89`) | materials/fleet/platform packaging | KEEP |
| `quick-xml 0.41` | Потоковый PPTX XML (`pptx_analysis.rs:1-3`) | materials | KEEP; не заменять на ChristopherVR/ooxml в Rust core |
| `raw-window-handle 0.6` | Получение HWND eframe (`main.rs:377-409`) | platform-windows/legacy UI | KEEP до удаления egui Controller; Agent по-прежнему нужен HWND |
| `sha2 0.10` | Fleet identity/cache, embedded DLL (`fleet/transfer.rs`, `mpv.rs:10`) | core/storage/fleet/platform | KEEP |
| `windows 0.58` | Win32/COM/DPAPI/MF/Job Objects (`Cargo.toml:39-58`) | platform-windows | KEEP только в platform/engines adapters |
| `winresource 0.1` (build) | Icon/version resources (`build.rs:14-24`) | apps/desktop build | KEEP для Windows packaging |

**Потенциально неиспользуемых прямых библиотек статически не подтверждено.** Наличие
имени в коде проверено в контексте функций, а не только в lock-файле. При выделении
crates часть зависимостей станет необязательной для конкретного компонента, но это
не удаление из продукта.

## 3. Пересечения и features

- PDFium и Hayro пересекаются намеренно: настройка и fallback являются полезной
  функциональностью. Нельзя удалить одну библиотеку только из-за одинакового PDF API.
- Fleet использует rustls/pinning, Vinteo — reqwest с native-tls и Windows CA. Это
  разные требования доверия, не дублирующийся сетевой стек для одной задачи.
- Старый `net` и Fleet совместно используют Tokio/WebSocket. После удаления legacy
  исчезнет использование, но сами crates остаются нужны Fleet.
- `image` и собственный PPTX XML analysis не заменяются OOXML viewer: анализ и
  подготовка Raster остаются на Rust/Controller.
- `eframe` собран с `default-features = false`, `glow`, `default_fonts`, `x11`,
  `wayland` (`Cargo.toml:12`). Для Windows-only пакета x11/wayland выглядят
  избыточно, но влияют на переносимость и lock graph; изменение проверять отдельно
  после разбиения Agent/Controller, не в аудите.
- `tokio` включает rt/net/sync/time/macros/io-util/fs (`Cargo.toml:18`). Features
  пересматриваются при создании crates; нет доказательства, что каждая из них лишняя.
- `reqwest` cookies и multipart фактически используются ВКС; gzip/deflate включены
  для HTTP. Не отключать features без проверки реального ГТ2-1080.
- `pdfium-render` `thread_safe` соответствует worker модели; `hayro embed-fonts`
  влияет на визуальный результат. Оба требуют native/visual regression при изменении.

## 4. Разделение Controller / Agent / core

| Область | Нужны | Не должны быть обязательны |
|---|---|---|
| Универсальное core | serde при необходимости DTO, sha2 для identity, std time | eframe, Tauri, windows, reqwest, COM, PDFium |
| Fleet | tokio, tungstenite, rustls, rcgen, x509, base64, serde, sha2 | egui, React, OOXML, PowerPoint |
| Controller | materials, PDF/image/video engines, COM export, Vinteo, storage | Для core-логики — никаких UI crates |
| Agent | Fleet, storage, engines, egui, Windows Native/media | Tauri, React, WebView2 API в исполняемом пути Agent |
| Tauri desktop | api/application, Tauri, platform launcher | React/Node как runtime-зависимость Rust core |
| Android в будущем | core/Fleet/storage ports | HWND, COM, DPAPI, PowerPoint, PDFium Windows loader |

## 5. Ограничения Tauri 2 + WebView2

1. **Два event loop.** Сейчас eframe владеет `main` и режим переключается внутри
   `AppShell`. Нельзя предполагать, что Tauri и eframe можно по очереди запускать
   как обычные функции в одном потоке. Нужен prototype с Controller→Agent→Controller
   и подтверждённым ShutdownBarrier.
2. **Один EXE не доказан.** Совместная линковка, статические/динамические WebView2
   loader components, размер и запуск Agent на машине без WebView2 проверяются в №2.
   Допустимый fallback — отдельные binaries — требует решения владельца, потому что
   меняет текущую портативность/переключение режима.
3. **Offline.** React assets должны быть собраны и встроены заранее. На компьютере
   пользователя не нужны Node.js, Bun, dev server или интернет. Node/Bun допустимы
   только на машине сборки.
4. **WebView2.** Controller проверяет Evergreen WebView2 до создания окна и выдаёт
   понятную локальную ошибку. Agent не должен требовать WebView2 для своей работы.
5. **IPC.** Не пересылать большие RGBA/PNG через JSON по каждому кадру. Нужны
   ресурсные дескрипторы/локальные версионированные URL, bounded binary channels
   и отмена; без обязательного HTTP server.
6. **Сборка.** Текущий `build.rs` требует Windows x64 и PDFium (`build.rs:7-13`),
   а `build_release.ps1` объединяет check/test/build. Tauri bundler не должен молча
   заменить существующий одно-EXE путь или добавить установщик как обязательный.
7. **Лицензии.** Новые npm/Rust transitive packages и WebView2 redistribution
   проверяются до интеграции; существующие GPL libmpv/FFmpeg и BSD PDFium сохраняются.

## 6. ChristopherVR/ooxml — только гипотеза для проверки

По [странице репозитория](https://github.com/ChristopherVR/ooxml) проект написан на
TypeScript, имеет `pptx-react-viewer`, работает локально и распространяется под
Apache-2.0. Там же указано, что PowerPoint пока не оценён по stability policy.
Не подтверждены: точность рендера, последовательные анимации, triggers, hyperlinks,
embedded audio/video, управление слайд-шоу, отмена загрузки и поведение в WebView2.

Пакет №2 обязан закрепить версию/лицензии и построить маленький offline prototype
на реальных fixtures. До этого OOXML не становится зависимостью Rust core и не
служит основанием удалять Native/Preview/COM код.
