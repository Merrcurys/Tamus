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
$timer = [Diagnostics.Stopwatch]::StartNew()
while (-not $window.HasExited -and $window.MainWindowHandle -eq 0 -and $timer.Elapsed.TotalSeconds -lt 45) {
    Start-Sleep -Milliseconds 250
    $window.Refresh()
}
if ($window.HasExited -or $window.MainWindowHandle -eq 0) { throw 'Installed Tamus failed to open a window' }
if (-not $window.CloseMainWindow() -or -not $window.WaitForExit(30000) -or $window.ExitCode -ne 0) {
    throw 'Installed Tamus failed to exit cleanly'
}
$uninstall = Start-Process -FilePath "$base\Uninstall.exe" -ArgumentList "/S _?=$base" -PassThru -Wait
if ($uninstall.ExitCode -ne 0 -or (Test-Path -LiteralPath "$base\Tamus.exe") -or -not (Test-Path -LiteralPath "$base\Проверка проекта.rsf")) {
    throw "Failed to remove Tamus and retain user data ($($uninstall.ExitCode))"
}
