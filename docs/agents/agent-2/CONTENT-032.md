# CONTENT-032 — лицо поверх кожи под одеждой

[Задание](../../assignments/CONTENT-032.md) · [Пример](../../../crates/assets/examples/compose_surface.rs) · [Тесты](../../../crates/assets/examples/compose_surface/tests.rs) · [Результаты](content032/checks.json)

## Правила SDK

До изменения примера сверены пять файлов предоставленной пользователем папки с деревом SDK на `c8f74c43e229e0510f246b17c0650c050ae0d203`. Для каждого файла SHA-1 объекта Git с заголовком совпал с идентификатором из `git --no-lazy-fetch ls-tree`. Размеры и SHA-256 приведены в отчёте.

[HumanClothes.cs](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs#L993-L1009) задаёт параметры материала, в том числе лицо. См. также [параметры брюк](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs#L1054) и [выбор Standard/Clothes](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs#L1653). Ссылка на шейдер в [Clothes.mat](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Resources/Materials/Clothes.mat#L11) совпадает с [GUID шейдера](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Shaders/Standard/StandardClothes.shader.meta#L2). Для [лица](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Resources/Materials/Clothes.mat#L43-L46) и [рубашки](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Resources/Materials/Clothes.mat#L79-L82) в материале сохранены единичный масштаб и нулевое смещение.

[StandardClothes.shader, строки 49–63](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Shaders/Standard/StandardClothes.shader#L49-L63) задаёт координаты лица `(s, t) = (8u − 6, 8v − 7)` и маску единичного квадрата. Вычисление предшествует изменению UV рубашки по `_FlipShirt`. На цвет кожи накладывается лицо с учётом его прозрачности, затем рубашка и брюки.

## Правила утилиты

Флаг `--face face.raw` добавляет к прежним аргументам ровно 1024 байта RGBA8 sRGB без заголовка, 16×16 с прямым альфа-каналом. Непрозрачная основа `--base` уже содержит цвет кожи. С лицом требуется 128×128. Все строки идут сверху вниз. Только у лица можно явно выбрать обратное хранение через `--face-bottom-up`. Этот флаг требует `--face`. Ориентацию исходных байтов задаёт автор файла.

В системе клиента центр пикселя имеет `u = (x + 0.5) / 128` и `v = 1 − (y + 0.5) / 128`. Подстановка в формулу SDK даёт включительные границы по X от 96 до 111 и по Y от 0 до 15. Для входа с верхней строкой первой столбец равен `floor(16s)`, строка равна `floor(16(1 − t))`. Тест вычисляет эти значения независимо от копирования 16 строк в прозрачный слой.

Существующий `surface_layers::compose` получает лицо первым и все `--layer` в порядке аргументов. Один проход смешивает цвета в линейном пространстве с округлением в sRGB только в конце. Лицо занимает один из четырёх слоёв. Остаётся до трёх слоёв одежды, без лица до четырёх. Поле отчёта `layers` считает только `--layer`. Одна сетка остаётся обычным режимом, двум нужен явный `--shared-atlas`. Идентификаторы и UV каждой сохраняются.

Ограничения входных пикселей и выходных записей по 32 МиБ сохранены. Форма атласа и число слоёв проверяются до открытия позиций. Длины всех входов изображений сверяются до выделения буферов пикселей. При трёх слоях одежды с диска читается 263168 байт изображений. После расширения лица его исходные 1024 байта освобождаются до чтения основы. На этапе смешивания пять входов по 65536 байт и результат занимают до 393216 байт пикселей. Это расчёт без остальных структур и буферов кодирования. Пиковое потребление процесса не измерялось.

## Проверки

```powershell
& ./tools/dev.ps1 -Agent 2 -EnvironmentProbe | Out-Null
rustfmt --edition 2024 --check crates/assets/examples/compose_surface.rs
& ./tools/dev.ps1 -Agent 2 -CargoArgs @('test','--locked','-p','native-assets','--example','compose_surface')
& ./tools/dev.ps1 -Agent 2 -CargoArgs @('clippy','--locked','-p','native-assets','--example','compose_surface','--','-D','warnings')
```

На Windows прошли rustfmt для примера и его тестового модуля, 16 тестов и Clippy с запретом предупреждений. Для двух направлений строк на одной и двух сетках проверено шесть декодированных изображений по 16384 пикселя. У каждого проверены 256 пикселей внутри лица, четыре разных угла и 16128 снаружи. Два направления при соответствующем порядке байтов дают одинаковый файл. Проверены скрытый RGB, полупрозрачность, перекрытие двумя слоями одежды, сохранность входов. При частичном перекрытии получается 158, двойное округление дало бы 159. Полностью прозрачное лицо на узорчатой коже оставляет файл побайтно прежним.

Неверная ширина, высота, длина лица, лишний слой и флаг направления без лица отклоняются. Повторная запись не меняет готовый файл. Данные тестов созданы в примере. Общие проверки оставлены GitHub. Клиент, GPU и запуск пользователя не проверялись и не менялись. Здесь проверен цвет по центрам пикселей. Фильтрация, отражение рубашки, свечение, блеск и освещение Unity в пример не входят.
