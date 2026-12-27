[CmdletBinding()]
param(
    [string]$Toolchain = 'D:\project\blood-tools',
    [string]$Corpus = (Join-Path $env:LOCALAPPDATA 'FeatherDev\corpus'),
    [ValidateRange(1,1000)][int]$SmokeCycles = 1,
    [ValidateRange(1,1000)][int]$AsyncCycles = 1
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
& (Join-Path $Toolchain 'Use-Blood.ps1')
if ($env:VCToolsVersion -ne '14.36.32532') { throw 'Expected pinned app-local VC143 CRT from MSVC 14.36.32532.' }
$vcRoot = (Resolve-Path -LiteralPath (Join-Path $env:VCToolsInstallDir '..\..\..')).Path
$redistRoot = Join-Path $vcRoot 'Redist\MSVC'
$redist = Join-Path $redistRoot '14.36.32532\x64\Microsoft.VC143.CRT\vcruntime140.dll'
if (-not (Test-Path -LiteralPath $redist -PathType Leaf)) { throw "Missing official VC143 app-local redistributable: $redist" }
$signature = Get-AuthenticodeSignature -LiteralPath $redist
if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '(?:^|, )O=Microsoft Corporation(?:,|$)') { throw "Could not verify signature of $redist : $($signature.Status)" }
$stage = Join-Path $env:TEMP ('feather-package-' + [guid]::NewGuid().ToString('N'))
$payload = Join-Path $stage 'payload'
$extracted = Join-Path $stage 'extracted'
$out = Join-Path $root 'out'
$archive = Join-Path $out 'Feather-0.1.1-dev-win-x64.zip'
$exe = Join-Path $out 'Feather.exe'
$stagedArchive = Join-Path $stage 'feather.zip'
New-Item -ItemType Directory -Path $payload | Out-Null
try {
    Copy-Item -LiteralPath $exe,$redist,(Join-Path $root 'README.md') -Destination $payload
    Compress-Archive -Path (Join-Path $payload '*') -DestinationPath $stagedArchive
    Expand-Archive -LiteralPath $stagedArchive -DestinationPath $extracted
    $extractedExe = Join-Path $extracted 'Feather.exe'
    if ((Get-FileHash $exe).Hash -ne (Get-FileHash $extractedExe).Hash) { throw 'Extracted executable differs from build.' }
    & (Join-Path $PSScriptRoot 'Test.ps1') -Exe $extractedExe -Corpus $Corpus -SmokeCycles $SmokeCycles -AsyncCycles $AsyncCycles
    Copy-Item -LiteralPath $stagedArchive -Destination $archive -Force
    $hash = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash *$(Split-Path -Leaf $archive)" | Set-Content -LiteralPath "$archive.sha256" -Encoding Ascii
    "Package: $archive"
    "SHA-256: $hash"
} finally { Remove-Item -LiteralPath $stage -Force -Recurse }
