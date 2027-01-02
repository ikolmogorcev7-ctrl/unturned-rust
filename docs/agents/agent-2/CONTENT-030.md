# CONTENT-030 — файл текстуры для предпросмотра

[Задание](../../assignments/CONTENT-030.md) · [Результаты](content030/checks.json) · [Утилита](../../../crates/assets/examples/compose_surface.rs)

`compose_surface` готовит один новый `colour.rgba` для одной сетки. Поколение позиций и ключ всего файла UV передаются явно. Имена из содержимого кэша никогда не используются для открытия файлов. Утилита передаёт проверенные данные в `surface_layers::compose`, `CharacterSurface::validate` и `surface_encoder::encode`. Общие форматы и зависимости сохранены.

## Откуда берутся правила

Сверен локальный [HumanClothes.cs](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs#L995-L1060) на ревизии `c8f74c43e229e0510f246b17c0650c050ae0d203`. Размер 43 350 байт и SHA-256 совпали с [проверкой CONTENT-014](content014/setters-recipe.md). Строки 995, 1006 и 1054 задают разные текстуры лица, рубашки и брюк. [Строка 1653](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs#L1653) запрашивает Standard/Clothes. Эти вызовы не раскрывают формулу шейдера. Порядок задаётся повторением `--layer`, последний слой сверху. Для авторских данных применяются [правила CONTENT-029](CONTENT-029.md).

## Как повторить

Команды для PowerShell 7 в копии агента №2. Нужен Python 3 с указанным локальным путём. Для этой синтетической проверки ключ UV получен из свежего файла доверенного генератора. Для внешнего набора передавайте заранее известные ключи. Для нового запуска используйте новое имя каталога.

```powershell
$ErrorActionPreference = 'Stop'
& ./tools/dev.ps1 -Agent 2 -EnvironmentProbe | Out-Null
$python = Join-Path $env:UNTURNED_AGENT_CACHE 'uv-python\cpython-3.13-windows-x86_64-none\python.exe'
$tag = 'content030-' + [guid]::NewGuid().ToString('N').Substring(0,8)
$walker = Join-Path $env:UNTURNED_AGENT_OUTPUTS "$tag-walker"
$keys = & $python -B ./tools/qa/preview_fixture.py --rig walker --ordinal 0 $walker | ConvertFrom-Json
if ($LASTEXITCODE) {throw 'walker'}
$uvKey = (Get-FileHash -LiteralPath "$walker\mesh.uv" -Algorithm SHA256).Hash.ToLowerInvariant()
$raw = [byte[]]$(foreach ($y in 0..3) {foreach ($x in 0..7) {(23+29*$x), (32+61*$y), 73, 255}})
[IO.File]::WriteAllBytes("$walker\base.raw", $raw)
[IO.File]::WriteAllBytes("$walker\lower.raw", [byte[]](@(10,30,250,128)*32))
[IO.File]::WriteAllBytes("$walker\upper.raw", [byte[]](@(222,60,8,255,1,2,3,0)*16))
foreach ($case in 'plain','dressed','again') {
    New-Item -ItemType Directory -Path (Join-Path $env:UNTURNED_AGENT_OUTPUTS "$tag-$case") | Out-Null
}
$common = @('run','--locked','-q','-p','native-assets','--example','compose_surface','--',
    '--positions',"$walker\positions.bin",'--generation',$keys.generation,
    '--uv',"$walker\mesh.uv",'--uv-sha256',$uvKey,'--width','8','--height','4','--base',"$walker\base.raw")
$overlays = @('--layer',"$walker\lower.raw",'--layer',"$walker\upper.raw")
foreach ($case in 'plain','dressed','again') {
    $cli = $common
    if ($case -ne 'plain') { $cli += $overlays }
    $report = & ./tools/dev.ps1 -Agent 2 -CargoArgs ($cli + @('--output-dir',"$tag-$case")) | ConvertFrom-Json
    if ($LASTEXITCODE) {throw "compose $case"}
    $report | ConvertTo-Json -Compress
}
```

В каталоге `$tag-walker` остаётся исходный набор генератора. Для следующего шага ведущий берёт `$tag-dressed/colour.rgba`, прежние `positions.bin`, `mesh.uv`, клипы и два новых ключа из JSON. Требуется отдельный `preview.json` со своим новым ключом. CLI не создаёт его и не запускает клиент.

## Файлы и память

- Одна пара ширины и высоты задаёт форму всех входов. Строки RGBA8 sRGB идут сверху вниз без отступов, у слоёв обычная альфа. Сырые пиксели не содержат заголовка. При другом количестве пикселей утилита отказывает, отличить две формы с равным числом пикселей по длине невозможно.
- Размер кэша позиций ограничен 8 МиБ, у прочитанного кэша собственный предел 10 МиБ. Буфер файла освобождается до чтения UV. Для одной сетки из N вершин [UVPAIR01](../../contracts/UV_PAIR_STREAM_V1.md) занимает 84 + 8N байт при N ≤ 50 000. Проверяются размеры открытых файлов, чтение до точной длины и отсутствие лишнего байта.
- Все входные пиксели вместе занимают до 32 МиБ. Длины всех слоёв проверяются до выделения их буферов. Во время смешивания одновременно хранятся входы и одно итоговое изображение. До кодирования входы освобождаются. Затем хранятся изображение и [SURFRG01](../../contracts/CHARACTER_WORLD_PREVIEW_V1.md#opaque-surface) с 120 байтами заголовков. Это до 64 МиБ данных цвета плюс заголовки. Дополнительно остаются кэш, файл UV и координаты. Повторное декодирование при сверке кодером добавляет до 400 000 байт пар UV до резервирования файла. Оценка относится к полезным данным, память процесса не измерялась. Работа линейна по объёму входов, выполняется вне кадра.
- `--output-dir` принимает имя существующего непосредственного подкаталога `UNTURNED_AGENT_OUTPUTS` из букв ASCII, цифр, дефиса и подчёркивания. Корень задаёт обёртка. Проверяются предки, ссылки, точки повторной обработки Windows и канонический родитель. После записи и синхронизации временного файла в том же каталоге выполняется повторная проверка и `persist_noclobber`. Каталоги находятся под контролем агента. Защита от одновременной злонамеренной замены самих каталогов не заявляется.

## Проверки

Код `a27f9a432e5f2ff2a6f43e2d330426c84ef73b95bb47e2b3dabebafcc139c90b`. На Windows прошли `rustfmt --edition 2024 --check crates/assets/examples/compose_surface.rs`, `test --locked -p native-assets --example compose_surface` (10 из 10) и `clippy --locked -p native-assets --example compose_surface -- -D warnings`. Cargo запускался через `tools/dev.ps1 -Agent 2`. Первый прогон обнаружил ошибку ожидания текста в тесте прозрачной основы. Теперь он проверяет вариант ошибки, номер пикселя и альфу. Добавлена проверка четвёртого и пятого слоёв.

Walker с 752 вершинами дал файлы по 248 байт. Без наложений все байты совпали с эталоном генератора. С двумя слоями результат повторён дважды с полным совпадением. CLI отклонил сгенерированную пару и попытку записать поверх исходного файла. Размеры и SHA-256 всех девяти файлов тестового каталога сохранились.

Для дополнительного чтения файла используйте сразу после команд выше следующий блок. Контрольная пара требуется существующему тесту кодера. Утилита по-прежнему принимает только одну сетку.

```powershell
$env:UNTURNED_SURFACE_QA_FIXTURES = Join-Path $env:UNTURNED_AGENT_OUTPUTS "$tag-proof"
$proof = Join-Path $env:UNTURNED_SURFACE_QA_FIXTURES 'walker'
$pair = Join-Path $env:UNTURNED_SURFACE_QA_FIXTURES 'pair'
New-Item -ItemType Directory -Path $proof | Out-Null
$pairKeys = & $python -B ./tools/qa/surface_fixture.py --rig pair $pair
if ($LASTEXITCODE) {throw 'pair generation'}
[IO.File]::WriteAllText("$pair\keys.json",$pairKeys)
Copy-Item -LiteralPath "$walker\positions.bin","$walker\mesh.uv" -Destination $proof
Copy-Item -LiteralPath "$env:UNTURNED_AGENT_OUTPUTS\$tag-dressed\colour.rgba" -Destination $proof
$verified = @{rig='walker';generation=$keys.generation;uv_sha256=$uvKey;colour_sha256=$report.colour_sha256;image_sha256=@($report.image_sha256)}
[IO.File]::WriteAllText("$proof\keys.json", ($verified | ConvertTo-Json -Compress))
& ./tools/dev.ps1 -Agent 2 -CargoArgs @('test','--locked','-p','native-assets','--lib','surface_encoder::tests::qa_surface_fixtures','--','--ignored','--exact')
if ($LASTEXITCODE) { throw 'surface readback' }
```

Связанный тест прошёл. Подтверждены ключи, обратное чтение и побайтовое повторное кодирование. Проверка ссылок Unix на Windows не запускалась. Общие проверки оставлены GitHub по поручению ведущего. Использованы свои изображения. Кадр, игровая внешность и оригинальные ассеты не проверялись.
