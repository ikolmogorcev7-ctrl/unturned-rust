# Original Unturned visual reference: Ultra / SMAA, 2026-12-11

Пользователь прислал 24 снимка и указал Ultra / SMAA. Все 24 явно перечисленных PNG найдены; их заголовки IHDR подтверждают размер 3440 x 1440. Каталог [2026-12-11-ultra-smaa-reference.json](2026-12-11-ultra-smaa-reference.json) содержит точные пути, размеры файлов, SHA-256 и номера изображений. Исходные PNG в Steam прочитаны без изменений и копирования; изображения и игровые данные не добавлялись в Git.

На оверлее отображается `3.26.3.16`; это видимый текст версии, а не независимая проверка установленной сборки. Размер PNG также не доказывает родное разрешение монитора или отсутствие масштабирования.

Настройки зафиксированы изображениями 23 (`18-50-01`, верхняя часть меню) и 24 (`18-50-06`, нижняя часть меню):

- Anti-Aliasing: **SMAA**; Render Mode: **Deferred [Recommended]**; Anisotropic Filtering: **Forced On**.
- Max Draw Distance: **200%**; Nearby Draw Distance и Landmark Draw Distance: **100%**.
- Ultra: Landmarks, Effect Duration, Grass Density, Sun Shafts Quality, Lighting Quality, Screen Space Reflection Quality, Water Quality, Planar Reflection Quality, Dual-Render Scope Quality, Outline Quality, Terrain Quality.
- Включены Load Clutter, Ragdolls, Debris, Ambient Occlusion, Bloom, Film Grain, Terrain Transition, Grass Displacement, Wind Effects, Scope Focus Foliage, Blast Marks, Rain Puddles, Snow Glitter, Triplanar Mapping, Skybox Reflection, Item Icon Anti-Aliasing и Chromatic Aberration.
- Darken Scope Peripheral выглядит выключенным; это визуальное чтение меню.

Набор достаточен для первого визуального ориентира: дневной снег и переход к земле; зелёная трава, склоны и цветы; кроны вблизи и вдали; тени строений и растительности; солнце и лучи; дневные и ночные помещения; ночное небо и наружная сцена. Цветные каймы на отдельных кадрах видны, но единственная причина по статичному кадру не установлена.

Снимки не являются замером производительности: цифры FPS в оверлее не заменяют трассу времени кадров. Не закреплены точные FOV, преобразование камеры, игровое время, погода или экспозиция; снежный и зелёный наборы не объявляются парными кадрами одного состояния. Парного сравнения SMAA с FXAA нет. Для дальнейшего точного сопоставления света потребуются одинаковые положения камеры и условия оригинала/порта; для мерцания листвы — короткая запись движения. Сейчас дополнительные снимки не требуются.

Этот каталог фиксирует только визуальные ориентиры и не расширяет текущую интеграцию исходных данных персонажа и GPU skinning до работ над освещением.
