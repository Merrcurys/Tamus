# Run only on a clean, disposable Windows runner. The uninstaller must
# leave a user-created project in place.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'This check requires an ephemeral GitHub-hosted runner'
}
if (Test-Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Tamus.Native') {
    throw 'A Tamus installation already exists'
}
# Keep the Win32 probe outside both distributable packages.
& cargo build --locked -p tamus-wincheck
if ($LASTEXITCODE -ne 0) { throw 'Failed to build the window frame test' }
$frameTest = (Resolve-Path -LiteralPath 'target\debug\tamus-wincheck.exe').Path
$base = Join-Path $env:RUNNER_TEMP ('Tamus test ' + [System.Guid]::NewGuid().ToString('N'))
$installer = (Get-Item 'target\packages\*-setup.exe').FullName
$install = Start-Process -FilePath $installer -ArgumentList "/S /D=$base" -PassThru -Wait
if ($install.ExitCode -ne 0 -or -not (Test-Path -LiteralPath "$base\Tamus.exe")) {
    throw "Failed to install Tamus ($($install.ExitCode))"
}
& "$base\tamus-cli.exe" demo "$base\Проверка проекта.rsf"
if ($LASTEXITCODE -ne 0) { throw 'Installed command-line tool failed' }
& "$base\tamus-cli.exe" check "$base\Проверка проекта.rsf"
if ($LASTEXITCODE -ne 0) { throw 'Installed project check failed' }
& "$base\tamus-cli.exe" export "$base\Проверка проекта.rsf" "$base\Комплект.pdf" --all
if ($LASTEXITCODE -ne 0 -or (Get-Item -LiteralPath "$base\Комплект.pdf").Length -lt 256) {
    throw 'Installed PDF export failed'
}
$before = (Get-FileHash -LiteralPath "$base\Проверка проекта.rsf" -Algorithm SHA256).Hash
$window = Start-Process -FilePath "$base\Tamus.exe" -ArgumentList ('"' + $base + '\Проверка проекта.rsf"') -PassThru
# Windows may publish a handle before eframe is ready to process a
# close request. Require the title set by the first rendered project.
$timer = [Diagnostics.Stopwatch]::StartNew()
$loaded = $false
while ($timer.Elapsed.TotalSeconds -lt 45) {
    $window.Refresh()
    if ($window.HasExited) { throw "Tamus exited during startup ($($window.ExitCode))" }
    if ($window.MainWindowHandle -ne 0 -and $window.MainWindowTitle -like 'Проверка проекта.rsf*' -and $window.Responding) {
        $loaded = $true
        break
    }
    Start-Sleep -Milliseconds 250
}
if (-not $loaded) { throw "Tamus did not display the test project. Title was '$($window.MainWindowTitle)'" }
Write-Host "Opened '$($window.MainWindowTitle)' in $($timer.ElapsedMilliseconds) ms"
# The last simulated click is the editor's own close button. Confirm that
# the installed process actually exits and the project stays unchanged.
$handle = $window.MainWindowHandle.ToInt64()
# This guard is deliberately paired with the ephemeral-runner check above.
# Only the probe cursor can move. Every press targets the known test HWND.
& $frameTest $handle $window.Id --isolated-desktop
if ($LASTEXITCODE -ne 0) { throw 'Installed Tamus window controls failed' }
if (-not $window.WaitForExit(30000)) {
    $window.Refresh()
    throw "Timeout after close. Title '$($window.MainWindowTitle)', responding $($window.Responding)"
}
if ($window.ExitCode -ne 0) { throw "Installed Tamus exited with $($window.ExitCode)" }
if ((Get-FileHash -LiteralPath "$base\Проверка проекта.rsf" -Algorithm SHA256).Hash -ne $before) {
    throw 'Window controls changed the test project'
}
# Re-run the installer exactly as the in-app updater does. A portable
# upgrade must not redirect the installed copy's registry entries.
$portable = Join-Path $env:RUNNER_TEMP ('Tamus portable ' + [System.Guid]::NewGuid().ToString('N'))
$upgrade = Start-Process -FilePath $installer -ArgumentList "/S /WAITPID=$($window.Id) /PORTABLE /D=$portable" -PassThru -Wait
if ($upgrade.ExitCode -ne 0 -or -not (Test-Path -LiteralPath "$portable\tamus-cli.exe") -or (Test-Path -LiteralPath "$portable\Uninstall.exe")) {
    throw 'Portable upgrade registered an installation or failed to write the program'
}
$installed = Get-ItemPropertyValue 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Tamus.Native' -Name InstallLocation
if ($installed -ne $base) { throw 'Portable upgrade changed the installed copy' }
$upgrade = Start-Process -FilePath $installer -ArgumentList "/S /WAITPID=$($window.Id) /D=$base" -PassThru -Wait
if ($upgrade.ExitCode -ne 0 -or (Get-FileHash -LiteralPath "$base\Проверка проекта.rsf" -Algorithm SHA256).Hash -ne $before) {
    throw 'Upgrade failed or modified a project'
}
$uninstall = Start-Process -FilePath "$base\Uninstall.exe" -ArgumentList "/S _?=$base" -PassThru -Wait
if ($uninstall.ExitCode -ne 0 -or (Test-Path -LiteralPath "$base\Tamus.exe") -or -not (Test-Path -LiteralPath "$base\Проверка проекта.rsf")) {
    throw "Failed to remove Tamus and retain user data ($($uninstall.ExitCode))"
}
