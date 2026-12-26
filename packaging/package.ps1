# Run from PowerShell 7 or Windows PowerShell with a native Rust MSVC toolchain.
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
function Assert-TamusCommand {
    if ($LASTEXITCODE -ne 0) { throw "Tamus build failed with exit code $LASTEXITCODE" }
}
$stage = Join-Path 'target' ('package-' + [System.Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $stage | Out-Null
New-Item -ItemType Directory -Path 'target/packages' -Force | Out-Null
cargo build --locked --release --bin tamus --no-default-features
Assert-TamusCommand
Copy-Item -LiteralPath 'target/release/tamus.exe' -Destination "$stage/tamus-cli.exe"
$version = (& "$stage/tamus-cli.exe" --version).Split(' ')[1]
Assert-TamusCommand
& "$stage/tamus-cli.exe" demo "$stage/Example.rsf"
Assert-TamusCommand
& "$stage/tamus-cli.exe" check "$stage/Example.rsf"
Assert-TamusCommand
cargo build --locked --release --bin tamus --features windowed
Assert-TamusCommand
Copy-Item -LiteralPath 'target/release/tamus.exe' -Destination "$stage/Tamus.exe"
Copy-Item -LiteralPath 'LICENSE','RUST.md' -Destination $stage
Copy-Item -LiteralPath 'rust/fonts/LICENSE.txt' -Destination "$stage/Liberation-OFL.txt"
Compress-Archive -Path "$stage/*" -DestinationPath "target/packages/Tamus-$version-windows-x64.zip" -Force
Get-ChildItem -LiteralPath 'target/packages'

$compiler = (Get-Command makensis.exe -ErrorAction SilentlyContinue).Source
if (-not $compiler) {
    $compiler = Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe'
}
if (Test-Path -LiteralPath $compiler -PathType Leaf) {
    $installer = Join-Path $PWD "target\packages\Tamus-$version-windows-x64-setup.exe"
    $source = (Resolve-Path -LiteralPath $stage).Path
    & $compiler /V2 /INPUTCHARSET UTF8 "/DVERSION=$version" "/DSTAGE=$source" "/DOUTPUT=$installer" packaging\windows.nsi
    Assert-TamusCommand
    Get-Item -LiteralPath $installer
} elseif ($env:GITHUB_ACTIONS -eq 'true') {
    throw 'NSIS 3 is required for the Windows setup package'
} else {
    Write-Warning 'NSIS 3 is missing. Only the portable package was built.'
}
