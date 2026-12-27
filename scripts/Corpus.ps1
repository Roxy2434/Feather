[CmdletBinding()]
param([string]$Output = (Join-Path $env:LOCALAPPDATA 'FeatherDev\corpus'), [ValidateSet('720p30','4K30','4K60')][string[]]$Profiles = @('720p30','4K30','4K60'), [ValidateRange(2,30)][int]$Seconds = 4)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force -Path $Output | Out-Null
$ffmpeg = (Get-Command ffmpeg -CommandType Application).Source
$ffprobe = (Get-Command ffprobe -CommandType Application).Source
$font = ((Join-Path $env:WINDIR 'Fonts\consola.ttf') -replace '\\','/') -replace ':','\:'
$marker = "drawtext=fontfile='$font':text='%{n}':fontsize=64:fontcolor=white:box=1:boxcolor=black:x=32:y=32"
foreach ($item in $Profiles) {
    $width = 3840; $height = 2160; $fps = 30
    if ($item -eq '720p30') { $width = 1280; $height = 720 }
    if ($item -eq '4K60') { $fps = 60 }
    $path = Join-Path $Output "Feather $item.mp4"
    & $ffmpeg -hide_banner -loglevel error -y -filter_threads 2 -f lavfi -i "testsrc2=size=${width}x${height}:rate=${fps}:duration=${Seconds}" -vf $marker -c:v libx264 -preset ultrafast -threads:v 4 -profile:v high -x264-params '8x8dct=1:cabac=1' -bf 2 -crf 25 -pix_fmt yuv420p -colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv -an -movflags +faststart $path
    if ($LASTEXITCODE -ne 0) { throw "FFmpeg failed for $item" }
    $report = & $ffprobe -v error -show_entries stream=codec_name,codec_type,profile,width,height,r_frame_rate,nb_frames,color_space -of json $path
    if ($LASTEXITCODE -ne 0) { throw "ffprobe failed for $item" }
    $streams = ($report | ConvertFrom-Json).streams
    $v = $streams[0]
    if ($streams.Count -ne 1 -or $v.codec_name -ne 'h264' -or $v.profile -ne 'High' -or $v.color_space -ne 'bt709' -or $v.width -ne $width -or $v.height -ne $height -or $v.r_frame_rate -ne "$fps/1" -or [int]$v.nb_frames -ne ($fps * $Seconds)) { throw "Unexpected corpus metadata for ${item}: $report" }
    [pscustomobject]@{ Profile = $item; Path = $path; Width = $width; Height = $height; Rate = $fps; Frames = [int]$v.nb_frames; Sha256 = (Get-FileHash $path).Hash }
}
