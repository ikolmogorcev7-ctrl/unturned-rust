# Local test fixture only. Reads the supplied SDK and the installed item metadata.
# No source assets or generated profiles belong in the repository.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Sdk,
    [Parameter(Mandatory)][string]$Items,
    [Parameter(Mandatory)][string]$Destination,
    [Parameter(Mandatory)][string]$ArtBuilder,
    [string]$Name = 'Survivor',
    [switch]$ProBadge,
    [ValidateRange(0,10)][int]$Skillset = 0
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$dest = [IO.Path]::GetFullPath($Destination)
if ((Test-Path -LiteralPath $dest) -or !(Test-Path -LiteralPath (Split-Path $dest) -PathType Container)) {
    throw 'Supply a new directory under an existing output folder'
}
foreach ($source in @($Sdk, $Items)) {
    $path = (Resolve-Path -LiteralPath $source).Path.TrimEnd('\','/') + [IO.Path]::DirectorySeparatorChar
    if ($dest.StartsWith($path,[StringComparison]::OrdinalIgnoreCase)) { throw 'Output overlaps a source' }
}
$recipe = [Collections.Generic.List[object]]::new()
function Read-FixtureEntry([string]$folder,[string]$icon,[int]$page=0) {
    $dir = Join-Path $Items $folder
    $data = @{}
    foreach ($line in (Get-Content -LiteralPath (Join-Path $dir ((Split-Path $dir -Leaf)+'.dat')))) {
        if ($line -match '^(ID|Size_X|Size_Y|Width|Height|Rarity|Type|Useable|Health|Water|Food|Bleeding_Modifier|Bones_Modifier|Size_Z|Use_Auto_Icon_Measurements)\s+(\S+)') {
            $data.Add($Matches[1],$Matches[2])
        }
    }
    $text = Get-Content -LiteralPath (Join-Path $dir 'English.dat')
    $description = @($text | Where-Object { $_ -match '^Description\s+' })
    if ($description.Count -ne 1) { throw "Missing or ambiguous description in $dir" }
    $name = $text | Where-Object { $_ -match '^Name\s+' }
    if (@($name).Length -ne 1) { throw "Missing or ambiguous display name in $dir" }
    $definition = [ordered]@{ id = [uint16]$data.ID; size = @([byte]$data.Size_X,[byte]$data.Size_Y) }
    if ($page) {
        $definition.storage = [ordered]@{ page=$page; size=@([byte]$data.Width,[byte]$data.Height) }
    }
    $model = [ordered]@{
        id=$definition.id
        icon=$icon
        folder=$folder
        size=$definition.size
        automatic=($data['Use_Auto_Icon_Measurements'] -ne 'false')
        half_height=if ($data.ContainsKey('Size_Z')) { [float]::Parse($data['Size_Z'],[Globalization.CultureInfo]::InvariantCulture) } else { $null }
    }
    switch ($page) {
        3 { $model.attachment='backpack' }
        4 { $model.attachment='vest' }
        5 { $model.layer='shirt' }
        6 { $model.layer='pants' }
    }
    $recipe.Add($model)
    [ordered]@{
        definition = $definition
        details = [ordered]@{
            category = switch ($data.Type) {
                'Water' { 'Drink' }
                'Medical' { 'Medicine' }
                'Supply' { 'Crafting Supply' }
                default { $data.Type }
            }
            description = ($description[0] -replace '^Description\s+','').Trim()
            usable = $data.ContainsKey('Useable')
            water = [int]$data['Water']
            health = [int]$data['Health']
            food = [int]$data['Food']
            bleeding = $data['Bleeding_Modifier'] -eq 'Heal'
            bones = $data['Bones_Modifier'] -eq 'Heal'
        }
        name = ($name -replace '^Name\s+','').Trim()
        icon = $icon
        rarity = if ($data.ContainsKey('Rarity')) { $data['Rarity'].ToLowerInvariant() } else { 'common' }
    }
}
$catalog = @(
    Read-FixtureEntry Backpacks/Dufflebag_Orange pack 3
    Read-FixtureEntry Vests/Vest_Spec_Ops vest 4
    Read-FixtureEntry Shirts/Tee_Black shirt 5
    Read-FixtureEntry Pants/Trouser_Pants pants 6
    Read-FixtureEntry Water/Bottled_Water water
    Read-FixtureEntry Medical/Medkit medkit
    Read-FixtureEntry Medical/Bandage bandage
    Read-FixtureEntry Supplies/Tape tape
    Read-FixtureEntry Water/Box_Milk milk
    Read-FixtureEntry Water/Box_Orange juice
    Read-FixtureEntry Supplies/Cloth cloth
    Read-FixtureEntry Supplies/Sheet_Metal metal
)
$ids = @{}
foreach ($entry in $catalog) { $ids.Add($entry.icon,$entry.definition.id) }
$font = Join-Path $Sdk 'Assets/Resources/Fonts/LiberationSans.ttf'
$profile = [ordered]@{
    schema = 2
    display_name = $Name
    pro_badge = $ProBadge.IsPresent
    skillset = $Skillset
    condition = @([ordered]@{item=1;percent=84})
    font_sha256 = (Get-FileHash -LiteralPath $font).Hash.ToLowerInvariant()
    hands = [ordered]@{page=2; size=@(5,3)}
    nearby = [ordered]@{page=8; size=@(8,16)}
    catalog = $catalog
    items = @(
        [ordered]@{id=1; kind=$ids.pack}
        [ordered]@{id=2; kind=$ids.vest}
        [ordered]@{id=3; kind=$ids.shirt}
        [ordered]@{id=4; kind=$ids.pants}
        [ordered]@{id=5; kind=$ids.milk; place=[ordered]@{page=2; cell=@(0,0); turn=1}}
        [ordered]@{id=6; kind=$ids.water; place=[ordered]@{page=2; cell=@(3,0)}}
        [ordered]@{id=7; kind=$ids.medkit; place=[ordered]@{page=3; cell=@(0,0)}}
        [ordered]@{id=8; kind=$ids.bandage; place=[ordered]@{page=3; cell=@(5,1)}}
    )
}
$null = New-Item -ItemType Directory -Path $dest
$inputFile = Join-Path $dest 'recipe.json'
[IO.File]::WriteAllText($inputFile,(ConvertTo-Json -InputObject $recipe -Depth 5 -Compress),[Text.UTF8Encoding]::new($false))
$bundle = Join-Path (Split-Path $Items -Parent) 'core.masterbundle'
$hash = & $ArtBuilder --bundle $bundle --scratch $dest --recipe $inputFile --output $dest
if ($LASTEXITCODE -ne 0 -or $hash -cnotmatch '^[a-f0-9]{64}$') { throw 'Inventory art builder failed' }
$profile.art_sha256 = $hash
$profile.distance_font_sha256 = & (Join-Path $PSScriptRoot 'new-dashboard-font.ps1') -Sdk $Sdk -Destination $dest
$json = ConvertTo-Json -InputObject $profile -Compress -Depth 10
Copy-Item -LiteralPath $font -Destination (Join-Path $dest 'inventory.ttf')
$file = Join-Path $dest 'inventory.json'
[IO.File]::WriteAllText($file,$json,[Text.UTF8Encoding]::new($false))
(Get-FileHash -LiteralPath $file).Hash.ToLowerInvariant()
