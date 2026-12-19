# Общие тестовые файлы Presentator

Синтетический набор для PDF, PowerPoint, изображений, видео, аудио, фона и ошибок
декодирования. Файлы не содержат пользовательских материалов и секретов.

## Пересоздание

```powershell
powershell -ExecutionPolicy Bypass -File scripts\prepare_test_files.ps1
```

Скрипт создаёт игнорируемую `.venv-testfiles`, устанавливает закреплённые в коде
Python-зависимости и запускает `scripts/make_test_files.py`. PowerPoint и системный
ffmpeg не нужны. Существующие fixtures не следует перезаписывать во время обычных
проверок без явного намерения обновить входы.

## Состав

| Файл | Назначение |
|---|---|
| `pdf_10_slides.pdf` | 10 страниц A4 с кириллицей: open, preview, GoTo и zoom |
| `pdf_heavy_vector.pdf` | 12 000 векторных линий: отзывчивость и отмена render |
| `pptx_5_slides.pptx` | Пять слайдов с текстом, списком, изображением и таблицей |
| `pptx_media.pptx` | Embedded video и audio |
| `pptx_linked_video.pptx` | Намеренно отсутствующее связанное видео и warning |
| `stage12_three_slides.pptx` | Компактный Native/Fleet regression input |
| `video_10s.mp4`, `stage12_video.mp4` | H.264/AAC playback, Seek, Stop и thumbnails |
| `video_5s.webm` | libmpv fallback |
| `video_bad.mp4` | Намеренно повреждённый input и честная ошибка |
| `music_30s.mp3`, `music_5s.wav` | Playlist, Seek, pause и insert |
| `music_10s.flac/.ogg/.m4a` | Локальные audio decoders |
| `image_1920x1080.png/.jpg/.bmp/.webp` | Основные image formats и вписывание |
| `image_1600x1200.jpg` | Соотношение 4:3 |
| `image_portrait_1080x1920.png` | Портретная ориентация |
| `anim_24_frames.gif/.webp/.png` | Анимированные изображения; на Agent — первый кадр |
| `background_1280x720.gif` | Локальный анимированный фон сцены |
| `background_1920x1080.png` | Статический фон |
| `poster.jpg` | Poster внутри PPTX media fixture |

## Правила использования

- Runners читают эти файлы, но не используют каталог для evidence и runtime-копий.
- `pptx_linked_video.pptx` намеренно ссылается на несуществующий путь.
- `video_bad.mp4` намеренно не является корректным видео.
- PSE/Native interactive fixtures находятся отдельно в `../ooxml/` и `../interactive/`.
- Автоматическая проверка не заменяет визуальную приёмку ориентации, фокуса, мониторов,
  нескольких Agent и слышимого звука.
