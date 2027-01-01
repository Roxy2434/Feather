[CmdletBinding()]
param([Parameter(Mandatory)][string]$Output,[string]$Toolchain = 'D:\project\blood-tools',[string]$SceneRuntime,[string]$MpvDll,[string]$MpvWorker)
$ErrorActionPreference = 'Stop'
$target = [IO.Path]::GetFullPath($Output)
if (Test-Path -LiteralPath $target) { throw 'Choose a new output directory.' }
New-Item -ItemType Directory -Path $target | Out-Null
foreach ($unit in @(
    @{ Name = 'app'; Binary = 'Feather.exe' },
    @{ Name = 'video'; Binary = 'Feather.Video.exe' },
    @{ Name = 'thumbnail'; Binary = 'Feather.Thumbnail.exe' }
)) {
    & (Join-Path $PSScriptRoot 'scripts/Build-Package.ps1') `
        -Source (Join-Path $PSScriptRoot ('packages/' + $unit.Name)) `
        -Output (Join-Path $target $unit.Binary) -Toolchain $Toolchain
}
foreach ($name in 'Feather.UI.exe','Feather.Web.exe') {
    Copy-Item -LiteralPath (Join-Path $target 'Feather.exe') -Destination (Join-Path $target $name)
}
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'ui') -Destination $target -Recurse
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'runtime/WebView2Loader.dll') -Destination $target
New-Item -ItemType Directory -Path (Join-Path $target 'licenses') | Out-Null
foreach ($name in 'LICENSE.txt','NOTICE.txt') {
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot "runtime/$name") -Destination (Join-Path $target "licenses/WebView2-$name")
}
if ($SceneRuntime) {
    Copy-Item -LiteralPath (Join-Path $SceneRuntime 'Feather.Scene.exe') -Destination $target
    foreach ($name in 'Frame-Rust-LICENSE.txt','Frame-Rust-NOTICE.md','Frame-Rust-THIRD-PARTY-NOTICES.txt') {
        Copy-Item -LiteralPath (Join-Path $SceneRuntime $name) -Destination (Join-Path $target 'licenses')
    }
} else {
    $sceneSource = Join-Path $PSScriptRoot 'work/rust-scene'
    $manifest = Join-Path $sceneSource 'Cargo.toml'
    if (Test-Path -LiteralPath $manifest -PathType Leaf) {
        $sceneTarget = if ($env:CARGO_TARGET_DIR) {
            [IO.Path]::GetFullPath($env:CARGO_TARGET_DIR)
        } else {
            Join-Path $sceneSource 'target'
        }
        cargo build --manifest-path $manifest --target-dir $sceneTarget --locked --offline --release -p feather-scene-worker --bin feather-scene-worker
        if ($LASTEXITCODE -ne 0) { throw "Rust Scene build failed with exit code $LASTEXITCODE." }
        $sceneBinary = Join-Path $sceneTarget 'release/feather-scene-worker.exe'
        Copy-Item -LiteralPath $sceneBinary -Destination (Join-Path $target 'Feather.Scene.exe')
        foreach ($license in @{
            'LICENSE' = 'Frame-Rust-LICENSE.txt'
            'FEATHER-INTEGRATION.md' = 'Frame-Rust-NOTICE.md'
            'THIRD_PARTY_NOTICES.txt' = 'Frame-Rust-THIRD-PARTY-NOTICES.txt'
        }.GetEnumerator()) {
            $notice = Join-Path $sceneSource $license.Key
            Copy-Item -LiteralPath $notice -Destination (Join-Path $target ('licenses/' + $license.Value))
        }
    }
}
if ($MpvDll -or $MpvWorker) {
    if (!$MpvDll -or !$MpvWorker) { throw 'Provide both the local libmpv DLL and the Rust WE Video worker.' }
    $library = (Resolve-Path -LiteralPath $MpvDll).Path
    if ((Get-FileHash -LiteralPath $library).Hash -ne 'CF0C240D16CB0C0761C700E9F1BA0A93F0722B77E2241B6521C1CD625665D069') { throw 'Wrong local libmpv library.' }
    if ([IO.Path]::GetPathRoot($library) -ne [IO.Path]::GetPathRoot($target)) { throw 'Use an output directory on the libmpv volume to reuse the DLL by hard link.' }
    Copy-Item -LiteralPath $MpvWorker -Destination (Join-Path $target 'Feather.Mpv.exe')
    New-Item -ItemType HardLink -Path (Join-Path $target 'libmpv-2.dll') -Target $library | Out-Null
}
