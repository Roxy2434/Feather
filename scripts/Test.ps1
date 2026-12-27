[CmdletBinding()]
param(
    [string]$Exe = (Join-Path (Split-Path -Parent $PSScriptRoot) 'out\Feather.exe'),
    [string]$Corpus = (Join-Path $env:LOCALAPPDATA 'FeatherDev\corpus'),
    [ValidateRange(1,1000)][int]$SmokeCycles = 1,
    [ValidateRange(1,1000)][int]$AsyncCycles = 1
)
$ErrorActionPreference = 'Stop'
$exePath = (Resolve-Path -LiteralPath $Exe).Path
$root = Join-Path $env:TEMP ('feather-test-' + [guid]::NewGuid().ToString('N'))
function Invoke-Feather([string[]]$Arguments) {
    $text = (& $exePath @Arguments | Out-String).Trim()
    [pscustomobject]@{ Code = $LASTEXITCODE; Text = $text }
}
New-Item -ItemType Directory -Path $root | Out-Null
try {
    Push-Location -LiteralPath $root
    try {
        for ($i = 0; $i -lt $SmokeCycles; $i++) {
            $r = Invoke-Feather @()
            if ($r.Code -ne 0 -or $r.Text -notmatch 'Win32 window smoke PASS' -or $r.Text -notmatch 'Win32 native thread/COM smoke PASS') { throw "Win32/COM smoke $i failed: $($r.Code), $($r.Text)" }
        }
        "Win32/COM smoke: $SmokeCycles completed"
        $missing = Invoke-Feather @('--probe', (Join-Path $root 'missing.mp4'))
        $bad = Join-Path $root 'invalid.mp4'
        [IO.File]::WriteAllBytes($bad, [byte[]](1,2,3,4))
        $corrupt = Invoke-Feather @('--probe', $bad)
        foreach ($r in @($missing, $corrupt)) {
            if ($r.Code -ne 21 -or $r.Text -notmatch 'MFCreateSourceReaderFromURL.*HRESULT=-\d+') { throw "Unexpected invalid-input result: $($r.Code) $($r.Text)" }
            $r.Text
        }
        $usage = Invoke-Feather @('--bad')
        if ($usage.Code -ne 11 -or $usage.Text -notmatch '^Usage:') { throw "Unexpected usage result: $($usage.Code), $($usage.Text)" }
        $clips = @{}
        foreach ($item in @('720p30','4K30','4K60')) {
            # Exercise UTF-16 file paths independently of source-file encoding and the system code page.
            $clip = Join-Path $root ("Feather $item " + [char]0x0111 + '.mp4')
            Copy-Item -LiteralPath (Join-Path $Corpus "Feather $item.mp4") -Destination $clip
            $clips[$item] = $clip
            $r = Invoke-Feather @('--probe', $clip)
            $dims = if ($item -eq '720p30') { '1280x720' } else { '3840x2160' }
            if ($r.Code -notin @(0,24) -or $r.Text -notmatch 'GPU-backed D3D11 sample PASS' -or $r.Text -notmatch "Video Processor readback: $dims,.*nonuniform=true, D3D11_QUERY_EVENT complete" -or $r.Text -notmatch "DXGI hidden Present: HRESULT=0 buffer=$dims") { throw "$item GPU probe failed: $($r.Code), $($r.Text)" }
            if ($r.Code -eq 24 -and $r.Text -notmatch 'Hardware decoder INCONCLUSIVE') { throw "Unexpected decoder classification for $item" }
            "$item `n$($r.Text)"
            $r = Invoke-Feather @('--decode-probe', $clip)
            $rate = if ($item -eq '4K60') { 60 } else { 30 }
            $frames = [int]((& ffprobe -v error -select_streams 'v:0' -show_entries 'stream=nb_frames' -of 'default=nw=1:nk=1' $clip) | Select-Object -First 1)
            if ($LASTEXITCODE -ne 0 -or $frames -lt $rate) { throw "Could not verify corpus frame count: $item" }
            if ($r.Code -ne 0 -or $r.Text -notmatch "Decode-only: samples=$frames .*eof=true") { throw "$item decode-to-EOF mismatch: $($r.Code), $($r.Text)" }
            $r.Text
            $drained = 0
            for ($j = 0; $j -lt $AsyncCycles; $j++) {
                $r = Invoke-Feather @('--async-probe', $clip)
                if ($r.Code -ne 0 -or $r.Text -notmatch 'OnFlush acknowledged; residual_completion=([01])') { throw "$item async smoke failed: $($r.Code), $($r.Text)" }
                $drained += [int]$Matches[1]
            }
            "$item async ReadSample/Flush: $AsyncCycles completed, residual completions drained: $drained"
            $r = Invoke-Feather @('--preview-test', $clip)
            $expected = $frames + 12
            if ($r.Code -ne 0 -or $r.Text -notmatch "presents=$expected loop_seeks=1 present_status_nonzero=0 hidden_test=1 test_pause_ms=\d+ test_stop_with_read_credit=true") { throw "$item hidden preview failed: $($r.Code), $($r.Text)" }
            $r.Text
        }
        $r = Invoke-Feather @('--replace-test', $clips['720p30'], $clips['4K60'])
        if ($r.Code -ne 0 -or ([regex]::Matches($r.Text, 'loop_seeks=1').Count -ne 2)) { throw "Replace failed: $($r.Code), $($r.Text)" }
        "Replace after full drain (same process): $($r.Text)"
        $desktop = Invoke-Feather @('--desktop-probe')
        if ($desktop.Code -notin @(0,71) -or $desktop.Text -notmatch '^Desktop probe:') { throw "Desktop discovery failed: $($desktop.Code), $($desktop.Text)" }
        $desktop.Text
    } finally { Pop-Location }
} finally { Remove-Item -LiteralPath $root -Force -Recurse }
