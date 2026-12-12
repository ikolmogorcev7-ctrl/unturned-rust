param(
    [string]$BaseRef,
    [string]$HeadRef = 'HEAD',
    [string]$HeadBranch,
    [string]$PullRequestBody = ''
)
$ErrorActionPreference = 'Stop'

function Test-AgentScope {
    param([object]$Policy, [string]$Branch, [string]$Body, [string[]]$Paths)
    $role = @($Policy.roles | Where-Object { $Branch -cmatch $_.branch_pattern })
    if ($role.Count -ne 1) { throw "Branch '$Branch' has no unique assigned role; ask the lead to assign it." }
    $role = $role[0]
    if ($role.task_pattern -and $Body -cnotmatch $role.task_pattern) {
        throw "PR body must contain a separate Task: line for the assigned $($role.name) task."
    }
    if ($role.task_pattern) {
        $taskLine = [regex]::Match($Body, $role.task_pattern).Value
        $task = ($taskLine -replace '^Task:\s*', '').Trim()
        if ($role.active_tasks -cnotcontains $task) {
            throw "Task '$task' is not assigned for execution; queued tasks need a lead assignment first."
        }
    }
    foreach ($path in $Paths) {
        # Git uses forward slashes. Reject ambiguous spellings rather than
        # accepting platform-specific path normalization in an ownership check.
        if ($path -match '(^/|\\|(^|/)\.\.?(/|$))') { throw "Ambiguous changed path: $path" }
        if (@($role.denied_paths | Where-Object { $path -ieq $_ }).Count) {
            throw "Shared contract requires a lead-owned prerequisite PR: $path"
        }
        if (@($role.denied_prefixes | Where-Object {
            $path.StartsWith($_, [StringComparison]::OrdinalIgnoreCase)
        }).Count) {
            throw "Shared contract directory belongs to the lead: $path"
        }
        $allowed = @($role.allowed_prefixes | Where-Object {
            if ($_ -eq '' -or $_.EndsWith('/')) {
                $path.StartsWith($_, [StringComparison]::Ordinal)
            } else {
                $path -ceq $_
            }
        }).Count -gt 0
        if (-not $allowed) { throw "Role '$($role.name)' does not own changed path: $path" }
    }
    return $role.name
}

# Dot-sourcing permits dependency-free tests of the exact policy function.
if ($MyInvocation.InvocationName -eq '.') { return }
if (-not $BaseRef -or -not $HeadBranch) { throw 'BaseRef and HeadBranch are required.' }
$policyPath = Join-Path $PSScriptRoot 'agent-scopes.json'
$policy = Get-Content -LiteralPath $policyPath -Raw | ConvertFrom-Json

# Resolve explicit commits first. This also fails when the checkout did not
# fetch the PR base; a shallow or missing comparison must never pass silently.
$baseCommit = & git rev-parse --verify "${BaseRef}^{commit}"
if ($LASTEXITCODE -ne 0) { throw 'Cannot resolve the PR base commit.' }
$headCommit = & git rev-parse --verify "${HeadRef}^{commit}"
if ($LASTEXITCODE -ne 0) { throw 'Cannot resolve the PR head commit.' }
$mergeBase = & git merge-base $baseCommit $headCommit
if ($LASTEXITCODE -ne 0) { throw 'PR commits have no available common ancestor.' }

# --no-renames checks BOTH sides of a rename. Git quotes unusual filenames;
# they consequently fail the exact allow-list, instead of bypassing it.
$paths = @(& git -c core.quotepath=false diff --name-only --no-renames "$mergeBase..$headCommit" --)
if ($LASTEXITCODE -ne 0) { throw 'Cannot enumerate changed paths.' }
$role = Test-AgentScope -Policy $policy -Branch $HeadBranch -Body $PullRequestBody -Paths $paths
Write-Output "Ownership PASS: role=$role, files=$($paths.Count), base=$mergeBase, head=$headCommit"
