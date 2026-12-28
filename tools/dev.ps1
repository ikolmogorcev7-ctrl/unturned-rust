[CmdletBinding()]
param(
    [ValidateSet('Auto', '1', '2', '3', 'Agent1', 'Agent2', 'Agent3')]
    [string]$Agent = 'Auto',
    [ValidateRange(1, 64)]
    [int]$Jobs = 2,
    [switch]$Gpu,
    [switch]$EnvironmentProbe,
    [string[]]$PerformanceArgs,
    [string]$PythonPath = 'python',
    [string]$VulkanLayerPath,
    [string]$VulkanIcdPath,
    [Parameter(Position = 0, ValueFromRemainingArguments = $true)]
    [string[]]$CargoArgs
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function Get-PlainAbsolutePath([string]$Path) {
    $absolute = [IO.Path]::GetFullPath($Path).TrimEnd('\', '/')
    if (-not $absolute.StartsWith('D:\', [StringComparison]::OrdinalIgnoreCase)) {
        throw "Agent development paths must stay on D: $absolute"
    }
    # Reject junction/symlink parents before creating any runtime directories.
    # Resolve-Path alone can retain a junction spelling whose target is on C:.
    $current = $absolute
    while ($current) {
        if (Test-Path -LiteralPath $current) {
            $item = Get-Item -LiteralPath $current -Force
            if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
                throw "Agent development paths cannot use a reparse point: $current"
            }
        }
        $parent = [IO.Directory]::GetParent($current)
        $current = if ($null -eq $parent) { $null } else { $parent.FullName }
    }
    return $absolute
}

function Get-CheckoutRoot([string]$Directory) {
    $lines = @(& git -C $Directory rev-parse --show-toplevel 2>$null)
    if ($LASTEXITCODE -ne 0 -or $lines.Count -ne 1) {
        throw "Run tools/dev.ps1 from inside the assigned Git checkout: $Directory"
    }
    return Get-PlainAbsolutePath $lines[0]
}

if ((Get-Location).Provider.Name -ne 'FileSystem') {
    throw 'Run tools/dev.ps1 from a filesystem directory inside the assigned checkout.'
}
$checkout = Get-CheckoutRoot (Get-Location).ProviderPath
$scriptCheckout = Get-CheckoutRoot $PSScriptRoot
if (-not $checkout.Equals($scriptCheckout, [StringComparison]::OrdinalIgnoreCase)) {
    throw "The invoked dev.ps1 belongs to $scriptCheckout, but the current checkout is $checkout. Use this checkout's own tools/dev.ps1."
}
$checkouts = @{
    '1' = 'D:\UnturnedRust\repo'
    '2' = 'D:\UnturnedRust\worktrees\agent-2-content\unturned-rust'
    '3' = 'D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust'
}
$detected = @($checkouts.Keys | Where-Object {
    $checkout.Equals($checkouts[$_], [StringComparison]::OrdinalIgnoreCase)
})
if ($detected.Count -ne 1) {
    throw "Unregistered agent checkout: $checkout. Expected one of the three assigned D:\UnturnedRust checkouts."
}
$agentId = $detected[0]
if ($Agent -ne 'Auto' -and $Agent.ToUpperInvariant().Replace('AGENT', '') -ne $agentId) {
    throw "Requested $Agent, but $checkout belongs to Agent$agentId. No Cargo command was started."
}


if ($PerformanceArgs) {
    if ($agentId -ne '1' -or $EnvironmentProbe -or $CargoArgs) {
        throw 'Performance runs require Agent 1 and cannot be combined with Cargo or an environment probe.'
    }
    if ($PerformanceArgs[0] -eq 'pair' -and -not $Gpu) {
        throw 'Pass -Gpu for paired measurements so another graphics workload cannot run concurrently.'
    }
}

if ($VulkanLayerPath) {
    $VulkanLayerPath = Get-PlainAbsolutePath $VulkanLayerPath
    if (-not (Test-Path -LiteralPath $VulkanLayerPath -PathType Container)) {
        throw "Vulkan layer directory does not exist: $VulkanLayerPath"
    }
}
if ($VulkanIcdPath) {
    $VulkanIcdPath = Get-PlainAbsolutePath $VulkanIcdPath
    if (-not (Test-Path -LiteralPath $VulkanIcdPath -PathType Leaf)) {
        throw "Vulkan ICD manifest does not exist: $VulkanIcdPath"
    }
}
$runtime = Get-PlainAbsolutePath "D:\UnturnedRust\agents\agent-$agentId"
$directories = @{}
foreach ($name in @('target', 'cargo-home', 'temp', 'cache', 'outputs')) {
    $path = Get-PlainAbsolutePath (Join-Path $runtime $name)
    [IO.Directory]::CreateDirectory($path) | Out-Null
    $directories[$name] = $path
}
$env:CARGO_HOME = $directories['cargo-home']
$env:CARGO_TARGET_DIR = $directories['target']
$env:CARGO_BUILD_JOBS = $Jobs.ToString([Globalization.CultureInfo]::InvariantCulture)
$env:TEMP = $directories['temp']
$env:TMP = $directories['temp']
$env:TMPDIR = $directories['temp']
$env:UNTURNED_AGENT_ID = $agentId
$env:UNTURNED_AGENT_CACHE = $directories['cache']
$env:UNTURNED_AGENT_OUTPUTS = $directories['outputs']
if ($VulkanLayerPath) { $env:VK_LAYER_PATH = $VulkanLayerPath }
if ($VulkanIcdPath) { $env:VK_ICD_FILENAMES = $VulkanIcdPath }

# Only the no-argument default selects a command and --locked. Explicit Cargo
# arguments are forwarded unchanged, including subcommand-specific separators.
[string[]]$command = if ($null -eq $CargoArgs -or $CargoArgs.Count -eq 0) {
    @('build', '--release', '--workspace', '--locked')
} else {
    $CargoArgs
}
$gpuLockPath = Get-PlainAbsolutePath 'D:\UnturnedRust\coordination\gpu.lock'
$gpuLock = $null
try {
    if ($Gpu) {
        [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($gpuLockPath)) | Out-Null
        try {
            # The exclusive handle, not the presence of the file, owns the
            # reservation. Process termination also releases the OS lock.
            $gpuLock = [IO.File]::Open($gpuLockPath, [IO.FileMode]::OpenOrCreate,
                [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
        } catch [IO.IOException] {
            throw "GPU is reserved by another process, or its reservation file is unavailable: $gpuLockPath. Retry after the other GPU run finishes."
        }
        $owner = [Text.Encoding]::UTF8.GetBytes("Agent$agentId PID=$PID checkout=$checkout")
        $gpuLock.SetLength(0)
        $gpuLock.Write($owner, 0, $owner.Length)
        $gpuLock.Flush()
    }
    if ($EnvironmentProbe) {
        # A probe creates only the declared D: directories and optional lock;
        # it performs no Cargo command, package fetch, build or Vulkan launch.
        [ordered]@{
            agent = "Agent$agentId"
            checkout = $checkout
            runtime = $runtime
            environment = [ordered]@{
                CARGO_HOME = $env:CARGO_HOME
                CARGO_TARGET_DIR = $env:CARGO_TARGET_DIR
                CARGO_BUILD_JOBS = $env:CARGO_BUILD_JOBS
                TEMP = $env:TEMP
                TMP = $env:TMP
                TMPDIR = $env:TMPDIR
                UNTURNED_AGENT_CACHE = $env:UNTURNED_AGENT_CACHE
                UNTURNED_AGENT_OUTPUTS = $env:UNTURNED_AGENT_OUTPUTS
                VK_LAYER_PATH = $env:VK_LAYER_PATH
                VK_ICD_FILENAMES = $env:VK_ICD_FILENAMES
            }
            cargo_args = @($command)
            gpu_lock = [ordered]@{
                requested = [bool]$Gpu
                acquired = $null -ne $gpuLock
                path = $gpuLockPath
            }
        } | ConvertTo-Json -Depth 4
        return
    }
    Push-Location -LiteralPath $checkout
    try {
        if ($PerformanceArgs) {
            & $PythonPath -B tools/qa/measure.py @PerformanceArgs
        } else {
            & cargo @command
        }
        $cargoExitCode = $LASTEXITCODE
    } finally {
        Pop-Location
    }
    if ($cargoExitCode -ne 0) {
        exit $cargoExitCode
    }
} finally {
    if ($null -ne $gpuLock) { $gpuLock.Dispose() }
}
