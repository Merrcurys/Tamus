$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$classes = (Get-ChildItem build/*/classes/java/main,build/*/resources/main | ForEach-Object {$_.FullName}) -join ';'
$cp = $classes + ';' + (Get-Content cp) + ';' + (Get-Content gui.cp)
java -cp $cp Check.java round.rsf ../test.rsf
if ($LASTEXITCODE) {throw 'Ramus round trip failed'}
foreach ($file in @('round.rsf','../test-branch.rsf')) {
    $result = java -cp $cp Render.java $file
    if ($LASTEXITCODE) {throw 'Ramus failed to load diagram'}
    $result
    if ($file -eq 'round.rsf' -and ($result -notcontains 'BLOCKS=1 ARROWS=4' -or $result -notcontains 'BLOCKS=3 ARROWS=8')) {throw 'Unexpected decomposition'}
    if ($file -ne 'round.rsf' -and $result -notcontains 'BLOCKS=1 ARROWS=3') {throw 'Unexpected branch'}
}
