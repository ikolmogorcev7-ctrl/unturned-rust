# Local test fixture only. Reads the supplied SDK and the installed item metadata.
# No source assets or generated profiles belong in the repository.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Sdk,
    [Parameter(Mandatory)][string]$Items,
    [Parameter(Mandatory)][string]$Destination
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
function Read-FixtureEntry([string]$folder,[string]$icon,[int]$page=0) {
    $dir = Join-Path $Items $folder
    $data = @{}
    foreach ($line in (Get-Content -LiteralPath (Join-Path $dir ((Split-Path $dir -Leaf)+'.dat')))) {
        if ($line -match '^(ID|Size_X|Size_Y|Width|Height|Rarity)\s+(\S+)') {
            $data.Add($Matches[1],$Matches[2])
        }
    }
    $name = Get-Content -LiteralPath (Join-Path $dir 'English.dat') | Where-Object { $_ -match '^Name\s+' }
    if (@($name).Length -ne 1) { throw "Missing or ambiguous display name in $dir" }
    $definition = [ordered]@{ id = [uint16]$data.ID; size = @([byte]$data.Size_X,[byte]$data.Size_Y) }
    if ($page) {
        $definition.storage = [ordered]@{ page=$page; size=@([byte]$data.Width,[byte]$data.Height) }
    }
    [ordered]@{
        definition = $definition
        name = ($name -replace '^Name\s+','').Trim()
        icon = $icon
        legendary = ($data['Rarity'] -eq 'Legendary')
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
    schema = 1
    font_sha256 = (Get-FileHash -LiteralPath $font).Hash.ToLowerInvariant()
    hands = [ordered]@{page=2; size=@(5,3)}
    nearby = [ordered]@{page=8; size=@(8,3)}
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
        [ordered]@{id=9; kind=$ids.juice; place=[ordered]@{page=8; cell=@(0,0)}}
    )
}
$json = ConvertTo-Json -InputObject $profile -Compress -Depth 10
$null = New-Item -ItemType Directory -Path $dest
Copy-Item -LiteralPath $font -Destination (Join-Path $dest 'inventory.ttf')
$file = Join-Path $dest 'inventory.json'
[IO.File]::WriteAllText($file,$json,[Text.UTF8Encoding]::new($false))
(Get-FileHash -LiteralPath $file).Hash.ToLowerInvariant()
