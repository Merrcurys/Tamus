# Run only on a clean, disposable Windows runner. The uninstaller must
# leave a user-created project in place.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'This check requires an ephemeral GitHub-hosted runner'
}
if (Test-Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Tamus.Native') {
    throw 'A Tamus installation already exists'
}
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
if (-not $window.CloseMainWindow()) { throw 'Installed Tamus did not accept the close request' }
if (-not $window.WaitForExit(30000)) {
    $window.Refresh()
    throw "Timeout after close. Title '$($window.MainWindowTitle)', responding $($window.Responding)"
}
if ($window.ExitCode -ne 0) { throw "Installed Tamus exited with $($window.ExitCode)" }
$uninstall = Start-Process -FilePath "$base\Uninstall.exe" -ArgumentList "/S _?=$base" -PassThru -Wait
if ($uninstall.ExitCode -ne 0 -or (Test-Path -LiteralPath "$base\Tamus.exe") -or -not (Test-Path -LiteralPath "$base\Проверка проекта.rsf")) {
    throw "Failed to remove Tamus and retain user data ($($uninstall.ExitCode))"
}
