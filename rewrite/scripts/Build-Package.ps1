[CmdletBinding()]
param([Parameter(Mandatory)][string]$Source,[Parameter(Mandatory)][string]$Output,[string]$BloodCache,
    [string[]]$AdditionalSource = @(),[string]$Toolchain = 'D:\project\blood-tools')
$ErrorActionPreference='Stop'
. (Join-Path $Toolchain 'Use-Blood.ps1')
$compiler=(Get-Command blood.exe -CommandType Application).Source
if ((Get-FileHash -LiteralPath $compiler).Hash -ne '2B3FDFA7FCA5C2E0A0E9CB160685F385D90509BCD801A13BA0C875792C9D0555') { throw 'Pinned Blood 0.0.24 required' }
if ($env:WindowsSDKVersion.TrimEnd('\') -ne '10.0.22000.0' -or $env:VCToolsVersion -ne '14.36.32532') { throw 'Pinned SDK/MSVC required' }
$clang=& clang --version
$lld=& lld-link --version
if ($clang -notcontains 'clang version 21.1.8' -or $lld -ne 'LLD 21.1.8') { throw 'Pinned Clang/LLD required' }
$Source=[IO.Path]::GetFullPath($Source)
$Output=[IO.Path]::GetFullPath($Output)
foreach($protected in @('C:\Users\Me\projects\Feather',(Join-Path $env:LOCALAPPDATA 'FeatherDev'))) {
    if ($Output.StartsWith($protected+'\',[StringComparison]::OrdinalIgnoreCase)) { throw "Refusing protected output $Output" }
}
$project=Split-Path -Parent $PSScriptRoot
$work=Join-Path $project 'work'
New-Item -ItemType Directory -Force -Path $work,(Split-Path -Parent $Output) | Out-Null
$env:BLOOD_CACHE_DIR=if($BloodCache){[IO.Path]::GetFullPath($BloodCache)}else{Join-Path $work 'blood-cache'}
New-Item -ItemType Directory -Force -Path $env:BLOOD_CACHE_DIR | Out-Null
$stage=Join-Path $work ('build-'+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $stage | Out-Null
Remove-Item Env:BLOOD_DB -ErrorAction SilentlyContinue
$log=[Collections.Generic.List[string]]::new()
Push-Location $stage
try {
    $inputs = @(Get-ChildItem -LiteralPath $Source -Filter '*.blood' -File)
    if ($AdditionalSource.Count) { $inputs += Get-Item -LiteralPath $AdditionalSource }
    $inputs | Copy-Item -Destination $stage
    foreach($arguments in @(@('check'),@('test'),@('build','--release','-o',$Output))) {
        $lines=& $compiler @arguments 2>&1
        $code=$LASTEXITCODE
        foreach($line in $lines){$log.Add($line.ToString());Write-Output $line}
        if($code -ne 0){throw "Blood $($arguments -join ' ') failed: $code"}
    }
    $headers=& dumpbin.exe /nologo /headers $Output
    if($LASTEXITCODE -ne 0 -or -not($headers -match '8664 machine \(x64\)')) {throw 'Expected x64 PE'}
    $inputs=@($inputs | Sort-Object Name | ForEach-Object { @{name=$_.Name;sha256=(Get-FileHash -LiteralPath $_.FullName).Hash.ToLower()} })
    @{exe_sha256=(Get-FileHash -LiteralPath $Output).Hash.ToLower();compiler_sha256=(Get-FileHash -LiteralPath $compiler).Hash.ToLower();sdk=$env:WindowsSDKVersion;msvc=$env:VCToolsVersion;clang=$clang;lld=$lld;release=$true;inputs=$inputs;validation=$log.ToArray()} | ConvertTo-Json -Depth 7 | Set-Content -LiteralPath ($Output+'.build.json') -Encoding utf8
} finally {
    Pop-Location
    $resolved=[IO.Path]::GetFullPath($stage)
    if(-not $resolved.StartsWith([IO.Path]::GetFullPath($work)+'\',[StringComparison]::OrdinalIgnoreCase)){throw 'Stage outside work'}
    Remove-Item -LiteralPath $resolved -Recurse -Force
}
