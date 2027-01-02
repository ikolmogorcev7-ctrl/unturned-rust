# GPU-002: синтетические эталоны

`fixtures.json` содержит только придуманные числа и параметры. Это тестовые
входы и ожидаемые результаты, **не DATA-001 DTO**, не оригинальные payload и
не доказательство визуального соответствия Unity Standard. `verify.rs`
подключается как тестовый модуль существующего `imported_gpu.rs`; новых
зависимостей или исполняемого material pipeline нет.

| Группа | Проверка сейчас | Критерий будущей проверки GPU-003 |
| --- | --- | --- |
| sRGB/linear | RGB декодируется по передаточной функции; alpha остаётся линейной; linear0.5 кодируется в byte188 | Маленькая synthetic RGBA-текстура и readback в согласованном формате; RGB отличается не более чем на1LSB, alpha не проходит RGB decode |
| UV | Scale/offset применяются до одной явно выбранной V-reflection; есть отрицательный scale | Асимметричная сетка2×2 с разными углами; отсутствие двойного переворота и совпадение slot transform |
| Normal/tangent | Inverse transpose, ортогональность, знак determinant при reflection; singular/zero frame отклоняются | Направленный свет и различимые оси synthetic normal map после nonuniform/negative scale; соглашение о packing сначала подтверждается DATA-001 |
| Pass binding | Именованное состояние берётся только из одного допустимого material value; missing/duplicate/fractional остаются pending | Тест одного фиксированного pass и одного material-bound pass с разными значениями, без использования serialized `val` как универсального fallback |
| Blend | Линейные RGB и отдельно заданные alpha factors; straight и premultiplied контроль | Перекрывающиеся synthetic треугольники на известном фоне; два прозрачных слоя в обоих порядках должны давать соответствующие разные RGBA. Алгоритм сортировки здесь не реализован |
| Alpha modes | Opaque сохраняет fragment при alpha0 и ниже cutoff; cutout отбрасывает только `alpha < cutoff`, равенство сохраняет; transparent передаёт непрерывную alpha в blend | Пограничные alpha samples, включая ровно порог; отсутствие безусловного clipping в opaque/transparent; source variant и sampler сначала фиксируются |
| Lighting | Только N·L calibration с известными векторами и цветами | Сначала unlit/control, затем утверждённый original BRDF slice; original runtime golden всё ещё требуется |
| Missing data | Проверяется полнота каталога различимых случаев; production validation ещё нет | Отдельные диагностики null texture, unresolved reference, missing normal/tangent и неизвестного channel semantic; отсутствие молчаливого «готового» материала |

Численный допуск CPU-эталонов — `1e-7`. Перцентили производительности здесь
не измеряются. GPU/readback пока **не выполняется этим pack**; критерии справа
предназначены для следующего этапа после DATA-001. Точные правила normal-map
packing, UV conventions и template defaults должны опираться на источники,
перечисленные в [MATERIAL_REQUIREMENTS.md](../MATERIAL_REQUIREMENTS.md), а не выводиться из этих fixtures.

Команда из назначенной рабочей копии после подключения модуля:

```powershell
.\tools\dev.ps1 -Agent 3 -CargoArgs @('test','-p','native-client','--test','imported_gpu','material_reference','--locked')
```

Для будущих графических запусков обязателен `tools/dev.ps1 -Agent 3 -Gpu`.
