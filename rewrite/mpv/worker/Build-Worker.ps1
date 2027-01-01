[CmdletBinding()]
param([ValidateSet('normal','diagnostic','both')][string]$Configuration='both')
$ErrorActionPreference='Stop'
. 'D:\project\blood-tools\Use-Blood.ps1'
$tree=Split-Path -Parent $PSScriptRoot
$manifest=Join-Path $PSScriptRoot Cargo.toml
$selected=if($Configuration -eq 'both'){@('normal','diagnostic')}else{@($Configuration)}
foreach($config in $selected){
 $target=Join-Path $tree $(if($config -eq 'normal'){'target'}else{'target-diagnostic'})
 $featureArguments=if($config -eq 'diagnostic'){@('--features','diagnostic-faults')}else{@('--no-default-features')}
 $logs=[Collections.Generic.List[string]]::new()
 foreach($verb in @('check','test','build')){
  $cargoArguments=@($verb,'--manifest-path',$manifest,'--locked','--offline','--target-dir',$target)+$featureArguments
  if($verb -eq 'build'){$cargoArguments+='--release'}
  $lines=@(& cargo @cargoArguments 2>&1);$code=$LASTEXITCODE
  foreach($line in $lines){$logs.Add($line.ToString());Write-Output $line}
  if($code -ne 0){throw "Worker $config cargo $verb failed: $code"}
 }
 $exe=Join-Path $target 'release\feather-integrated-mpv-worker.exe'
 $inputs=@(foreach($dir in @('worker','reference\frame-video')){Get-ChildItem -LiteralPath (Join-Path $tree $dir) -File -Recurse|Where-Object {$_.Extension -eq '.rs' -or $_.Name -in @('Cargo.toml','Cargo.lock')}|ForEach-Object{@{path=[IO.Path]::GetRelativePath($tree,$_.FullName).Replace('\','/');sha256=(Get-FileHash -LiteralPath $_.FullName).Hash.ToLowerInvariant()}}})
 @{configuration=$config;scope='Worker check/test/release only. No media/native app/GPU execution. Diagnostic fault feature excluded from normal release.';features=$(if($config -eq 'diagnostic'){@('diagnostic-faults')}else{@()});executable=$exe;exeSha256=(Get-FileHash -LiteralPath $exe).Hash.ToLowerInvariant();inputs=$inputs;commands='cargo check/test/build --locked --offline, build --release; separate target roots';cargo=@(& cargo -Vv);rustc=@(& rustc -Vv);sdk=$env:WindowsSDKVersion;msvc=$env:VCToolsVersion;logs=$logs.ToArray()}|ConvertTo-Json -Depth 8|Set-Content -LiteralPath (Join-Path $target worker-build.json) -Encoding utf8
 Write-Output "PASS worker configuration $config"
}
