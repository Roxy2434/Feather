[CmdletBinding()]
param([string]$Toolchain = 'D:\project\blood-tools')
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location -LiteralPath $root
try {
    & (Join-Path $Toolchain 'Use-Blood.ps1')
    $compiler = (Get-Command blood.exe -CommandType Application).Source
    $expected = '2B3FDFA7FCA5C2E0A0E9CB160685F385D90509BCD801A13BA0C875792C9D0555'
    if ((Get-FileHash -LiteralPath $compiler -Algorithm SHA256).Hash -ne $expected) { throw 'Wrong Blood release binary; expected official pinned Windows x64 Blood 0.0.24.' }
    $clang = & clang --version
    if ($LASTEXITCODE -ne 0 -or $clang -notcontains 'clang version 21.1.8' -or $clang -notcontains 'Target: x86_64-pc-windows-msvc') { throw 'Expected Clang 21.1.8 / x86_64-pc-windows-msvc.' }
    $lld = & lld-link --version
    if ($LASTEXITCODE -ne 0 -or $lld -ne 'LLD 21.1.8') { throw 'Expected LLD 21.1.8.' }
    if ($env:WindowsSDKVersion.TrimEnd('\') -ne '10.0.22000.0' -or $env:VCToolsVersion -ne '14.36.32532') { throw 'Expected Windows SDK 10.0.22000.0 and MSVC 14.36.32532.' }
    $env:BLOOD_DB = Join-Path $env:LOCALAPPDATA 'FeatherDev\blood-db'
    & $compiler --version
    & $compiler check
    if ($LASTEXITCODE -ne 0) { throw 'Blood check failed.' }
    & $compiler test
    if ($LASTEXITCODE -ne 0) { throw 'Blood tests failed.' }
    New-Item -ItemType Directory -Force -Path out | Out-Null
    & $compiler build --release -o out/Feather.exe
    if ($LASTEXITCODE -ne 0) { throw 'Blood release build failed.' }
    $peHeaders = & dumpbin /nologo /headers out/Feather.exe
    if ($LASTEXITCODE -ne 0 -or -not ($peHeaders -match '8664 machine \(x64\)')) { throw 'Feather.exe is not a verified x64 PE.' }
    & dumpbin /nologo /dependents out/Feather.exe
    if ($LASTEXITCODE -ne 0) { throw 'Import inspection failed.' }
} finally {
    Pop-Location
}
