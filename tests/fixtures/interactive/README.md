# Интегрированные interactive fixtures

Постоянные входы для Native/PSE/Raster hyperlink, trigger, animation и embedded media
сценариев. Это синтетические материалы без пользовательских настроек и секретов.

| Файл | SHA-256 | Назначение |
|---|---|---|
| `Presentator_144_Integrated_Test.pptx` | `a704331a270980a31f57d77d274bdc2408aaccea0d332d833c270b047bf9d78c` | Общий интерактивный сценарий |
| `Presentator_143_Embedded_Media_Test.pptx` | `4abc798448cb80509b0b139904c461015d43a316ae1f5715ab32e62e8c263193` | Embedded video/audio |
| `Presentator_1421_Trigger_Test.pptx` | `86f6ac53ac2ccb4eaee16668d91ebe9215446ba614b15ecdafa004d12e5f7fd4` | Native scoped trigger |
| `reference/Presentator_143_Clean_Navigation_Test.pptx` | `e95db28baacac927da44f1b444cc07ce203a5f4ab4097e4f98d6a56d647001c2` | Clean navigation/Close reference |

`Presentator_144_coordinates.json` привязан к SHA-256 интегрированного PPTX и содержит
логические регионы. Runner обязан преобразовывать актуальный DOM rect в physical screen
coordinates и проверять foreground/DPI, а не использовать исторические координаты окна.

`Presentator_144_ROUTES.md` описывает маршруты ручной приёмки. PowerShell runners в
`scripts/test_*144.ps1`, `test_native_media_behavior.ps1` и `test_native_trigger_behavior.ps1`
используют эти входы по умолчанию. Для двух отдельных Native media/trigger runners также
нужны SHA-matching координатные JSON через `-CoordinatesFile`; исходные JSON отсутствовали
в рабочем дереве и не подменяются несовместимым интегрированным файлом (`TEST-001`).
Результаты и runtime-копии создаются в `target/`.
