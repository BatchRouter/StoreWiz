# BuildWiz runs this before the install, after it and after the removal.
param([Parameter(Mandatory)] [ValidateSet('before', 'installed', 'removed')] [string] $Moment)
$ErrorActionPreference = 'Stop'
$ewiz = Join-Path $env:LOCALAPPDATA 'Programs\ExeWiz\ewiz.exe'
switch ($Moment) {
    before { if (Test-Path -LiteralPath $ewiz) { throw "$ewiz is here already." } }
    installed {
        & $ewiz --version
        if ($LASTEXITCODE -ne 0) { throw 'The setup did not get ExeWiz.' }
    }
    # Apps from StoreWiz still need ExeWiz.
    removed { if (-not (Test-Path -LiteralPath $ewiz)) { throw 'ExeWiz is gone.' } }
}
