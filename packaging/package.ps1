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
