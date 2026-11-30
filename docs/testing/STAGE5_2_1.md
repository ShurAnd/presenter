# Этап 5.2.1 / 5.2.1.1: испытания предпросмотра оператора

Дата: 30.11.2026. Версия 3.2.0, Fleet Protocol 4, `.fleet` 2.
Окружение: Windows, Microsoft Office PowerPoint 16, один рабочий стол.

## Автоматические

| Проверка | Результат |
|---|---|
| `cargo test` | **991 passed, 0 failed, 37 ignored** |
| `cargo test fleet` | 217 passed |
| `cargo test vinteo` | 140 passed |
| `cargo check --all-targets` | PASS |
| `cargo clippy --all-targets` | PASS; 50 предупреждений, все существующие/тестовые, новых в `preview*` нет |
| `cargo audit` | SKIP: `cargo-audit` не установлен |
| `python scripts/scan_ui_symbols.py` | OK, подозрительных символов нет |
| `git diff --check` | PASS |

50 тестов `preview::tests`, 7 тестов `preview_app::tests`, тест
`ShutdownBarrier` и 8 native-тестов PowerPoint покрывают обязательный список:
ключ кэша, повтор, изменение SHA, повреждение, `.part`, приоритеты, быстрые
переключения, устаревшие результаты, отмену Hash/Decode, лимиты
очереди/текстур/диска, очистку, изоляцию профилей, ошибки, недоступность
PowerPoint, закрытие во время генерации, отсутствие ложного закрытия COM,
позднее открытие старого материала, чужой документ PowerPoint и проверку
SHA-256 исходника.

## Реальные испытания PowerPoint

Команда: `powershell -ExecutionPolicy Bypass -File scripts/test_preview_stage5_2.ps1`
(или отдельные `cargo test <name> -- --ignored --nocapture` с
`PRESENTATOR_STAGE12_NATIVE=I_UNDERSTAND`).

| № | Сценарий | Результат | Доказательство |
|---|---|---|---|
| 1 | PPTX 4:3, 3 слайда, открытие без SlideShow | PASS | `slides=3 page=720x540`, 99 мс |
| 2 | Экспорт 4:3 | PASS | JPEG 1440×1080, 40 260 байт, 157 мс |
| 3 | PPTX 16:9, 5 слайдов | PASS | `slides=5 page=960x540`, 36 мс |
| 4 | Экспорт 16:9 | PASS | JPEG 1920×1080, 60 мс |
| 5 | Нет окна слайд-шоу | PASS | HWND slideshow = 0 |
| 6 | Нет видимых окон PowerPoint | PASS | `PPTFrameClass`/`screenClass` не найдены |
| 7 | Оригинал не изменён | PASS | SHA-256 до/после совпадает |
| 8 | 100 слайдов | PASS | `slides=100`, открытие+экспорт 390–834 мс |
| 8a | 100 слайдов: переходы 1→50→100→1 | PASS | все JPEG созданы, без slideshow |
| 9 | Холодный предпросмотр движка | PASS | 964–1102 мс, 1 экспорт |
| 10 | Повторный из кэша после перезапуска движка | PASS | 427–475 мс, 0 экспортов, 1 hit |
| 11 | Активный локальный показ | PASS (отсрочка) | `PreviewOpened Err: локальный показ PowerPoint активен` |
| 11a | Закрытие Presentator при активном документе предпросмотра | PASS | bridge shutdown, `PreviewPowerPoint` подтверждён |
| 11b | Исходник уже открыт пользователем в PowerPoint | PASS | preview подключился, чужой документ остался открыт |
| 12 | Возобновление после закрытия локального показа | SKIP | закрытие slideshow не подтвердилось в автоматизированном сеансе; unit-тест паузы/возобновления PASS |
| 13 | Быстрая смена материалов A→B→A на реальном COM | PASS | три поколения, три экспорта, без ошибок |
| 14 | Предпросмотр при активном удалённом показе Fleet | SKIP | нет второго физического Agent в сеансе |
| 15 | Совместимость с локальным PDF/видео/изображением | SKIP | реальный показ не запускался; код не затрагивает эти подсистемы |
| 16 | Повторное использование кэша после перезапуска Presentator | PASS | скриншоты cold (5 промахов) и warm (5 попаданий) |
| 17 | Очистка кэша во время Export/Decode | PASS (unit) | очистка отложена до завершения операции |
| 18 | Возврат к вытесненной текстуре | PASS (unit) | повторное Decode из диска без Export |
| 19 | Ошибка освобождения предпросмотра в ShutdownBarrier | PASS (unit) | флаг `PreviewPowerPoint` не даёт ложный успех |

## Измерения

| Показатель | Значение |
|---|---|
| Холодный предпросмотр текущего слайда | 964–1102 мс |
| Повторный из кэша | 427–475 мс |
| JPEG 1440×1080 | 40 260 байт |
| 5 изображений в панели | 0,1 МиБ на диске, 16,5 МиБ текстур |
| Одна крупная текстура 1440×1080 | 6 220 800 байт |
| 100 слайдов: открытие + первый экспорт | 390–834 мс |
| Controller с 5 изображениями: WorkingSet / Private / пик | 120 / 69 / 132 МиБ |
| PowerPoint (отдельный процесс) WorkingSet | ~122 МиБ |

## Скриншоты

- `docs/screenshots/stage5_2_1_preview_cold.png` — холодный кэш, 0 попаданий.
- `docs/screenshots/stage5_2_1_preview_warm.png` — после перезапуска, 5 попаданий.
- `docs/screenshots/stage5_2_1_preview_cache_hit.png` — подпись о попадании в кэш.

## Release

`target\release\presentator.exe`, 77 702 656 байт,
SHA-256 `605A7265C5E33B972001E771B85ACD37269935600C2E10E6BD0406C440C61BBF`,
собран 30.11.2026 16:00:00.

## Журналы

Журналы прогонов сохраняются в `%TEMP%` и копируются в архив ревью:
`preview_export_4_3_16_9.log`, `preview_local_show_defer.log`,
`preview_engine_cache.log`, `preview_large_100.log`, `preview_large_navigation.log`,
`preview_user_document.log`, `preview_rapid_aba.log`,
`preview_shutdown_active.log`. Абсолютные пути пользователя заменены на
`%TEMP%`/`%USERPROFILE%`.

Ключевые строки:

```text
[Preview] open gen=5201 slides=3 aspect=1.333 elapsed=99ms
[Preview] export slide=1 1440x1080 elapsed=157ms
[Preview] open gen=5202 slides=5 aspect=1.778 elapsed=36ms
[Preview] export slide=1 1920x1080 elapsed=60ms
Engine cold: 1068ms, exports=1, cache=1 files/40260 bytes, textures=1 (6220800 bytes)
Engine warm: 475ms, exports=0, cache_hits=1
Preview: slides=100 page=960x540
Large deck preview cold total: 390ms
```
