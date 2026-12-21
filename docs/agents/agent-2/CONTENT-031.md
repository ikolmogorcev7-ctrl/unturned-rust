# CONTENT-031 — общая текстура для двух сеток

[Задание](../../assignments/CONTENT-031.md) · [Ключи и результаты](content031/checks.json) · [Утилита](../../../crates/assets/examples/compose_surface.rs)

Без флага `compose_surface` по-прежнему принимает одну сетку. Флаг `--shared-atlas` означает, что автор проверил пригодность одной картинки для обеих развёрток. Он требует ровно две сетки. По совпадению размеров или числу вершин такого решения принять нельзя.

## Проверка источника

В [Player_Client.prefab, строки 1324–1331](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Resources/Characters/Player_Client.prefab#L1324-L1331) сверены две строки LOD объекта Third. Они ведут к разным renderer. [CONTENT-017](CONTENT-017.md) и [CONTENT-018](CONTENT-018.md) прослеживают Model_0 и Model_1 как два уровня детализации. Структурное соответствие сохраняет различие идентификаторов.

Для поколения `434c9f2be676f405c4076322235afb85b6888af95b5e47551569183bd74f8239` подтверждены 30 узлов и [статический кадр](../../reports/2026-12-13-character-frame.json) с корнем 0 и индексом сетки 0. [INT012](../../reports/2026-12-12-integration-12.json) даёт 464 и 188 вершин. Для 652 пар координат ожидается `44 + 2 × 8 + 652 × 8 + 32 = 5308` байт UVPAIR01. [INT011](../../reports/2026-12-11-integration-11.json) содержит счётчики 450 и 382 ключа, всего 832. Эти отчёты не предоставляют сами координаты, готовые клипы или подтверждение общего изображения. Все прогоны ниже использовали только собственные данные. Размеры и идентификаторы старого набора в код не внесены.

## Проверки и память

1. До открытия больших файлов проверяются размеры, умножение и два бюджета. Пусть `P = 4 × ширина × высота`. Для основы и 0–4 наложений требуется `P × (1 + число слоёв) ≤ 32 МиБ`. Для двух выходных записей требуется `2P ≤ 32 МиБ`. Одна сетка допускает до 32 МиБ. Форма сырого RGBA8 задана вызывающим кодом, по длине не отличить две формы с одинаковым числом пикселей.
2. UPOSCHR1 проверяется с ожидаемым поколением. По всем сеткам вычисляется точная длина UVPAIR01. Сверяются ключ файла, внутренний хеш, порядок и длины записей, конечность координат. Ошибка в последней координате останавливает работу до чтения цветов.
3. `surface_layers::compose` выполняется один раз. Обе записи заимствуют готовое изображение. `CharacterSurface::validate` сопоставляет по порядку обе пары renderer и mesh. `surface_encoder::encode` повторно проверяет биты UV и пишет две копии в один SURFRG01. JSON сохраняет один `image_sha256` для обеих записей и отдельный `colour_sha256` для всего файла. Форматы и зависимости сохранены.
4. На этапе смешивания одновременно нужны исходные пиксели и одна готовая картинка. К началу кодирования исходные пиксели освобождены. Пик полезных данных цвета ограничен 48 МиБ для пары и 64 МиБ для одной сетки. К длине файла добавляются 164 или 120 байт заголовков соответственно. Отдельно действуют лимиты позиций 8 МиБ на файл и 10 МиБ на кэш. Для пары файл UV занимает до 800 092 байт, каждый из двух декодированных наборов всех UV до 800 000 байт. Временный набор в кодере освобождается до выделения выходного файла. Это расчёт объёмов данных, RSS не измерялся.
5. Сохранены проверки пути и публикация через временный файл без перезаписи. Доверенный каталог агента должен оставаться под его контролем. Повторный запуск в занятом каталоге оставляет прежний файл целым.

## Воспроизведение

PowerShell в копии агента №2, Python 3 из его кэша. Ключи в этом примере происходят от доверенного генератора. Для внешнего набора требуются заранее известные ключи. Для каждого результата создаётся отдельный каталог, так как генератор уже записывает свой `colour.rgba`.

```powershell
& ./tools/dev.ps1 -Agent 2 -EnvironmentProbe | Out-Null
rustfmt --edition 2024 --check crates/assets/examples/compose_surface.rs
if ($LASTEXITCODE) {throw 'format check'}
& ./tools/dev.ps1 -Agent 2 -CargoArgs @('test','--locked','-p','native-assets','--example','compose_surface')
if ($LASTEXITCODE) {throw 'example tests'}
& ./tools/dev.ps1 -Agent 2 -CargoArgs @('clippy','--locked','-p','native-assets','--example','compose_surface','--','-D','warnings')
if ($LASTEXITCODE) {throw 'Clippy'}

$ErrorActionPreference = 'Stop'
& ./tools/dev.ps1 -Agent 2 -EnvironmentProbe | Out-Null
$python = Join-Path $env:UNTURNED_AGENT_CACHE 'uv-python\cpython-3.13-windows-x86_64-none\python.exe'
$root = $env:UNTURNED_AGENT_OUTPUTS
$tag = 'content031-' + [guid]::NewGuid().ToString('N').Substring(0,8)
$env:UNTURNED_SURFACE_QA_FIXTURES = Join-Path $root "$tag-proof"
foreach ($rig in 'pair','walker') {
    $src = Join-Path $root "$tag-$rig"
    $keys = & $python -B ./tools/qa/preview_fixture.py --rig $rig --ordinal 0 $src | ConvertFrom-Json
    if ($LASTEXITCODE) {throw 'fixture'}
    $uv = (Get-FileHash -LiteralPath "$src\mesh.uv" -Algorithm SHA256).Hash.ToLowerInvariant()
    $raw = [byte[]]$(foreach ($y in 0..3) {foreach ($x in 0..7) {(23+29*$x), (32+61*$y), 73, 255}})
    [IO.File]::WriteAllBytes("$src\base.raw", $raw)
    [IO.File]::WriteAllBytes("$src\lower.raw", [byte[]](@(10,30,250,128)*32))
    [IO.File]::WriteAllBytes("$src\upper.raw", [byte[]](@(222,60,8,255,1,2,3,0)*16))
    $common = @('run','--locked','-q','-p','native-assets','--example','compose_surface','--',
        '--positions',"$src\positions.bin",'--generation',$keys.generation,
        '--uv',"$src\mesh.uv",'--uv-sha256',$uv,'--width','8','--height','4','--base',"$src\base.raw")
    $count = 1
    if ($rig -eq 'pair') { $common += '--shared-atlas'; $count = 2 }
    foreach ($case in 'plain','dressed') {
        $dest = "$tag-$rig-$case"
        New-Item -ItemType Directory -Path "$root\$dest" | Out-Null
        $cli = $common + @('--output-dir',$dest)
        if ($case -eq 'dressed') { $cli += @('--layer',"$src\lower.raw",'--layer',"$src\upper.raw") }
        $report = & ./tools/dev.ps1 -Agent 2 -CargoArgs $cli | ConvertFrom-Json
        if ($LASTEXITCODE) {throw 'compose'}
        $report | ConvertTo-Json -Compress
        if ((Get-FileHash -LiteralPath "$root\$dest\colour.rgba").Hash -ne $report.colour_sha256) {throw 'output'}
        if ((Get-FileHash -LiteralPath "$src\colour.rgba").Hash -ne $keys.colour_sha256) {throw 'input'}
    }
    $proof = Join-Path $env:UNTURNED_SURFACE_QA_FIXTURES $rig
    New-Item -ItemType Directory -Path $proof | Out-Null
    Copy-Item -LiteralPath "$src\positions.bin","$src\mesh.uv","$root\$dest\colour.rgba" -Destination $proof
    $verified = @{rig=$rig; generation=$keys.generation; uv_sha256=$uv;
        colour_sha256=$report.colour_sha256; image_sha256=(@($report.image_sha256)*$count)}
    [IO.File]::WriteAllText("$proof\keys.json", ($verified | ConvertTo-Json -Compress))
}
& ./tools/dev.ps1 -Agent 2 -CargoArgs @('test','--locked','-p','native-assets','--lib',
    'surface_encoder::tests::qa_surface_fixtures','--','--ignored','--exact')
if ($LASTEXITCODE) {throw 'readback'}
```

| Вход | Байты UV | Байты SURFRG01 | Что проверено |
| --- | ---: | ---: | --- |
| pair, 8 × 4 | 228 | 420 | Две записи, общий ключ, ноль и два слоя |
| walker, 8 × 4 | 6100 | 248 | Сохранён прежний вывод, без слоёв совпал с генератором |
| Собственный вариант walker, 64 × 64 | 9116 | 32932 | 752 и 376 вершин, две записи с одинаковой картинкой и альфой 255 |

Для четырёх вариантов 8 × 4 независимо собраны эталоны Python. На чётных пикселях при двух слоях сверху непрозрачный оранжевый. На нечётных после перевода RGB из sRGB в линейное пространство взяты доли 127/255 основы и 128/255 нижнего слоя. Результат возвращён в sRGB с округлением до байта. Заголовки упакованы по порядку с числами little-endian. Все четыре файла совпали побайтно. При повторном запуске совпали ключи, исходные файлы остались целыми.

Для дополнительного набора использованы две сетки разной плотности и свои слои. Команда та же с `--shared-atlas --width 64 --height 64 --base base.raw --layer jacket.raw --layer trim.raw` и его собственными ключами. Независимо сверены заголовки, ключи, непрозрачность и равенство изображений. В тесте двух треугольников разметка каждой сетки проверяется побитово, включая отрицательный ноль. Проверены отказы при перестановке, ошибках второй записи с пересчитанными хешами, изменении пикселя второго изображения, неверных ключах и превышении лимита на один пиксель.

На Windows прошли 13 тестов примера, адресные rustfmt и Clippy. Отдельный тест чтения обеих конфигураций и повторной записи прошёл. Проверка ссылок Unix на Windows не запускалась. По назначению общие проверки выполняет GitHub. Экспорт игровых ресурсов, отрисовка и подбор материалов в проверку утилиты не входят.
